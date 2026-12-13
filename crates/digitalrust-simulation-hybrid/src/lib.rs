//! Domain-independent hybrid System Dynamics (Simlin) and Agent-Based Simulation (DigitalRust)
//! integration layer (ADR-029).
//!
//! This crate has zero dependencies on GroundSim or any military domain and is designed for direct
//! reuse by Dafrion enterprise simulations.

pub mod bindings;
pub mod coordinator;
pub mod experiment;
pub mod metrics;
pub mod sd;

pub use bindings::{AggregationMethod, BindingCategory, BindingDirection, BindingSet, BindingSpec};
pub use coordinator::{
    AbmSignal, EventTapPublisher, HybridCoordinator, HybridDomainBridge, StockReservationLedger,
};
pub use experiment::{
    DisruptionSpec, ExperimentConfig, HumanIntervention, InterventionCommand, RecordedIntervention,
};
pub use metrics::{ExperimentReport, ExperimentSummary, TimeSeriesRecorder, TimeSeriesRow};
pub use sd::{SimlinAdapter, SystemDynamicsEngine};

#[cfg(test)]
mod tests {
    use super::*;
    use digitalrust_simulation::{
        Action, Behaviour, Engine, Entity, EntityType, Event, Goal, Metamodel, Observation,
        PropertySpec, Publisher, Rules, Scenario, World,
    };
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    /// Minimal executable XMILE model (Stage 1 MVP):
    /// 1 resource stock (`ammo`), 1 backlog stock (`pending_supply_requests`),
    /// and 1 balancing feedback loop (demand -> service completion constrained by available ammo).
    const MVP_XMILE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<xmile version="1.0" xmlns="http://docs.oasis-open.org/xmile/ns/XMILE/v1.0">
  <header>
    <name>mvp_hybrid</name>
    <vendor>DigitalRust</vendor>
    <product version="0.1">digitalrust-simulation-hybrid</product>
  </header>
  <sim_specs>
    <start>0</start>
    <stop>50</stop>
    <dt>1</dt>
  </sim_specs>
  <model name="main">
    <variables>
      <stock name="ammo">
        <eqn>20</eqn>
        <inflow>ammo_replenishment</inflow>
        <outflow>ammo_withdrawal</outflow>
        <non_negative/>
      </stock>
      <stock name="pending_supply_requests">
        <eqn>0</eqn>
        <inflow>new_supply_requests</inflow>
        <outflow>completed_supply_requests</outflow>
        <non_negative/>
      </stock>
      <flow name="ammo_replenishment">
        <eqn>MIN(max_ammo - ammo, external_replenishment_rate * (1 - supply_disrupted))</eqn>
      </flow>
      <flow name="ammo_withdrawal">
        <eqn>MIN(ammo, abm_ammo_withdrawal)</eqn>
      </flow>
      <flow name="new_supply_requests">
        <eqn>abm_new_supply_requests</eqn>
      </flow>
      <flow name="completed_supply_requests">
        <eqn>MIN(pending_supply_requests, IF ammo &gt;= 2 THEN abm_completed_supply_requests ELSE 0)</eqn>
      </flow>
      <aux name="max_ammo"><eqn>40</eqn></aux>
      <aux name="external_replenishment_rate"><eqn>2</eqn></aux>
      <aux name="supply_disrupted"><eqn>0</eqn></aux>
      <aux name="abm_ammo_withdrawal"><eqn>0</eqn></aux>
      <aux name="abm_new_supply_requests"><eqn>0</eqn></aux>
      <aux name="abm_completed_supply_requests"><eqn>0</eqn></aux>
    </variables>
  </model>
</xmile>"#;

    struct SimpleEngine;
    impl Engine for SimpleEngine {
        fn step(&mut self, active: &[String]) -> Vec<String> {
            let mut ids = active.to_vec();
            ids.sort();
            ids
        }
        fn co_located(&mut self, _positions: &[(String, i32, i32)], _entity: &str) -> Vec<String> {
            Vec::new()
        }
    }

    struct SinkPublisher(Vec<Event>);
    impl Publisher for SinkPublisher {
        fn publish(&mut self, event: &Event) -> Result<(), String> {
            self.0.push(event.clone());
            Ok(())
        }
    }

    struct WorkerBehaviour;
    impl Behaviour for WorkerBehaviour {
        fn uses_co_located(&self) -> bool {
            false
        }
        fn propose(
            &self,
            agent: &Entity,
            _obs: &Observation,
            _goals: &[Goal],
            _seed: u64,
        ) -> Option<Action> {
            let stock = agent
                .beliefs
                .get("sd_ammo")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            if stock >= 3.0 {
                Some(Action {
                    actor: agent.id.clone(),
                    capability: "withdraw".into(),
                    payload: json!({ "amount": 3 }),
                })
            } else {
                Some(Action {
                    actor: agent.id.clone(),
                    capability: "request_supply".into(),
                    payload: json!({ "requests": 1 }),
                })
            }
        }
    }

