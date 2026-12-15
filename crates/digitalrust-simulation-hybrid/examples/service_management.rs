//! Civilian service queue using the same experiment contracts as the GroundSim host.

use digitalrust_simulation::{
    Action, Behaviour, Entity, Event, Goal, Observation, Publisher, Rules, World,
};
use digitalrust_simulation_hybrid::{
    AbmSignal, HybridCoordinator, HybridDomainBridge,
    analysis::{ExperimentComparison, ExperimentResult},
    templates::{Artifacts, ExperimentTemplate, Parameters},
};
use digitalrust_simulation_krabmaga::Krabmaga;
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Desk;

impl Behaviour for Desk {
    fn uses_co_located(&self) -> bool {
        false
    }

    fn propose(&self, entity: &Entity, _: &Observation, _: &[Goal], _: u64) -> Option<Action> {
        let pending = entity
            .beliefs
            .get("pending")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let capacity = entity
            .beliefs
            .get("capacity")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        Some(Action {
            actor: entity.id.clone(),
            capability: "process".into(),
            payload: json!({ "completed": pending.min(capacity) }),
        })
    }
}

impl Rules for Desk {
    fn apply(
        &mut self,
        _: &mut World,
        action: Action,
        _: u64,
    ) -> Result<Vec<(String, Option<String>, Value)>, String> {
        Ok(vec![(
            "service.processed".into(),
            Some(action.actor),
            action.payload,
        )])
    }

    fn evaluate_goals(&mut self, _: &mut World) -> Vec<(String, Option<String>, Value)> {
        Vec::new()
    }
}

impl HybridDomainBridge for Desk {
    fn expose_sd_state(
        &mut self,
        world: &mut World,
        _: &BTreeMap<String, f64>,
        observed: &BTreeMap<String, f64>,
    ) {
        for desk in world.entities.values_mut() {
            desk.beliefs.extend(
                observed
                    .iter()
                    .map(|(key, value)| (key.clone(), json!(value))),
            );
        }
    }

    fn collect_abm_signals(&mut self, _: &World, events: &[Event]) -> Vec<AbmSignal> {
        events
            .iter()
            .filter(|event| event.event_type == "service.processed")
            .flat_map(|event| {
                [
                    AbmSignal {
                        key: "demand".into(),
                        value: 1.0,
                        entity_id: event.entity_id.clone(),
                    },
                    AbmSignal {
                        key: "completed".into(),
                        value: event.payload["completed"].as_f64().unwrap_or(0.0),
                        entity_id: event.entity_id.clone(),
                    },
                ]
            })
            .collect()
    }

    fn collect_abm_metrics(&self, _: &World) -> BTreeMap<String, f64> {
        BTreeMap::new()
    }
}

impl Publisher for Desk {
    fn publish(&mut self, _: &Event) -> Result<(), String> {
        Ok(())
    }
}

