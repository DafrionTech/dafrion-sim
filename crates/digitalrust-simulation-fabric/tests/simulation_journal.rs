//! A tiny synthetic simulation publishing through `Fabric` into a local journal, with observers
//! that connect late or disconnect mid-run. No network, daemon or hub.

use digitalrust_simulation::{
    Action, Behaviour, Engine, Entity, EntityType, Event, Goal, Lifecycle, Metamodel, Observation,
    Rules, Scenario, Simulation, World,
};
use digitalrust_simulation_fabric::{Fabric, Observer};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

struct Sorted;
impl Engine for Sorted {
    fn step(&mut self, active: &[String]) -> Vec<String> {
        let mut ids = active.to_vec();
        ids.sort();
        ids
    }
    fn co_located(&mut self, _: &[(String, i32, i32)], _: &str) -> Vec<String> {
        Vec::new()
    }
}

struct Count;
impl Behaviour for Count {
    fn uses_co_located(&self) -> bool {
        false
    }
    fn propose(&self, agent: &Entity, _: &Observation, _: &[Goal], _: u64) -> Option<Action> {
        Some(Action {
            actor: agent.id.clone(),
            capability: "count".into(),
            payload: Value::Null,
        })
    }
}
impl Rules for Count {
    fn apply(
        &mut self,
        world: &mut World,
        action: Action,
        _: u64,
    ) -> Result<Vec<(String, Option<String>, Value)>, String> {
        let entity = world
            .entities
            .get_mut(&action.actor)
            .ok_or("missing actor")?;
        let total = entity.resources.entry("count".into()).or_insert(0);
        *total += 1;
        Ok(vec![(
            "counter.incremented".into(),
            Some(action.actor),
            json!({ "total": *total }),
        )])
    }
    fn evaluate_goals(&mut self, _: &mut World) -> Vec<(String, Option<String>, Value)> {
        Vec::new()
    }
}

const AGENTS: usize = 3;
const TICKS: u64 = 6;

fn simulation(id: &str, publisher: Fabric) -> Simulation<Sorted, Count, Count, Fabric> {
    let model = Metamodel {
        id: Some("counter".into()),
        types: BTreeMap::from([(
            "Counter".into(),
            EntityType {
                autonomous: Some(true),
                ..Default::default()
            },
        )]),
        ..Default::default()
    };
    let scenario = Scenario {
        id: id.into(),
        seed: 1,
        tick_ms: 1000,
        duration_ticks: TICKS,
        entities: (0..AGENTS)
            .map(|i| Entity {
                id: format!("c{i}"),
                kind: "Counter".into(),
                properties: BTreeMap::new(),
                relationships: BTreeMap::new(),
                resources: BTreeMap::new(),
                capabilities: vec!["count".into()],
                beliefs: BTreeMap::new(),
                intention: None,
            })
            .collect(),
        goals: Vec::new(),
    };
    Simulation::new(&model, scenario, Sorted, Count, Count, publisher).unwrap()
}

fn drain(observer: &mut Observer) -> Vec<Event> {
    let mut events = Vec::new();
    loop {
        let batch = observer.fetch().unwrap();
        if batch.is_empty() {
            return events;
        }
        events.extend(batch);
    }
}

fn open(path: &Path, run: &str) -> Fabric {
    Fabric::open(path, run.into(), false).unwrap()
}

#[test]
fn simulation_publishes_through_fabric_and_survives_observer_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("exercise.sqlite");
    let mut sim = simulation("journal-sim", open(&path, "live-disconnect"));
    sim.start().unwrap();

    let mut early = Observer::open(&path, "live-disconnect", "early").unwrap();
    sim.tick().unwrap();
    let seen = drain(&mut early);
    assert_eq!(seen[0].event_type, "simulation.started");
    assert_eq!(
        seen.iter()
            .filter(|e| e.event_type == "entity.created")
            .count(),
        AGENTS
    );
    // The observer disconnects mid-run; publication must carry on regardless.
    drop(early);

    while sim.lifecycle == Lifecycle::Running {
        sim.tick().unwrap();
    }
    assert_eq!(sim.world.tick, TICKS);
    assert!(
        sim.world
            .entities
            .values()
            .all(|e| e.resources["count"] == TICKS as i64)
    );

    // The disconnected consumer's checkpoint pinned the journal: a later observer receives the
    // unacknowledged tail, gap-free, through to the stop event.
    let tail = drain(&mut Observer::open(&path, "live-disconnect", "later").unwrap());
    assert_eq!(tail[0].sequence, seen.last().unwrap().sequence + 1);
    let all: Vec<_> = seen.iter().chain(&tail).collect();
    assert!(
        all.iter()
            .all(|e| e.synthetic_exercise && e.simulation_id == "journal-sim")
    );
    assert!(all.windows(2).all(|w| w[1].sequence == w[0].sequence + 1));
    assert_eq!(tail.last().unwrap().event_type, "simulation.stopped");
    assert_eq!(
        all.iter()
            .filter(|e| e.event_type == "counter.incremented")
            .count(),
        AGENTS * TICKS as usize
    );
    assert_eq!(all.last().unwrap().simulation_time_ms, TICKS * 1000);
}

#[test]
fn concurrent_simulations_stay_isolated_by_exercise_scope() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shared.sqlite");
    let mut a = simulation("sim-a", open(&path, "run-a"));
    let mut b = simulation("sim-b", open(&path, "run-b"));
    // Consumer ids are broker-wide, so each scope gets its own; subscribe before publishing.
    let mut viewers = [("run-a", "sim-a"), ("run-b", "sim-b")].map(|(run, id)| {
        (
            run,
            id,
            Observer::open(&path, run, &format!("viewer-{run}")).unwrap(),
        )
    });
    a.start().unwrap();
    b.start().unwrap();
    while a.lifecycle == Lifecycle::Running || b.lifecycle == Lifecycle::Running {
        for sim in [&mut a, &mut b] {
            if sim.lifecycle == Lifecycle::Running {
                sim.tick().unwrap();
            }
        }
    }
    for (run, id, observer) in &mut viewers {
        let events = drain(observer);
        assert!(!events.is_empty());
        assert!(
            events.iter().all(|e| e.simulation_id == *id),
            "{run} leaked"
        );
        assert_eq!(events.last().unwrap().event_type, "simulation.stopped");
    }
}

#[test]
#[ignore = "gap: Observer::open re-subscribes an existing consumer and the broker refuses it \
            (BROKER_CONSUMER_EXISTS), so a disconnected observer cannot resume its checkpoint"]
fn reconnecting_observer_resumes_after_its_acknowledged_events() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("exercise.sqlite");
    let mut sim = simulation("resume-sim", open(&path, "resume"));
    sim.start().unwrap();
    let seen = drain(&mut Observer::open(&path, "resume", "durable").unwrap());
    while sim.lifecycle == Lifecycle::Running {
        sim.tick().unwrap();
    }
    let rest = drain(&mut Observer::open(&path, "resume", "durable").unwrap());
    assert!(rest.first().unwrap().sequence > seen.last().unwrap().sequence);
    assert_eq!(rest.last().unwrap().event_type, "simulation.stopped");
}
