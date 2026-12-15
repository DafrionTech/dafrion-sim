//! Declarative experiment definitions layered over the existing coordinator config.

use crate::{
    BindingSet, ExperimentConfig, InterventionCommand, SimlinAdapter, SystemDynamicsEngine,
};
use digitalrust_simulation::{Metamodel, Scenario};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

pub const TEMPLATE_SCHEMA: &str = "digitalrust.experiment-template/1";
pub type Parameters = BTreeMap<String, Value>;
pub type Artifacts = BTreeMap<String, Vec<u8>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExperimentTemplate {
    pub schema_version: String,
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub domain: String,
    pub model_references: ModelReferences,
    pub base_config: String,
    #[serde(default)]
    pub permitted_interventions: InterventionPermissions,
    pub parameters: Vec<ParameterDefinition>,
    #[serde(default)]
    pub constraints: Vec<Comparison>,
    pub variables: Vec<ExperimentVariable>,
    pub measurements: Vec<MeasurementDefinition>,
    pub hypothesis: ExperimentHypothesis,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelReferences {
    pub metamodel_id: String,
    pub metamodel_layers: Vec<String>,
    pub scenario: String,
    pub sd_model: String,
    pub bindings: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterventionPermissions {
    #[serde(default)]
    pub set_inputs: Vec<String>,
    #[serde(default)]
    pub disruption_inputs: Vec<String>,
    pub max_information_delay_ticks: Option<u64>,
}

fn enabled() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExperimentDefinition {
    pub template: ExperimentTemplate,
    pub parameters: Parameters,
    pub config: ExperimentConfig,
    #[serde(default = "enabled")]
    pub observations_available: bool,
    pub artifact_hashes: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterType {
    Integer,
    Decimal,
    Boolean,
    String,
    Enum,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterDefinition {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: ParameterType,
    pub required: bool,
    pub default: Option<Value>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub unit: Option<String>,
    pub semantic_id: Option<String>,
    #[serde(default)]
    pub choices: Vec<String>,
    pub bindings: Vec<ParameterBinding>,
}

impl ParameterDefinition {
    pub fn validate(&self, value: &Value) -> Result<(), String> {
        let valid_type = match self.kind {
            ParameterType::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
            ParameterType::Decimal => value.as_f64().is_some(),
            ParameterType::Boolean => value.is_boolean(),
            ParameterType::String => value.is_string(),
            ParameterType::Enum => value
                .as_str()
                .is_some_and(|v| self.choices.iter().any(|choice| choice == v)),
        };
        if !valid_type {
            return Err(format!("invalid value for parameter '{}'", self.id));
        }
        if let Some(value) = value.as_f64()
            && (!value.is_finite()
                || self.minimum.is_some_and(|minimum| value < minimum)
                || self.maximum.is_some_and(|maximum| value > maximum))
        {
            return Err(format!("parameter '{}' is outside its range", self.id));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterBinding {
    pub target: BindingTarget,
    pub when: Option<Comparison>,
    #[serde(default)]
    pub use_base_at_default: bool,
    #[serde(default)]
    pub mapping: Parameters,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BindingTarget {
    Config {
        field: ConfigField,
    },
    XmileInput {
        field: String,
    },
    Disruption {
        entry_id: String,
        field: DisruptionField,
    },
    Intervention {
        entry_id: String,
        field: InterventionField,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigField {
    Seed,
    DurationTicks,
    TickMs,
    SyncIntervalTicks,
    InformationDelayTicks,
    ObservationsAvailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisruptionField {
    StartTick,
    EndTick,
    DurationTicks,
    TargetVariable,
    OverrideValue,
    RestoreValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterventionField {
    Tick,
    Variable,
    Value,
    Enabled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExperimentVariable {
    pub id: String,
    pub role: VariableRole,
    pub reference: String,
    pub semantic_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableRole {
    Independent,
    Dependent,
    Controlled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasurementDefinition {
    pub id: String,
    pub semantic_id: Option<String>,
    pub source: MeasurementSource,
    pub unit: String,
    pub aggregation: Aggregation,
    #[serde(default)]
    pub start_tick: u64,
    pub threshold: Option<f64>,
    pub percentile: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MeasurementSource {
    Sd { key: String },
    Abm { key: String },
    Summary { key: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aggregation {
    Minimum,
    Maximum,
    Mean,
    Median,
    StandardDeviation,
    Percentile,
    ThresholdViolations,
    DurationBelow,
    DurationAbove,
    RecoveryTime,
    Cumulative,
    AreaUnderCurve,
    Final,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExperimentHypothesis {
    pub description: String,
    pub condition: Comparison,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub operator: ComparisonOperator,
    pub left: Operand,
    pub right: Operand,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonOperator {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Operand {
    Reference { reference: String },
    Literal(Value),
}

impl Comparison {
    pub fn evaluate(&self, values: &Parameters) -> Option<bool> {
        fn resolve<'a>(operand: &'a Operand, values: &'a Parameters) -> Option<&'a Value> {
            match operand {
                Operand::Reference { reference } => values.get(reference),
                Operand::Literal(value) if scalar(value) => Some(value),
                Operand::Literal(_) => None,
            }
        }
        let left = resolve(&self.left, values)?;
        let right = resolve(&self.right, values)?;
        let as_integer = |value: &Value| {
            value
                .as_i64()
                .map(i128::from)
                .or_else(|| value.as_u64().map(i128::from))
        };
        let order = as_integer(left)
            .zip(as_integer(right))
            .map(|(a, b)| a.cmp(&b))
            .or_else(|| {
                let (a, b) = left.as_f64().zip(right.as_f64())?;
                a.partial_cmp(&b)
            });
        let equal = order.map_or_else(|| left == right, |order| order.is_eq());
        Some(match self.operator {
            ComparisonOperator::Eq => equal,
            ComparisonOperator::Ne => !equal,
            ComparisonOperator::Lt => order?.is_lt(),
            ComparisonOperator::Lte => order?.is_le(),
            ComparisonOperator::Gt => order?.is_gt(),
            ComparisonOperator::Gte => order?.is_ge(),
        })
    }

    fn validate_references(&self, identifiers: &BTreeSet<&str>) -> Result<(), String> {
        for operand in [&self.left, &self.right] {
            match operand {
                Operand::Reference { reference } if !identifiers.contains(reference.as_str()) => {
                    return Err(format!("unknown comparison reference '{reference}'"));
                }
                Operand::Literal(value) if !scalar(value) => {
                    return Err("comparison operands must be scalars or references".into());
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn scalar(value: &Value) -> bool {
    value.is_boolean() || value.is_number() || value.is_string()
}

fn identifier(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_alphabetic())
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
}

fn unique_ids<'a>(ids: impl Iterator<Item = &'a str>) -> Result<BTreeSet<&'a str>, String> {
    let mut result = BTreeSet::new();
    for id in ids {
        if !identifier(id) || !result.insert(id) {
            return Err(format!("invalid or duplicate identifier '{id}'"));
        }
    }
    Ok(result)
}

impl ExperimentTemplate {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let template: Self = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        template.validate()?;
        Ok(template)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != TEMPLATE_SCHEMA {
            return Err(format!(
                "unsupported template schema '{}'",
                self.schema_version
            ));
        }
        let version: Vec<_> = self.version.split('.').collect();
        if version.len() != 3
            || version.iter().any(|part| {
                part.parse::<u64>().is_err()
                    || (part.len() > 1 && part.starts_with('0'))
                    || !part.bytes().all(|c| c.is_ascii_digit())
            })
        {
            return Err(format!("invalid template version '{}'", self.version));
        }
        if ![
            &self.id,
            &self.domain,
            &self.category,
            &self.model_references.metamodel_id,
        ]
        .into_iter()
        .all(|value| identifier(value))
            || self.name.trim().is_empty()
            || self.description.trim().is_empty()
            || self.hypothesis.description.trim().is_empty()
            || self.model_references.metamodel_layers.is_empty()
            || self.measurements.is_empty()
        {
            return Err(
                "template identity, descriptions, layers and measurements are required".into(),
            );
        }
        let parameters = unique_ids(self.parameters.iter().map(|item| item.id.as_str()))?;
        let measurements = unique_ids(self.measurements.iter().map(|item| item.id.as_str()))?;
        unique_ids(self.variables.iter().map(|item| item.id.as_str()))?;

        for parameter in &self.parameters {
            if parameter.label.trim().is_empty()
                || matches!((parameter.minimum, parameter.maximum), (Some(a), Some(b)) if a > b)
                || (parameter.kind == ParameterType::Enum) == parameter.choices.is_empty()
                || parameter.choices.iter().collect::<BTreeSet<_>>().len()
                    != parameter.choices.len()
                || (!matches!(
                    parameter.kind,
                    ParameterType::Integer | ParameterType::Decimal
                ) && (parameter.minimum.is_some() || parameter.maximum.is_some()))
            {
                return Err(format!(
                    "invalid declaration for parameter '{}'",
                    parameter.id
                ));
            }
            if let Some(value) = &parameter.default {
                parameter.validate(value)?;
            }
            for binding in &parameter.bindings {
                if let Some(condition) = &binding.when {
                    condition.validate_references(&parameters)?;
                }
                if binding.mapping.values().any(|value| !scalar(value)) {
                    return Err(format!("non-scalar binding value for '{}'", parameter.id));
                }
            }
        }
        for constraint in &self.constraints {
            constraint.validate_references(&parameters)?;
        }
        for variable in &self.variables {
            let valid_reference = match variable.role {
                VariableRole::Independent => parameters.contains(variable.reference.as_str()),
                VariableRole::Dependent => measurements.contains(variable.reference.as_str()),
                VariableRole::Controlled => identifier(&variable.reference),
            };
            if !valid_reference {
                return Err(format!("invalid reference for variable '{}'", variable.id));
            }
        }
        for measurement in &self.measurements {
            measurement.validate()?;
        }
        self.hypothesis.condition.validate_references(&measurements)
    }

    pub fn instantiate(
        &self,
        artifacts: &Artifacts,
        overrides: &Parameters,
    ) -> Result<ExperimentDefinition, String> {
        self.validate()?;
        let mut config: ExperimentConfig = parse_artifact(artifacts, "base_config")?;
        let mut observations_available = true;
        let mut parameters = Parameters::new();
        for name in overrides.keys() {
            if !self
                .parameters
                .iter()
                .any(|parameter| parameter.id == *name)
            {
                return Err(format!("unknown parameter '{name}'"));
            }
        }
        for parameter in &self.parameters {
            if let Some(value) = overrides.get(&parameter.id).or(parameter.default.as_ref()) {
                parameter.validate(value)?;
                parameters.insert(parameter.id.clone(), value.clone());
            } else if parameter.required {
                return Err(format!("missing required parameter '{}'", parameter.id));
            }
        }
        for constraint in &self.constraints {
            if constraint.evaluate(&parameters) != Some(true) {
                return Err(format!("parameter constraint failed: {constraint:?}"));
            }
        }

        let mut destinations = BTreeSet::new();
        let mut durations = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        for parameter in &self.parameters {
            let Some(value) = parameters.get(&parameter.id) else {
                continue;
            };
            for binding in &parameter.bindings {
                if let Some(condition) = &binding.when {
                    match condition.evaluate(&parameters) {
                        Some(true) => {}
                        Some(false) => continue,
                        None => {
                            return Err(format!(
                                "unresolved binding condition for '{}'",
                                parameter.id
                            ));
                        }
                    }
                }
                if binding.use_base_at_default && parameter.default.as_ref() == Some(value) {
                    continue;
                }
                if !destinations.insert(&binding.target) {
                    return Err(format!("multiple bindings write {:?}", binding.target));
                }
                let mapped = if binding.mapping.is_empty() {
                    value
                } else {
                    value
                        .as_str()
                        .and_then(|key| binding.mapping.get(key))
                        .ok_or_else(|| format!("missing binding mapping for '{}'", parameter.id))?
                };
                binding.target.apply(
                    &mut config,
                    mapped,
                    &mut durations,
                    &mut disabled,
                    &mut observations_available,
                )?;
            }
        }
        for disruption in &mut config.disruptions {
            if let Some(duration) = durations.get(&disruption.id) {
                if destinations.contains(&BindingTarget::Disruption {
                    entry_id: disruption.id.clone(),
                    field: DisruptionField::EndTick,
                }) {
                    return Err(format!(
                        "both duration and end tick set for '{}'",
                        disruption.id
                    ));
                }
                disruption.end_tick = duration
                    .checked_sub(1)
                    .and_then(|offset| disruption.start_tick.checked_add(offset))
                    .ok_or_else(|| {
                        format!("invalid disruption duration for '{}'", disruption.id)
                    })?;
            }
        }
        config
            .scheduled_interventions
            .retain(|item| !disabled.contains(&item.id));
        config.validate()?;
        if config
            .disruptions
            .iter()
            .any(|d| d.end_tick > config.duration_ticks)
            || config
                .scheduled_interventions
                .iter()
                .any(|i| i.tick == 0 || i.tick > config.duration_ticks)
        {
            return Err("scheduled changes must be within the experiment duration".into());
        }
        Ok(ExperimentDefinition {
            template: self.clone(),
            parameters,
            config,
            observations_available,
            artifact_hashes: crate::runs::artifact_hashes(artifacts),
        })
    }

    pub fn read_artifacts(&self, root: &Path) -> Result<Artifacts, String> {
        let mut artifacts = Artifacts::from([
            (
                "base_config".into(),
                read_relative(root, &self.base_config)?,
            ),
            (
                "scenario".into(),
                read_relative(root, &self.model_references.scenario)?,
            ),
            (
                "sd_model".into(),
                read_relative(root, &self.model_references.sd_model)?,
            ),
            (
                "bindings".into(),
                read_relative(root, &self.model_references.bindings)?,
            ),
        ]);
        for (index, path) in self.model_references.metamodel_layers.iter().enumerate() {
            artifacts.insert(format!("metamodel/{index}"), read_relative(root, path)?);
        }
        Ok(artifacts)
    }
}

impl MeasurementDefinition {
    fn validate(&self) -> Result<(), String> {
        let threshold = matches!(
            self.aggregation,
            Aggregation::ThresholdViolations
                | Aggregation::DurationBelow
                | Aggregation::DurationAbove
                | Aggregation::RecoveryTime
        );
        let percentile = self.aggregation == Aggregation::Percentile;
        if self.unit.trim().is_empty()
            || threshold != self.threshold.is_some()
            || percentile != self.percentile.is_some()
            || self.threshold.is_some_and(|v| !v.is_finite())
            || self.percentile.is_some_and(|v| !(0.0..=100.0).contains(&v))
        {
            return Err(format!("invalid measurement '{}'", self.id));
        }
        Ok(())
    }
}

impl BindingTarget {
    fn apply(
        &self,
        config: &mut ExperimentConfig,
        value: &Value,
        durations: &mut BTreeMap<String, u64>,
        disabled: &mut BTreeSet<String>,
        observations_available: &mut bool,
    ) -> Result<(), String> {
        let invalid = || format!("invalid value {value} for {self:?}");
        let ticks = || value.as_u64().ok_or_else(invalid);
        let number = || {
            value
                .as_f64()
                .or_else(|| value.as_bool().map(|v| f64::from(u8::from(v))))
                .ok_or_else(invalid)
        };
        let text = || value.as_str().map(str::to_owned).ok_or_else(invalid);
        match self {
            Self::Config {
                field: ConfigField::ObservationsAvailable,
            } => {
                *observations_available = value.as_bool().ok_or_else(invalid)?;
            }
            Self::Config { field } => {
                let setting = match field {
                    ConfigField::Seed => &mut config.seed,
                    ConfigField::DurationTicks => &mut config.duration_ticks,
                    ConfigField::TickMs => &mut config.tick_ms,
                    ConfigField::SyncIntervalTicks => &mut config.sync_interval_ticks,
                    ConfigField::InformationDelayTicks => &mut config.information_delay_ticks,
                    ConfigField::ObservationsAvailable => unreachable!(),
                };
                *setting = ticks()?;
            }
            Self::XmileInput { field } => {
                config.initial_inputs.insert(field.clone(), number()?);
            }
            Self::Disruption { entry_id, field } => {
                let item = config
                    .disruptions
                    .iter_mut()
                    .find(|item| item.id == *entry_id)
                    .ok_or_else(|| format!("missing disruption '{entry_id}'"))?;
                match field {
                    DisruptionField::StartTick => item.start_tick = ticks()?,
                    DisruptionField::EndTick => item.end_tick = ticks()?,
                    DisruptionField::DurationTicks => {
                        durations.insert(entry_id.clone(), ticks()?);
                    }
                    DisruptionField::TargetVariable => item.target_variable = text()?,
                    DisruptionField::OverrideValue => item.override_value = number()?,
                    DisruptionField::RestoreValue => item.restore_value = number()?,
                }
            }
            Self::Intervention { entry_id, field } => {
                let item = config
                    .scheduled_interventions
                    .iter_mut()
                    .find(|item| item.id == *entry_id)
                    .ok_or_else(|| format!("missing intervention '{entry_id}'"))?;
                match (field, &mut item.command) {
                    (InterventionField::Tick, _) => item.tick = ticks()?,
                    (InterventionField::Enabled, _) => {
                        if !value.as_bool().ok_or_else(invalid)? {
                            disabled.insert(entry_id.clone());
                        }
                    }
                    (
                        InterventionField::Variable,
                        InterventionCommand::SetInput { variable, .. },
                    )
                    | (
                        InterventionField::Variable,
                        InterventionCommand::SetDisruption { variable, .. },
                    ) => {
                        *variable = text()?;
                    }
                    (InterventionField::Value, InterventionCommand::SetInput { value, .. }) => {
                        *value = number()?
                    }
                    _ => return Err(format!("invalid field for intervention '{entry_id}'")),
                }
            }
        }
        Ok(())
    }
}

pub struct LoadedModels {
    pub metamodel: Metamodel,
    pub scenario: Scenario,
    pub sd: SimlinAdapter,
    pub bindings: BindingSet,
}

impl ExperimentDefinition {
    /// Load verified bytes so validation and execution use the same artifacts.
    pub fn load_models(&self, artifacts: &Artifacts) -> Result<LoadedModels, String> {
        if crate::runs::artifact_hashes(artifacts) != self.artifact_hashes {
            return Err("resolved experiment artifact hashes do not match".into());
        }
        let layers = (0..self.template.model_references.metamodel_layers.len())
            .map(|i| parse_artifact::<Metamodel>(artifacts, &format!("metamodel/{i}")))
            .collect::<Result<Vec<_>, _>>()?;
        let metamodel = Metamodel::compose(&layers.iter().collect::<Vec<_>>())?;
        if metamodel.id.as_deref() != Some(self.template.model_references.metamodel_id.as_str()) {
            return Err("composed metamodel identifier is incompatible with the template".into());
        }
        let scenario = parse_artifact(artifacts, "scenario")?;
        let bindings: BindingSet = parse_artifact(artifacts, "bindings")?;
        let xmile = std::str::from_utf8(artifact(artifacts, "sd_model")?)
            .map_err(|error| error.to_string())?;
        let sd = SimlinAdapter::from_xmile(xmile)?;
        let permissions = &self.template.permitted_interventions;
        let inputs = self
            .config
            .initial_inputs
            .keys()
            .chain(&permissions.set_inputs)
            .chain(&permissions.disruption_inputs)
            .chain(self.config.disruptions.iter().map(|d| &d.target_variable))
            .chain(self.config.scheduled_interventions.iter().filter_map(
                |item| match &item.command {
                    InterventionCommand::SetInput { variable, .. }
                    | InterventionCommand::SetDisruption { variable, .. } => Some(variable),
                    _ => None,
                },
            ));
        for input in inputs {
            if !sd.is_overridable(input)
                || bindings
                    .bindings
                    .iter()
                    .any(|b| b.direction == crate::BindingDirection::AbmToSd && b.target == *input)
            {
                return Err(format!(
                    "'{input}' is not an available external XMILE input"
                ));
            }
        }
        for measurement in &self.template.measurements {
            if let MeasurementSource::Sd { key } = &measurement.source {
                sd.read(key)?;
            }
        }
        bindings
            .validate_with_overridable(&sd.variable_names(), |input| sd.is_overridable(input))?;
        Ok(LoadedModels {
            metamodel,
            scenario,
            sd,
            bindings,
        })
    }
}

pub fn artifact<'a>(artifacts: &'a Artifacts, key: &str) -> Result<&'a [u8], String> {
    artifacts
        .get(key)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("missing artifact '{key}'"))
}

fn parse_artifact<T: serde::de::DeserializeOwned>(
    artifacts: &Artifacts,
    key: &str,
) -> Result<T, String> {
    serde_json::from_slice(artifact(artifacts, key)?)
        .map_err(|error| format!("invalid {key}: {error}"))
}

fn read_relative(root: &Path, name: &str) -> Result<Vec<u8>, String> {
    let relative = Path::new(name);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(format!("invalid library-relative artifact path '{name}'"));
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let path = root
        .join(relative)
        .canonicalize()
        .map_err(|error| format!("{name}: {error}"))?;
    if !path.starts_with(&root) || !path.is_file() {
        return Err(format!(
            "artifact '{name}' is outside the library or is not a file"
        ));
    }
    fs::read(path).map_err(|error| format!("{name}: {error}"))
}

#[derive(Default)]
pub struct TemplateLibrary {
    pub templates: Vec<(PathBuf, ExperimentTemplate)>,
    pub errors: Vec<String>,
}

impl TemplateLibrary {
    pub fn discover(directory: &Path) -> Result<Self, String> {
        let mut paths = fs::read_dir(directory)
            .map_err(|error| error.to_string())?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        paths.sort();
        let mut library = Self::default();
        let mut identities = BTreeSet::new();
        for path in paths
            .into_iter()
            .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "json"))
        {
            let template = fs::read(&path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| ExperimentTemplate::from_json(&bytes));
            match template {
                Ok(template)
                    if identities.insert((template.id.clone(), template.version.clone())) =>
                {
                    library.templates.push((path, template))
                }
                Ok(template) => library.errors.push(format!(
                    "duplicate template {} version {} at {}",
                    template.id,
                    template.version,
                    path.display()
                )),
                Err(error) => library.errors.push(format!("{}: {error}", path.display())),
            }
        }
        Ok(library)
    }
}
