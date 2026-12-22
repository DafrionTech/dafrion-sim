//! ADR-030 Experiment Manager library tests: templates, run planning, receipts, reproduction and
//! analysis, on the crate's own civilian service-desk fixture (no GroundSim data).

use digitalrust_simulation::{
    Action, Behaviour, Entity, Event, Goal, Observation, Publisher, Rules, World,
};
use digitalrust_simulation_hybrid::{
    AbmSignal, ExperimentReport, ExperimentSummary, HybridCoordinator, HybridDomainBridge,
    RecordedIntervention, TimeSeriesRow,
    analysis::{
        ExperimentComparison, ExperimentResult, HypothesisOutcome, Measurement, RegretAnalysis,
        RegretRun, measure, summarize_independent, validate_comparison,
    },
    runs::{
        ExecutionMode, ExecutionState, ExperimentBatch, ExperimentRun, ParameterSweep, RUN_SCHEMA,
        ResourceLimits, RunManifest, RuntimeIdentity, SIMLIN_REVISION, SweepAxis, SweepValues,
        artifact_hashes, prepare_runs, sha256, validate_batch,
    },
    templates::{
        Aggregation, Artifacts, ExperimentDefinition, ExperimentTemplate, MeasurementDefinition,
        MeasurementSource, Parameters, TemplateLibrary,
    },
};
use digitalrust_simulation_krabmaga::Krabmaga;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::{Arc, Barrier, Mutex, atomic::AtomicUsize, atomic::Ordering},
};

const XMILE: &[u8] = include_bytes!("../examples/data/service-desk.xmile");

// ---- service-desk domain (same shape as examples/service_management.rs) ----

struct Desk;

