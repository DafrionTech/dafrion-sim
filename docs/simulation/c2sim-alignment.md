# C2SIM Metamodel Alignment, Migration & DAF/Dafrion Applicability

See [ADR-028](../adr/ADR-028-c2sim-metamodel.md) for the adopted architectural decision and [c2sim-uri-mapping.json](c2sim-uri-mapping.json) for the machine-readable URI mapping.

## 1. Reference Ontologies Verified

Extracted programmatically from MIT-licensed `OpenC2SIM/C2SIMArtifacts`:
- **Core** (`C2SIM_v1.0.0.rdf`, `http://www.sisostds.org/ontologies/C2SIM`): 91 classes, 53 object properties, 67 datatype properties, 16 enumerated classes.
- **SMX** (`C2SIM_SMX_v1.0.0.rdf`, `http://www.sisostds.org/ontologies/smx`, imports Core): 52 classes, 19 object properties, 19 datatype properties, 7 enumerated classes.
- **LOX** (`C2SIM_LOX_v1.0.0.rdf`, `http://www.sisostds.org/ontologies/lox`, imports SMX): 21 classes, 10 object properties, 7 datatype properties, 4 enumerated classes (out of scope for initial entity metamodel alignment).

DigitalRust does **not** claim SISO-STD-019-2020 / SISO-STD-020-2020 compliance.

## 2. Three-Layer Architecture

1. **Layer 1 — Generic Simulation Concepts** ([c2sim-core-layer.json](../../crates/digitalrust-simulation-c2sim/data/c2sim-core-layer.json)):
   `Entity`, `ActorEntity`, `CollectiveEntity`, `Organization`, `Resource`. Zero military terminology; reusable by DAF enterprise simulations.
2. **Layer 2 — SMX Domain Profile** ([c2sim-smx-profile.json](../../crates/digitalrust-simulation-c2sim/data/c2sim-smx-profile.json)):
   `ForceSide`, `MilitaryOrganization`, `MilitaryUnit`, `HostilityStatusCode`, `EchelonCode`, `UnitOperationalStatusCode`.
3. **Layer 3 — GroundSim Game Extension** ([ground-metamodel.json](https://github.com/FreeTAKTeam/r3akt-simmanager/blob/c99c87c9eb05d1ddf4faa1a00c67769f7936872f/crates/groundsim/data/ground-metamodel.json)):
   `GroundUnit <: MilitaryUnit`, `Group <: CollectiveEntity`, `GameZone`, `Environment`, `Position`, `GameResource`. Retains all fictional game mechanics (`shield`, `radar`, `weapon_range`, `effectiveness`, `damage`, `score`, `initiative`, `destroyed`).

```mermaid
classDiagram
    class Entity { <<abstract>> }
    class ActorEntity { <<abstract>> }
    class CollectiveEntity { <<abstract>> }
    class Organization
    class Resource
    class ForceSide
    class MilitaryOrganization { <<abstract>> }
    class MilitaryUnit { <<abstract>> }
    class GroundUnit
    class Group
    Entity <|-- ActorEntity
    Entity <|-- Organization
    Entity <|-- Resource
    Entity <|-- ForceSide
    ActorEntity <|-- CollectiveEntity
    CollectiveEntity <|-- MilitaryOrganization
    CollectiveEntity <|-- Group
    MilitaryOrganization <|-- MilitaryUnit
    MilitaryUnit <|-- GroundUnit
    MilitaryUnit --> ForceSide : side [1..1]
    GroundUnit --> Group : group [1..1]
```

## 3. Migration Guide (v1 Flat Metamodel → v2 Layered Profile)

- **Backward compatibility:** Existing v1 flat metamodels (such as GroundSim's `crates/groundsim/data/daf-metamodel.json` in [r3akt-simmanager](https://github.com/FreeTAKTeam/r3akt-simmanager)) remain 100% valid; `properties` accept either `"string"` shorthand or detailed objects, and `relationships` accept either `["name"]` arrays or typed maps.
- **Migrating a GroundSim v1 scenario to v2:**
  1. Add `ForceSide` entities (`side-red`, `side-blue`) with `hostile_to` links.
  2. Add `echelon` (e.g., `"TEAM"`), `operational_status` (`"OPR"`), and `relationships.side` (`["side-red"]` / `["side-blue"]`) to each `GroundUnit`.
  3. Optionally populate `relationships.subordinates` on `Group` entities.
  4. Keep `destroyed: bool` alongside `operational_status` (`OPR` → `MOPS` at `shield == 1` → `NOP` at `shield == 0`) so existing observers and RCH projections continue working without wire changes.
  5. Load the composed metamodel via `groundsim::load_ground_metamodel()` (which composes Layer 1 + Layer 2 + Layer 3 via `Metamodel::compose`).

## 4. Applicability to DAF and Dafrion

- **DAF alignment:** Layer 1 maps cleanly to DAF's enterprise concepts (`ActorEntity` ↔ `dActor`, `CollectiveEntity`/`Organization` ↔ `dSystem`/`dOrganization`, `Resource` ↔ `dResource`, `Goal` ↔ `dGoal`), allowing DAF simulations to compose their own Layer 2 enterprise profile without importing SMX or military concepts.
- **Dafrion integration:** Dafrion already includes `oxrdfxml`, `dafrion-store-rdf`, `dafrion-import-rdf`, `dafrion-metamodel`, and `dafrion-mapping`. It can import C2SIM RDF into a reference graph, visualize class hierarchies, and map selected subsets to DAF. Generating `digitalrust-simulation` JSON profiles from Dafrion is a clean future design-time cartridge target; Dafrion remains strictly out of the simulation runtime.
