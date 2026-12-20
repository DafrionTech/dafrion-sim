# ADR-032: Move the simulation libraries to a DafrionTech simulation foundation and share one SD engine with Dafrion

- Date: 2026-12-17
- Last reviewed revision: 06826d0
- Owner/approver: DigitalRust owner; approved 2026-12-17
- Decision status: Adopted
- Implementation status: Partial (steps 1 to 4 done, step 2 without CI; step 5 done; step 6 implemented locally in Dafrion, not verified)
- Related decisions: ADR-025, ADR-027, ADR-028, ADR-029, ADR-030, ADR-031

## Context

After ADR-031, `FreeTAKTeam/r3akt-simmanager` holds the battle-management implementation: GroundSim, its director, agents and training, RCH map sharing and the SimManager Rune app. It pins five DigitalRust crates: `digitalrust-simulation`, `-krabmaga`, `-fabric`, `-hybrid` and `-c2sim`. No other DigitalRust crate uses them.

The owner wants a reusable simulator, separate from the battle, that runs other metamodels and equations. The first case is the construction-enterprise System Dynamics models of [Dafrion #367](https://github.com/DafrionTech/Dafrion/issues/367). Dafrion runs SD in its own crate, `dafrion-dynamics` (proprietary). That crate has a second Simlin wrapper (`src/engine.rs`: load once, run to the end many times with constant overrides, plus a run ledger), at the same Simlin revision (`40ae5e95f3b9a421405d26eb3cce257b33c19b4f`) as `digitalrust-simulation-hybrid/src/sd.rs` (step by step, for SD and ABM coupling). The owner wants SD and agent simulation consolidated.

## Decision

1. Create a DafrionTech repository, `DafrionTech/dafrion-sim` (name chosen by the owner on 2026-12-17), licensed EPL-2.0. Move the five simulation crates there with their history (`git filter-repo`), tests and examples, without code changes. Crate names stay as they are; a rename is a later decision.
2. ADR-027 (library parts), ADR-028, ADR-029 and the library parts of ADR-030 move with the code. Until cut-over they stay here with their current status.
3. `r3akt-simmanager` pins `dafrion-sim` for the simulation crates and keeps the DigitalRust pin only for `dionysus-theme`, `dionysus-visualization` and `dionysus-ui-rune`. The Rune lockstep of ADR-031 does not change.
4. In `dafrion-sim`, one SD engine: `sd.rs` moves to a new crate, `digitalrust-simulation-sd`, whose only dependencies are Simlin and serde. `-hybrid` re-exports it unchanged. The crate gains a batch API: compile once; run to the end with overrides; read series; a run and step ledger; `Send + Sync`. The batch API is newly written under EPL-2.0, and no proprietary code is copied into it.
5. Dafrion's `dafrion-dynamics` runs Simlin through `digitalrust-simulation-sd`. Its DAF-specific parts (compile, port, binding, checks, benchmark, service) stay proprietary in Dafrion. That change is recorded by a Dafrion ADR.

## Plan

1. The owner approves this ADR, the repository name and the licence. Dafrion records its ADR.
2. Create the repository and import the history. Gate: fmt, Clippy `-D warnings`, the same test count as here, `service_management` runs, and CI (authorization needed).
3. Re-point `r3akt-simmanager`. Gate: fmt, Clippy and 131 tests `--all-features`; `simmanager` builds.
4. Remove the crates here, leave a pointer in `docs/simulation/README.md`, and update ADR-025 and ADR-027 to ADR-031. Gate: CI green.
5. Add `digitalrust-simulation-sd` with the batch API and its own tests (constant rate, Euler decay, stepwise run equal to batch run). Gate: the hybrid tests and r3akt's tests after the pin bump.
6. Dafrion switches `engine.rs` to the shared crate. Gate:
   - all `dafrion-dynamics` tests, including the byte-identical equivalence tests and `beer_game`
   - an unchanged `ExecutionV1` ledger
   - an unchanged record digest for the TELUS case
   - no slowdown of a 200-member run

Status on 2026-12-19:

- Step 1: done. The owner approved this ADR, the name `DafrionTech/dafrion-sim`, EPL-2.0 and a public repository.
- Step 2: done except CI. [DafrionTech/dafrion-sim](https://github.com/DafrionTech/dafrion-sim) is public at f49aabe. It holds the five crates with their history (36 commits, filtered from `main` at 06826d0 with `git filter-branch`), byte-identical to this repository's copies, and `Cargo.lock` pruned from this repository's with no version change. Locally, on toolchain 1.99.1: fmt, Clippy `-D warnings`, 41 tests (1 ignored, as here) and the `service_management` example pass. No CI workflow, pending the owner's authorization.
- Step 3: done. [r3akt-simmanager PR #1](https://github.com/FreeTAKTeam/r3akt-simmanager/pull/1) (merged as f55e8f2) pins dafrion-sim f49aabe for the five crates and keeps DigitalRust 876e860 for the Dionysus crates and Rune. `Cargo.lock` changes only those five sources. Locally: fmt, Clippy, 131 tests and the `simmanager` build pass. The app was not launched, and there is no CI there.
- Step 4: done in [DigitalRust PR #216](https://github.com/DafrionTech/DigitalRust/pull/216), merged on 2026-12-20 as 1af4198 with CI green (`workspace`, `msrv`, `separate-workspaces`). The five crates are removed, and `Cargo.lock` only drops their 159 packages. The workspace CI job no longer installs Fontconfig or runs `service_management`. The `simulation` area is gone from the crate-map placement, and the map is regenerated. The `docs/simulation` files moved to dafrion-sim's `docs/simulation`, with a pointer left here. The specification, ADR-025 and ADR-027 to ADR-031 point to dafrion-sim, and dafrion-sim's copies of ADR-027 to ADR-030 are authoritative for the library parts.
- Step 5: implemented in [dafrion-sim PR #1](https://github.com/DafrionTech/dafrion-sim/pull/1) (2f26632), merged on 2026-12-19 as a332b64. `digitalrust-simulation-sd` depends only on serde and Simlin 40ae5e95. It holds the stepwise adapter moved from `-hybrid` (which re-exports it unchanged) and a newly written batch API. The batch API's signatures mirror `dafrion-dynamics`' `engine.rs` so step 6 can be a thin layer; the bodies are new EPL code. `engine.rs`'s `at`, `at_times` and `iter_col` are not in it and step 6 builds them on `values` and `searchsorted`. Rechecked locally on 2026-12-19: fmt, Clippy `-D warnings`, 46 tests (1 ignored) in dafrion-sim; r3akt-simmanager pinned to 2f26632 in a scratch worktree: Clippy and 131 tests pass. No CI in either repository. [r3akt-simmanager PR #2](https://github.com/FreeTAKTeam/r3akt-simmanager/pull/2) pins a332b64 (Clippy, 131 tests and the `simmanager` build pass locally; `Cargo.lock` changes only the dafrion-sim sources and adds the new crate), merged on 2026-12-19 as 1f1c025.
- Step 6: implemented locally in Dafrion bdf4b8c (not pushed), pinning dafrion-sim 2f26632, whose crates are identical to a332b64. Proposed in the Dafrion ADR `docs/adr/ADR-shared-sd-engine.md` (56b8d72, local), owner approval pending. Gate not run. Open: Dafrion's `deny.toml` does not allow the dafrion-sim git source, and an unused `simlin-engine` workspace dependency remains.

## Consequences and risks

- DigitalRust no longer contains simulation. Its CI loses the `service_management` run and the libraries' tests, which move with the crates.
- `r3akt-simmanager` will pin two repositories.
- New repository CI uses hosted minutes and needs authorization.
- Calls into Simlin must mirror `dafrion-dynamics`' entry points exactly (compile options, LTM overlay). Otherwise the equivalence tests fail.

## Alternatives

- **Keep the libraries in DigitalRust:** lower risk. DigitalRust is already a DafrionTech EPL-2.0 repository, and Dafrion already pins it (`digitalrust-view`, ADR-023), so steps 2 to 4 would not be needed. The owner chose the separate repository on 2026-12-17.
- **Unify the run, sweep and receipt frameworks now** (ADR-030 `runs` with Dafrion's `RunOptionsV1` and `ExecutionV1`): deferred. Both are wire contracts, and Dafrion's are byte-tested.
- **Move all of `dafrion-dynamics` into the foundation:** rejected. It would open-source DAF-specific compilation and checks.
- **Move C2SIM to r3akt-simmanager:** deferred. It moves unchanged with the other crates.

## Evidence

Step 2: local runs in dafrion-sim at f49aabe, as listed under Plan. There is no CI there yet.

## Open owner decisions

EPL-2.0 for the repository approved 2026-12-17. Open: CI authorization; copyright notices (as in ADR-031); later crate rename and C2SIM placement.

## Change history

- 2026-12-17: Proposed. No code, dependency, interface or wire change.
- 2026-12-17: Owner chose the repository name `DafrionTech/dafrion-sim`. Decision status stays Proposed.
- 2026-12-17: Owner approved ADR-032, the name `DafrionTech/dafrion-sim`, EPL-2.0 and a public repository. Decision status Adopted; implementation status Not started.
- 2026-12-17: Step 2 done except CI: dafrion-sim created and the crates imported unchanged. Implementation status Partial.
- 2026-12-17: Step 3 implemented in r3akt-simmanager PR #1, not merged.
- 2026-12-18: Step 3 done (r3akt-simmanager PR #1 merged). Step 4 done in this PR: crates and their docs removed here, pointer left. Implementation status Partial.
- 2026-12-19: Step 5 implemented in dafrion-sim PR #1 and its gates rechecked; step 6 not started. Fixed the step 3 link.
- 2026-12-19: Step 5 done (dafrion-sim PR #1 merged as a332b64). r3akt-simmanager PR #2 pins it, not merged.
- 2026-12-19: r3akt-simmanager PR #2 merged as 1f1c025; r3akt-simmanager uses dafrion-sim a332b64.
- 2026-12-19: Step 6 found implemented locally in Dafrion (bdf4b8c, unpushed); Dafrion ADR proposed (56b8d72, local). Gate not run.
- 2026-12-20: Step 4 merged in DigitalRust (PR #216, 1af4198), CI green.
