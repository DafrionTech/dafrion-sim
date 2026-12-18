# ADR-029: Hybrid System Dynamics and Agent-Based Simulation

- Date: 2026-12-12
- Last reviewed revision: `feat/groundsim-2-hybrid`
- Owner/approver: DigitalRust owner; approved 2026-12-12
- Decision status: Adopted
- Implementation status: Implemented (local unit/integration tests, 6 experiments A–F, Exercise Director, Rune visualization; not operational/RCH certification)
- Location (2026-12-16, ADR-031): `digitalrust-simulation-hybrid` and its own tests (stepping, coordinator, synchronization, Experiment Manager library, the `service_management` example run in CI) are here. The GroundSim reference implementation (XMILE models, bindings, experiments A–O, Exercise Director, Rune hybrid viewer) and the GroundSim 2.1 amendment below, with their tests, training data and evaluation, are in [r3akt-simmanager](https://github.com/FreeTAKTeam/r3akt-simmanager) (`crates/groundsim/`, `apps/simmanager/`, `docs/simulation/groundsim-2.1/`). `examples/groundsim` paths in this record are historical.

## Context

[ADR-027](ADR-027-simulation.md) established `digitalrust-simulation` as a domain-independent agent-based simulation (ABM) runtime with replaceable `krABMaga` scheduling and isolated synthetic Fabric publication. [ADR-028](ADR-028-c2sim-metamodel.md) introduced the layered C2SIM-aligned metamodel.

To experiment with autonomous agents operating under finite shared resources, interdependent stocks and flows, reinforcing/balancing feedback loops, service delays, external disruptions, information latency, and human-in-the-loop interventions—and to establish a reusable Management Flight Simulator foundation for Dafrion enterprise simulations—DigitalRust needs a generic hybrid simulation layer coupling System Dynamics (SD) with ABM.

## Decision

1. **Introduce a domain-independent crate `crates/digitalrust-simulation-hybrid`:**
   - Contains zero GroundSim-specific types or dependencies so Dafrion and other enterprise domains can reuse it directly.
   - Keeps `crates/digitalrust-simulation` free of system-dynamics dependencies.
2. **Separate four responsibilities:**
   - **System Dynamics (`SystemDynamicsEngine` trait + `SimlinAdapter`):** Owns aggregate resource stocks, inflows/outflows, accumulated service backlogs, feedback equations, time delays, and aggregate system behaviour via external XMILE models.
   - **Agent-Based Simulation (`digitalrust-simulation` + domain app):** Owns individual entities, individual inventories (`Entity.resources`) and health, goals, beliefs, observations, decisions, action validation, and individual service interactions.
   - **Hybrid Coordinator (`HybridCoordinator`):** Owns deterministic time synchronization, external variable bindings (`SD -> ABM` and `ABM -> SD`), event aggregation, resource conservation and overdraft prevention, information-delay buffering, validated/timestamped human exercise-director interventions, experiment configuration, and time-series recording/export (CSV/JSON).
   - **Fabric (`digitalrust-simulation-fabric`):** Distributes synthetic simulation, SD state, measurement, and intervention events to external observers (including RCH and future Dafrion/REM consumers) without becoming authoritative state.
3. **Integrate `simlin-engine` behind a replaceable adapter:**
   - Pin `simlin-engine` (Apache-2.0) to the same revision used by Dafrion (`https://github.com/bpowers/simlin`, rev `40ae5e95f3b9a421405d26eb3cce257b33c19b4f`, `default-features = false`).
   - Use `simlin_engine::open_xmile` + `compile_sim` + incremental `Vm` stepping (`run_initials`, `run_until`, `get_value_now`, `set_value` on constant auxiliary inputs) under Euler integration so XMILE remains the single authoritative equation format.
   - Clarification (2026-12-17, maintainer review pending): every `Vm` the adapter creates (first load, the overridable-input probe, `apply_initial_inputs`, `reset`) carries the conveyor and queue plans of `compile_sim`'s `SimBuild` (`set_conveyor_plans`, `set_queue_plans`), as Simlin's own `build_vm` does and as Dafrion's `dafrion-dynamics` engine wrapper does. Without them an XMILE conveyor loads but never discharges. A slot the conveyor or queue pass writes is not an overridable input.
4. **Enforce single source of truth and conservation invariants:**
   - Shared resource stocks are authoritative in Simlin; individual entity inventories and health are authoritative in DigitalRust ABM. The same quantity is never independently maintained in both engines.
   - Resource transfers (stock -> entity inventory) are distinct from consumption (entity inventory -> spent) to prevent double counting.
   - Concurrent withdrawal requests within a synchronization step cannot exceed available stock.
5. **Preserve legacy execution and existing AI providers:**
   - GroundSim continues to run with SD disabled; existing decision providers (`TeamBehaviour`, `Doctrine`, `MlpPolicy` v1–v3) remain untouched and un-retrained.
   - Visualization reuses Dionysus (`dionysus-visualization` + Rune UI) for game state, stock-and-flow/causal diagrams, time-series graphs, backlogs, and intervention history.

## Alternatives and consequences

- **Hardcoding resource counters in Rust inside `GroundRules`:** Rejected; lacks declarative XMILE equations, loses reusability for Dafrion enterprise models, and risks ad-hoc feedback bugs.
- **Putting `simlin-engine` directly in `digitalrust-simulation`:** Rejected; bloats the portable ABM core and forces SD dependencies on pure-ABM consumers.
- **Running Simlin offline in batch mode per tick (`run_to_end`):** Rejected; `simlin-engine`'s `Vm` supports native incremental `run_until` + `set_value`, avoiding re-simulating history on every tick.
- **Consequence:** `simlin-engine` is a git dependency (not yet on crates.io), matching Dafrion's `dafrion-dynamics` pin. `digitalrust-simulation-hybrid` requires `edition = "2024"` and tracks the workspace MSRV policy; `simlin-engine` transitives remain isolated to `digitalrust-simulation-hybrid` and its consumers.

## Physical components and boundary contracts

- `crates/digitalrust-simulation-hybrid`: `SystemDynamicsEngine`, `SimlinAdapter`, `BindingSpec`, `ExperimentConfig`, `HybridCoordinator`, `HumanIntervention`, `TimeSeriesRecorder` (CSV/JSON).
- `examples/groundsim`: extended 3-layer metamodel (`MedicalUnit`, `LogisticsUnit`), external XMILE models, binding definitions, six experiment configs (A–F), Exercise Director CLI/event interface, and Rune hybrid dashboard.
- `docs/simulation/`: stock-and-flow diagram, causal loop diagram, and Dafrion applicability assessment.

## Evidence and outstanding decisions

- Owner approved ADR-029, `crates/digitalrust-simulation-hybrid`, `simlin-engine` rev `40ae5e95`, and Rune visualization on 2026-12-12.
- Verification evidence (unit, integration, conservation, determinism, 6 experiments, legacy regression, and crate isolation checks) will be recorded in `docs/simulation/hybrid-applicability.md` upon completion.

Initial Experiment Manager characterization reproduced a lost withdrawal pulse with one-tick bindings and a two-tick SD interval. A separate one-tick fixture balanced SD stock plus participant holdings and observed feedback after replenishment resumed. A one-tick GroundSim fixture also balanced all four resource categories against entity holdings, capacity-bounded replenishment, and recorded consumption at every boundary. GroundSim accounting for other scenario variants remains open. [Reproduction and batch limits](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/docs/simulation/experiment-manager-plan.md#engine-qualification-and-admission)

## Change history

- 2026-12-12: Owner approved adoption of ADR-029 (`digitalrust-simulation-hybrid`, `simlin-engine` rev `40ae5e95`, Rune visualization).
- 2026-12-13: Proposed amendment below (GroundSim 2.1 heterogeneous game environment); owner approval pending. The adopted decision above is unchanged.
- 2026-12-16: ADR-031 phase 4: the GroundSim reference implementation left this repository for r3akt-simmanager; the library stays. Decision and statuses unchanged; the location of implementation and evidence is stated above.
- 2026-12-17: Fix, maintainer review pending: `SimlinAdapter` kept only `SimBuild::compiled` and built its VMs with `Vm::new`, so XMILE conveyors (and queues) never moved and the probe reported a conveyor outflow as overridable. The adapter now keeps the whole `SimBuild` and attaches its conveyor and queue plans to every VM (`sd.rs`, `new_vm`). No new dependency, trait or wire change; the Euler rule and the pinned `simlin-engine` revision are unchanged. Behaviour change for consumers: a model with a conveyor or queue now runs it, and `is_overridable`/`write_input` refuse the slots those passes write. Models without conveyors or queues are unaffected. Evidence: unit tests `sd::tests::{conveyor_discharges, conveyor_discharges_after_reset, conveyor_discharges_after_initial_inputs, probe_does_not_admit_conveyor_slots}` (local, not certification). Decision and implementation status unchanged.

## Proposed amendment: GroundSim 2.1 heterogeneous game environment (owner review pending)

- Date: 2026-12-13. Last reviewed revision: `fix/simulation-groundsim-audit` working tree on `b580ea0`, uncommitted.
- Decision status: **Proposed**. Implementation status: Implemented locally (`examples/groundsim` only), not verified. Primary evaluation recorded as screening evidence in [experimental-results](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/docs/simulation/groundsim-2.1/experimental-results.md), including a regression of the round-2 networks on experiment G.
- Scope: a synthetic, fictional computer game for AI-agent research; no real-world system or performance claim. Documentation: [GroundSim 2.1](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/docs/simulation/groundsim-2.1/README.md).

**Problem.** GroundSim 2.0 had three piece kinds hard-coded in several places, three entry points that scored a match differently (benchmark, MCP, director), native agents that read the full world while MCP players saw a radar-limited view, and no seeded, mirrored experiment runner.

**Decisions (each Proposed).**

1. *Lifecycle predicates:* `groundsim::kinds` is the single definition of what each kind is (alive, occupies a cell, counts for objectives and match continuation, combatant, capacities). Two opt-in kinds, `ArmoredUnit` and `AerialUnit`, with rules in `HybridGroundRules` (cadence and fuel per hex; absolute flight up to `max_move_hexes`, information-only; declared resource capacities; armor and evasion applied to every shot, with no extra roll). New event type `hybrid.defence_applied`; new ABM metrics only when the kinds are fielded. Metamodel layer: [ADR-028 amendment](ADR-028-c2sim-metamodel.md).
2. *Common observation contract:* `groundsim::observation::picture` serves native agents (through `restrict`) and MCP views. Modes `legacy` (default, pre-2.1 code untouched), `local`, `shared`, `perfect`, `delayed:N`, set per side.
3. *Authoritative match result:* `groundsim::result::match_result` with `ScoringRule::Authoritative` for new experiments and `LegacyBench`, `LegacyMcp`, `LegacyDirector` reproducing the pre-2.1 rules. Default `legacy-mcp` for A–F MCP sessions, `authoritative` for G–N and for the runner. The choice of the authoritative rule needs owner sign-off.
4. *Experiment runner:* `bench_hybrid --experiment` plays seeded, optionally mirrored games through the MCP server, reports failed games separately, and writes `groundsim-2.1-experiment-result/1`. Statistics: seed-level paired bootstrap, Wilson interval. Experiments G–N as external JSON with `research` and `arms`; the 2.1 fields are read by a second parse because `ExperimentConfig` ignores unknown fields.
5. *LLM test double:* `groundsim::llm_double`, a deterministic local player of the MCP faction interface. Not an LLM; no external inference.
6. *Additive MCP wire changes* (inputs `scenario`, `observation_mode`, `scoring`, `composition`, move `x`/`y`; outputs `observation_mode`, `piece`, extended sightings, `match_result.scoring/observation/detail` for non-legacy sessions) and MCP neural doctrines loading the trained model files (a behaviour change for A–F sessions too).
7. *Kind-specific agents and retrained networks* (added 2026-12-13, Proposed): opt-in `ArmorPolicy` and `AerialPolicy` linear scorers (`groundsim::kind_agents`) for a side whose agent name carries `+kinds`, reading only the restricted observation and the piece's own beliefs; retrained networks as new doctrines `mlp-21`..`mlp5-21` with their own weight files (old files, names and `Doctrine::ALL` unchanged); one trainer `train_v21` on seeds 60000+ with a 24-game gate on 70000–70011. Round 1 produced `mlp`, `mlp2`, `mlp3`, `mlp5`, `armor`, `aerial`; `mlp4` failed its gate (see decision 8 for round 2). Additive MCP output key `kind_agents` only in opted-in sessions. No new dependency. [Agents and training](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/docs/simulation/groundsim-2.1/agents-and-training.md).
8. *Board size and line-up robustness* (added 2026-12-13, Proposed): optional experiment field `board: {width, height}` (absent = unchanged); `experiment::scale_board` stretches the scenario per axis keeping red/blue mirror pairs, `board_duration` scales the time limit by (width + height), and `load_metamodel_for` raises the position bounds to fit. No second scenario format, no new rules. `train_v21` round 2 draws board (50×25, 50×35, 60×43 ×2; 60×43 is the owner's target) and line-up (8/1/1, 10/1/1, 10/2/1) per seed, gates on 96 validation games (48 on 60×43) against both the original and the round-1 weights, and keeps replaced round-1 files as `-round1` evidence. Round 2 replaced `mlp-21`, `mlp3-21`, `mlp5-21` and `armor`, produced `mlp4-21`, and kept the round-1 `mlp2-21` and `aerial` files. Experiment O (held-out 70×51, 10/2/1) added and evaluated with round-2 models only. `hybrid_director --board` applies the same `board_duration` rule unless `--duration-ticks` is given. The old network inputs are unchanged and still partly size-dependent ([limitations](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/docs/simulation/groundsim-2.1/limitations.md)).

**Alternatives.** Keep per-consumer scoring and kind lists (rejected: results not comparable across entry points); give native agents a separate observation function (rejected: the two player kinds would not be comparable); change `digitalrust-simulation` or `digitalrust-simulation-hybrid` (rejected: not needed; ADR-027 boundary kept); run a real LLM (not done: no paid inference used).

**Compatibility.** No simulation crate, dependency or `Cargo.toml` changed. A–F and the ground scenario are guarded by a digest baseline captured at `b580ea0` (`examples/groundsim/tests/legacy_baseline.rs`). Behaviour changes outside 2.1 sessions: MCP neural doctrines now use trained files; the pre-2.1 benchmark excludes failed simulations; MCP views carry `observation_mode` and `piece` keys in every session.

**Open owner decisions.** Authoritative scoring rule; provisional piece costs (ArmoredUnit 3.0, AerialUnit 0.75, legacy 1.0); G and H compositions; additive MCP keys; 0-fuel aircraft stays alive and spots; trained networks in MCP.

**Gaps.** Listed in [limitations](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/docs/simulation/groundsim-2.1/limitations.md); among them: ArmoredUnit agents out of distribution; LLM interface validated only with the test double, which is much weaker than `utility` (experiment L confound); Euclidean radar versus hex movement; Rune fog toggle duplicates the radar rule (ADR-014); the GroundSim MCP server itself (pre-2.1) is example-local and recorded in no ADR (relation to ADR-007 open).

**Evidence.** Tests `examples/groundsim/tests/v21_rules.rs`, `v21_integration.rs`, `v21_bench.rs`, `v21_agents.rs` and `legacy_baseline.rs`; training logs in `examples/groundsim/data/hybrid/training/` (validation only, not evaluation); the baseline was reported passing unchanged after every edit. No pinned CI run and no evaluation results yet. Evidence, not certification.
- 2026-12-18: ADR-032 step 4: the library crates of this decision and their documentation were removed from this repository and are maintained in [DafrionTech/dafrion-sim](https://github.com/DafrionTech/dafrion-sim), whose copy of this ADR is authoritative for them from now on. Decision and implementation status unchanged.