impl Behaviour for Desk {
    fn uses_co_located(&self) -> bool {
        false
    }
    fn propose(&self, entity: &Entity, _: &Observation, _: &[Goal], _: u64) -> Option<Action> {
        let belief = |key: &str| {
            entity
                .beliefs
                .get(key)
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
        };
        Some(Action {
            actor: entity.id.clone(),
            capability: "process".into(),
            payload: json!({ "completed": belief("pending").min(belief("capacity")) }),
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
            desk.beliefs
                .extend(observed.iter().map(|(k, v)| (k.clone(), json!(v))));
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

// ---- fixtures ----

fn template_json() -> Value {
    json!({
        "schema_version": "digitalrust.experiment-template/1",
        "id": "desk-interruption", "version": "1.0.0", "name": "Service desk interruption",
        "description": "Measure the backlog as restoration is delayed.",
        "category": "disruption", "domain": "service-desk",
        "model_references": {
            "metamodel_id": "service-desk", "metamodel_layers": ["desk.json"],
            "scenario": "scenario.json", "sd_model": "service-desk.xmile", "bindings": "bindings.json"
        },
        "base_config": "config.json",
        "permitted_interventions": { "set_inputs": ["external_outage"] },
        "parameters": [
            {
                "id": "duration", "label": "Outage duration", "type": "integer", "required": true,
                "default": 2, "minimum": 1, "maximum": 10, "unit": "ticks",
                "bindings": [{ "target": { "kind": "disruption", "entry_id": "outage", "field": "duration_ticks" } }]
            },
            {
                "id": "ticks", "label": "Run length", "type": "integer", "required": true,
                "default": 20, "minimum": 5, "maximum": 30,
                "bindings": [{ "target": { "kind": "config", "field": "duration_ticks" }, "use_base_at_default": true }]
            },
            {
                "id": "severity", "label": "Outage severity", "type": "enum", "required": false,
                "default": "full", "choices": ["full", "partial"],
                "bindings": [{
                    "target": { "kind": "disruption", "entry_id": "outage", "field": "override_value" },
                    "mapping": { "full": 1, "partial": 0.5 }
                }]
            },
            {
                "id": "director_reset", "label": "Director reset", "type": "boolean", "required": false,
                "default": true,
                "bindings": [{ "target": { "kind": "intervention", "entry_id": "reset", "field": "enabled" } }]
            }
        ],
        "constraints": [
            { "operator": "lt", "left": { "reference": "duration" }, "right": { "reference": "ticks" } }
        ],
        "variables": [
            { "id": "outage_duration", "reference": "duration", "role": "independent" },
            { "id": "backlog", "reference": "peak", "role": "dependent" },
            { "id": "desk_count", "reference": "desks", "role": "controlled" }
        ],
        "measurements": [
            { "id": "peak", "source": { "kind": "sd", "key": "pending" }, "unit": "requests", "aggregation": "maximum" },
            { "id": "final", "source": { "kind": "sd", "key": "pending" }, "unit": "requests", "aggregation": "final" },
            { "id": "accepted", "source": { "kind": "summary", "key": "accepted_interventions" }, "unit": "count", "aggregation": "final" }
        ],
        "hypothesis": {
            "description": "The outage raises peak backlog above two requests.",
            "condition": { "operator": "gt", "left": { "reference": "peak" }, "right": 2 }
        }
    })
}

fn template() -> ExperimentTemplate {
    ExperimentTemplate::from_json(&serde_json::to_vec(&template_json()).unwrap()).unwrap()
}

fn input_documents() -> Vec<(&'static str, Value)> {
    let binding =
        |id: &str, category: &str, direction: &str, source: &str, target: &str, agg: &str| {
            json!({ "id": id, "category": category, "direction": direction, "source": source,
            "target": target, "aggregation": agg, "unit": "requests" })
        };
    vec![
        (
            "base_config",
            json!({
                "id": "service-interruption", "name": "Service interruption", "seed": 2026,
                "duration_ticks": 20, "monitored_variables": ["pending", "service_capacity"],
                "disruptions": [{
                    "id": "outage", "target_variable": "external_outage", "start_tick": 3,
                    "end_tick": 4, "override_value": 1, "restore_value": 0
                }],
                "scheduled_interventions": [{
                    "id": "reset", "tick": 10, "actor": "director",
                    "command": { "kind": "set_input", "variable": "external_outage", "value": 0 }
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
    ]
}

fn artifacts() -> Artifacts {
    let mut artifacts: Artifacts = input_documents()
        .into_iter()
        .map(|(key, value)| (key.into(), value.to_string().into_bytes()))
        .collect();
    artifacts.insert("sd_model".into(), XMILE.to_vec());
    artifacts
}

fn params(pairs: &[(&str, Value)]) -> Parameters {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn execute(
    definition: &ExperimentDefinition,
    artifacts: &Artifacts,
    replay: Option<&[RecordedIntervention]>,
) -> Result<ExperimentReport, String> {
    let model = definition.load_models(artifacts)?;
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
    coordinator.set_observation_availability(definition.observations_available);
    if let Some(records) = replay {
        coordinator.load_intervention_replay(records)?;
    }
    coordinator.run_accelerated()?;
    Ok(coordinator.report())
}

fn runtime() -> RuntimeIdentity {
    RuntimeIdentity {
        digitalrust_revision: "test".into(),
        executable_sha256: sha256(b"test-runner"),
        simlin_revision: SIMLIN_REVISION.into(),
        decision_providers: Vec::new(),
    }
}

fn reject(edit: impl FnOnce(&mut Value), expected: &str) {
    let mut document = template_json();
    edit(&mut document);
    let error =
        ExperimentTemplate::from_json(&serde_json::to_vec(&document).unwrap()).expect_err(expected);
    assert!(error.contains(expected), "{error:?} lacks {expected:?}");
}

/// A unique scratch directory under the system temp dir, removed on drop.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("digitalrust-hybrid-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ---- templates ----

#[test]
fn template_parses_and_rejects_invalid_declarations() {
    let template = template();
    assert_eq!(template.id, "desk-interruption");
    assert_eq!(template.parameters.len(), 4);

    reject(
        |t| t["schema_version"] = json!("digitalrust.experiment-template/2"),
        "unsupported template schema",
    );
    reject(|t| t["version"] = json!("1.0"), "invalid template version");
    reject(
        |t| t["version"] = json!("01.0.0"),
        "invalid template version",
    );
    reject(|t| t["id"] = json!("9starts-with-digit"), "identity");
    reject(|t| t["name"] = json!("  "), "identity");
    reject(|t| t["measurements"] = json!([]), "identity");
    reject(
        |t| t["model_references"]["metamodel_layers"] = json!([]),
        "identity",
    );
    reject(|t| t["surprise"] = json!(1), "unknown field");
    reject(
        |t| t["parameters"][1]["id"] = json!("duration"),
        "duplicate identifier",
    );
    reject(
        |t| t["parameters"][0]["default"] = json!(11),
        "outside its range",
    );
    reject(
        |t| t["parameters"][0]["default"] = json!("two"),
        "invalid value",
    );
    reject(
        |t| t["parameters"][0]["minimum"] = json!(20),
        "invalid declaration",
    );
    reject(
        |t| t["parameters"][2]["choices"] = json!([]),
        "invalid declaration",
    );
    reject(
        |t| t["parameters"][2]["choices"] = json!(["full", "full"]),
        "invalid declaration",
    );
    reject(
        |t| t["parameters"][3]["minimum"] = json!(0),
        "invalid declaration",
    );
    reject(
        |t| t["constraints"][0]["right"] = json!({ "reference": "nope" }),
        "unknown comparison reference",
    );
    reject(
        |t| t["constraints"][0]["right"] = json!([1, 2]),
        "scalars or references",
    );
    reject(
        |t| t["variables"][0]["reference"] = json!("peak"),
        "invalid reference",
    );
    reject(
        |t| t["variables"][1]["reference"] = json!("duration"),
        "invalid reference",
    );
    reject(
        |t| t["measurements"][0]["aggregation"] = json!("recovery_time"),
        "invalid measurement",
    );
    reject(
        |t| {
            t["measurements"][0]["aggregation"] = json!("percentile");
            t["measurements"][0]["percentile"] = json!(101);
        },
        "invalid measurement",
    );
    reject(
        |t| t["hypothesis"]["condition"]["left"] = json!({ "reference": "duration" }),
        "unknown comparison reference",
    );
}

#[test]
fn instantiation_resolves_defaults_overrides_bindings_and_constraints() {
    let template = template();
    let artifacts = artifacts();

    let base = template
        .instantiate(&artifacts, &Parameters::new())
        .unwrap();
    assert_eq!(base.parameters["duration"], json!(2));
    assert_eq!(base.parameters["severity"], json!("full"));
    assert_eq!(base.config.duration_ticks, 20);
    assert_eq!(
        base.config.disruptions[0].end_tick, 4,
        "start 3 + 2 ticks - 1"
    );
    assert_eq!(base.config.disruptions[0].override_value, 1.0);
    assert_eq!(base.config.scheduled_interventions.len(), 1);
    assert!(base.observations_available);
    assert_eq!(base.artifact_hashes, artifact_hashes(&artifacts));
    assert_eq!(base.artifact_hashes["sd_model"], sha256(XMILE));

    let custom = template
        .instantiate(
            &artifacts,
            &params(&[
                ("duration", json!(6)),
                ("ticks", json!(25)),
                ("severity", json!("partial")),
                ("director_reset", json!(false)),
            ]),
        )
        .unwrap();
    assert_eq!(custom.config.disruptions[0].end_tick, 8);
    assert_eq!(custom.config.duration_ticks, 25);
    assert_eq!(custom.config.disruptions[0].override_value, 0.5);
    assert!(custom.config.scheduled_interventions.is_empty());

    let refuse = |overrides: Parameters, expected: &str| {
        let error = template.instantiate(&artifacts, &overrides).unwrap_err();
        assert!(error.contains(expected), "{error:?} lacks {expected:?}");
    };
    refuse(params(&[("unknown", json!(1))]), "unknown parameter");
    refuse(params(&[("duration", json!(0))]), "outside its range");
    refuse(params(&[("duration", json!(2.5))]), "invalid value");
    refuse(params(&[("severity", json!("none"))]), "invalid value");
    refuse(
        params(&[("duration", json!(9)), ("ticks", json!(9))]),
        "constraint failed",
    );
    // The director reset at tick 10 falls outside a 6-tick run.
    refuse(
        params(&[("duration", json!(1)), ("ticks", json!(6))]),
        "within the experiment duration",
    );

    let mut required = template_json();
    required["parameters"][0]["default"] = Value::Null;
    let required = ExperimentTemplate::from_json(&serde_json::to_vec(&required).unwrap()).unwrap();
    assert!(
        required
            .instantiate(&artifacts, &Parameters::new())
            .unwrap_err()
            .contains("missing required parameter")
    );

    let mut missing = artifacts.clone();
    missing.remove("base_config");
    assert!(
        template
            .instantiate(&missing, &Parameters::new())
            .unwrap_err()
            .contains("missing artifact")
    );
}

#[test]
fn load_models_verifies_artifact_hashes_and_model_compatibility() {
    let template = template();
    let artifacts = artifacts();
    let definition = template
        .instantiate(&artifacts, &Parameters::new())
        .unwrap();
    let models = definition.load_models(&artifacts).unwrap();
    assert_eq!(models.metamodel.id.as_deref(), Some("service-desk"));
    assert_eq!(models.bindings.bindings.len(), 4);

    let mut tampered = artifacts.clone();
    tampered.insert("sd_model".into(), b"<xmile/>".to_vec());
    assert!(
        definition
            .load_models(&tampered)
            .err()
            .unwrap()
            .contains("hashes do not match")
    );

    // A different composed metamodel id is refused even when hashes are consistent.
    let mut other = artifacts.clone();
    other.insert(
        "metamodel/0".into(),
        json!({ "id": "other", "types": { "Desk": { "autonomous": true } } })
            .to_string()
            .into_bytes(),
    );
    let definition = template.instantiate(&other, &Parameters::new()).unwrap();
    assert!(
        definition
            .load_models(&other)
            .err()
            .unwrap()
            .contains("incompatible")
    );

    // An ABM-driven XMILE input cannot also be a director-permitted input.
    let mut document = template_json();
    document["permitted_interventions"]["set_inputs"] = json!(["incoming_requests"]);
    let template = ExperimentTemplate::from_json(&serde_json::to_vec(&document).unwrap()).unwrap();
    let definition = template
        .instantiate(&artifacts, &Parameters::new())
        .unwrap();
    assert!(
        definition
            .load_models(&artifacts)
            .err()
            .unwrap()
            .contains("not an available external XMILE input")
    );
}

#[test]
fn template_library_discovers_reads_artifacts_and_reports_errors() {
    let scratch = Scratch::new("library");
    let root = &scratch.0;
    let templates = root.join("templates");
    fs::create_dir_all(&templates).unwrap();
    let write = |name: &str, value: &Value| {
        fs::write(templates.join(name), serde_json::to_vec(value).unwrap()).unwrap();
    };
    write("a.json", &template_json());
    write("b-duplicate.json", &template_json());
    let mut broken = template_json();
    broken["version"] = json!("x");
    write("c-broken.json", &broken);
    let mut variant = template_json();
    variant["id"] = json!("desk-variant");
    write("d-variant.json", &variant);
    fs::write(templates.join("notes.txt"), "ignored").unwrap();

    let library = TemplateLibrary::discover(&templates).unwrap();
    let ids: Vec<_> = library
        .templates
        .iter()
        .map(|(_, t)| t.id.as_str())
        .collect();
    assert_eq!(ids, ["desk-interruption", "desk-variant"]);
    assert_eq!(library.errors.len(), 2, "{:?}", library.errors);
    assert!(library.errors[0].contains("duplicate template desk-interruption"));
    assert!(library.errors[1].contains("invalid template version"));

    // read_artifacts resolves library-relative files into the keys instantiate expects.
    let files = [
        ("config.json", "base_config"),
        ("desk.json", "metamodel/0"),
        ("scenario.json", "scenario"),
        ("bindings.json", "bindings"),
    ];
    let documents: BTreeMap<_, _> = input_documents().into_iter().collect();
    for (file, key) in files {
        fs::write(root.join(file), documents[key].to_string()).unwrap();
    }
    fs::write(root.join("service-desk.xmile"), XMILE).unwrap();
    let template = &library.templates[0].1;
    let read = template.read_artifacts(root).unwrap();
    assert_eq!(artifact_hashes(&read), artifact_hashes(&artifacts()));

    let mut escaping = template.clone();
    escaping.base_config = "../config.json".into();
    assert!(
        escaping
            .read_artifacts(root)
            .unwrap_err()
            .contains("invalid library-relative artifact path")
    );
    escaping.base_config = root.join("config.json").display().to_string();
    assert!(escaping.read_artifacts(root).is_err());
    escaping.base_config = "templates".into();
    assert!(
        escaping
            .read_artifacts(root)
            .unwrap_err()
            .contains("not a file")
    );
}

// ---- run planning ----

#[test]
fn run_planning_expands_seeds_and_sweeps_within_limits() {
    let template = template();
    let artifacts = Arc::new(artifacts());
    let limits = ResourceLimits::default();
    let plan = |mode: &ExecutionMode, limits: ResourceLimits| {
        prepare_runs(
            &template,
            Arc::clone(&artifacts),
            &Parameters::new(),
            mode,
            limits,
        )
    };

    assert_eq!(plan(&ExecutionMode::Single, limits).unwrap().len(), 1);

    let repeated = plan(
        &ExecutionMode::Repeated {
            seeds: vec![7, 3, 11],
        },
        limits,
    )
    .unwrap();
    assert_eq!(
        repeated
            .iter()
            .map(|r| r.definition.config.seed)
            .collect::<Vec<_>>(),
        [7, 3, 11]
    );
    assert!(repeated.iter().all(|r| r.replay.is_none()));
    for seeds in [vec![], vec![1, 1]] {
        assert!(plan(&ExecutionMode::Repeated { seeds }, limits).is_err());
    }
    let tight = ResourceLimits {
        max_runs: 2,
        ..limits
    };
    assert!(
        plan(
            &ExecutionMode::Repeated {
                seeds: vec![1, 2, 3]
            },
            tight
        )
        .is_err()
    );
    assert!(plan(&ExecutionMode::Comparative, limits).is_err());

    let sweep = ExecutionMode::Sweep {
        sweep: ParameterSweep {
            axes: vec![
                SweepAxis {
                    parameter: "duration".into(),
                    values: SweepValues::Integers {
                        start: 1,
                        end: 5,
                        step: 2,
                    },
                },
                SweepAxis {
                    parameter: "severity".into(),
                    values: SweepValues::Discrete {
                        values: vec![json!("full"), json!("partial")],
                    },
                },
            ],
        },
    };
    let runs = plan(&sweep, limits).unwrap();
    let grid: Vec<_> = runs
        .iter()
        .map(|r| {
            (
                r.definition.config.disruptions[0].end_tick,
                r.definition.config.disruptions[0].override_value,
            )
        })
        .collect();
    assert_eq!(
        grid,
        [(3, 1.0), (3, 0.5), (5, 1.0), (5, 0.5), (7, 1.0), (7, 0.5)]
    );
    assert!(
        plan(
            &sweep,
            ResourceLimits {
                max_runs: 5,
                ..limits
            }
        )
        .is_err()
    );

    // A sweep value that the template rejects fails planning.
    let invalid = ExecutionMode::Sweep {
        sweep: ParameterSweep {
            axes: vec![SweepAxis {
                parameter: "duration".into(),
                values: SweepValues::Integers {
                    start: 9,
                    end: 11,
                    step: 1,
                },
            }],
        },
    };
    assert!(plan(&invalid, limits).is_err());
}

#[test]
fn sweep_axes_validate_intervals_and_decimal_endpoints() {
    let limits = ResourceLimits::default();
    let expand = |values: SweepValues| {
        ParameterSweep {
            axes: vec![SweepAxis {
                parameter: "p".into(),
                values,
            }],
        }
        .expand(&params(&[("fixed", json!(true))]), limits)
    };
    let rows = expand(SweepValues::Decimals {
        start: 0.1,
        end: 0.3,
        step: 0.1,
    })
    .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[2]["p"],
        json!(0.3),
        "exact endpoint, not 0.30000000000000004"
    );
    assert!(rows.iter().all(|row| row["fixed"] == json!(true)));
    assert_eq!(
        expand(SweepValues::Decimals {
            start: 0.0,
            end: 1.0,
            step: 0.3
        })
        .unwrap()
        .len(),
        4
    );
    assert_eq!(
        expand(SweepValues::Integers {
            start: -2,
            end: 2,
            step: 2
        })
        .unwrap()
        .iter()
        .map(|r| r["p"].clone())
        .collect::<Vec<_>>(),
        [json!(-2), json!(0), json!(2)]
    );
    for invalid in [
        SweepValues::Integers {
            start: 3,
            end: 1,
            step: 1,
        },
        SweepValues::Integers {
            start: 0,
            end: 1,
            step: 0,
        },
        SweepValues::Integers {
            start: 0,
            end: 1_000,
            step: 1,
        },
        SweepValues::Decimals {
            start: 0.0,
            end: 1.0,
            step: 0.0,
        },
        SweepValues::Decimals {
            start: 0.0,
            end: f64::NAN,
            step: 0.1,
        },
        // Representable bounds whose step vanishes at this magnitude.
        SweepValues::Decimals {
            start: 1e17,
            end: 1e17 + 32.0,
            step: 1.0,
        },
        SweepValues::Discrete { values: vec![] },
    ] {
        assert!(expand(invalid.clone()).is_err(), "{invalid:?}");
    }
    let duplicate = ParameterSweep {
        axes: vec![
            SweepAxis {
                parameter: "p".into(),
                values: SweepValues::Discrete {
                    values: vec![json!(1)],
                },
            },
            SweepAxis {
                parameter: "p".into(),
                values: SweepValues::Discrete {
                    values: vec![json!(2)],
                },
            },
        ],
    };
    assert!(duplicate.expand(&Parameters::new(), limits).is_err());
    assert!(
        ParameterSweep { axes: vec![] }
            .expand(&Parameters::new(), limits)
            .is_err()
    );
}

#[test]
fn batch_admission_enforces_limits_sync_interval_and_controlled_comparison() {
    let template = template();
    let artifacts = Arc::new(artifacts());
    let limits = ResourceLimits::default();
    let repeated = prepare_runs(
        &template,
        Arc::clone(&artifacts),
        &Parameters::new(),
        &ExecutionMode::Repeated { seeds: vec![1, 2] },
        limits,
    )
    .unwrap();
    assert_eq!(validate_batch(&repeated, false, limits).unwrap(), 40);
    assert!(validate_batch(&[], false, limits).is_err());
    assert!(
        validate_batch(
            &repeated,
            false,
            ResourceLimits {
                max_ticks_per_run: 19,
                ..limits
            }
        )
        .is_err()
    );
    assert!(
        validate_batch(
            &repeated,
            false,
            ResourceLimits {
                max_total_ticks: 39,
                ..limits
            }
        )
        .is_err()
    );
    assert!(
        validate_batch(
            &repeated,
            false,
            ResourceLimits {
                max_workers: 0,
                ..limits
            }
        )
        .is_err()
    );
    // Different seeds are not controlled initial conditions.
    assert!(
        validate_batch(&repeated, true, limits)
            .unwrap_err()
            .contains("same starting artifacts, inputs and seed")
    );

    let comparative = prepare_runs(
        &template,
        Arc::clone(&artifacts),
        &Parameters::new(),
        &ExecutionMode::Sweep {
            sweep: ParameterSweep {
                axes: vec![SweepAxis {
                    parameter: "duration".into(),
                    values: SweepValues::Discrete {
                        values: vec![json!(2), json!(6)],
                    },
                }],
            },
        },
        limits,
    )
    .unwrap();
    assert!(validate_batch(&comparative, true, limits).is_ok());

    let mut wide = repeated[0].clone();
    wide.definition.config.sync_interval_ticks = 2;
    assert!(
        validate_batch(&[wide], false, limits)
            .unwrap_err()
            .contains("one-tick")
    );
}

// ---- execution, receipts and reproduction ----

#[test]
fn batch_runs_write_receipts_that_verify_and_reproduce_identical_reports() {
    let template = template();
    let artifacts = Arc::new(artifacts());
    let limits = ResourceLimits::default();
    let plans = prepare_runs(
        &template,
        Arc::clone(&artifacts),
        &Parameters::new(),
        &ExecutionMode::Repeated {
            seeds: vec![5, 6, 7],
        },
        limits,
    )
    .unwrap();
    let receipts = Arc::new(Mutex::new(Vec::<RunManifest>::new()));
    let store = Arc::clone(&receipts);
    let batch = ExperimentBatch::start(
        "batch".into(),
        plans,
        false,
        limits,
        |run: &ExperimentRun, control| {
            let report = execute(&run.definition, &run.artifacts, run.replay.as_deref())?;
            assert!(control.checkpoint(run.definition.config.duration_ticks));
            Ok(Some(report))
        },
        move |batch_id, run, progress, output| {
            let report = output?.ok_or("cancelled")?;
            let definition_sha256 = sha256(&serde_json::to_vec(&run.definition).unwrap());
            store.lock().unwrap().push(RunManifest {
                schema_version: RUN_SCHEMA.into(),
                batch_id: batch_id.into(),
                run_id: progress.id.clone(),
                definition: run.definition.clone(),
                definition_sha256,
                runtime: runtime(),
                interventions: report.interventions.clone(),
                elapsed_ms: progress.elapsed_ms.unwrap_or(0),
                status: progress.state,
                report_sha256: Some(sha256(&serde_json::to_vec(&report).unwrap())),
                failure: None,
            });
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(batch.runs.len(), 3);
    let progress = batch.wait();
    assert!(
        progress
            .iter()
            .all(|p| p.state == ExecutionState::Completed && p.tick == 20)
    );
    assert_eq!(
        progress
            .iter()
            .map(|p| p.id.as_str())
            .collect::<BTreeSet<_>>(),
        ["batch-1", "batch-2", "batch-3"].into()
    );

    let receipts = receipts.lock().unwrap().clone();
    assert_eq!(receipts.len(), 3);
    for receipt in &receipts {
        // A receipt survives its archive format and still verifies.
        let archived: RunManifest =
            serde_json::from_slice(&serde_json::to_vec(receipt).unwrap()).unwrap();
        archived.verify(&artifacts, &runtime()).unwrap();
        assert_eq!(archived.interventions.len(), 1);
        assert!(archived.interventions[0].accepted);

        let replayed = execute(
            &archived.definition,
            &artifacts,
            Some(&archived.interventions),
        )
        .unwrap();
        assert_eq!(
            Some(sha256(&serde_json::to_vec(&replayed).unwrap())),
            archived.report_sha256,
            "reproduction from the receipt must give the same report"
        );
    }

    // Refusals: changed artifacts, runtime, definition digest, schema or status.
    let receipt = &receipts[0];
    let mut changed = (*artifacts).clone();
    changed.insert("scenario".into(), b"{}".to_vec());
    assert!(
        receipt
            .verify(&changed, &runtime())
            .unwrap_err()
            .contains("immutable manifest")
    );
    let mut other_runtime = runtime();
    other_runtime.simlin_revision = "other".into();
    assert!(
        receipt
            .verify(&artifacts, &other_runtime)
            .unwrap_err()
            .contains("identity differs")
    );
    let mut edited = receipt.clone();
    edited.definition.config.seed += 1;
    assert!(
        edited
            .verify(&artifacts, &runtime())
            .unwrap_err()
            .contains("recorded digest")
    );
    let mut edited = receipt.clone();
    edited.schema_version = "digitalrust.experiment-run/0".into();
    assert!(edited.verify(&artifacts, &runtime()).is_err());
    let mut edited = receipt.clone();
    edited.status = ExecutionState::Failed;
    assert!(
        edited
            .verify(&artifacts, &runtime())
            .unwrap_err()
            .contains("only completed")
    );
}

#[test]
fn same_seed_is_deterministic_and_reports_feed_analysis() {
    let template = template();
    let artifacts = artifacts();
    let run = |overrides: Parameters| {
        let definition = template.instantiate(&artifacts, &overrides).unwrap();
        let report = execute(&definition, &artifacts, None).unwrap();
        (definition, report)
    };
    let (early_definition, early) = run(params(&[("duration", json!(2))]));
    let (_, again) = run(params(&[("duration", json!(2))]));
    assert_eq!(
        early, again,
        "identical definition and seed must give identical reports"
    );
    let (late_definition, late) = run(params(&[("duration", json!(6))]));
    assert_eq!(early.summary.total_ticks, 20);
    assert_eq!(early.summary.conservation_violations, 0);

    let early = ExperimentResult::from_report(&early_definition, early);
    let late = ExperimentResult::from_report(&late_definition, late);
    let peak = |result: &ExperimentResult| result.measurements["peak"].value.unwrap();
    assert!(
        peak(&late) > peak(&early),
        "{} vs {}",
        peak(&late),
        peak(&early)
    );
    assert_eq!(late.hypothesis, HypothesisOutcome::Supported);
    assert_eq!(late.measurements["accepted"].value, Some(1.0));
    assert_eq!(
        late.measurements["peak"].observed,
        late.measurements["peak"].expected
    );

    let comparison =
        ExperimentComparison::new(&early_definition, &early, &late_definition, &late).unwrap();
    assert_eq!(comparison.left_parameters["duration"], json!(2));
    assert_eq!(comparison.right_parameters["duration"], json!(6));
    assert_eq!(
        comparison.right_measurements["peak"].value,
        Some(peak(&late))
    );
    // Controlled comparison holds: same artifacts, inputs and seed.
    validate_comparison(&early_definition, &late_definition, true).unwrap();

    let mut other_domain = late_definition.clone();
    other_domain.template.domain = "elsewhere".into();
    assert!(ExperimentComparison::new(&early_definition, &early, &other_domain, &late).is_err());
    let mut other_tick = late_definition.clone();
    other_tick.config.tick_ms = 500;
    assert!(validate_comparison(&early_definition, &other_tick, false).is_err());
    let mut other_seed = late_definition.clone();
    other_seed.config.seed = 1;
    assert!(validate_comparison(&early_definition, &other_seed, false).is_ok());
    assert!(validate_comparison(&early_definition, &other_seed, true).is_err());
}

#[test]
fn batch_reports_failures_cancellation_and_receipt_errors() {
    let template = template();
    let artifacts = Arc::new(artifacts());
    let limits = ResourceLimits {
        max_workers: 1,
        ..ResourceLimits::default()
    };
    let plans = || {
        prepare_runs(
            &template,
            Arc::clone(&artifacts),
            &Parameters::new(),
            &ExecutionMode::Repeated {
                seeds: vec![1, 2, 3],
            },
            limits,
        )
        .unwrap()
    };

    // One worker: the first run holds the queue until the test has cancelled the second.
    let barrier = Arc::new(Barrier::new(2));
    let calls = Arc::new(AtomicUsize::new(0));
    let (gate, counter) = (Arc::clone(&barrier), Arc::clone(&calls));
    let batch = ExperimentBatch::start(
        "mixed".into(),
        plans(),
        false,
        limits,
        move |run: &ExperimentRun, _| match counter.fetch_add(1, Ordering::SeqCst) {
            0 => {
                gate.wait();
                Err("domain failure".into())
            }
            _ => Ok(Some(execute(&run.definition, &run.artifacts, None)?)),
        },
        |_, run, _, _| {
            if run.definition.config.seed == 3 {
                Err("disk full".into())
            } else {
                Ok(())
            }
        },
    )
    .unwrap();
    batch.runs[1].cancel();
    barrier.wait();
    let progress = batch.wait();
    assert_eq!(progress[0].state, ExecutionState::Failed);
    assert_eq!(progress[0].error.as_deref(), Some("domain failure"));
    assert_eq!(progress[1].state, ExecutionState::Cancelled);
    assert_eq!(progress[2].state, ExecutionState::Failed);
    assert!(
        progress[2]
            .error
            .as_deref()
            .unwrap()
            .contains("terminal receipt failed: disk full")
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "the cancelled run never executes"
    );

    // A panicking domain is reported as a failed run, not a crashed batch.
    let progress = ExperimentBatch::start(
        "panic".into(),
        plans(),
        false,
        limits,
        |_: &ExperimentRun, _| panic!("domain bug"),
        |_, _, _, _| Ok(()),
    )
    .unwrap()
    .wait();
    assert!(progress.iter().all(|p| p.state == ExecutionState::Failed
        && p.error.as_deref() == Some("experiment worker panicked")));
}

// ---- analysis ----

fn spec(
    aggregation: Aggregation,
    threshold: Option<f64>,
    percentile: Option<f64>,
) -> MeasurementDefinition {
    MeasurementDefinition {
        id: "m".into(),
        semantic_id: None,
        source: MeasurementSource::Sd { key: "x".into() },
        unit: "u".into(),
        aggregation,
        start_tick: 0,
        threshold,
        percentile,
    }
}

fn report(values: &[Option<f64>]) -> ExperimentReport {
    ExperimentReport {
        summary: ExperimentSummary {
            experiment_id: "synthetic".into(),
            seed: 1,
            total_ticks: values.len() as u64 - 1,
            shortage_ticks: BTreeMap::new(),
            recovery_ticks: BTreeMap::new(),
            total_interventions: 2,
            conservation_violations: 0,
            final_sd_values: BTreeMap::new(),
            final_abm_metrics: BTreeMap::new(),
        },
        interventions: Vec::new(),
        series: values
            .iter()
            .enumerate()
            .map(|(tick, value)| TimeSeriesRow {
                tick: tick as u64,
                simulation_time_ms: tick as u64 * 1000,
                sd_time: tick as f64,
                sd_values: value.map(|v| ("x".to_owned(), v)).into_iter().collect(),
                abm_metrics: BTreeMap::from([("y".to_owned(), tick as f64)]),
                interventions_at_tick: 0,
            })
            .collect(),
    }
}

#[test]
fn measurements_aggregate_complete_series_and_refuse_gaps() {
    // One sample per second: 4, 2, 1, 3, 5.
    let series = report(&[Some(4.0), Some(2.0), Some(1.0), Some(3.0), Some(5.0)]);
    let value = |aggregation, threshold, percentile| {
        measure(&spec(aggregation, threshold, percentile), &series)
            .value
            .unwrap()
    };
    assert_eq!(value(Aggregation::Minimum, None, None), 1.0);
    assert_eq!(value(Aggregation::Maximum, None, None), 5.0);
    assert_eq!(value(Aggregation::Final, None, None), 5.0);
    assert_eq!(value(Aggregation::Mean, None, None), 3.0);
    assert_eq!(value(Aggregation::Median, None, None), 3.0);
    assert_eq!(value(Aggregation::Percentile, None, Some(25.0)), 2.0);
    assert!((value(Aggregation::Percentile, None, Some(90.0)) - 4.6).abs() < 1e-12);
    assert!((value(Aggregation::StandardDeviation, None, None) - 2.5f64.sqrt()).abs() < 1e-12);
    assert_eq!(value(Aggregation::Cumulative, None, None), 1.0);
    assert_eq!(
        value(Aggregation::ThresholdViolations, Some(3.0), None),
        2.0
    );
    assert_eq!(value(Aggregation::DurationBelow, Some(3.0), None), 2.0);
    assert_eq!(value(Aggregation::DurationAbove, Some(3.0), None), 1.0);
    assert_eq!(value(Aggregation::RecoveryTime, Some(3.0), None), 2.0);
    assert_eq!(value(Aggregation::AreaUnderCurve, None, None), 10.5);

    let mut later = spec(Aggregation::Minimum, None, None);
    later.start_tick = 3;
    assert_eq!(measure(&later, &series).value, Some(3.0));
    assert_eq!(measure(&later, &series).expected, 2);

    let abm = MeasurementDefinition {
        source: MeasurementSource::Abm { key: "y".into() },
        ..spec(Aggregation::Final, None, None)
    };
    assert_eq!(measure(&abm, &series).value, Some(4.0));

    // A missing or non-finite sample withholds the aggregate.
    for gap in [None, Some(f64::NAN)] {
        let measured = measure(
            &spec(Aggregation::Maximum, None, None),
            &report(&[Some(1.0), gap, Some(2.0)]),
        );
        assert_eq!(
            (measured.value, measured.observed, measured.expected),
            (None, 2, 3)
        );
    }
    assert_eq!(
        measure(
            &spec(Aggregation::StandardDeviation, None, None),
            &report(&[Some(1.0)])
        )
        .value,
        None
    );
    assert_eq!(
        measure(
            &spec(Aggregation::RecoveryTime, Some(3.0), None),
            &report(&[Some(4.0), Some(1.0)])
        )
        .value,
        None
    );

    let summary = |key: &str| MeasurementDefinition {
        source: MeasurementSource::Summary { key: key.into() },
        ..spec(Aggregation::Final, None, None)
    };
    assert_eq!(
        measure(&summary("accepted_interventions"), &series).value,
        Some(2.0)
    );
    assert_eq!(
        measure(&summary("conservation_violations"), &series).value,
        Some(0.0)
    );
    assert_eq!(
        measure(&summary("rejected_interventions"), &series).value,
        Some(0.0)
    );
    let unknown = measure(&summary("unknown"), &series);
    assert_eq!(
        (unknown.value, unknown.observed, unknown.expected),
        (None, 0, 1)
    );
}

#[test]
fn hypothesis_outcomes_and_independent_statistics() {
    let template = template();
    let artifacts = artifacts();
    let definition = template
        .instantiate(&artifacts, &Parameters::new())
        .unwrap();
    let outcome = |values: &[Option<f64>]| {
        let mut report = report(values);
        for row in &mut report.series {
            if let Some(v) = row.sd_values.remove("x") {
                row.sd_values.insert("pending".into(), v);
            }
        }
        ExperimentResult::from_report(&definition, report).hypothesis
    };
    assert_eq!(
        outcome(&[Some(0.0), Some(3.0)]),
        HypothesisOutcome::Supported
    );
    assert_eq!(
        outcome(&[Some(0.0), Some(2.0)]),
        HypothesisOutcome::NotSupported
    );
    assert_eq!(outcome(&[Some(0.0), None]), HypothesisOutcome::Inconclusive);

    let estimate =
        summarize_independent([None, Some(2.0), Some(4.0), Some(6.0), Some(f64::INFINITY)]);
    assert_eq!((estimate.included, estimate.missing), (3, 2));
    assert_eq!(estimate.mean, Some(4.0));
    assert_eq!(estimate.sample_sd, Some(2.0));
    let [low, high] = estimate.confidence_95.unwrap();
    let margin = 4.303 * 2.0 / 3f64.sqrt();
    assert!((low - (4.0 - margin)).abs() < 1e-9 && (high - (4.0 + margin)).abs() < 1e-9);

    let single = summarize_independent([Some(1.0)]);
    assert_eq!(
        (single.mean, single.sample_sd, single.confidence_95),
        (Some(1.0), None, None)
    );
    let empty = summarize_independent(std::iter::empty());
    assert_eq!((empty.included, empty.mean), (0, None));
}

#[test]
fn regret_reads_experiment_results_on_identical_stress_cases() {
    let base = template()
        .instantiate(&artifacts(), &Parameters::new())
        .unwrap();
    // Alternatives change a decision input; stress cases change the scheduled disruptions.
    let definition = |alternative: f64, stress: u64| {
        let mut d = base.clone();
        d.config
            .initial_inputs
            .insert("decision_lever".into(), alternative);
        for disruption in &mut d.config.disruptions {
            disruption.end_tick = disruption.start_tick + stress;
        }
        d
    };
    let result = |value: Option<f64>, observed: usize| ExperimentResult {
        report: report(&[Some(0.0)]),
        measurements: BTreeMap::from([(
            "npv".to_owned(),
            Measurement {
                value,
                observed,
                expected: 3,
            },
        )]),
        hypothesis: HypothesisOutcome::Inconclusive,
        drift: None,
    };
    let defs = [
        definition(1.0, 1),
        definition(1.0, 4),
        definition(2.0, 1),
        definition(2.0, 4),
    ];
    let results = [
        result(Some(100.0), 3),
        result(Some(0.0), 3),
        result(Some(60.0), 3),
        result(Some(50.0), 3),
    ];
    let r = RegretAnalysis::from_results("npv", &regret_runs(&defs, &results)).unwrap();
    assert_eq!(r.minimum_regret_choices, ["hold"]);
    assert_eq!(r.alternatives[0].max_regret, 40.0);
    assert_eq!(r.alternatives[1].max_regret, 50.0);
    assert_eq!(r.alternatives[1].max_regret_cases, ["severe"]);
    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["minimum_regret_choices"], json!(["hold"]));

    // A stress case that differs between alternatives is not an identical comparison.
    let mut uneven = defs.clone();
    uneven[3].config.seed += 1;
    let err = RegretAnalysis::from_results("npv", &regret_runs(&uneven, &results)).unwrap_err();
    assert!(err.contains("not identical"), "{err}");

    // A measurement with missing samples makes the comparison incomplete.
    let mut gappy = results.clone();
    gappy[1] = result(Some(0.0), 2);
    let err = RegretAnalysis::from_results("npv", &regret_runs(&defs, &gappy)).unwrap_err();
    assert!(err.contains("incomplete comparison"), "{err}");

    // A missing (alternative, case) pair is refused too.
    let three = &regret_runs(&defs, &results)[..3];
    assert!(
        RegretAnalysis::from_results("npv", three)
            .unwrap_err()
            .contains("incomplete")
    );
}

fn regret_runs<'a>(
    defs: &'a [ExperimentDefinition; 4],
    results: &'a [ExperimentResult; 4],
) -> Vec<RegretRun<'a>> {
    [
        ("expand", "mild"),
        ("expand", "severe"),
        ("hold", "mild"),
        ("hold", "severe"),
    ]
    .into_iter()
    .zip(defs.iter().zip(results.iter()))
    .map(|((alternative, case), (definition, result))| RegretRun {
        alternative,
        case,
        definition,
        result,
    })
    .collect()
}
