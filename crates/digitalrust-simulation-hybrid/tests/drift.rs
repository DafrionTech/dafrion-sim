//! dafrion-sim #2: evidence drift and forecast-error drift are reported separately.

use digitalrust_simulation_hybrid::analysis::{ExperimentResult, HypothesisOutcome};
use digitalrust_simulation_hybrid::drift::{
    DateWindow, DatedObservation, DriftReport, DriftSettings, DriftStatus, ERROR_METRIC,
    INPUT_METRIC, detect_drift,
};
use digitalrust_simulation_hybrid::{ExperimentReport, ExperimentSummary};
use std::collections::BTreeMap;

/// Day `i` of 2026 (28-day months keep the dates simple), `i` in `0..336`.
fn date(i: usize) -> String {
    format!("2026-{:02}-{:02}", 1 + i / 28, 1 + i % 28)
}

/// A deterministic wiggle in [-1, 1] so windows have spread without randomness.
fn wiggle(i: usize) -> f64 {
    ((i * 37 % 17) as f64 - 8.0) / 8.0
}

/// Days 0..112 (Jan–Apr) are the reference, days 112..168 (May–Jun) the recent window.
fn settings() -> DriftSettings {
    DriftSettings {
        reference: DateWindow {
            from: date(0),
            to: date(111),
        },
        recent: DateWindow {
            from: date(112),
            to: date(167),
        },
        min_samples: 8,
        input_threshold: 2.0,
        error_threshold: 0.5,
    }
}

/// Weekly observations of `f(day)` over both windows.
fn weekly(f: impl Fn(usize) -> f64) -> Vec<DatedObservation> {
    (0..168)
        .step_by(7)
        .map(|i| DatedObservation {
            date: date(i),
            value: f(i),
        })
        .collect()
}

fn coverage(shift_at: Option<usize>) -> Vec<DatedObservation> {
    weekly(|i| {
        let level = if shift_at.is_some_and(|s| i >= s) {
            0.70
        } else {
            0.95
        };
        level + 0.01 * wiggle(i)
    })
}

fn errors(worsen_at: Option<usize>) -> BTreeMap<u32, Vec<DatedObservation>> {
    BTreeMap::from([
        (7, weekly(|i| 2.0 * wiggle(i + 3))),
        (
            30,
            weekly(|i| {
                let scale = if worsen_at.is_some_and(|s| i >= s) {
                    9.0
                } else {
                    3.0
                };
                scale * wiggle(i + 5)
            }),
        ),
    ])
}

fn run(inputs: &[DatedObservation], errs: &BTreeMap<u32, Vec<DatedObservation>>) -> DriftReport {
    detect_drift("source_coverage", inputs, errs, &settings()).unwrap()
}

#[test]
fn stable_data_gives_no_warning() {
    let r = run(&coverage(None), &errors(None));
    assert_eq!(
        (r.input_change, r.forecast_error_change),
        (DriftStatus::Stable, DriftStatus::Stable)
    );
    assert_eq!(r.input.metric, INPUT_METRIC);
    assert_eq!(r.input.threshold, 2.0);
    assert_eq!((r.input.reference.count, r.input.recent.count), (16, 8));
    assert_eq!(r.input.reference.first.as_deref(), Some("2026-01-01"));
    assert_eq!(r.input.recent.from, "2026-05-01");
    assert!(
        r.forecast_errors
            .iter()
            .all(|c| c.metric == ERROR_METRIC && c.status == DriftStatus::Stable)
    );
    assert_eq!(r.automatic_action, "none");
    assert!(!r.input.reason.is_empty());
}

#[test]
fn source_coverage_shift_with_stable_errors_is_an_input_warning_only() {
    let r = run(&coverage(Some(112)), &errors(None));
    assert_eq!(r.input_change, DriftStatus::Warning);
    assert_eq!(r.forecast_error_change, DriftStatus::Stable);
    assert!(r.input.statistic.unwrap() > 2.0);
    assert!(
        r.input.reason.contains("reference SDs"),
        "{}",
        r.input.reason
    );
}