fn main() -> Result<(), String> {
    let source = |key: &str, unit: &str| {
        json!({
            "id": key, "source": { "kind": "sd", "key": "pending" }, "unit": unit, "aggregation": "maximum"
        })
    };
    let template = ExperimentTemplate::from_json(&serde_json::to_vec(&json!({
        "schema_version": "digitalrust.experiment-template/1",
        "id": "desk-interruption", "version": "1.0.0", "name": "Service desk interruption",
        "description": "Measure the backlog as restoration is delayed.",
        "category": "disruption", "domain": "service-desk",
        "model_references": {
            "metamodel_id": "service-desk", "metamodel_layers": ["desk.json"], "scenario": "scenario.json",
            "sd_model": "service-desk.xmile", "bindings": "bindings.json"
        },
        "base_config": "config.json",
        "parameters": [{
            "id": "duration", "label": "Outage duration", "type": "integer", "required": true,
            "default": 2, "minimum": 1, "maximum": 10, "unit": "ticks",
            "bindings": [{ "target": { "kind": "disruption", "entry_id": "outage", "field": "duration_ticks" } }]
        }],
        "variables": [
            { "id": "outage_duration", "reference": "duration", "role": "independent" },
            { "id": "backlog", "reference": "peak", "role": "dependent" }
        ],
        "measurements": [source("peak", "requests")],
        "hypothesis": {
            "description": "The outage raises peak backlog above two requests.",
            "condition": { "operator": "gt", "left": { "reference": "peak" }, "right": 2 }
        }
    })).map_err(|e| e.to_string())?)?;
    let binding = |id: &str,
                   category: &str,
                   direction: &str,
                   source: &str,
                   target: &str,
                   aggregation: &str| {
        json!({ "id": id, "category": category, "direction": direction, "source": source,
            "target": target, "aggregation": aggregation, "unit": "requests" })
    };
    let input_documents = [
        (
            "base_config",
            json!({
                "id": "service-interruption", "name": "Service interruption", "seed": 2026,
                "duration_ticks": 20, "monitored_variables": ["pending", "service_capacity"],
                "disruptions": [{
                    "id": "outage", "target_variable": "external_outage", "start_tick": 3,
                    "end_tick": 4, "override_value": 1, "restore_value": 0
                }]
            }),
        ),
        (
            "metamodel/0",
            json!({ "id": "service-desk", "types": { "Desk": { "autonomous": true, "properties": {} } } }),
        ),
        (
            "scenario",
            json!({
                "id": "service-desk", "seed": 2026, "tick_ms": 1000, "duration_ticks": 20,
                "entities": [{ "id": "intake", "kind": "Desk", "capabilities": ["process"] }], "goals": []
            }),
        ),
        (
            "bindings",
            json!({
                "id": "desk-bindings", "version": "1.0.0", "bindings": [
                    binding("pending", "external_condition", "sd_to_abm", "pending", "pending", "last"),
                    binding("capacity", "external_condition", "sd_to_abm", "service_capacity", "capacity", "last"),
                    binding("arrivals", "new_service_request", "abm_to_sd", "demand", "incoming_requests", "sum"),
                    binding("resolved", "completed_service", "abm_to_sd", "completed", "completed_requests", "sum")
                ]
            }),
        ),
    ];
    let mut artifacts: Artifacts = input_documents
        .into_iter()
        .map(|(key, value)| (key.into(), value.to_string().into_bytes()))
        .collect();
    artifacts.insert(
        "sd_model".into(),
        include_bytes!("data/service-desk.xmile").to_vec(),
    );

    let run = |duration| -> Result<_, String> {
        let definition = template.instantiate(
            &artifacts,
            &Parameters::from([("duration".into(), json!(duration))]),
        )?;
        let model = definition.load_models(&artifacts)?;
        let scheduler = Krabmaga::new(model.metamodel.autonomous(&model.scenario));
        let mut coordinator = HybridCoordinator::new(
            &model.metamodel,
            model.scenario,
            scheduler,
            Desk,
            Desk,
            Desk,
            model.sd,
            model.bindings,
            definition.config.clone(),
            Desk,
            vec!["pending".into()],
        )?;
        coordinator.run_accelerated()?;
        let report = coordinator.recorder.report(
            &definition.config.id,
            definition.config.seed,
            &definition.config.shortage_thresholds,
        );
        let result = ExperimentResult::from_report(&definition, report);
        Ok((definition, result))
    };
    let (early_definition, early) = run(2)?;
    let (late_definition, late) = run(6)?;
    let comparison = ExperimentComparison::new(&early_definition, &early, &late_definition, &late)?;
    let (early_peak, late_peak) = (
        comparison.left_measurements["peak"].value,
        comparison.right_measurements["peak"].value,
    );
    if !matches!((early_peak, late_peak), (Some(early), Some(late)) if late > early) {
        return Err(
            "service desk fixture did not produce a larger backlog under delayed restoration"
                .into(),
        );
    }
    println!("Peak backlog with restoration after two ticks: {early_peak:?}");
    println!("Peak backlog with restoration after six ticks: {late_peak:?}");
    Ok(())
}
