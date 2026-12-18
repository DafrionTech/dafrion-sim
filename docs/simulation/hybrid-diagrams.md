# GroundSim 2.0 System Dynamics Diagrams

Authoritative equations live in `crates/groundsim/data/hybrid/groundsim-resources.xmile` in [r3akt-simmanager](https://github.com/FreeTAKTeam/r3akt-simmanager) (moved from `examples/groundsim`, ADR-031). Each fictional organization (`red`, `blue`) instantiates the symmetric stock-and-flow and feedback structure below.

## 1. Stock-and-Flow Diagram (per organization)

```mermaid
flowchart LR
  ExtReplenish["External Replenishment\n(configurable rate * budget_scale * (1 - supply_disrupted))"]
  Ammo["[Stock] Ammo\n(action credits)"]
  Fuel["[Stock] Fuel\n(movement credits)"]
  Food["[Stock] Food\n(sustenance)"]
  MedSup["[Stock] MedicalSupplies\n(health restoration credits)"]

  CumCons["[Stocks] Cumulative Consumption\n(Ammo, Fuel, Food, Medical)"]

  PendSup["[Stock] PendingSupplyRequests\n(supply backlog)"]
  PendMed["[Stock] PendingMedicalRequests\n(medical backlog)"]

  ResIdx(["[Aux] Resource Availability Index"])
  Wellbeing(["[ABM] Aggregate Participant Wellbeing"])
  SvcAvail(["[Aux] Service Availability\n(1 - service_disrupted) * f(Resources, Wellbeing)"])

  ExtReplenish -->|inflow| Ammo
  ExtReplenish -->|inflow| Fuel
  ExtReplenish -->|inflow| Food
  ExtReplenish -->|inflow| MedSup

  Ammo -->|validated withdrawal| CumCons
  Fuel -->|validated withdrawal| CumCons
  Food -->|validated withdrawal| CumCons
  MedSup -->|validated withdrawal| CumCons

  Ammo -.-> ResIdx
  Fuel -.-> ResIdx
  Food -.-> ResIdx
  MedSup -.-> ResIdx

  ResIdx -.-> SvcAvail
  Wellbeing -.-> SvcAvail

  NewSup["ABM New Supply Requests"] -->|inflow| PendSup
  PendSup -->|resolution / supply_service_delay| DoneSup["Completed Supply Services"]
  SvcAvail -.-> DoneSup

  NewMed["ABM New Medical Requests"] -->|inflow| PendMed
  PendMed -->|resolution / medical_service_delay| DoneMed["Completed Medical Services"]
  SvcAvail -.-> DoneMed
```

## 2. Causal Loop Diagram (R1, B1, B2)

```mermaid
flowchart TD
  ResAvail["Resource Availability\n(Ammo, Fuel, Food, MedicalSupplies)"]
  SvcAvail["Service Availability"]
  SvcExec["Support Service Throughput\n(LogisticsUnit & MedicalUnit)"]
  Wellbeing["Participant Wellbeing\n(ABM aggregate health/shield)"]
  Backlog["Outstanding Backlogs\n(PendingSupply & PendingMedical)"]
  Activity["Agent Activity & Withdrawals"]
  Replenish["External Replenishment\n(subject to disruptions & shared budget)"]

  %% R1: Reinforcing - Resource and Service Availability
  ResAvail -->|"+ (R1)"| SvcAvail
  Wellbeing -->|"+ (R1)"| SvcAvail
  SvcAvail -->|"+ (R1)"| SvcExec
  SvcExec -->|"+ (R1)"| Wellbeing

  %% B1: Balancing - Service Demand and Resolution
  Backlog -->|"+ (B1)"| SvcExec
  SvcExec -->|"- (B1)"| Backlog

  %% B2: Balancing - Resource Consumption and Replenishment
  ResAvail -->|"+ (B2)"| Activity
  Activity -->|"- (B2)"| ResAvail
  Replenish -->|"+ (B2)"| ResAvail
```

### Feedback Loop Summary

| Loop | Polarity | Mechanism |
|---|---|---|
| **R1 — Resource & Service Availability** | Reinforcing (`+`) | Higher resource availability and higher participant wellbeing increase service availability, enabling more effective logistics/medical support, which sustains wellbeing and readiness. Under scarcity or disruption, the same loop drives cascading degradation. |
| **B1 — Service Demand & Resolution** | Balancing (`-`) | Unmet needs accumulate in `PendingSupplyRequests` and `PendingMedicalRequests`. Completed support services drain the backlogs, constrained by `service_availability`, available supplies, and configurable `supply_service_delay` / `medical_service_delay`. |
| **B2 — Resource Consumption & Replenishment** | Balancing (`-`) | Agent activity withdraws resources from shared stocks; depletion lowers availability and constrains further withdrawals, while external replenishment gradually restores stocks up to capacity. |
