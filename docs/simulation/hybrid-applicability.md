# GroundSim 2.0 — Hybrid SD/ABM Applicability Assessment for Dafrion

This document records the architecture, conceptual mapping, and reusability assessment of `digitalrust-simulation-hybrid` (ADR-029) as a Management Flight Simulator (MFS) foundation for Dafrion enterprise simulations.

## 1. Crate Boundary and Independence

`crates/digitalrust-simulation-hybrid` contains **zero** GroundSim-specific types, enums, or dependencies:

- Direct dependencies: `digitalrust-simulation`, `simlin-engine` (Apache-2.0, pinned to Dafrion's `40ae5e95`), `serde`, `serde_json`.
- Domain logic is injected strictly via the `HybridDomainBridge` trait (`expose_sd_state`, `collect_abm_signals`, `collect_abm_metrics`), while SD equations (`*.xmile`), variable bindings (`*.json`), and experiment configurations (`*.json`) remain external data files.
- `crates/digitalrust-simulation` remains untouched and dependency-free of Simlin, so pure ABM consumers pay zero compile or runtime cost.

## 2. Conceptual Mapping: GroundSim 2.0 to Dafrion Enterprise Simulation

| GroundSim 2.0 Concept | Dafrion Enterprise Concept | Generic Mechanism in `digitalrust-simulation-hybrid` |
|---|---|---|
| Resource stock (`Ammo`, `Fuel`, `Food`, `MedicalSupplies`) | Enterprise inventory / capacity pool | XMILE `<stock>` with `<non_negative/>`, max capacity, and cumulative consumption |
| External replenishment | Procurement or production inflow | Configurable XMILE constant rate + optional shared budget (`budget_scale`) |
| Resource consumption | Operating expenditure / burn | ABM `Entity.resources` consumption distinct from SD stock transfers |
| Medical service (`MedicalUnit`) | Maintenance or technical support | Autonomous support entity restoring participant condition from SD stock |
| Logistics service (`LogisticsUnit`) | Supply-chain / fulfilment service | Autonomous support entity transferring SD stock into entity inventories |
| Outstanding requests (`PendingSupplyRequests`, `PendingMedicalRequests`) | Business backlog / service queue | XMILE backlog `<stock>` drained by completed services subject to delay |
| Service availability (`service_availability`) | Operational capacity | R1 reinforcing auxiliary combining SD resource availability and ABM participant wellbeing |
| External disruption | Business / supply-chain disruption | `DisruptionSpec` scheduled window or live `InterventionCommand::SetDisruption` |
| Exercise director | Business manager / flight simulator operator | `HumanIntervention` validated, timestamped, emitted to Fabric and replayed deterministically |
| Experiment result (`ExperimentSummary`, CSV/JSON) | Business simulation KPI report | `TimeSeriesRecorder` (shortage duration, recovery time, interventions, conservation) |

## 3. Reuse Path for Dafrion

1. **Direct Cargo Dependency:** Dafrion can depend on `digitalrust-simulation-hybrid` alongside `dafrion-dynamics` (both pin the exact same `simlin-engine` commit `40ae5e95f3b9a421405d26eb3cce257b33c19b4f`).
2. **Design-Time Authoring:** Dafrion's existing DAF/XMILE tooling can author enterprise XMILE models, `BindingSet` JSON manifests, and `ExperimentConfig` suites, then execute them on `HybridCoordinator` without importing GroundSim.
3. **Human-in-the-Loop & Mixed Exercises:** The `HumanIntervention` command schema and synthetic-only `Fabric` journal (`synthetic-exercise:{run_id}`) isolate synthetic experiments from operational data and prepare for future human-controlled entities over RCH/REM.
4. **Visualization:** The SimManager app (`apps/simmanager` in [r3akt-simmanager](https://github.com/FreeTAKTeam/r3akt-simmanager), formerly `clients/dionysus-ui-rune/examples/groundsim_hybrid.rs`) demonstrates rendering time-series charts, inventory/backlog bars, stock-and-flow diagrams, and causal loop diagrams using `dionysus-visualization` and Rune with zero Simlin coupling in the UI crate.

## 4. Known Gaps & Non-Claims

- Passing unit and integration tests verify deterministic local execution, resource conservation, non-negativity, feedback loop behaviour (R1/B1/B2), and isolated Fabric journal publication; they do **not** claim SISO C2SIM certification or live RCH mesh/radio qualification (tracked separately in DigitalRust #195).
- Human-controlled individual support entities over RCH/REM remain a future extension; this delivery implements the human Exercise Director role and event contract.
