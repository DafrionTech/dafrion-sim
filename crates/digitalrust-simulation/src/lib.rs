//! Engine-independent, synthetic simulation contracts. Domain decisions and rules are supplied by hosts.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EntityType {
    pub autonomous: bool,
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
    #[serde(default)]
    pub relationships: Vec<String>,
    #[serde(default)]
    pub constraints: BTreeMap<String, Bounds>,
    #[serde(default)]
    pub spatial: Option<SpatialProperties>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpatialProperties {
    pub x: String,
    pub y: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bounds {
    pub minimum: Option<i64>,
    pub maximum: Option<i64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Metamodel {
    pub types: BTreeMap<String, EntityType>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entity {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
    #[serde(default)]
    pub relationships: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub resources: BTreeMap<String, i64>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub beliefs: BTreeMap<String, Value>,
    /// The action currently being evaluated; cleared after its outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intention: Option<Action>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Goal {
    pub id: String,
    pub owner: String,
    pub priority: i32,
    pub target: Value,
    pub success: Value,
    pub deadline: Option<u64>,
    pub progress: u64,
    pub status: GoalStatus,
    #[serde(default)]
    pub dependencies: Vec<String>,
    #[serde(default)]
    pub subgoals: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    Active,
    Achieved,
    Failed,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scenario {
    pub id: String,
    pub seed: u64,
    pub tick_ms: u64,
    pub duration_ticks: u64,
    pub entities: Vec<Entity>,
    pub goals: Vec<Goal>,
}
/// A domain-defined measurement; the domain owns its source of truth and units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    pub name: String,
    pub value: i64,
    pub unit: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub simulation_id: String,
    pub entity_id: Option<String>,
    pub event_type: String,
    pub simulation_time_ms: u64,
    pub sequence: u64,
    pub synthetic_exercise: bool,
    pub payload: Value,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub actor: String,
    pub capability: String,
    pub payload: Value,
}
#[derive(Clone, Debug)]
pub struct Observation {
    pub entities: Vec<Entity>,
    pub tick: u64,
    pub co_located: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Ready,
    Running,
    Paused,
    Stopped,
}

/// Host-supplied decisions operate on a snapshot and cannot modify the world directly.
pub trait Behaviour {
    /// Domain-specific eligibility and ordering; defaults preserve engine order.
    fn can_act(&self, _agent: &Entity) -> bool {
        true
    }
    fn order(&self, agents: Vec<String>, _world: &World) -> Vec<String> {
        agents
    }
    /// Update this agent's beliefs from its observation. Domain code owns their meaning.
    fn observe(&self, agent: &Entity, _observation: &Observation) -> BTreeMap<String, Value> {
        agent.beliefs.clone()
    }
    fn propose(
        &self,
        agent: &Entity,
        observation: &Observation,
        goals: &[Goal],
        seed: u64,
    ) -> Option<Action>;
}
/// A domain-owned evaluator checks a proposal and applies its allowed transition.
pub trait Rules {
    fn begin_round(
        &mut self,
        _world: &mut World,
        _seed: u64,
    ) -> Vec<(String, Option<String>, Value)> {
        Vec::new()
    }
    fn apply(
        &mut self,
        world: &mut World,
        action: Action,
    ) -> Result<Vec<(String, Option<String>, Value)>, String>;
    fn evaluate_goals(&mut self, world: &mut World) -> Vec<(String, Option<String>, Value)>;
}
/// A replaceable scheduler returns each autonomous agent once per step in a stable order.
pub trait Engine {
    fn step(&mut self, active: &[String]) -> Vec<String>;
    fn co_located(&mut self, positions: &[(String, i32, i32)], entity: &str) -> Vec<String>;
}
/// The host decides where events go; a failure is returned to the caller.
pub trait Publisher {
    fn publish(&mut self, event: &Event) -> Result<(), String>;
}

#[derive(Clone, Debug)]
pub struct World {
    pub entities: BTreeMap<String, Entity>,
    pub goals: Vec<Goal>,
    pub tick: u64,
}
pub struct Simulation<E, B, R, P> {
    pub world: World,
    pub lifecycle: Lifecycle,
    scenario: Scenario,
    model: Metamodel,
    engine: E,
    behaviour: B,
    rules: R,
    publisher: P,
    sequence: u64,
}
impl Metamodel {
    pub fn validate(&self, scenario: &Scenario) -> Result<(), String> {
        if scenario.id.is_empty()
            || scenario.tick_ms == 0
            || scenario.duration_ticks == 0
            || scenario.duration_ticks > 16_000_000
            || scenario
                .tick_ms
                .checked_mul(scenario.duration_ticks)
                .is_none()
        {
            return Err("invalid simulation identity, tick, or duration".into());
        }
        let mut ids = BTreeSet::new();
        for entity in &scenario.entities {
            if entity.id.is_empty() || !ids.insert(entity.id.clone()) {
                return Err(format!("duplicate or empty entity id: {}", entity.id));
            }
            let ty = self
                .types
                .get(&entity.kind)
                .ok_or_else(|| format!("unknown type {}", entity.kind))?;
            for (name, value) in &entity.properties {
                let expected = ty
                    .properties
                    .get(name)
                    .ok_or_else(|| format!("unknown property {}.{}", entity.kind, name))?;
                let valid = match expected.as_str() {
                    "string" => value.is_string(),
                    "integer" => value.as_i64().is_some(),
                    "boolean" => value.is_boolean(),
                    "number" => value.is_number(),
                    _ => false,
                };
                if !valid {
                    return Err(format!("invalid {}.{}", entity.kind, name));
                }
            }
            if let Some(spatial) = &ty.spatial {
                for name in [&spatial.x, &spatial.y] {
                    if entity
                        .properties
                        .get(name)
                        .and_then(Value::as_i64)
                        .and_then(|v| i32::try_from(v).ok())
                        .is_none()
                    {
                        return Err(format!("invalid spatial property {}.{}", entity.id, name));
                    }
                }
            }
            for (name, bounds) in &ty.constraints {
                let n = entity
                    .properties
                    .get(name)
                    .and_then(Value::as_i64)
                    .ok_or_else(|| {
                        format!("constraint requires integer {}.{}", entity.kind, name)
                    })?;
                if bounds.minimum.is_some_and(|min| n < min)
                    || bounds.maximum.is_some_and(|max| n > max)
                {
                    return Err(format!("constraint violated on {}.{}", entity.id, name));
                }
            }
            if ty
                .properties
                .keys()
                .any(|name| !entity.properties.contains_key(name))
            {
                return Err(format!("missing property on {}", entity.id));
            }
            if entity
                .relationships
                .keys()
                .any(|name| !ty.relationships.contains(name))
            {
                return Err(format!("unknown relationship on {}", entity.id));
            }
        }
        for entity in &scenario.entities {
            for target in entity.relationships.values().flatten() {
                if !ids.contains(target) {
                    return Err(format!("unknown relationship target {target}"));
                }
            }
        }
        let goal_ids: BTreeSet<_> = scenario.goals.iter().map(|g| g.id.as_str()).collect();
        if goal_ids.len() != scenario.goals.len() {
            return Err("duplicate goal id".into());
        }
        for goal in &scenario.goals {
            if goal.id.is_empty()
                || !ids.contains(&goal.owner)
                || goal
                    .dependencies
                    .iter()
                    .chain(&goal.subgoals)
                    .any(|id| !goal_ids.contains(id.as_str()))
            {
                return Err(format!("invalid goal {}", goal.id));
            }
        }
        Ok(())
    }
    pub fn autonomous(&self, scenario: &Scenario) -> Vec<String> {
        scenario
            .entities
            .iter()
            .filter(|e| self.types.get(&e.kind).is_some_and(|t| t.autonomous))
            .map(|e| e.id.clone())
            .collect()
    }
}
impl<E: Engine, B: Behaviour, R: Rules, P: Publisher> Simulation<E, B, R, P> {
    pub fn new(
        model: &Metamodel,
        scenario: Scenario,
        engine: E,
        behaviour: B,
        rules: R,
        publisher: P,
    ) -> Result<Self, String> {
        model.validate(&scenario)?;
        let world = World {
            entities: scenario
                .entities
                .iter()
                .cloned()
                .map(|e| (e.id.clone(), e))
                .collect(),
            goals: scenario.goals.clone(),
            tick: 0,
        };
        Ok(Self {
            world,
            lifecycle: Lifecycle::Ready,
            scenario,
            model: model.clone(),
            engine,
            behaviour,
            rules,
            publisher,
            sequence: 0,
        })
    }
    fn emit(&mut self, kind: &str, entity: Option<String>, payload: Value) -> Result<(), String> {
        self.sequence += 1;
        self.publisher.publish(&Event {
            simulation_id: self.scenario.id.clone(),
            entity_id: entity,
            event_type: kind.into(),
            simulation_time_ms: self.world.tick * self.scenario.tick_ms,
            sequence: self.sequence,
            synthetic_exercise: true,
            payload,
        })
    }
    pub fn start(&mut self) -> Result<(), String> {
        if self.lifecycle != Lifecycle::Ready {
            return Err("simulation already started".into());
        }
        self.lifecycle = Lifecycle::Running;
        self.emit(
            "simulation.started",
            None,
            serde_json::json!({"seed": self.scenario.seed}),
        )?;
        for e in self.world.entities.values().cloned().collect::<Vec<_>>() {
            self.emit(
                "entity.created",
                Some(e.id.clone()),
                serde_json::to_value(e).map_err(|e| e.to_string())?,
            )?;
        }
        Ok(())
    }
    pub fn pause(&mut self) -> Result<(), String> {
        if self.lifecycle != Lifecycle::Running {
            return Err("simulation is not running".into());
        }
        self.lifecycle = Lifecycle::Paused;
        self.emit("simulation.paused", None, Value::Null)
    }
    pub fn resume(&mut self) -> Result<(), String> {
        if self.lifecycle != Lifecycle::Paused {
            return Err("simulation is not paused".into());
        }
        self.lifecycle = Lifecycle::Running;
        self.emit("simulation.resumed", None, Value::Null)
    }
    pub fn stop(&mut self) -> Result<(), String> {
        if self.lifecycle == Lifecycle::Stopped {
            return Err("simulation already stopped".into());
        }
        self.lifecycle = Lifecycle::Stopped;
        self.emit("simulation.stopped", None, Value::Null)
    }
    pub fn tick(&mut self) -> Result<(), String> {
        if self.lifecycle != Lifecycle::Running {
            return Err("simulation is not running".into());
        }
        self.world.tick += 1;
        let before_round = self.world.clone();
        let round_events = self.rules.begin_round(&mut self.world, self.scenario.seed);
        let mut candidate = self.scenario.clone();
        candidate.entities = self.world.entities.values().cloned().collect();
        candidate.goals = self.world.goals.clone();
        if let Err(reason) = self.model.validate(&candidate) {
            self.world = before_round;
            return Err(format!("round setup violated the metamodel: {reason}"));
        }
        for (kind, entity, payload) in round_events {
            self.emit(&kind, entity, payload)?;
        }
        let active: Vec<String> = self
            .world
            .entities
            .values()
            .filter(|e| {
                self.model.types.get(&e.kind).is_some_and(|t| t.autonomous)
                    && self.behaviour.can_act(e)
                    && (!self.world.goals.iter().any(|g| g.owner == e.id)
                        || self
                            .world
                            .goals
                            .iter()
                            .any(|g| g.owner == e.id && g.status == GoalStatus::Active))
            })
            .map(|e| e.id.clone())
            .collect();
        let scheduled = self.engine.step(&active);
        for id in self.behaviour.order(scheduled, &self.world) {
            let Some(agent) = self.world.entities.get(&id).cloned() else {
                return Err(format!("scheduled unknown entity {id}"));
            };
            if !self.behaviour.can_act(&agent) {
                continue;
            }
            if !self
                .model
                .types
                .get(&agent.kind)
                .is_some_and(|t| t.autonomous)
            {
                return Err(format!("scheduled passive entity {id}"));
            }
            let positions: Vec<_> = self
                .world
                .entities
                .values()
                .filter_map(|e| {
                    let spatial = self.model.types.get(&e.kind)?.spatial.as_ref()?;
                    let x = i32::try_from(e.properties.get(&spatial.x)?.as_i64()?).ok()?;
                    let y = i32::try_from(e.properties.get(&spatial.y)?.as_i64()?).ok()?;
                    Some((e.id.clone(), x, y))
                })
                .collect();
            let co_located = self.engine.co_located(&positions, &id);
            let observation = Observation {
                entities: self.world.entities.values().cloned().collect(),
                tick: self.world.tick,
                co_located,
            };
            let beliefs = self.behaviour.observe(&agent, &observation);
            if beliefs != agent.beliefs {
                self.world
                    .entities
                    .get_mut(&id)
                    .expect("agent was just read")
                    .beliefs = beliefs.clone();
                self.emit(
                    "agent.beliefs",
                    Some(id.clone()),
                    serde_json::to_value(&beliefs).map_err(|e| e.to_string())?,
                )?;
            }
            let agent = self
                .world
                .entities
                .get(&id)
                .expect("agent was just read")
                .clone();
            if let Some(action) =
                self.behaviour
                    .propose(&agent, &observation, &self.world.goals, self.scenario.seed)
            {
                if action.actor != id || !agent.capabilities.contains(&action.capability) {
                    self.emit(
                        "action.rejected",
                        Some(id),
                        serde_json::json!({"reason":"capability or actor invalid"}),
                    )?;
                    continue;
                }
                let before = self.world.clone();
                self.world
                    .entities
                    .get_mut(&id)
                    .expect("agent was just read")
                    .intention = Some(action.clone());
                self.emit(
                    "action.proposed",
                    Some(id.clone()),
                    serde_json::to_value(&action).map_err(|e| e.to_string())?,
                )?;
                let capability = action.capability.clone();
                let result = self
                    .rules
                    .apply(&mut self.world, action)
                    .and_then(|events| {
                        let mut candidate = self.scenario.clone();
                        candidate.entities = self.world.entities.values().cloned().collect();
                        candidate.goals = self.world.goals.clone();
                        self.model.validate(&candidate)?;
                        Ok(events)
                    });
                if result.is_err() {
                    self.world = before;
                }
                match result {
                    Ok(events) => {
                        if let Some(agent) = self.world.entities.get_mut(&id) {
                            agent.intention = None;
                        }
                        for (kind, entity, payload) in events {
                            self.emit(&kind, entity, payload)?;
                        }
                        self.emit(
                            "action.completed",
                            Some(id.clone()),
                            serde_json::json!({"capability": capability}),
                        )?;
                    }
                    Err(reason) => self.emit(
                        "action.rejected",
                        Some(id),
                        serde_json::json!({"reason":reason}),
                    )?,
                }
            }
        }
        let before_goals = self.world.clone();
        let goal_events = self.rules.evaluate_goals(&mut self.world);
        let mut candidate = self.scenario.clone();
        candidate.entities = self.world.entities.values().cloned().collect();
        candidate.goals = self.world.goals.clone();
        if let Err(reason) = self.model.validate(&candidate) {
            self.world = before_goals;
            return Err(format!("goal evaluation violated the metamodel: {reason}"));
        }
        for (kind, entity, payload) in goal_events {
            self.emit(&kind, entity, payload)?;
        }
        if self.world.tick >= self.scenario.duration_ticks
            || (!self.world.goals.is_empty()
                && self
                    .world
                    .goals
                    .iter()
                    .all(|g| g.status != GoalStatus::Active))
        {
            self.stop()?;
        }
        Ok(())
    }
    pub fn tick_ms(&self) -> u64 {
        self.scenario.tick_ms
    }
}
