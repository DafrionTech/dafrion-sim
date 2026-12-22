# ADR-030 — Reusable Experiment Manager

- Decision status: Adopted, owner approved 2026-12-14
- Implementation status: Partial, local GroundSim reference implementation (in r3akt-simmanager since 2026-12-16); the reusable experiment semantics in `digitalrust-simulation-hybrid` (`templates`, `runs`, `analysis`) and their library tests stay in this repository
- Proposed: 2026-12-14
- Related decisions: ADR-001, ADR-003, ADR-014, ADR-017, ADR-027, ADR-028 and ADR-029
- See [ADR-031](ADR-031-simmanager-repository.md) (adopted 2026-12-16): this ADR will move with SimManager to a new repository at cut-over. Status unchanged.
- Ownership moved on 2026-12-16 (ADR-031 decision 4, phase 4): this decision and the GroundSim host, Rune experiment views and experiment templates that implement it are maintained in [r3akt-simmanager](https://github.com/FreeTAKTeam/r3akt-simmanager) (reference copy at `docs/adr/ADR-030-experiment-manager.md` there). This record is kept here as history and is no longer maintained here. Example, `experiments/` and plan paths below refer to that repository.

## Context

DigitalRust can already run a configured SD/ABM simulation, accept operator commands and collect observations. The Experiment Manager adds reusable experimental designs, execution records and comparisons for R3AKT and future Dafrion applications. The first delivery milestone is a template-driven run in Rune whose results can be reproduced from the recorded artifacts.

## Decision

1. Extend `digitalrust-simulation-hybrid` with host-neutral experiment definitions, planning, report analysis and reproduction validation. Keep `ExperimentConfig`, `HybridCoordinator`, `BindingSet`, and the domain bridge as the execution boundary. Preserve the existing decision-provider contracts. A host supplies its domain adapter, provenance, runtime and storage. Add no new simulation or UI technology.
2. Define versioned JSON documents for templates, configured experiments and run receipts. Bind parameters to typed destinations on the existing config, declared overridable XMILE inputs and identified entries of an intervention or disruption schedule. Allow a finite set of typed constraints and selector cases. Validate the composed metamodel, scenario, XMILE and bindings through the existing machinery before queue admission.
3. Use a host-owned bounded local worker queue for accelerated execution. Keep Rune's live session and Exercise Director interactive. The two paths construct the same domain run from a resolved definition and record the same report format. Reuse the GroundSim director process and stream for live visualization. Keep Fabric observation scoped and optional.
4. Archive the exact inputs as SHA-256-addressed artifacts with a self-contained durable receipt per terminal run. Propose `sha2` 0.10 as a direct dependency at the already locked version. Keep file persistence and the retained local executable in the reference host. Reuse the existing durable file-write pattern. Dafrion supplies its own storage implementation. Version these files independently of the existing simulation and Fabric wire contracts.
5. Derive measurement and hypothesis results from the existing time-series report. Require compatible measurement definitions and explicit controlled conditions for comparison. Limit batch execution to one-tick synchronization and one-tick bindings until wider windows pass conservation and closed-loop evidence. Treat accounting failures as visible experimental failures.

## Alternatives

Putting the manager in the Rune application would simplify the first UI integration and oblige future Dafrion consumers to duplicate planning and analysis. A new core crate would avoid a dependency on Simlin for design-only consumers and add a separate public package and boundary. Revisit that split if a design-only host needs it. Treating live session output or the GroundSim benchmark as the experiment service would inherit domain-specific launch, scoring and pairing assumptions.

## Consequences and acceptance

GroundSim-specific assembly and adapters stay under the example. The six source configurations remain regression fixtures. Template definitions pin their resolved inputs so later template versions can coexist. Existing Live Simulation behavior, Fabric wire semantics and model-generation responsibility remain governed by the related ADRs.

Before wider batch admission, produce evidence for exact pulse accounting, coupled resource balance and the relative timing of ABM and SD steps. Track per-run failures, missing observations and reproduction refusal in UI and API results. The implementation plan details the phase tests, migration and Dafrion boundary. [Experiment Manager plan](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/docs/simulation/experiment-manager-plan.md)

The GroundSim director is the local storage and runtime host. Rune uses the shared contracts in its example target and invokes the director for execution. The civilian service-desk example uses the existing krABMaga adapter as a development dependency. [User guide](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/experiments/README.md)

## Change history

- 2026-12-14: Owner approved the architecture.
- 2026-12-16: ADR-031 phase 4: the GroundSim reference implementation, Rune experiment views, templates and plan moved to r3akt-simmanager, which now owns this decision. The library modules of `digitalrust-simulation-hybrid` stay here. Decision status unchanged; the policy has no status for a decision maintained in another repository (open owner question).
- 2026-12-18: ADR-032 step 4: the library crates of this decision and their documentation were removed from this repository and are maintained in [DafrionTech/dafrion-sim](https://github.com/DafrionTech/dafrion-sim), whose copy of this ADR is authoritative for them from now on. Decision and implementation status unchanged.
- 2026-12-22: dafrion-sim #2: `analysis` gains an evidence and forecast-error drift diagnostic (`drift` module) recorded as an optional `drift` field of `ExperimentResult`. Additive: no new dependency, earlier results still read, no automatic model change. Decision and implementation status unchanged.
- 2026-12-22: dafrion-sim #3: `analysis` gains a minimax-regret ranking of decision alternatives over identical stress cases (`RegretAnalysis`, `minimax_regret`), read from existing experiment results. Additive: no new dependency or wire-contract change. Decision and implementation status unchanged.
