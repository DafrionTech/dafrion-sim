//! External experiment configuration schema and human exercise-director interventions.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Scheduled external disruption window applied to a constant SD input variable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DisruptionSpec {
    pub id: String,
    pub target_variable: String,
    pub start_tick: u64,
    pub end_tick: u64,
    pub override_value: f64,
    pub restore_value: f64,
    #[serde(default)]
    pub description: String,
}

/// Validated human exercise-director command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InterventionCommand {
    Pause,
    Resume,
    Stop,
    SetInput {
        variable: String,
        value: f64,
    },
    SetDisruption {
        variable: String,
        active: bool,
        override_value: f64,
        restore_value: f64,
    },
    SetInformationDelay {
        ticks: u64,
    },
}

/// A human exercise-director intervention (live or scripted for repeatable experiments).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HumanIntervention {
    pub id: String,
    pub tick: u64,
    pub actor: String,
    pub command: InterventionCommand,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Timestamped, validated record of a processed intervention.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordedIntervention {
    pub id: String,
    pub tick: u64,
    pub simulation_time_ms: u64,
    pub actor: String,
    pub command: InterventionCommand,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// External experiment configuration enabling repeatable runs without code changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExperimentConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub seed: u64,
    pub duration_ticks: u64,
    #[serde(default = "default_tick_ms")]
    pub tick_ms: u64,
    #[serde(default = "default_sync_interval")]
    pub sync_interval_ticks: u64,
    /// Initial SD constant overrides (initial stocks, replenishment rates, delays, budgets).
    #[serde(default)]
    pub initial_inputs: BTreeMap<String, f64>,
    /// Scheduled external disruptions.
    #[serde(default)]
    pub disruptions: Vec<DisruptionSpec>,
    /// Observation latency in ticks for SD state exposed to observers/human directors (Experiment F).
    #[serde(default)]
    pub information_delay_ticks: u64,
    /// Scripted human interventions for repeatable runs (Experiment E).
    #[serde(default)]
    pub scheduled_interventions: Vec<HumanIntervention>,
    /// SD variables to sample on every sync step (empty = all model variables).
    #[serde(default)]
    pub monitored_variables: Vec<String>,
    /// Stock variables and thresholds below which a tick counts as a resource shortage.
    #[serde(default)]
    pub shortage_thresholds: BTreeMap<String, f64>,
}

fn default_tick_ms() -> u64 {
    1000
}

fn default_sync_interval() -> u64 {
    1
}

impl ExperimentConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty() {
            return Err("experiment id must not be empty".into());
        }
        if self.duration_ticks == 0 {
            return Err("experiment duration_ticks must be >= 1".into());
        }
        if self.tick_ms == 0 {
            return Err("experiment tick_ms must be >= 1".into());
        }
        if self.sync_interval_ticks == 0 {
            return Err("experiment sync_interval_ticks must be >= 1".into());
        }
        if self.tick_ms.checked_mul(self.duration_ticks).is_none() {
            return Err("experiment tick_ms * duration_ticks overflows u64".into());
        }
        for (k, v) in &self.initial_inputs {
            if !v.is_finite() {
                return Err(format!("non-finite initial_input for '{k}'"));
            }
        }
        for (k, v) in &self.shortage_thresholds {
            if !v.is_finite() {
                return Err(format!("non-finite shortage_threshold for '{k}'"));
            }
        }
        let mut seen_disruption_ids = BTreeSet::new();
        for d in &self.disruptions {
            if d.id.is_empty() || d.target_variable.is_empty() {
                return Err("disruption id and target_variable must not be empty".into());
            }
            if !seen_disruption_ids.insert(d.id.as_str()) {
                return Err(format!("duplicate disruption id '{}'", d.id));
            }
            if d.end_tick < d.start_tick {
                return Err(format!("disruption '{}' has end_tick < start_tick", d.id));
            }
            if !d.override_value.is_finite() || !d.restore_value.is_finite() {
                return Err(format!("disruption '{}' has non-finite values", d.id));
            }
        }
        Ok(())
    }
}
