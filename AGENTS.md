# dafrion-sim contributor and coding-agent instructions

dafrion-sim is the reusable simulation foundation moved out of DigitalRust by [ADR-032](docs/adr/ADR-032-simulation-foundation.md). It must stay domain-independent: no battle, game or enterprise rules here. Those belong to the repositories that use it (r3akt-simmanager, Dafrion).

## Architecture decisions

This repository has no ADR register of its own yet. The governing decisions are ADR-027 (library parts), ADR-028, ADR-029, ADR-030 (library parts) and ADR-032. Since the cut-over on 2026-12-18 (ADR-032 step 4) the copies under `docs/adr/` are authoritative for this repository's code; update them here in the same PR as the code. ADR-031 is a reference copy; the [DigitalRust register](https://github.com/DafrionTech/DigitalRust/blob/main/docs/adr/README.md) keeps the index and history.

- Name the affected ADR IDs in the plan, issue and PR. If a material architectural choice is not covered, raise it with the owner before implementing it.
- Do not replace, remove or defer an adopted architectural choice silently. New or changed architectural decisions, including library substitutions, need owner approval. Record deviations and corrective issues.
- Keep adopted versus proposed and implemented versus verified separate. A passing test suite is not certification. Report failures, unverified claims and remaining gaps.

## Boundaries

- One System Dynamics engine: Simlin is used only through this repository's adapter; consumers do not add a second Simlin wrapper (ADR-032). Simlin and krABMaga types do not cross the public interfaces.
- A new dependency or interface, and any change to an existing wire contract (experiment template schema, run manifests and receipts, Fabric events, metamodel JSON), needs owner review first. Consumers pin this repository by revision.
- Keep simulation output marked as simulated.

## Code quality

- Smallest complete change; no duplicated business logic and no second generator.
- `unsafe_code` is forbidden workspace-wide.
- Before committing: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --locked --all-features`, and run the `service_management` example. Use the toolchain from `rust-toolchain.toml`.
- Keep `Cargo.lock` committed and build with `--locked`; report any dependency version change in the PR.
- In the PR description list the ADR IDs affected (or "none" with the reason), the verification you ran and the remaining risks and open owner decisions.

## Open owner decisions

CI authorization (no workflow is committed yet), copyright notices, crate renames and the placement of C2SIM (ADR-032).