#[test]
fn worsening_errors_with_stable_inputs_is_an_error_warning_only() {
    let r = run(&coverage(None), &errors(Some(112)));
    assert_eq!(r.input_change, DriftStatus::Stable);
    assert_eq!(r.forecast_error_change, DriftStatus::Warning);
    let by_h: BTreeMap<_, _> = r
        .forecast_errors
        .iter()
        .map(|c| (c.horizon.unwrap(), c))
        .collect();
    assert_eq!(by_h[&7].status, DriftStatus::Stable);
    assert_eq!(by_h[&30].status, DriftStatus::Warning);
    assert!(
        (by_h[&30].statistic.unwrap() - 3.0).abs() < 0.5,
        "{:?}",
        by_h[&30].statistic
    );
}

#[test]
fn thin_windows_are_insufficient_data_and_order_does_not_matter() {
    let mut s = settings();
    s.recent = DateWindow {
        from: date(112),
        to: date(120),
    };
    let r = detect_drift(
        "source_coverage",
        &coverage(Some(112)),
        &errors(Some(112)),
        &s,
    )
    .unwrap();
    assert_eq!(r.input_change, DriftStatus::InsufficientData);
    assert_eq!(r.forecast_error_change, DriftStatus::InsufficientData);
    assert_eq!(r.input.statistic, None);
    assert!(r.input.reason.contains("at least 8"), "{}", r.input.reason);

    let mut shuffled = coverage(Some(112));
    shuffled.reverse();
    assert_eq!(
        run(&shuffled, &errors(None)),
        run(&coverage(Some(112)), &errors(None))
    );

    // Non-finite values inside a window are left out and counted.
    let mut gaps = coverage(None);
    gaps[2].value = f64::NAN;
    let r = run(&gaps, &errors(None));
    assert_eq!(
        (r.input.reference.count, r.input.reference.excluded),
        (15, 1)
    );
}

#[test]
fn malformed_requests_are_refused() {
    let mut overlap = settings();
    overlap.recent.from = date(100);
    assert!(detect_drift("x", &coverage(None), &errors(None), &overlap).is_err());
    let mut bad_threshold = settings();
    bad_threshold.error_threshold = 0.0;
    assert!(detect_drift("x", &coverage(None), &errors(None), &bad_threshold).is_err());
    let mut dup = coverage(None);
    dup.push(dup[0].clone());
    assert!(
        detect_drift("x", &dup, &errors(None), &settings())
            .unwrap_err()
            .contains("two observations")
    );
    let mut bad_date = coverage(None);
    bad_date[0].date = "2026-13-01".into();
    assert!(detect_drift("x", &bad_date, &errors(None), &settings()).is_err());
}

#[test]
fn drift_is_recorded_in_the_experiment_result_without_touching_it() {
    let report = ExperimentReport {
        summary: ExperimentSummary {
            experiment_id: "exp".into(),
            seed: 1,
            total_ticks: 1,
            shortage_ticks: BTreeMap::new(),
            recovery_ticks: BTreeMap::new(),
            total_interventions: 0,
            conservation_violations: 0,
            final_sd_values: BTreeMap::new(),
            final_abm_metrics: BTreeMap::new(),
        },
        interventions: Vec::new(),
        series: Vec::new(),
    };
    let result = ExperimentResult {
        report,
        measurements: BTreeMap::new(),
        hypothesis: HypothesisOutcome::Inconclusive,
        drift: None,
    };
    // Results written before the field existed still read.
    let mut old = serde_json::to_value(&result).unwrap();
    assert!(old.get("drift").is_none());
    old.as_object_mut().unwrap().remove("drift");
    let read: ExperimentResult = serde_json::from_value(old).unwrap();
    assert!(read.drift.is_none());

    let drift = run(&coverage(Some(112)), &errors(None));
    let with = result.with_drift(drift.clone());
    assert_eq!(with.hypothesis, HypothesisOutcome::Inconclusive);
    let json = serde_json::to_value(&with).unwrap();
    assert_eq!(json["drift"]["input_change"], "warning");
    assert_eq!(json["drift"]["input"]["reference"]["count"], 16);
    assert_eq!(json["drift"]["settings"]["input_threshold"], 2.0);
    let back: ExperimentResult = serde_json::from_value(json).unwrap();
    assert_eq!(back.drift, Some(drift));
}
