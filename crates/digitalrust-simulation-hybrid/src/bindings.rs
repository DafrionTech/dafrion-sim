//! External variable-binding definitions between System Dynamics (SD) and ABM.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Category of coupled variable binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingCategory {
    StockAvailability,
    ExternalCondition,
    ValidatedWithdrawal,
    CompletedService,
    NewServiceRequest,
    AggregateParticipantCondition,
}

/// Direction of variable transfer across the hybrid boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingDirection {
    SdToAbm,
    AbmToSd,
}

/// Aggregation method applied to ABM signals within a synchronization window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AggregationMethod {
    Sum,
    Mean,
    Count,
    Last,
    Min,
    Max,
}

impl AggregationMethod {
    /// Aggregate a slice of finite observations into a single scalar value.
    pub fn aggregate(self, values: &[f64]) -> f64 {
        if values.is_empty() {
            return 0.0;
        }
        match self {
            Self::Sum => values.iter().copied().sum(),
            Self::Mean => values.iter().copied().sum::<f64>() / values.len() as f64,
            Self::Count => values.len() as f64,
            Self::Last => *values.last().unwrap_or(&0.0),
            Self::Min => values.iter().copied().fold(f64::INFINITY, f64::min),
            Self::Max => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        }
    }
}

/// Declarative external binding between an SD variable and an ABM signal or context key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BindingSpec {
    pub id: String,
    pub category: BindingCategory,
    pub direction: BindingDirection,
    /// SD variable name (for `SdToAbm`) or ABM signal/event key (for `AbmToSd`).
    pub source: String,
    /// ABM context key (for `SdToAbm`) or SD constant input variable (for `AbmToSd`).
    pub target: String,
    pub unit: String,
    pub aggregation: AggregationMethod,
    #[serde(default = "default_sync_every")]
    pub sync_every_ticks: u64,
    /// Optional SD stock variable that bounds this withdrawal binding to prevent overdraft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guarded_stock: Option<String>,
}

fn default_sync_every() -> u64 {
    1
}

/// Collection of external variable bindings loaded from JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BindingSet {
    pub id: String,
    pub version: String,
    pub bindings: Vec<BindingSpec>,
}

impl BindingSet {
    /// Validate binding uniqueness, sync frequencies, and presence of referenced SD variables.
    pub fn validate(&self, sd_variables: &[String]) -> Result<(), String> {
        self.validate_with_overridable(sd_variables, |_| true)
    }

    /// Validate bindings including verifying that `AbmToSd` targets are overridable SD constants.
    pub fn validate_with_overridable(
        &self,
        sd_variables: &[String],
        is_overridable: impl Fn(&str) -> bool,
    ) -> Result<(), String> {
        if self.id.is_empty() {
            return Err("binding set id must not be empty".into());
        }
        let sd_set: BTreeSet<&str> = sd_variables.iter().map(String::as_str).collect();
        let mut seen_ids = BTreeSet::new();
        let mut seen_sd_to_abm_targets = BTreeSet::new();
        let mut seen_abm_to_sd_targets = BTreeSet::new();
        for b in &self.bindings {
            if b.id.is_empty() || !seen_ids.insert(b.id.as_str()) {
                return Err(format!("duplicate or empty binding id '{}'", b.id));
            }
            if b.source.is_empty() || b.target.is_empty() {
                return Err(format!("binding '{}' has empty source or target", b.id));
            }
            if b.sync_every_ticks == 0 {
                return Err(format!("binding '{}' sync_every_ticks must be >= 1", b.id));
            }
            match b.direction {
                BindingDirection::SdToAbm => {
                    if !sd_set.contains(b.source.as_str()) {
                        return Err(format!(
                            "binding '{}' references unknown SD source variable '{}'",
                            b.id, b.source
                        ));
                    }
                    if !seen_sd_to_abm_targets.insert(b.target.as_str()) {
                        return Err(format!(
                            "duplicate SdToAbm target '{}' on binding '{}'",
                            b.target, b.id
                        ));
                    }
                }
                BindingDirection::AbmToSd => {
                    if !sd_set.contains(b.target.as_str()) {
                        return Err(format!(
                            "binding '{}' references unknown SD target variable '{}'",
                            b.id, b.target
                        ));
                    }
                    if !is_overridable(&b.target) {
                        return Err(format!(
                            "binding '{}' target '{}' is not an overridable SD constant",
                            b.id, b.target
                        ));
                    }
                    if !seen_abm_to_sd_targets.insert(b.target.as_str()) {
                        return Err(format!(
                            "duplicate AbmToSd target '{}' on binding '{}'",
                            b.target, b.id
                        ));
                    }
                }
            }
            if let Some(stock) = &b.guarded_stock
                && !sd_set.contains(stock.as_str())
            {
                return Err(format!(
                    "binding '{}' guarded_stock '{}' not found in SD model",
                    b.id, stock
                ));
            }
        }
        Ok(())
    }
}
