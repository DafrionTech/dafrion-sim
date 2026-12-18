# ADR-028: Layered C2SIM-Aligned Simulation Metamodel

- Date: 2026-12-11
- Last reviewed revision: `corvo/groundsim-live`
- Owner/approver: DigitalRust owner; approved 2026-12-11
- Decision status: Adopted
- Implementation status: Implemented (local reference profile and unit/integration tests; not SISO C2SIM certification)

## Context

[ADR-027](ADR-027-simulation.md) established `digitalrust-simulation` as a domain-independent simulation library with external JSON metamodels. The initial metamodel format supported only flat types, untyped relationship lists, and primitive integer bounds. Aligning the simulation metamodel with C2SIM Core (`SISO-STD-019-2020`, `C2SIM_v1.0.0.rdf`) and SMX (`C2SIM_SMX_v1.0.0.rdf`)—while preserving domain independence for future DAF and Dafrion enterprise simulations—requires layered metamodel composition, inheritance, enumerations, typed relationships with cardinalities, and external semantic URI traceability.

## Decision

1. **Extend `digitalrust-simulation::Metamodel` with backwards-compatible generic capabilities (no new dependencies, no OWL reasoner):**
   - Versioning and namespaces: optional `id`, `version`, `namespace`, and `prefixes`.
   - Inheritance and abstraction: optional `extends` (single parent, cycle-checked) and `abstract` flag (preventing direct instantiation).
   - Controlled vocabularies: named `enums` table and `enum` / inline `values` validation on string properties.
   - Typed relationships: structured `RelationshipDef { target, min, max, semantic_uri }` alongside legacy plain-name arrays (`["group"]`), enforcing target subtype compatibility and cardinalities.
   - Classification vs. runtime state separation: optional `mutability: "descriptor" | "state"` enforced by `Metamodel::validate_transition(&before, &after)` so static descriptors cannot be mutated during simulation ticks.
   - Traceability and composition: optional `semantic_uri` on types, properties, and relationships, and `Metamodel::compose(&[...])` to compose ordered metamodel layers.
