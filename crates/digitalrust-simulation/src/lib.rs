//! Engine-independent, synthetic simulation contracts. Domain decisions and rules are supplied by hosts.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyMutability {
    /// Static classification/identity property; cannot be mutated after simulation startup.
    Descriptor,
    /// Mutable runtime state property (default).
    State,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropertyDef {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, rename = "enum", skip_serializing_if = "Option::is_none")]
    pub enum_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutability: Option<PropertyMutability>,
    #[serde(default)]
    pub optional: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PropertySpec {
    Simple(String),
    Detailed(PropertyDef),
}
impl PropertySpec {
    pub fn kind(&self) -> &str {
        match self {
            Self::Simple(s) => s.as_str(),
            Self::Detailed(d) => d.kind.as_str(),
        }
    }
    pub fn enum_name(&self) -> Option<&str> {
        match self {
            Self::Simple(_) => None,
            Self::Detailed(d) => d.enum_name.as_deref(),
        }
    }
    pub fn inline_values(&self) -> &[String] {
        match self {
            Self::Simple(_) => &[],
            Self::Detailed(d) => &d.values,
        }
    }
    pub fn is_descriptor(&self) -> bool {
        matches!(
            self,
            Self::Detailed(PropertyDef {
                mutability: Some(PropertyMutability::Descriptor),
                ..
            })
        )
    }
    pub fn is_optional(&self) -> bool {
        matches!(self, Self::Detailed(PropertyDef { optional: true, .. }))
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_uri: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Relationships {
    Names(Vec<String>),
    Typed(BTreeMap<String, RelationshipDef>),
}
impl Default for Relationships {
    fn default() -> Self {
        Self::Names(Vec::new())
    }
}
impl Relationships {
    pub fn to_map(&self) -> BTreeMap<String, RelationshipDef> {
        match self {
            Self::Names(names) => names
                .iter()
                .map(|n| (n.clone(), RelationshipDef::default()))
                .collect(),
            Self::Typed(map) => map.clone(),
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityType {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autonomous: Option<bool>,
    #[serde(default, rename = "abstract")]
    pub abstract_type: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_uri: Option<String>,
    #[serde(default)]
    pub properties: BTreeMap<String, PropertySpec>,
    #[serde(default)]
    pub relationships: Relationships,
    #[serde(default)]
    pub constraints: BTreeMap<String, Bounds>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial: Option<SpatialProperties>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpatialProperties {
    pub x: String,
    pub y: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bounds {
    pub minimum: Option<i64>,
    pub maximum: Option<i64>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metamodel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prefixes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub enums: BTreeMap<String, Vec<String>>,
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
    /// Whether this behaviour reads `Observation::co_located`. Returning `false` skips spatial indexing.
    fn uses_co_located(&self) -> bool {
        true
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
        seed: u64,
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
struct ResolvedType {
    autonomous: bool,
    abstract_type: bool,
    properties: BTreeMap<String, PropertySpec>,
    relationships: BTreeMap<String, RelationshipDef>,
    constraints: BTreeMap<String, Bounds>,
    spatial: Option<SpatialProperties>,
}

impl Metamodel {
    /// Compose ordered metamodel layers (e.g., Core -> Domain Profile -> Application) into one metamodel.
    pub fn compose(layers: &[&Metamodel]) -> Result<Self, String> {
        let mut merged = Self::default();
        for layer in layers {
            if layer.id.is_some() {
                merged.id = layer.id.clone();
            }
            if layer.version.is_some() {
                merged.version = layer.version.clone();
            }
            if layer.namespace.is_some() {
                merged.namespace = layer.namespace.clone();
            }
            for (prefix, uri) in &layer.prefixes {
                merged.prefixes.insert(prefix.clone(), uri.clone());
            }
            for (name, values) in &layer.enums {
                if merged.enums.contains_key(name) {
                    return Err(format!("duplicate enum definition {name} across layers"));
                }
                merged.enums.insert(name.clone(), values.clone());
            }
            for (name, ty) in &layer.types {
                if merged.types.contains_key(name) {
                    return Err(format!("duplicate type definition {name} across layers"));
                }
                merged.types.insert(name.clone(), ty.clone());
            }
        }
        merged.validate_schema()?;
        Ok(merged)
    }

    /// Return true if `child` equals `ancestor` or inherits from `ancestor` via `extends`.
    pub fn is_subtype(&self, child: &str, ancestor: &str) -> bool {
        let mut current = Some(child);
        let mut visited = BTreeSet::new();
        while let Some(name) = current {
            if name == ancestor {
                return true;
            }
            if !visited.insert(name) {
                return false;
            }
            current = self.types.get(name).and_then(|t| t.extends.as_deref());
        }
        false
    }

    fn resolve_type(&self, name: &str) -> Result<ResolvedType, String> {
        let mut chain = Vec::new();
        let mut seen = BTreeSet::new();
        let mut current = Some(name);
        while let Some(ty_name) = current {
            if !seen.insert(ty_name) {
                return Err(format!("inheritance cycle involving type {ty_name}"));
            }
            let ty = self
                .types
                .get(ty_name)
                .ok_or_else(|| format!("unknown type {ty_name}"))?;
            chain.push(ty);
            current = ty.extends.as_deref();
        }
        chain.reverse();
        let mut autonomous = false;
        let mut properties: BTreeMap<String, PropertySpec> = BTreeMap::new();
        let mut relationships = BTreeMap::new();
        let mut constraints = BTreeMap::new();
        let mut spatial = None;
        for ty in &chain {
            if let Some(a) = ty.autonomous {
                autonomous = a;
            }
            for (k, v) in &ty.properties {
                if let Some(prev) = properties.get(k) {
                    if prev.kind() != v.kind() {
                        return Err(format!(
                            "type {name} cannot change inherited property {k} kind from {} to {}",
                            prev.kind(),
                            v.kind()
                        ));
                    }
                    if prev.is_descriptor() && !v.is_descriptor() {
                        return Err(format!(
                            "type {name} cannot relax inherited descriptor property {k} to state"
                        ));
                    }
                }
                properties.insert(k.clone(), v.clone());
            }
            for (k, v) in ty.relationships.to_map() {
                relationships.insert(k, v);
            }
            for (k, v) in &ty.constraints {
                constraints.insert(k.clone(), v.clone());
            }
            if let Some(s) = &ty.spatial {
                spatial = Some(s.clone());
            }
        }
        let leaf = chain.last().expect("chain is non-empty");
        Ok(ResolvedType {
            autonomous,
            abstract_type: leaf.abstract_type,
            properties,
            relationships,
            constraints,
            spatial,
        })
    }

    pub fn validate_schema(&self) -> Result<(), String> {
        for (name, values) in &self.enums {
            if values.is_empty() {
                return Err(format!("enum {name} must not be empty"));
            }
        }
        for (name, ty) in &self.types {
            if let Relationships::Names(rel_names) = &ty.relationships {
                let mut seen_rel = BTreeSet::new();
                for rel_name in rel_names {
                    if !seen_rel.insert(rel_name.as_str()) {
                        return Err(format!("duplicate relationship name {name}.{rel_name}"));
                    }
                }
            }
            let resolved = self.resolve_type(name)?;
            for (prop_name, spec) in &resolved.properties {
                if !matches!(spec.kind(), "string" | "integer" | "boolean" | "number") {
                    return Err(format!("invalid property type on {name}.{prop_name}"));
                }
                if !spec.inline_values().is_empty() && spec.kind() != "string" {
                    return Err(format!(
                        "inline values on {name}.{prop_name} require type string"
                    ));
                }
                if let Some(enum_name) = spec.enum_name() {
                    if spec.kind() != "string" {
                        return Err(format!("enum property {name}.{prop_name} must be string"));
                    }
                    if !self.enums.contains_key(enum_name) {
                        return Err(format!("unknown enum {enum_name} on {name}.{prop_name}"));
                    }
                }
            }
            for (prop_name, bounds) in &resolved.constraints {
                if let (Some(min), Some(max)) = (bounds.minimum, bounds.maximum)
                    && min > max
                {
                    return Err(format!(
                        "invalid constraint minimum > maximum on {name}.{prop_name}"
                    ));
                }
                match resolved.properties.get(prop_name) {
                    Some(spec) if spec.kind() == "integer" => {}
                    _ => {
                        return Err(format!(
                            "constraint on {name}.{prop_name} requires declared integer property"
                        ));
                    }
                }
            }
            if let Some(spatial) = &resolved.spatial {
                for coord in [&spatial.x, &spatial.y] {
                    match resolved.properties.get(coord) {
                        Some(spec) if spec.kind() == "integer" => {}
                        _ => {
                            return Err(format!(
                                "spatial coordinate {name}.{coord} requires declared integer property"
                            ));
                        }
                    }
                }
            }
            for (rel_name, rel) in &resolved.relationships {
                if let Some(target) = &rel.target
                    && !self.types.contains_key(target)
                {
                    return Err(format!(
                        "unknown relationship target type {target} on {name}.{rel_name}"
                    ));
                }
                if let (Some(min), Some(max)) = (rel.min, rel.max)
                    && min > max
                {
                    return Err(format!(
                        "invalid cardinality min > max on {name}.{rel_name}"
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn is_autonomous_type(&self, kind: &str) -> bool {
        self.resolve_type(kind).is_ok_and(|t| t.autonomous)
    }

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
        self.validate_schema()?;
        for entity in &scenario.entities {
            if entity.intention.is_some() {
                return Err(format!(
                    "initial entity {} must not have a pending intention",
                    entity.id
                ));
            }
        }
        self.validate_entities_and_goals(scenario.entities.iter(), &scenario.goals)
    }
    pub fn validate_world(&self, world: &World) -> Result<(), String> {
        for (key, entity) in &world.entities {
            if key != &entity.id {
                return Err(format!(
                    "world entity key '{key}' does not match entity.id '{}'",
                    entity.id
                ));
            }
        }
        self.validate_entities_and_goals(world.entities.values(), &world.goals)
    }
    pub fn validate_transition(&self, before: &World, after: &World) -> Result<(), String> {
        if before.tick != after.tick {
            return Err(format!(
                "world.tick cannot be mutated during transition (before {}, after {})",
                before.tick, after.tick
            ));
        }
        if before.entities.len() != after.entities.len()
            || !before.entities.keys().eq(after.entities.keys())
        {
            return Err("entities cannot be added or removed during simulation".into());
        }
        self.validate_world(after)?;
        let mut resolved_cache: BTreeMap<&str, ResolvedType> = BTreeMap::new();
        for (id, after_entity) in &after.entities {
            if let Some(before_entity) = before.entities.get(id) {
                if before_entity.kind != after_entity.kind {
                    return Err(format!("entity {id} cannot change kind during simulation"));
                }
                if !resolved_cache.contains_key(after_entity.kind.as_str()) {
                    let resolved = self.resolve_type(&after_entity.kind)?;
                    resolved_cache.insert(after_entity.kind.as_str(), resolved);
                }
                let ty = &resolved_cache[after_entity.kind.as_str()];
                for (prop_name, spec) in &ty.properties {
                    if spec.is_descriptor()
                        && before_entity.properties.get(prop_name)
                            != after_entity.properties.get(prop_name)
                    {
                        return Err(format!(
                            "descriptor property {id}.{prop_name} cannot be mutated"
                        ));
                    }
                }
            }
        }
        Ok(())
    }
    fn validate_entities_and_goals<'a, I>(&self, entities: I, goals: &[Goal]) -> Result<(), String>
    where
        I: IntoIterator<Item = &'a Entity> + Clone,
    {
        let mut kinds: BTreeMap<&str, &str> = BTreeMap::new();
        let mut resolved_cache: BTreeMap<&str, ResolvedType> = BTreeMap::new();
        for entity in entities.clone() {
            if entity.id.is_empty()
                || kinds
                    .insert(entity.id.as_str(), entity.kind.as_str())
                    .is_some()
            {
                return Err(format!("duplicate or empty entity id: {}", entity.id));
            }
            if !resolved_cache.contains_key(entity.kind.as_str()) {
                let resolved = self.resolve_type(&entity.kind)?;
                resolved_cache.insert(entity.kind.as_str(), resolved);
            }
            let ty = &resolved_cache[entity.kind.as_str()];
            if ty.abstract_type {
                return Err(format!(
                    "cannot instantiate abstract type {} on {}",
                    entity.kind, entity.id
                ));
            }
            for (name, value) in &entity.properties {
                let spec = ty
                    .properties
                    .get(name)
                    .ok_or_else(|| format!("unknown property {}.{}", entity.kind, name))?;
                let valid = match spec.kind() {
                    "string" => value.is_string(),
                    "integer" => value.as_i64().is_some(),
                    "boolean" => value.is_boolean(),
                    "number" => value.is_number(),
                    _ => false,
                };
                if !valid {
                    return Err(format!("invalid {}.{}", entity.kind, name));
                }
                if let Some(enum_name) = spec.enum_name() {
                    let allowed = self
                        .enums
                        .get(enum_name)
                        .ok_or_else(|| format!("unknown enum {enum_name}"))?;
                    let s = value.as_str().unwrap_or_default();
                    if !allowed.iter().any(|v| v == s) {
                        return Err(format!(
                            "invalid enum value '{s}' for {}.{} (enum {enum_name})",
                            entity.id, name
                        ));
                    }
                }
                if !spec.inline_values().is_empty() {
                    let s = value.as_str().unwrap_or_default();
                    if !spec.inline_values().iter().any(|v| v == s) {
                        return Err(format!("invalid value '{s}' for {}.{}", entity.id, name));
                    }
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
                let Some(val) = entity.properties.get(name) else {
                    if ty
                        .properties
                        .get(name)
                        .is_some_and(PropertySpec::is_optional)
                    {
                        continue;
                    }
                    return Err(format!(
                        "constraint requires integer {}.{}",
                        entity.kind, name
                    ));
                };
                let n = val.as_i64().ok_or_else(|| {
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
                .iter()
                .any(|(name, spec)| !spec.is_optional() && !entity.properties.contains_key(name))
            {
                return Err(format!("missing property on {}", entity.id));
            }
            if entity
                .relationships
                .keys()
                .any(|name| !ty.relationships.contains_key(name))
            {
                return Err(format!("unknown relationship on {}", entity.id));
            }
        }
        for entity in entities {
            let ty = &resolved_cache[entity.kind.as_str()];
            for (rel_name, rel_def) in &ty.relationships {
                let targets = entity
                    .relationships
                    .get(rel_name)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                if rel_def.min.is_some_and(|min| targets.len() < min) {
                    return Err(format!(
                        "relationship {}.{} requires at least {} target(s)",
                        entity.id,
                        rel_name,
                        rel_def.min.unwrap_or(0)
                    ));
                }
                if rel_def.max.is_some_and(|max| targets.len() > max) {
                    return Err(format!(
                        "relationship {}.{} allows at most {} target(s)",
                        entity.id,
                        rel_name,
                        rel_def.max.unwrap_or(0)
                    ));
                }
                let mut seen_targets = BTreeSet::new();
                for target_id in targets {
                    if !seen_targets.insert(target_id.as_str()) {
                        return Err(format!(
                            "duplicate relationship target {target_id} on {}.{}",
                            entity.id, rel_name
                        ));
                    }
                    let Some(&target_kind) = kinds.get(target_id.as_str()) else {
                        return Err(format!("unknown relationship target {target_id}"));
                    };
                    if let Some(expected_type) = &rel_def.target
                        && !self.is_subtype(target_kind, expected_type)
                    {
                        return Err(format!(
                            "relationship {}.{} target {} has type {}, expected {}",
                            entity.id, rel_name, target_id, target_kind, expected_type
                        ));
                    }
                }
            }
        }
        let goal_map: BTreeMap<&str, &Goal> = goals.iter().map(|g| (g.id.as_str(), g)).collect();
        if goal_map.len() != goals.len() {
            return Err("duplicate goal id".into());
        }
        for goal in goals {
            if goal.id.is_empty()
                || !kinds.contains_key(goal.owner.as_str())
                || goal
                    .dependencies
                    .iter()
                    .chain(&goal.subgoals)
                    .any(|id| id == &goal.id || !goal_map.contains_key(id.as_str()))
            {
                return Err(format!("invalid goal {}", goal.id));
            }
        }
        // Detect cycles across goal dependencies and subgoals.
        let mut color: BTreeMap<&str, u8> = BTreeMap::new(); // 0=unvisited, 1=visiting, 2=done
        fn has_goal_cycle<'a>(
            id: &'a str,
            goal_map: &BTreeMap<&'a str, &'a Goal>,
            color: &mut BTreeMap<&'a str, u8>,
        ) -> bool {
            color.insert(id, 1);
            if let Some(goal) = goal_map.get(id) {
                for next in goal.dependencies.iter().chain(&goal.subgoals) {
                    match color.get(next.as_str()).copied().unwrap_or(0) {
                        1 => return true,
                        0 if has_goal_cycle(next.as_str(), goal_map, color) => return true,
                        _ => {}
                    }
                }
            }
            color.insert(id, 2);
            false
        }
        for goal in goals {
            if color.get(goal.id.as_str()).copied().unwrap_or(0) == 0
                && has_goal_cycle(goal.id.as_str(), &goal_map, &mut color)
            {
                return Err(format!("goal cycle involving {}", goal.id));
            }
        }
        Ok(())
    }
    pub fn autonomous(&self, scenario: &Scenario) -> Vec<String> {
        scenario
            .entities
            .iter()
            .filter(|e| self.is_autonomous_type(&e.kind))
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
        let sim_time_ms = self
            .world
            .tick
            .checked_mul(self.scenario.tick_ms)
            .ok_or_else(|| "simulation time overflow".to_string())?;
        let next_sequence = self.sequence + 1;
        self.publisher.publish(&Event {
            simulation_id: self.scenario.id.clone(),
            entity_id: entity,
            event_type: kind.into(),
            simulation_time_ms: sim_time_ms,
            sequence: next_sequence,
            synthetic_exercise: true,
            payload,
        })?;
        self.sequence = next_sequence;
        Ok(())
    }
    pub fn start(&mut self) -> Result<(), String> {
        if self.lifecycle != Lifecycle::Ready {
            return Err("simulation already started".into());
        }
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
        self.lifecycle = Lifecycle::Running;
        Ok(())
    }
    pub fn pause(&mut self) -> Result<(), String> {
        if self.lifecycle != Lifecycle::Running {
            return Err("simulation is not running".into());
        }
        self.emit("simulation.paused", None, Value::Null)?;
        self.lifecycle = Lifecycle::Paused;
        Ok(())
    }
    pub fn resume(&mut self) -> Result<(), String> {
        if self.lifecycle != Lifecycle::Paused {
            return Err("simulation is not paused".into());
        }
        self.emit("simulation.resumed", None, Value::Null)?;
        self.lifecycle = Lifecycle::Running;
        Ok(())
    }
    pub fn stop(&mut self) -> Result<(), String> {
        if self.lifecycle == Lifecycle::Stopped {
            return Err("simulation already stopped".into());
        }
        self.emit("simulation.stopped", None, Value::Null)?;
        self.lifecycle = Lifecycle::Stopped;
        Ok(())
    }
    pub fn tick(&mut self) -> Result<(), String> {
        if self.lifecycle != Lifecycle::Running {
            return Err("simulation is not running".into());
        }
        let saved_world = self.world.clone();
        self.world.tick += 1;
        let before_round = self.world.clone();
        let round_events = self.rules.begin_round(&mut self.world, self.scenario.seed);
        if let Err(reason) = self.model.validate_transition(&before_round, &self.world) {
            self.world = saved_world;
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
                self.model.is_autonomous_type(&e.kind)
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
        let active_set: BTreeSet<&str> = active.iter().map(String::as_str).collect();
        let scheduled = self.engine.step(&active);
        let scheduled_set: BTreeSet<&str> = scheduled.iter().map(String::as_str).collect();
        if scheduled_set.len() != scheduled.len() || !scheduled_set.is_subset(&active_set) {
            return Err("engine returned duplicate or inactive entity".into());
        }
        let ordered = self.behaviour.order(scheduled.clone(), &self.world);
        let mut seen = BTreeSet::new();
        for id in &ordered {
            if !scheduled_set.contains(id.as_str()) || !seen.insert(id.as_str()) {
                return Err(format!(
                    "behaviour ordering returned unscheduled or duplicate entity {id}"
                ));
            }
        }
        if ordered.len() != scheduled_set.len() {
            return Err("behaviour ordering omitted one or more scheduled entities".into());
        }
        let uses_co_located = self.behaviour.uses_co_located();
        let mut positions: Vec<(String, i32, i32)> = Vec::new();
        let mut positions_dirty = uses_co_located;
        for id in ordered {
            let Some(agent) = self.world.entities.get(&id).cloned() else {
                return Err(format!("scheduled unknown entity {id}"));
            };
            if !self.behaviour.can_act(&agent) {
                continue;
            }
            if !self.model.is_autonomous_type(&agent.kind) {
                return Err(format!("scheduled passive entity {id}"));
            }
            let co_located = if uses_co_located {
                if positions_dirty {
                    positions = self
                        .world
                        .entities
                        .values()
                        .filter_map(|e| {
                            let resolved = self.model.resolve_type(&e.kind).ok()?;
                            let spatial = resolved.spatial.as_ref()?;
                            let x = i32::try_from(e.properties.get(&spatial.x)?.as_i64()?).ok()?;
                            let y = i32::try_from(e.properties.get(&spatial.y)?.as_i64()?).ok()?;
                            Some((e.id.clone(), x, y))
                        })
                        .collect();
                    positions_dirty = false;
                }
                self.engine.co_located(&positions, &id)
            } else {
                Vec::new()
            };
            let mut observation = Observation {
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
                if let Some(obs_agent) = observation.entities.iter_mut().find(|e| e.id == id) {
                    obs_agent.beliefs = beliefs.clone();
                }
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
                if let Err(err) = self.emit(
                    "action.proposed",
                    Some(id.clone()),
                    serde_json::to_value(&action).map_err(|e| e.to_string())?,
                ) {
                    self.world = before;
                    return Err(err);
                }
                let capability = action.capability.clone();
                let result = self
                    .rules
                    .apply(&mut self.world, action, self.scenario.seed)
                    .and_then(|events| {
                        self.model.validate_transition(&before, &self.world)?;
                        Ok(events)
                    });
                if result.is_err() {
                    self.world = before;
                }
                match result {
                    Ok(events) => {
                        if uses_co_located {
                            positions_dirty = true;
                        }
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
        if let Err(reason) = self.model.validate_transition(&before_goals, &self.world) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn composes_layers_and_enforces_inheritance_abstract_enums_and_typed_relationships() {
        let core: Metamodel = serde_json::from_value(json!({
            "id": "core",
            "version": "1.0.0",
            "types": {
                "Entity": {
                    "abstract": true,
                    "properties": {
                        "name": { "type": "string", "mutability": "descriptor" }
                    }
                },
                "Side": {
                    "extends": "Entity",
                    "autonomous": false
                }
            }
        }))
        .unwrap();
        let domain: Metamodel = serde_json::from_value(json!({
            "id": "domain",
            "version": "1.0.0",
            "enums": { "Status": ["OPR", "NOP"] },
            "types": {
                "Unit": {
                    "extends": "Entity",
                    "autonomous": true,
                    "properties": {
                        "status": { "type": "string", "enum": "Status", "mutability": "state" }
                    },
                    "relationships": {
                        "side": { "target": "Side", "min": 1, "max": 1 }
                    }
                }
            }
        }))
        .unwrap();
        let composed = Metamodel::compose(&[&core, &domain]).unwrap();
        assert!(composed.is_subtype("Unit", "Entity"));
        assert!(composed.is_autonomous_type("Unit"));

        let base_scenario = |entities: Vec<Entity>| Scenario {
            id: "s".into(),
            seed: 1,
            tick_ms: 1000,
            duration_ticks: 10,
            entities,
            goals: vec![],
        };
        let side = Entity {
            id: "side-1".into(),
            kind: "Side".into(),
            properties: BTreeMap::from([("name".into(), json!("Blue"))]),
            relationships: BTreeMap::new(),
            resources: BTreeMap::new(),
            capabilities: vec![],
            beliefs: BTreeMap::new(),
            intention: None,
        };
        let unit = Entity {
            id: "u-1".into(),
            kind: "Unit".into(),
            properties: BTreeMap::from([
                ("name".into(), json!("Alpha")),
                ("status".into(), json!("OPR")),
            ]),
            relationships: BTreeMap::from([("side".into(), vec!["side-1".into()])]),
            resources: BTreeMap::new(),
            capabilities: vec![],
            beliefs: BTreeMap::new(),
            intention: None,
        };
        composed
            .validate(&base_scenario(vec![side.clone(), unit.clone()]))
            .unwrap();

        // Reject abstract instantiation
        let abs = Entity {
            kind: "Entity".into(),
            ..side.clone()
        };
        assert!(
            composed
                .validate(&base_scenario(vec![abs]))
                .unwrap_err()
                .contains("abstract")
        );

        // Reject invalid enum value
        let mut bad_enum = unit.clone();
        bad_enum
            .properties
            .insert("status".into(), json!("INVALID"));
        assert!(
            composed
                .validate(&base_scenario(vec![side.clone(), bad_enum]))
                .unwrap_err()
                .contains("invalid enum value")
        );

        // Reject missing required relationship (min = 1)
        let mut missing_rel = unit.clone();
        missing_rel.relationships.clear();
        assert!(
            composed
                .validate(&base_scenario(vec![side.clone(), missing_rel]))
                .unwrap_err()
                .contains("at least 1")
        );

        // Reject wrong relationship target type
        let mut wrong_target = unit.clone();
        wrong_target
            .relationships
            .insert("side".into(), vec!["u-1".into()]);
        assert!(
            composed
                .validate(&base_scenario(vec![side.clone(), wrong_target]))
                .unwrap_err()
                .contains("expected Side")
        );

        // Reject descriptor mutation in validate_transition
        let before = World {
            entities: BTreeMap::from([
                (side.id.clone(), side.clone()),
                (unit.id.clone(), unit.clone()),
            ]),
            goals: vec![],
            tick: 1,
        };
        let mut after = before.clone();
        after
            .entities
            .get_mut("u-1")
            .unwrap()
            .properties
            .insert("name".into(), json!("Mutated"));
        assert!(
            composed
                .validate_transition(&before, &after)
                .unwrap_err()
                .contains("descriptor property")
        );
    }

    #[test]
    fn detects_inheritance_cycles() {
        let cyclic: Metamodel = serde_json::from_value(json!({
            "types": {
                "A": { "extends": "B" },
                "B": { "extends": "A" }
            }
        }))
        .unwrap();
        assert!(cyclic.validate_schema().unwrap_err().contains("cycle"));
    }

    #[test]
    fn denies_unknown_fields_and_validates_schema_invariants() {
        // Unknown field in PropertyDef
        let bad: Result<Metamodel, _> = serde_json::from_value(json!({
            "types": {
                "Unit": {
                    "properties": {
                        "name": { "type": "string", "mutablity": "descriptor" }
                    }
                }
            }
        }));
        assert!(bad.is_err());

        // Min > max constraint rejected
        let bad_bounds: Metamodel = serde_json::from_value(json!({
            "types": {
                "Unit": {
                    "properties": { "hp": "integer" },
                    "constraints": { "hp": { "minimum": 10, "maximum": 5 } }
                }
            }
        }))
        .unwrap();
        assert!(
            bad_bounds
                .validate_schema()
                .unwrap_err()
                .contains("minimum > maximum")
        );

        // Relaxing descriptor mutability in subtype rejected
        let bad_sub: Metamodel = serde_json::from_value(json!({
            "types": {
                "Base": {
                    "properties": {
                        "id_code": { "type": "string", "mutability": "descriptor" }
                    }
                },
                "Child": {
                    "extends": "Base",
                    "properties": {
                        "id_code": { "type": "string", "mutability": "state" }
                    }
                }
            }
        }))
        .unwrap();
        assert!(
            bad_sub
                .validate_schema()
                .unwrap_err()
                .contains("relax inherited descriptor")
        );

        // Duplicate type across layers rejected by compose
        let a: Metamodel = serde_json::from_value(json!({
            "types": { "Unit": { "properties": { "hp": "integer" } } }
        }))
        .unwrap();
        let b: Metamodel = serde_json::from_value(json!({
            "types": { "Unit": { "properties": { "hp": "integer" } } }
        }))
        .unwrap();
        assert!(
            Metamodel::compose(&[&a, &b])
                .unwrap_err()
                .contains("duplicate type")
        );
    }

    #[test]
    fn optional_constrained_property_and_goal_cycles_and_transition_invariants() {
        let model: Metamodel = serde_json::from_value(json!({
            "types": {
                "Unit": {
                    "autonomous": true,
                    "properties": {
                        "hp": { "type": "integer", "optional": true }
                    },
                    "constraints": {
                        "hp": { "minimum": 0, "maximum": 10 }
                    },
                    "relationships": {
                        "allies": { "target": "Unit" }
                    }
                }
            }
        }))
        .unwrap();

        let u1 = Entity {
            id: "u1".into(),
            kind: "Unit".into(),
            properties: BTreeMap::new(), // optional hp omitted
            relationships: BTreeMap::new(),
            resources: BTreeMap::new(),
            capabilities: vec!["act".into()],
            beliefs: BTreeMap::new(),
            intention: None,
        };
        let scenario = Scenario {
            id: "s1".into(),
            seed: 1,
            tick_ms: 100,
            duration_ticks: 5,
            entities: vec![u1.clone()],
            goals: vec![],
        };
        model.validate(&scenario).unwrap();

        // Duplicate relationship target rejected
        let mut dup_rel = scenario.clone();
        dup_rel.entities[0]
            .relationships
            .insert("allies".into(), vec!["u1".into(), "u1".into()]);
        assert!(
            model
                .validate(&dup_rel)
                .unwrap_err()
                .contains("duplicate relationship target")
        );

        // Goal cycle rejected
        let mut cyclic_goals = scenario.clone();
        cyclic_goals.goals = vec![
            Goal {
                id: "g1".into(),
                owner: "u1".into(),
                priority: 1,
                target: json!(1),
                success: json!(1),
                deadline: None,
                progress: 0,
                status: GoalStatus::Active,
                dependencies: vec!["g2".into()],
                subgoals: vec![],
            },
            Goal {
                id: "g2".into(),
                owner: "u1".into(),
                priority: 1,
                target: json!(1),
                success: json!(1),
                deadline: None,
                progress: 0,
                status: GoalStatus::Active,
                dependencies: vec!["g1".into()],
                subgoals: vec![],
            },
        ];
        assert!(
            model
                .validate(&cyclic_goals)
                .unwrap_err()
                .contains("goal cycle")
        );

        // Transition rejects tick mutation, entity removal, and key/id mismatch
        let before = World {
            entities: BTreeMap::from([("u1".into(), u1.clone())]),
            goals: vec![],
            tick: 1,
        };
        let mut tick_mut = before.clone();
        tick_mut.tick = 2;
        assert!(
            model
                .validate_transition(&before, &tick_mut)
                .unwrap_err()
                .contains("world.tick")
        );
        let mut removed = before.clone();
        removed.entities.clear();
        assert!(
            model
                .validate_transition(&before, &removed)
                .unwrap_err()
                .contains("added or removed")
        );
        let mut mismatched = before.clone();
        mismatched.entities.get_mut("u1").unwrap().id = "u2".into();
        assert!(
            model
                .validate_world(&mismatched)
                .unwrap_err()
                .contains("does not match")
        );
    }

    #[test]
    fn simulation_lifecycle_atomic_on_publisher_error_and_belief_observation_consistent() {
        struct FailOncePub {
            fail: bool,
            events: Vec<Event>,
        }
        impl Publisher for FailOncePub {
            fn publish(&mut self, event: &Event) -> Result<(), String> {
                if self.fail {
                    self.fail = false;
                    return Err("injected publish error".into());
                }
                self.events.push(event.clone());
                Ok(())
            }
        }
        struct SimpleEngine;
        impl Engine for SimpleEngine {
            fn step(&mut self, active: &[String]) -> Vec<String> {
                active.to_vec()
            }
            fn co_located(&mut self, _: &[(String, i32, i32)], _: &str) -> Vec<String> {
                vec![]
            }
        }
        struct CheckBeliefBehaviour;
        impl Behaviour for CheckBeliefBehaviour {
            fn observe(&self, _agent: &Entity, _obs: &Observation) -> BTreeMap<String, Value> {
                BTreeMap::from([("seen".into(), json!(true))])
            }
            fn propose(
                &self,
                agent: &Entity,
                observation: &Observation,
                _goals: &[Goal],
                _seed: u64,
            ) -> Option<Action> {
                // Verify observation.entities has the updated belief for agent
                let obs_self = observation.entities.iter().find(|e| e.id == agent.id)?;
                assert_eq!(obs_self.beliefs, agent.beliefs);
                Some(Action {
                    actor: agent.id.clone(),
                    capability: "ping".into(),
                    payload: Value::Null,
                })
            }
        }
        struct NoopRules;
        impl Rules for NoopRules {
            fn apply(
                &mut self,
                _world: &mut World,
                _action: Action,
                _seed: u64,
            ) -> Result<Vec<(String, Option<String>, Value)>, String> {
                Ok(vec![])
            }
            fn evaluate_goals(
                &mut self,
                _world: &mut World,
            ) -> Vec<(String, Option<String>, Value)> {
                vec![]
            }
        }

        let model: Metamodel = serde_json::from_value(json!({
            "types": { "Agent": { "autonomous": true } }
        }))
        .unwrap();
        let scenario = Scenario {
            id: "sim-1".into(),
            seed: 7,
            tick_ms: 100,
            duration_ticks: 2,
            entities: vec![Entity {
                id: "a1".into(),
                kind: "Agent".into(),
                properties: BTreeMap::new(),
                relationships: BTreeMap::new(),
                resources: BTreeMap::new(),
                capabilities: vec!["ping".into()],
                beliefs: BTreeMap::new(),
                intention: None,
            }],
            goals: vec![],
        };
        let mut sim = Simulation::new(
            &model,
            scenario,
            SimpleEngine,
            CheckBeliefBehaviour,
            NoopRules,
            FailOncePub {
                fail: true,
                events: vec![],
            },
        )
        .unwrap();

        // Failed start must keep lifecycle Ready so retry works
        assert!(sim.start().is_err());
        assert_eq!(sim.lifecycle, Lifecycle::Ready);
        sim.start().unwrap();
        assert_eq!(sim.lifecycle, Lifecycle::Running);
        sim.tick().unwrap();
        assert_eq!(sim.world.tick, 1);
    }
}