    struct WorkerRules;
    impl Rules for WorkerRules {
        fn apply(
            &mut self,
            world: &mut World,
            action: Action,
            _seed: u64,
        ) -> Result<Vec<(String, Option<String>, Value)>, String> {
            let entity = world
                .entities
                .get_mut(&action.actor)
                .ok_or_else(|| "missing actor".to_string())?;
            match action.capability.as_str() {
                "withdraw" => {
                    let amt = action.payload["amount"].as_i64().unwrap_or(0);
                    *entity.resources.entry("ammo".into()).or_insert(0) += amt;
                    Ok(vec![(
                        "resource.withdrawn".into(),
                        Some(action.actor),
                        json!({ "amount": amt }),
                    )])
                }
                "request_supply" => Ok(vec![(
                    "supply.requested".into(),
                    Some(action.actor),
                    json!({ "count": 1 }),
                )]),
                _ => Err("unsupported capability".into()),
            }
        }
        fn evaluate_goals(&mut self, _world: &mut World) -> Vec<(String, Option<String>, Value)> {
            Vec::new()
        }
    }

    struct WorkerBridge;
    impl HybridDomainBridge for WorkerBridge {
        fn expose_sd_state(
            &mut self,
            world: &mut World,
            sd_state: &BTreeMap<String, f64>,
            delayed_sd_state: &BTreeMap<String, f64>,
        ) {
            let ammo = sd_state.get("ammo").copied().unwrap_or(0.0);
            let delayed_ammo = delayed_sd_state.get("ammo").copied().unwrap_or(ammo);
            for entity in world.entities.values_mut() {
                entity.beliefs.insert("sd_ammo".into(), json!(ammo));
                entity
                    .beliefs
                    .insert("sd_ammo_delayed".into(), json!(delayed_ammo));
            }
        }

        fn collect_abm_signals(&mut self, _world: &World, events: &[Event]) -> Vec<AbmSignal> {
            let mut out = Vec::new();
            for ev in events {
                if ev.event_type == "resource.withdrawn"
                    && let Some(amt) = ev.payload.get("amount").and_then(Value::as_f64)
                {
                    out.push(AbmSignal {
                        key: "ammo_withdrawn".into(),
                        value: amt,
                        entity_id: ev.entity_id.clone(),
                    });
                } else if ev.event_type == "supply.requested"
                    && let Some(cnt) = ev.payload.get("count").and_then(Value::as_f64)
                {
                    out.push(AbmSignal {
                        key: "supply_requested".into(),
                        value: cnt,
                        entity_id: ev.entity_id.clone(),
                    });
                }
            }
            out
        }

        fn collect_abm_metrics(&self, world: &World) -> BTreeMap<String, f64> {
            let total_inventory: i64 = world
                .entities
                .values()
                .map(|e| e.resources.get("ammo").copied().unwrap_or(0))
                .sum();
            let mut m = BTreeMap::new();
            m.insert("abm_inventory_ammo".into(), total_inventory as f64);
            m
        }
    }

    fn mvp_metamodel() -> Metamodel {
        let mut types = BTreeMap::new();
        let mut props = BTreeMap::new();
        props.insert("name".into(), PropertySpec::Simple("string".into()));
        types.insert(
            "Worker".into(),
            EntityType {
                autonomous: Some(true),
                properties: props,
                ..Default::default()
            },
        );
        Metamodel {
            id: Some("mvp.test".into()),
            version: Some("1.0".into()),
            types,
            ..Default::default()
        }
    }

    fn mvp_scenario() -> Scenario {
        Scenario {
            id: "mvp-hybrid-test".into(),
            seed: 42,
            tick_ms: 1000,
            duration_ticks: 10,
            entities: vec![
                Entity {
                    id: "w1".into(),
                    kind: "Worker".into(),
                    properties: BTreeMap::from([("name".into(), json!("w1"))]),
                    relationships: BTreeMap::new(),
                    resources: BTreeMap::new(),
                    capabilities: vec!["withdraw".into(), "request_supply".into()],
                    beliefs: BTreeMap::new(),
                    intention: None,
                },
                Entity {
                    id: "w2".into(),
                    kind: "Worker".into(),
                    properties: BTreeMap::from([("name".into(), json!("w2"))]),
                    relationships: BTreeMap::new(),
                    resources: BTreeMap::new(),
                    capabilities: vec!["withdraw".into(), "request_supply".into()],
                    beliefs: BTreeMap::new(),
                    intention: None,
                },
            ],
            goals: Vec::new(),
        }
    }

    fn mvp_bindings() -> BindingSet {
        BindingSet {
            id: "mvp-bindings".into(),
            version: "1.0".into(),
            bindings: vec![
                BindingSpec {
                    id: "sd-ammo".into(),
                    category: BindingCategory::StockAvailability,
                    direction: BindingDirection::SdToAbm,
                    source: "ammo".into(),
                    target: "ammo".into(),
                    unit: "credits".into(),
                    aggregation: AggregationMethod::Last,
                    sync_every_ticks: 1,
                    guarded_stock: None,
                },
                BindingSpec {
                    id: "abm-withdraw-ammo".into(),
                    category: BindingCategory::ValidatedWithdrawal,
                    direction: BindingDirection::AbmToSd,
                    source: "ammo_withdrawn".into(),
                    target: "abm_ammo_withdrawal".into(),
                    unit: "credits/tick".into(),
                    aggregation: AggregationMethod::Sum,
                    sync_every_ticks: 1,
                    guarded_stock: Some("ammo".into()),
                },
                BindingSpec {
                    id: "abm-new-req".into(),
                    category: BindingCategory::NewServiceRequest,
                    direction: BindingDirection::AbmToSd,
                    source: "supply_requested".into(),
                    target: "abm_new_supply_requests".into(),
                    unit: "requests/tick".into(),
                    aggregation: AggregationMethod::Sum,
                    sync_every_ticks: 1,
                    guarded_stock: None,
                },
            ],
        }
    }