2. **Adopt a three-layer metamodel architecture:**
   - **Layer 1 (`crates/digitalrust-simulation-c2sim/data/c2sim-core-layer.json`, `digitalrust_simulation_c2sim::CORE_LAYER`):** Domain-independent, DAF-reusable concepts inspired by C2SIM Core (`Entity`, `ActorEntity`, `CollectiveEntity`, `Organization`, `Resource`). Contains zero military terminology.
   - **Layer 2 (`crates/digitalrust-simulation-c2sim/data/c2sim-smx-profile.json`, `digitalrust_simulation_c2sim::SMX_PROFILE`):** Military domain classification profile inspired by C2SIM SMX (`ForceSide`, `MilitaryOrganization`, `MilitaryUnit`, `HostilityStatusCode`, `EchelonCode`, `UnitOperationalStatusCode`) with explicit C2SIM/SMX ontology URIs.
   - **Layer 3 (`examples/groundsim/data/ground-metamodel.json`; since 2026-12-16 `crates/groundsim/data/ground-metamodel.json` in [r3akt-simmanager](https://github.com/FreeTAKTeam/r3akt-simmanager), ADR-031):** Fictional GroundSim game extension (`GroundUnit <: MilitaryUnit`, `Group <: CollectiveEntity`, `GameZone`, `Environment`, `Position`, `GameResource`). Keeps `destroyed: bool` alongside `operational_status` (`OPR` / `MOPS` / `NOP`) for observer/RCH backwards compatibility.
3. **Keep Dafrion strictly design-time:** Dafrion's existing RDF/OWL tooling (`oxrdfxml`, `dafrion-store-rdf`, `dafrion-metamodel`) may author, visualize, and export profiles, but Dafrion is never a runtime dependency of `digitalrust-simulation`.

## Alternatives and consequences

- **Embedding an OWL reasoner:** Rejected; adds heavy dependencies and non-deterministic/complex runtime semantics not needed for bounded scenario validation.
- **Putting military concepts into `digitalrust-simulation`:** Rejected; violates ADR-001 and ADR-027 and breaks reusability for DAF enterprise simulations.
- **Replacing `destroyed: bool` immediately:** Deferred; keeping both `operational_status` and `destroyed` preserves existing RCH/observer compatibility during migration.

## Evidence and outstanding decisions

- Reference ontologies verified from `OpenC2SIM/C2SIMArtifacts` (MIT license): `C2SIM_v1.0.0.rdf`, `C2SIM_SMX_v1.0.0.rdf`, `C2SIM_LOX_v1.0.0.rdf`.
- Detailed gap analysis, UML diagrams, URI mapping, migration guide, and DAF/Dafrion applicability report live in [c2sim-alignment.md](https://github.com/DafrionTech/dafrion-sim/blob/main/docs/simulation/c2sim-alignment.md) and [c2sim-uri-mapping.json](https://github.com/DafrionTech/dafrion-sim/blob/main/docs/simulation/c2sim-uri-mapping.json).
- This is C2SIM-aligned profile reuse, not SISO-STD-019/020 compliance certification.

## Change history

- 2026-12-11: Owner approved ADR-028 capabilities, 3-layer profile, and `operational_status` + `destroyed` compatibility strategy; implemented and verified with unit/integration tests and Clippy.
- 2026-12-16: Owner decided that a crate ships layers 1 and 2, so consumers outside the repository (r3akt-simmanager, ADR-031) use them without copying. The two files moved unchanged (same bytes) from `docs/simulation/` to the new `digitalrust-simulation-c2sim` crate, which exposes them as `CORE_LAYER` and `SMX_PROFILE`; no runtime dependency, no other API. The layers themselves are unchanged.
- 2026-12-16: ADR-031 phase 4: GroundSim left this repository. Layers 1 and 2 stay here (`digitalrust-simulation-c2sim`); the game layers (layer 3 and the proposed `ground-armor-layer.json`) and the tests cited as evidence for the amendment below are in r3akt-simmanager under `crates/groundsim/`. Decision unchanged.
- 2026-12-13: Proposed amendment below (GroundSim 2.1 opt-in piece layer); owner approval pending. The adopted decision above is unchanged.

## Proposed amendment: GroundSim 2.1 opt-in piece layer (owner review pending)

- Date: 2026-12-13. Last reviewed revision: `fix/simulation-groundsim-audit` working tree on `b580ea0`, uncommitted.
- Decision status: **Proposed**. Implementation status: Implemented locally, not verified.

**Decision.** Add an optional fourth, game-only layer `examples/groundsim/data/hybrid/ground-armor-layer.json` (id `digitalrust.examples.groundsim`, version `2.1.0`) declaring `ArmoredUnit` and `AerialUnit` as `extends: MilitaryUnit` with descriptor properties and integer bounds (for example `armor` 0–10, `evasion` 0–90, `move_interval_ticks` 1–20, `max_move_hexes` 1–20, `{resource}_capacity`). `groundsim::experiment::load_metamodel_for` composes it onto the hybrid metamodel with the existing `Metamodel::compose`, and only when a scenario fields one of the two kinds, so scenarios without them validate against exactly the pre-2.1 metamodel. For a scenario stretched to a larger board (`board` field, added 2026-12-13, Proposed), `load_metamodel_for` raises — never lowers — the composed metamodel's `x`/`y` maximum bounds to the scenario's `Environment` size; the layer files are unchanged and on the stock board nothing changes. No change to `digitalrust-simulation`, the Core or SMX layers, or the schema capabilities; no new dependency.

**Alternatives.** (1) Add the kinds to layer 3 `ground-metamodel.json`: rejected, it would change the metamodel every A–F scenario validates against. (2) Reuse `GroundUnit` with extra optional properties: rejected, the kinds differ in capabilities, lifecycle and resource set. (3) Keep three layers and leave the kinds out: not possible for the requested pieces.

**Consequences and gaps.** This departs from the adopted "three-layer" wording by adding an opt-in game layer above layer 3; it needs owner approval. The two types have `semantic_uri` only on `x`/`y`, no type-level URI, and are not in `docs/simulation/c2sim-uri-mapping.json`. The layer reuses the layer-3 id with a new version. All values are fictional game parameters; no C2SIM conformance is claimed.

**Evidence.** Tests `examples/groundsim/tests/v21_rules.rs` (`every_scenario_and_experiment_validates_against_its_metamodel`, `out_of_range_defensive_properties_are_rejected_by_the_metamodel`); the A–F digest baseline (`tests/legacy_baseline.rs`) was reported passing after every edit of this change. No pinned CI run yet. Evidence, not certification. Details: [GroundSim 2.1](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/docs/simulation/groundsim-2.1/README.md).
- 2026-12-18: ADR-032 step 4: the library crates of this decision and their documentation were removed from this repository and are maintained in [DafrionTech/dafrion-sim](https://github.com/DafrionTech/dafrion-sim), whose copy of this ADR is authoritative for them from now on. Decision and implementation status unchanged.
