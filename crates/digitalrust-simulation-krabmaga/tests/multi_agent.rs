//! A minimal multi-agent domain scheduled by krABMaga: traders move on a small grid with
//! seed-dependent steps and hand a coin to a co-located neighbour.

use digitalrust_simulation::{
    Action, Behaviour, Entity, EntityType, Event, Goal, Lifecycle, Metamodel, Observation,
    PropertySpec, Publisher, Rules, Scenario, Simulation, SpatialProperties, World,
};
use digitalrust_simulation_krabmaga::Krabmaga;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const AGENTS: i64 = 6;
const TICKS: u64 = 12;
const COINS: i64 = 5;

/// Cheap deterministic mix so movement depends on seed, tick and agent.
fn mix(seed: u64, tick: u64, id: &str) -> u64 {
    let mut h = seed ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for byte in id.bytes() {
        h = (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
    }
    h ^ (h >> 29)
}

struct Trader;
impl Behaviour for Trader {
    fn propose(&self, agent: &Entity, obs: &Observation, _: &[Goal], seed: u64) -> Option<Action> {
        let coins = agent.resources["coins"];
        if coins > 0
            && let Some(partner) = obs.co_located.first()
        {
            return Some(Action {
                actor: agent.id.clone(),
                capability: "give".into(),
                payload: json!(partner),
            });
        }
        let r = mix(seed, obs.tick, &agent.id);
        Some(Action {
            actor: agent.id.clone(),
            capability: "move".into(),
            payload: json!([(r % 3) as i64 - 1, ((r >> 8) % 3) as i64 - 1]),
        })
    }
}

struct Market;
impl Rules for Market {
    fn apply(
        &mut self,
        world: &mut World,
        action: Action,
        _: u64,
    ) -> Result<Vec<(String, Option<String>, Value)>, String> {
        match action.capability.as_str() {
            "give" => {
                let to = action.payload.as_str().ok_or("partner")?.to_owned();
                *world
                    .entities
                    .get_mut(&action.actor)
                    .ok_or("actor")?
                    .resources
                    .get_mut("coins")
                    .ok_or("coins")? -= 1;
                *world
                    .entities
                    .get_mut(&to)
                    .ok_or("partner")?
                    .resources
                    .get_mut("coins")
                    .ok_or("coins")? += 1;
                Ok(vec![("coin.given".into(), Some(action.actor), json!(to))])
            }
            "move" => {
                let step = action.payload.as_array().ok_or("step")?;
                let agent = world.entities.get_mut(&action.actor).ok_or("actor")?;
                for (axis, delta) in ["x", "y"].into_iter().zip(step) {
                    let position = agent.properties[axis].as_i64().ok_or("position")?;
                    let next = (position + delta.as_i64().ok_or("delta")?).clamp(0, 2);
                    agent.properties.insert(axis.into(), json!(next));
                }
                Ok(Vec::new())
            }
            _ => Err("unknown capability".into()),
        }
    }
    fn evaluate_goals(&mut self, _: &mut World) -> Vec<(String, Option<String>, Value)> {
        Vec::new()
    }
}

struct Log(Vec<Event>);
impl Publisher for &mut Log {
    fn publish(&mut self, event: &Event) -> Result<(), String> {
        self.0.push(event.clone());
        Ok(())
    }
}

fn run(seed: u64) -> (Vec<Event>, BTreeMap<String, Entity>) {
    let model = Metamodel {
        id: Some("market".into()),
        types: BTreeMap::from([(
            "Trader".into(),
            EntityType {
                autonomous: Some(true),
                properties: BTreeMap::from([
                    ("x".into(), PropertySpec::Simple("integer".into())),
                    ("y".into(), PropertySpec::Simple("integer".into())),
                ]),
                spatial: Some(SpatialProperties {
                    x: "x".into(),
                    y: "y".into(),
                }),
                ..Default::default()
            },
        )]),
        ..Default::default()
    };
    let scenario = Scenario {
        id: "market".into(),
        seed,
        tick_ms: 1000,
        duration_ticks: TICKS,
        entities: (0..AGENTS)
            .map(|i| Entity {
                id: format!("t{i}"),
                kind: "Trader".into(),
                properties: BTreeMap::from([
                    ("x".into(), json!(i % 3)),
                    ("y".into(), json!(i / 3)),
                ]),
                relationships: BTreeMap::new(),
                resources: BTreeMap::from([("coins".into(), COINS)]),
                capabilities: vec!["give".into(), "move".into()],
                beliefs: BTreeMap::new(),
                intention: None,
            })
            .collect(),
        goals: Vec::new(),
    };
    let mut log = Log(Vec::new());
    let engine = Krabmaga::new(model.autonomous(&scenario));
    let mut sim = Simulation::new(&model, scenario, engine, Trader, Market, &mut log).unwrap();
    sim.start().unwrap();
    while sim.lifecycle == Lifecycle::Running {
        sim.tick().unwrap();
    }
    let world = sim.world.entities.clone();
    drop(sim);
    (log.0, world)
}

#[test]
fn krabmaga_schedules_interacting_agents_deterministically() {
    let (events, world) = run(42);
    let (again, again_world) = run(42);
    assert_eq!(events, again, "same seed must give the same event trace");
    assert_eq!(world, again_world);

    // Every agent is scheduled and completes one action on every tick.
    let completed = |id: &str| {
        events
            .iter()
            .filter(|e| e.event_type == "action.completed" && e.entity_id.as_deref() == Some(id))
            .count() as u64
    };
    assert!((0..AGENTS).all(|i| completed(&format!("t{i}")) == TICKS));
    assert!(events.iter().all(|e| e.event_type != "action.rejected"));
    assert_eq!(events.last().unwrap().event_type, "simulation.stopped");
    assert_eq!(events.last().unwrap().simulation_time_ms, TICKS * 1000);

    // Agents interact: coins change hands through co-location and are conserved.
    let gifts = events
        .iter()
        .filter(|e| e.event_type == "coin.given")
        .count();
    assert!(gifts > 0, "no co-located trades happened");
    let coins: Vec<_> = world.values().map(|e| e.resources["coins"]).collect();
    assert_eq!(coins.iter().sum::<i64>(), AGENTS * COINS);
    assert!(
        coins.iter().any(|&c| c != COINS),
        "trades should redistribute coins"
    );

    // The seed reaches agent decisions through the scheduler-driven loop.
    assert_ne!(run(7).0, events);
}