    #[test]
    fn simlin_adapter_steps_incrementally_and_accepts_live_inputs() {
        let mut sd = SimlinAdapter::from_xmile(MVP_XMILE).expect("load MVP XMILE");
        assert_eq!(sd.current_time(), 0.0);
        assert!((sd.read("ammo").unwrap() - 20.0).abs() < 1e-6);

        // Inject withdrawal of 6 with replenishment 2 -> net -4 per tick.
        sd.write_input("abm_ammo_withdrawal", 6.0).unwrap();
        sd.advance_to(1.0).unwrap();
        assert!((sd.read("ammo").unwrap() - 16.0).abs() < 1e-6);

        // Disrupt supply (0 replenishment) and withdraw 4 -> net -4 -> 12.
        sd.write_input("supply_disrupted", 1.0).unwrap();
        sd.write_input("abm_ammo_withdrawal", 4.0).unwrap();
        sd.advance_to(2.0).unwrap();
        assert!((sd.read("ammo").unwrap() - 12.0).abs() < 1e-6);
    }

    #[test]
    fn mvp_hybrid_coordinator_is_deterministic_conserves_stock_and_exports_csv_json() {
        let make_run = || {
            let sd = SimlinAdapter::from_xmile(MVP_XMILE).unwrap();
            let config = ExperimentConfig {
                id: "mvp-exp".into(),
                name: "MVP Hybrid".into(),
                description: "1 stock, 1 backlog, 1 loop".into(),
                seed: 42,
                duration_ticks: 10,
                tick_ms: 1000,
                sync_interval_ticks: 1,
                initial_inputs: BTreeMap::from([("external_replenishment_rate".into(), 2.0)]),
                disruptions: vec![DisruptionSpec {
                    id: "cut-supply".into(),
                    target_variable: "supply_disrupted".into(),
                    start_tick: 3,
                    end_tick: 5,
                    override_value: 1.0,
                    restore_value: 0.0,
                    description: "Temporary supply cut".into(),
                }],
                information_delay_ticks: 2,
                scheduled_interventions: vec![HumanIntervention {
                    id: "boost-replenish".into(),
                    tick: 6,
                    actor: "exercise-director".into(),
                    command: InterventionCommand::SetInput {
                        variable: "external_replenishment_rate".into(),
                        value: 5.0,
                    },
                    note: Some("Director increases replenishment".into()),
                }],
                monitored_variables: vec!["ammo".into(), "pending_supply_requests".into()],
                shortage_thresholds: BTreeMap::from([("ammo".into(), 5.0)]),
            };
            let mut coord = HybridCoordinator::new(
                &mvp_metamodel(),
                mvp_scenario(),
                SimpleEngine,
                WorkerBehaviour,
                WorkerRules,
                SinkPublisher(Vec::new()),
                sd,
                mvp_bindings(),
                config,
                WorkerBridge,
                vec!["ammo".into(), "pending_supply_requests".into()],
            )
            .unwrap();
            let summary = coord.run_accelerated().unwrap();
            let csv = coord.recorder.to_csv();
            let json = coord
                .recorder
                .to_json_pretty(
                    &coord.config.id,
                    coord.config.seed,
                    &coord.config.shortage_thresholds,
                )
                .unwrap();
            (summary, csv, json)
        };

        let (s1, csv1, json1) = make_run();
        let (s2, csv2, json2) = make_run();

        assert_eq!(s1, s2, "identical seed and config must be deterministic");
        assert_eq!(csv1, csv2);
        assert_eq!(json1, json2);
        assert_eq!(s1.conservation_violations, 0);
        assert_eq!(s1.total_interventions, 1);
        assert!(
            s1.shortage_ticks["ammo"] > 0,
            "scarcity + disruption should trigger shortage"
        );
        assert!(csv1.contains("sd.ammo") && csv1.contains("abm.abm_inventory_ammo"));
    }

    #[test]
    fn stock_reservation_ledger_prevents_concurrent_overdraft() {
        let mut ledger = StockReservationLedger::default();
        ledger.reset_from_snapshot(&BTreeMap::from([("ammo".into(), 5.0)]));
        assert_eq!(ledger.reserve("ammo", 3.0), 3.0);
        assert_eq!(ledger.reserve("ammo", 4.0), 2.0);
        assert_eq!(ledger.reserve("ammo", 1.0), 0.0);
        assert_eq!(ledger.remaining("ammo"), 0.0);
    }
}
