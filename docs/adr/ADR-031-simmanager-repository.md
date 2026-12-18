# ADR-031: Move SimManager to a dedicated R3AKT repository

- Date: 2026-12-16
- Last reviewed revision: a92c72d
- Owner/approver: DigitalRust owner; approved 2026-12-16
- Decision status: Adopted
- Implementation status: Partial (phases 1, 2 done; phase 3 partly evidenced; phase 4 done; phase 5 not done)
- Related decisions: ADR-014, ADR-025, ADR-027, ADR-029, ADR-030

## Context

SimManager is the Rune app `clients/dionysus-ui-rune/examples/groundsim_hybrid.rs` (4,487 lines) with its modules `examples/experiment_manager/` and `examples/rch_map/` (3,123 lines; 7,610 in all), plus the GroundSim game and tools in `examples/groundsim`: the library, `hybrid_director`, `rch_marker_sender`, the agents and training binaries, scenarios and trained data. The GroundSim experiment templates are in `experiments/` and the documentation is in `docs/simulation/`. SimManager shares its maps with the Reticulum Community Hub over Fabric/LXMF. It is an R3AKT application, not part of DigitalRust's specification scope. [FreeTAKTeam/r3akt-uas](https://github.com/FreeTAKTeam/r3akt-uas) sets the precedent: a standalone EPL-2.0 R3AKT app that pins the shared FreeTAKTeam libraries (RCH, LXMF-rs) by git revision. The earlier plan in [docs/simulation](https://github.com/DafrionTech/DigitalRust/blob/876e8609914fccdb5088b525320bb6b15d84d57f/docs/simulation/README.md#migration-to-rch) was to copy GroundSim into RCH.

## Decision

1. Move the SimManager app and GroundSim (game, director, map sender, data, templates and their documentation) to a new repository, `FreeTAKTeam/r3akt-simmanager`. The name follows `r3akt-uas` and avoids a clash with the existing `FreeTAKTeam/FreeTAKServer-Simulator`.
2. Keep `digitalrust-simulation`, `digitalrust-simulation-krabmaga`, `digitalrust-simulation-fabric`, `digitalrust-simulation-hybrid` and `digitalrust-simulation-c2sim` (the ADR-028 C2SIM core layer and SMX profile, which GroundSim composes) in DigitalRust. The adopted choices of ADR-027 and ADR-029 stand. These crates do not depend on the DigitalRust core, and other DigitalRust code uses them, for example `crates/digitalrust-simulation-hybrid/examples/service_management.rs`.
3. The new repository pins a DigitalRust git revision. From it, it uses the five simulation crates, `dionysus-theme`, `dionysus-visualization` and `dionysus-ui-rune` (for `architecture_view` and `render::Skin`). No code is copied, so no business logic is duplicated. Both repositories are EPL-2.0, so nothing is relicensed. The history of the moved paths is imported with `git filter-repo`.
4. ADR ownership: the RCH map-sharing parts of ADR-027 and all of ADR-030 move with the code. ADR-029 and the library parts of ADR-027 stay. Until cut-over these ADRs stay here with their current status.

## Plan

1. The owner approves this ADR. Done on 2026-12-16, with the repository name.
2. Create the repository and import the history. Restructure it as a workspace, with `apps/simmanager` as a real binary instead of an example and `crates/groundsim`. Pin the DigitalRust, RCH and LXMF-rs revisions. Carry over the code-quality rules and agent instructions.
3. Acceptance in the new repository: tests, Clippy and fmt pass; the app builds and runs; one live map-sharing run on the staging hub succeeds.
4. Remove the moved code from DigitalRust and leave a pointer in `docs/simulation/`. Update this register, the ADR-025 crate-map placement (it lists `groundsim`) and the workspace members. DigitalRust CI stays green, including the libraries' tests.
5. Move or link the open issues.

Status on 2026-12-16:

- Step 2: done. [FreeTAKTeam/r3akt-simmanager](https://github.com/FreeTAKTeam/r3akt-simmanager) is public, with the moved history; it pins DigitalRust 876e860 (the merge of the `digitalrust-simulation-c2sim` crate, PR #212), RCH and LXMF-rs by revision.
- Step 3: partly evidenced. In r3akt-simmanager at c99c87c, locally: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` and 131 tests (`cargo test --workspace --all-features`) pass, and `simmanager` builds. Not done: the app was not launched, the live map-sharing run on the staging hub was not made, and that repository has no CI.
- Owner decision, 2026-12-16: do step 4 before step 3's live run. This changes the plan's order; the live run remains outstanding evidence.
- Step 4: done by PR #213 (removal, pointer in `docs/simulation/README.md`, register, ADR-025 placement, workspace members). CI passed on the PR (bad6fe8) and on `main` after the merge (bcecb64): jobs `workspace`, `msrv` and `separate-workspaces`.
- Step 5: not done. Issue #195 (library) stays here.
- Open in r3akt-simmanager: the SimManager app depends on the `groundsim` crate to resolve the C2SIM layers when it reads templates (alternatives: resolve them in `digitalrust-simulation-hybrid`'s template reader, an interface change needing review, or a second copy of the resolver); the test `rch_map::tests::supervises_a_fake_sender_through_ready_drain_and_unsent` fails intermittently with "Text file busy" (os error 26).

## Consequences and risks

- **Rune lockstep:** the new repository must use exactly the Rune revision of the pinned DigitalRust revision. `dionysus-visualization` does not depend on Rune, but `dionysus-ui-rune`'s `architecture_view` and `render` hand Rune types (`El`, `Cx`) to the app. Every Rune bump becomes a change in two repositories.
- **Heavy dependency:** `dionysus-ui-rune` also pulls in the Filmology server stack (`digitalrust-conformance`, `digitalrust-runtime`, `digitalrust-axum`, `axum`, `tokio`). A later step may split `architecture_view` into a small crate. That split is not decided here.
- **CI cost:** GitHub Actions in the new repository uses hosted CI minutes and needs the owner's authorization.
- **Copyright notices:** the code was written in the DafrionTech repository, and EPL-2.0 permits redistribution. The notices to carry are the owner's decision.
- **Lost end-to-end coverage:** DigitalRust loses GroundSim's end-to-end use of its simulation libraries, so the libraries' own tests must carry that coverage. On a92c72d the in-crate tests are:
  - `digitalrust-simulation`: 5 unit tests (metamodel layers, cycles and schema invariants; atomic lifecycle on a publisher error).
  - `digitalrust-simulation-krabmaga`: 1 test (`schedules_lifecycle_and_uses_spatial_index`).
  - `digitalrust-simulation-fabric`: 5 tests against a temporary local broker journal (scope isolation, retained tail, redelivery of unacknowledged batches, open validation).
  - `digitalrust-simulation-hybrid`: 9 tests, all in `lib.rs` (Simlin stepping, coordinator determinism and conservation, synchronization, reservation ledger, delay, pause and resume, startup validation).

  Gaps: `templates.rs`, `runs.rs` and `analysis.rs` (1,641 lines of ADR-030 templates, planning, receipts and reproduction) have no in-crate tests. Only the moving code exercises them: GroundSim's `tests/experiment_manager.rs` and the Rune app. No library test exercises Fabric beyond hand-built events: a simulation run publishing through `Fabric` and the real-time observer-disconnect checks exist only in GroundSim (`tests/live_observer.rs`, `hybrid_publishes_synthetic_events_to_isolated_fabric_journal` in `tests/hybrid_experiments.rs`). krABMaga with a multi-agent domain runs only in GroundSim's `end_to_end.rs` and `legacy_baseline.rs`. CI compiles `service_management` but does not run it. Phase 4 must close these gaps first, either with library tests or by running that example in CI. Closed on 2026-12-16 by PR #210: library tests for the Experiment Manager, Fabric publishing with observer disconnect and a multi-agent krABMaga domain, CI runs `service_management`, and `Observer::open` now resumes an existing consumer. Real-time pacing and console checks stay with the host app.

## Alternatives

- **Move the libraries too:** rejected for now. It would reverse ADR-027 and ADR-029 and make DigitalRust depend on FreeTAKTeam for its simulation layer.
- **Keep SimManager in DigitalRust:** this keeps an R3AKT application outside DigitalRust's scope in the repository and CI.
- **Copy GroundSim into RCH (the earlier plan):** this adds a game and a desktop app to the hub's repository.

## Evidence

Phase 2 and the local part of phase 3 as listed under Plan (local runs, no CI in r3akt-simmanager). Phase 4: this repository's CI is green on `main` at bcecb64, after the removal (PR #213). Missing: the app launch and the live map-sharing run (phase 3).

## Open owner decisions

CI authorization; the copyright notices. (Whether the libraries move later was settled by ADR-032 on 2026-12-17.) The repository name `FreeTAKTeam/r3akt-simmanager` was approved on 2026-12-16.

## Change history

- 2026-12-16: Proposed; maintainer approval pending. No code, dependency or interface change.
- 2026-12-16: Owner approved the ADR and the repository name `FreeTAKTeam/r3akt-simmanager`. Decision status Adopted; implementation status stays Not started. No code, dependency or interface change.
- 2026-12-16: Owner decided that the ADR-028 C2SIM layers are not copied into the new repository: the new crate `digitalrust-simulation-c2sim` ships them, so decisions 2 and 3 now name five simulation crates consumed by revision. No other dependency or interface change.
- 2026-12-16: Phase 2 done (r3akt-simmanager public, pinned to DigitalRust 876e860). Phase 3 partly evidenced (local fmt, Clippy, 131 tests, app build; no GUI launch, no live run, no CI). Owner decided to do phase 4 before phase 3's live run; phase 4 implemented in this PR, pending CI. Implementation status Partial. Decision status unchanged.
- 2026-12-16: Phase 4 done: PR #213 merged (bcecb64), CI green on the PR and on `main`. Phase 3's app launch and live run and phase 5 remain open. Implementation status stays Partial. Decision status unchanged.
- 2026-12-18: The open owner decision on moving the libraries later is settled by ADR-032: they moved to DafrionTech/dafrion-sim, and r3akt-simmanager pins them there (its PR #1). Implementation status unchanged.
