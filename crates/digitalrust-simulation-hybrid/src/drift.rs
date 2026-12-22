//! Drift diagnostic over dated numeric observations (dafrion-sim #2).
//!
//! Compares a reference window with a recent window, separately for one input (evidence) series
//! and for one resolved forecast-error series per horizon, so a change in the evidence and a
//! change in forecast accuracy are reported apart: a source whose coverage shifts while the
//! errors hold is an input warning only, and errors that worsen while the inputs hold are a
//! forecast-error warning only. Each check records its window dates, sample counts, metric,
//! threshold, statistic and reason, or `insufficient_data` when a window has too few samples.
//!
//! The diagnostic only reports. It never changes model weights or any other model input; the
//! report says so in [`DriftReport::automatic_action`].

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Metric of the input check: `|mean(recent) - mean(reference)| / sd(reference)`.
pub const INPUT_METRIC: &str = "standardized_mean_shift";
/// Metric of the forecast-error checks: `mean|error|(recent) / mean|error|(reference)`.
pub const ERROR_METRIC: &str = "mean_absolute_error_ratio";

/// One dated observation; `date` is an ISO-8601 calendar date (`YYYY-MM-DD`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DatedObservation {
    pub date: String,
    pub value: f64,
}

/// Inclusive date window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateWindow {
    pub from: String,
    pub to: String,
}

/// Configuration of one drift diagnostic.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriftSettings {
    pub reference: DateWindow,
    pub recent: DateWindow,
    /// Finite samples each window needs before a check can be made (at least 2).
    pub min_samples: usize,
    /// Input warning when the standardized mean shift exceeds this (in reference SDs).
    pub input_threshold: f64,
    /// Error warning when the recent mean absolute error exceeds the reference by more than this
    /// fraction (`0.5` = 50 % worse).
    pub error_threshold: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriftStatus {
    Stable,
    Warning,
    InsufficientData,
}

/// What one window held.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSummary {
    pub from: String,
    pub to: String,
    /// Finite samples inside the window.
    pub count: usize,
    /// Samples inside the window that were not finite and were left out.
    pub excluded: usize,
    /// First and last observation dates inside the window.
    pub first: Option<String>,
    pub last: Option<String>,
    /// The window's value of the metric's location (mean, or mean absolute error).
    pub location: Option<f64>,
}

/// One comparison of the reference and recent windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriftCheck {
    pub series: String,
    /// Forecast horizon of an error series; `None` for the input series.
    pub horizon: Option<u32>,
    pub metric: String,
    pub threshold: f64,
    pub statistic: Option<f64>,
    pub reference: WindowSummary,
    pub recent: WindowSummary,
    pub status: DriftStatus,
    pub reason: String,
}

/// Separate input-change and forecast-error verdicts with every check behind them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriftReport {
    pub input_change: DriftStatus,
    pub forecast_error_change: DriftStatus,
    pub input: DriftCheck,
    pub forecast_errors: Vec<DriftCheck>,
    pub settings: DriftSettings,
    /// Always `"none"`: the diagnostic never alters model weights or inputs.
    pub automatic_action: String,
}

fn valid_date(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && (1..=12).contains(&d[5..7].parse::<u8>().unwrap_or(0))
        && (1..=31).contains(&d[8..10].parse::<u8>().unwrap_or(0))
}

fn check_window(w: &DateWindow, name: &str) -> Result<(), String> {
    if !valid_date(&w.from) || !valid_date(&w.to) {
        return Err(format!(
            "{name} window dates must be YYYY-MM-DD, got {}..{}",
            w.from, w.to
        ));
    }
    if w.from > w.to {
        return Err(format!(
            "{name} window ends before it starts: {}..{}",
            w.from, w.to
        ));
    }
    Ok(())
}

fn check_series(name: &str, series: &[DatedObservation]) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for o in series {
        if !valid_date(&o.date) {
            return Err(format!(
                "{name}: observation date {:?} is not YYYY-MM-DD",
                o.date
            ));
        }
        if !seen.insert(o.date.as_str()) {
            return Err(format!("{name}: two observations dated {}", o.date));
        }
    }
    Ok(())
}

