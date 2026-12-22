//! Measurement analysis over reports produced by the existing time-series recorder.

use crate::{
    ExperimentReport,
    drift::DriftReport,
    templates::{
        Aggregation, ExperimentDefinition, MeasurementDefinition, MeasurementSource, Parameters,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HypothesisOutcome {
    Supported,
    NotSupported,
    Inconclusive,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Measurement {
    pub value: Option<f64>,
    pub observed: usize,
    pub expected: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExperimentResult {
    pub report: ExperimentReport,
    pub measurements: BTreeMap<String, Measurement>,
    pub hypothesis: HypothesisOutcome,
    /// Evidence and forecast-error drift diagnostic attached with [`Self::with_drift`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<DriftReport>,
}

impl ExperimentResult {
    pub fn from_report(definition: &ExperimentDefinition, report: ExperimentReport) -> Self {
        let measurements: BTreeMap<_, _> = definition
            .template
            .measurements
            .iter()
            .map(|spec| (spec.id.clone(), measure(spec, &report)))
            .collect();
        let values: Parameters = measurements
            .iter()
            .filter_map(|(id, measure)| measure.value.map(|value| (id.clone(), Value::from(value))))
            .collect();
        let hypothesis = match definition.template.hypothesis.condition.evaluate(&values) {
            Some(true) => HypothesisOutcome::Supported,
            Some(false) => HypothesisOutcome::NotSupported,
            None => HypothesisOutcome::Inconclusive,
        };
        Self {
            report,
            measurements,
            hypothesis,
            drift: None,
        }
    }

    /// Record a drift diagnostic in the result. The result's measurements and hypothesis are
    /// left as they are: drift is reported, never acted on.
    pub fn with_drift(mut self, drift: DriftReport) -> Self {
        self.drift = Some(drift);
        self
    }
}

pub fn measure(spec: &MeasurementDefinition, report: &ExperimentReport) -> Measurement {
    if let MeasurementSource::Summary { key } = &spec.source {
        let summary = &report.summary;
        let value = match key.as_str() {
            "conservation_violations" => Some(summary.conservation_violations as f64),
            "accepted_interventions" => Some(summary.total_interventions as f64),
            "rejected_interventions" => Some(
                report
                    .interventions
                    .iter()
                    .filter(|value| !value.accepted)
                    .count() as f64,
            ),
            _ => None,
        };
        return Measurement {
            value,
            observed: usize::from(value.is_some()),
            expected: 1,
        };
    }

    let observations = report
        .series
        .iter()
        .filter(|row| row.tick >= spec.start_tick);
    let expected = observations.clone().count();
    let samples: Vec<_> = observations
        .filter_map(|row| {
            let value = match &spec.source {
                MeasurementSource::Sd { key } => row.sd_values.get(key),
                MeasurementSource::Abm { key } => row.abm_metrics.get(key),
                MeasurementSource::Summary { .. } => None,
            }
            .copied()?;
            value.is_finite().then_some((row.simulation_time_ms, value))
        })
        .collect();
    let observed = samples.len();
    // Aggregations require complete coverage so a missing sample cannot shift an interval or peak.
    let value = (observed > 0 && observed == expected)
        .then(|| aggregate(spec, &samples))
        .flatten()
        .filter(|value| value.is_finite())
        .map(|value| if value == 0.0 { 0.0 } else { value });
    Measurement {
        value,
        observed,
        expected,
    }
}

fn aggregate(spec: &MeasurementDefinition, samples: &[(u64, f64)]) -> Option<f64> {
    let head = samples.first()?;
    let tail = samples.last()?;
    let n = samples.len() as f64;
    let mean = || samples.iter().map(|(_, value)| value / n).sum::<f64>();
    let seconds = |from: u64, to: u64| to.saturating_sub(from) as f64 / 1_000.0;
    Some(match spec.aggregation {
        Aggregation::Minimum => samples.iter().map(|&(_, value)| value).reduce(f64::min)?,
        Aggregation::Maximum => samples.iter().map(|&(_, value)| value).reduce(f64::max)?,
        Aggregation::Final => tail.1,
        Aggregation::Mean => mean(),
        Aggregation::Median | Aggregation::Percentile => {
            let rank = if spec.aggregation == Aggregation::Median {
                50.0
            } else {
                spec.percentile?
            };
            let mut sorted: Vec<_> = samples.iter().map(|&(_, value)| value).collect();
            sorted.sort_by(f64::total_cmp);
            let position = rank / 100.0 * (n - 1.0);
            let index = position.floor() as usize;
            sorted[index] * (1.0 - position.fract())
                + sorted[position.ceil() as usize] * position.fract()
        }
        Aggregation::StandardDeviation if samples.len() > 1 => {
            let mean = mean();
            (samples
                .iter()
                .map(|&(_, value)| (value - mean).powi(2))
                .sum::<f64>()
                / (n - 1.0))
                .sqrt()
        }
        Aggregation::StandardDeviation => return None,
        Aggregation::Cumulative => tail.1 - head.1,
        Aggregation::ThresholdViolations => {
            let threshold = spec.threshold?;
            samples
                .iter()
                .filter(|&&(_, value)| value < threshold)
                .count() as f64
        }
        Aggregation::DurationBelow | Aggregation::DurationAbove => {
            let threshold = spec.threshold?;
            samples
                .windows(2)
                .filter(|pair| {
                    if spec.aggregation == Aggregation::DurationBelow {
                        pair[0].1 < threshold
                    } else {
                        pair[0].1 > threshold
                    }
                })
                .map(|pair| seconds(pair[0].0, pair[1].0))
                .sum()
        }
        Aggregation::RecoveryTime => {
            let threshold = spec.threshold?;
            let first = samples.iter().position(|&(_, value)| value < threshold)?;
            let recovered = samples[first + 1..]
                .iter()
                .find(|&&(_, value)| value >= threshold)?;
            seconds(samples[first].0, recovered.0)
        }
        Aggregation::AreaUnderCurve => samples
            .windows(2)
            .map(|pair| seconds(pair[0].0, pair[1].0) * (pair[0].1 / 2.0 + pair[1].1 / 2.0))
            .sum(),
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndependentStatistics {
    pub included: usize,
    pub missing: usize,
    pub mean: Option<f64>,
    pub sample_sd: Option<f64>,
    pub confidence_95: Option<[f64; 2]>,
}

/// Approximate Student-t interval. Each supplied value is an independent seed-level estimate.
pub fn summarize_independent(
    values: impl IntoIterator<Item = Option<f64>>,
) -> IndependentStatistics {
    let mut count = 0;
    let mut missing = 0;
    let mut mean = 0.0;
    let mut sum_squared_error = 0.0;
    for value in values {
        let Some(value) = value.filter(|v| v.is_finite()) else {
            missing += 1;
            continue;
        };
        count += 1;
        let delta = value - mean;
        mean += delta / count as f64;
        sum_squared_error += delta * (value - mean);
    }
    let sample_sd = (count > 1)
        .then(|| (sum_squared_error.max(0.0) / (count - 1) as f64).sqrt())
        .filter(|v| v.is_finite());
    // Two-sided 95% critical values, with conservative brackets beyond 30 degrees of freedom.
    const T: [f64; 30] = [
        12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160,
        2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056,
        2.052, 2.048, 2.045, 2.042,
    ];
    let confidence_95 = sample_sd.and_then(|sd| {
        let margin = T[(count - 2).min(T.len() - 1)] * sd / (count as f64).sqrt();
        let interval = [mean - margin, mean + margin];
        interval.iter().all(|v| v.is_finite()).then_some(interval)
    });
    IndependentStatistics {
        included: count,
        missing,
        mean: (count > 0 && mean.is_finite()).then_some(mean),
        sample_sd,
        confidence_95,
    }
}

pub fn validate_comparison(
    a: &ExperimentDefinition,
    b: &ExperimentDefinition,
    controlled_initial_conditions: bool,
) -> Result<(), String> {
    if a.template.domain != b.template.domain
        || a.template.model_references.metamodel_id != b.template.model_references.metamodel_id
        || a.config.tick_ms != b.config.tick_ms
        || a.template.measurements != b.template.measurements
    {
        return Err("incompatible domain, measurements, units or sampling time".into());
    }
    if controlled_initial_conditions
        && (a.artifact_hashes.get("scenario") != b.artifact_hashes.get("scenario")
            || a.artifact_hashes.get("sd_model") != b.artifact_hashes.get("sd_model")
            || a.artifact_hashes.get("bindings") != b.artifact_hashes.get("bindings")
            || a.config.initial_inputs != b.config.initial_inputs
            || a.config.seed != b.config.seed)
    {
        return Err(
            "comparative execution requires the same starting artifacts, inputs and seed".into(),
        );
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExperimentComparison {
    pub left_parameters: Parameters,
    pub right_parameters: Parameters,
    pub left_inputs: BTreeMap<String, f64>,
    pub right_inputs: BTreeMap<String, f64>,
    pub left_model_hashes: BTreeMap<String, String>,
    pub right_model_hashes: BTreeMap<String, String>,
    pub left_measurements: BTreeMap<String, Measurement>,
    pub right_measurements: BTreeMap<String, Measurement>,
}

impl ExperimentComparison {
    pub fn new(
        a: &ExperimentDefinition,
        left: &ExperimentResult,
        b: &ExperimentDefinition,
        right: &ExperimentResult,
    ) -> Result<Self, String> {
        validate_comparison(a, b, false)?;
        Ok(Self {
            left_parameters: a.parameters.clone(),
            right_parameters: b.parameters.clone(),
            left_inputs: a.config.initial_inputs.clone(),
            right_inputs: b.config.initial_inputs.clone(),
            left_model_hashes: a.artifact_hashes.clone(),
            right_model_hashes: b.artifact_hashes.clone(),
            left_measurements: left.measurements.clone(),
            right_measurements: right.measurements.clone(),
        })
    }
}