/// Finite values in the window, in date order, and the count of non-finite ones left out.
fn in_window<'a>(series: &'a [DatedObservation], w: &DateWindow) -> (Vec<(&'a str, f64)>, usize) {
    let mut inside: Vec<(&str, f64)> = series
        .iter()
        .filter(|o| w.from.as_str() <= o.date.as_str() && o.date.as_str() <= w.to.as_str())
        .map(|o| (o.date.as_str(), o.value))
        .collect();
    inside.sort_by(|a, b| a.0.cmp(b.0));
    let excluded = inside.iter().filter(|(_, v)| !v.is_finite()).count();
    inside.retain(|(_, v)| v.is_finite());
    (inside, excluded)
}

fn mean(values: impl Iterator<Item = f64> + Clone) -> f64 {
    let n = values.clone().count() as f64;
    values.sum::<f64>() / n
}

fn summary(
    w: &DateWindow,
    inside: &[(&str, f64)],
    excluded: usize,
    location: Option<f64>,
) -> WindowSummary {
    WindowSummary {
        from: w.from.clone(),
        to: w.to.clone(),
        count: inside.len(),
        excluded,
        first: inside.first().map(|(d, _)| (*d).to_owned()),
        last: inside.last().map(|(d, _)| (*d).to_owned()),
        location,
    }
}

/// Small positive floor for a scale, relative to the size of the values it divides.
fn floor(scale: f64, size: f64) -> f64 {
    scale.max(1e-9 * size.abs().max(1.0))
}

fn compare(
    series: &str,
    horizon: Option<u32>,
    data: &[DatedObservation],
    settings: &DriftSettings,
) -> DriftCheck {
    let is_input = horizon.is_none();
    let (reference, ref_excluded) = in_window(data, &settings.reference);
    let (recent, rec_excluded) = in_window(data, &settings.recent);
    let min = settings.min_samples.max(2);
    let (metric, threshold) = if is_input {
        (INPUT_METRIC, settings.input_threshold)
    } else {
        (ERROR_METRIC, settings.error_threshold)
    };
    let location = |w: &[(&str, f64)]| {
        (!w.is_empty()).then(|| {
            if is_input {
                mean(w.iter().map(|(_, v)| *v))
            } else {
                mean(w.iter().map(|(_, v)| v.abs()))
            }
        })
    };
    let (ref_loc, rec_loc) = (location(&reference), location(&recent));
    let mut check = DriftCheck {
        series: series.to_owned(),
        horizon,
        metric: metric.to_owned(),
        threshold,
        statistic: None,
        reference: summary(&settings.reference, &reference, ref_excluded, ref_loc),
        recent: summary(&settings.recent, &recent, rec_excluded, rec_loc),
        status: DriftStatus::InsufficientData,
        reason: String::new(),
    };
    if reference.len() < min || recent.len() < min {
        check.reason = format!(
            "need at least {min} finite samples in each window, have {} reference and {} recent",
            reference.len(),
            recent.len()
        );
        return check;
    }
    let (ref_loc, rec_loc) = (ref_loc.unwrap_or_default(), rec_loc.unwrap_or_default());
    let statistic = if is_input {
        let n = reference.len() as f64;
        let var = reference
            .iter()
            .map(|(_, v)| (v - ref_loc).powi(2))
            .sum::<f64>()
            / (n - 1.0);
        (rec_loc - ref_loc).abs() / floor(var.sqrt(), ref_loc)
    } else {
        rec_loc / floor(ref_loc, rec_loc)
    };
    check.statistic = Some(statistic);
    let (warn, reason) = if is_input {
        (
            statistic > threshold,
            format!(
                "recent mean {rec_loc} vs reference mean {ref_loc}: shift of {statistic:.3} reference SDs (threshold {threshold})"
            ),
        )
    } else {
        (
            statistic > 1.0 + threshold,
            format!(
                "recent mean absolute error {rec_loc} vs reference {ref_loc}: ratio {statistic:.3} (warning above {})",
                1.0 + threshold
            ),
        )
    };
    check.status = if warn {
        DriftStatus::Warning
    } else {
        DriftStatus::Stable
    };
    check.reason = reason;
    check
}

fn combine(statuses: impl IntoIterator<Item = DriftStatus>) -> DriftStatus {
    let all: Vec<_> = statuses.into_iter().collect();
    if all.contains(&DriftStatus::Warning) {
        DriftStatus::Warning
    } else if all.is_empty() || all.contains(&DriftStatus::InsufficientData) {
        DriftStatus::InsufficientData
    } else {
        DriftStatus::Stable
    }
}

/// Compare the reference and recent windows of one input series and of one resolved
/// forecast-error series per horizon.
///
/// Refuses malformed or overlapping windows (the recent window must start after the reference
/// window ends), a non-positive threshold, and a series with an invalid or repeated date. Values
/// outside both windows are ignored; non-finite values inside a window are counted as excluded.
pub fn detect_drift(
    input_series: &str,
    inputs: &[DatedObservation],
    errors_by_horizon: &BTreeMap<u32, Vec<DatedObservation>>,
    settings: &DriftSettings,
) -> Result<DriftReport, String> {
    check_window(&settings.reference, "reference")?;
    check_window(&settings.recent, "recent")?;
    if settings.recent.from <= settings.reference.to {
        return Err(format!(
            "the recent window ({}..{}) must start after the reference window ({}..{}) ends",
            settings.recent.from,
            settings.recent.to,
            settings.reference.from,
            settings.reference.to
        ));
    }
    for (name, t) in [
        ("input", settings.input_threshold),
        ("error", settings.error_threshold),
    ] {
        if !(t.is_finite() && t > 0.0) {
            return Err(format!(
                "{name}_threshold must be finite and positive, got {t}"
            ));
        }
    }
    check_series(input_series, inputs)?;
    for (h, series) in errors_by_horizon {
        check_series(&format!("forecast error at {h}"), series)?;
    }
    let input = compare(input_series, None, inputs, settings);
    let forecast_errors: Vec<_> = errors_by_horizon
        .iter()
        .map(|(h, series)| compare("forecast_error", Some(*h), series, settings))
        .collect();
    Ok(DriftReport {
        input_change: input.status,
        forecast_error_change: combine(forecast_errors.iter().map(|c| c.status)),
        input,
        forecast_errors,
        settings: settings.clone(),
        automatic_action: "none".into(),
    })
}
