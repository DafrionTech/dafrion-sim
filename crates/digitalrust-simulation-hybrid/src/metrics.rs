//! Time-series measurement collection, summary statistics, and CSV/JSON export.
use crate::experiment::RecordedIntervention;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Single synchronized time-series sample.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimeSeriesRow {
    pub tick: u64,
    pub simulation_time_ms: u64,
    pub sd_time: f64,
    pub sd_values: BTreeMap<String, f64>,
    pub abm_metrics: BTreeMap<String, f64>,
    pub interventions_at_tick: usize,
}

/// Summary KPIs computed over a completed hybrid simulation run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExperimentSummary {
    pub experiment_id: String,
    pub seed: u64,
    pub total_ticks: u64,
    pub shortage_ticks: BTreeMap<String, u64>,
    /// Ticks taken to recover above threshold after the first shortage, if recovery occurred.
    pub recovery_ticks: BTreeMap<String, Option<u64>>,
    pub total_interventions: usize,
    pub conservation_violations: usize,
    pub final_sd_values: BTreeMap<String, f64>,
    pub final_abm_metrics: BTreeMap<String, f64>,
}

/// Full exportable run artifact (JSON).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExperimentReport {
    pub summary: ExperimentSummary,
    pub interventions: Vec<RecordedIntervention>,
    pub series: Vec<TimeSeriesRow>,
}

/// Collects time-series rows and produces summary metrics and CSV/JSON exports.
#[derive(Clone, Debug, Default)]
pub struct TimeSeriesRecorder {
    rows: Vec<TimeSeriesRow>,
    interventions: Vec<RecordedIntervention>,
    conservation_violations: usize,
}

impl TimeSeriesRecorder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, row: TimeSeriesRow) {
        self.rows.push(row);
    }

    pub fn record_intervention(&mut self, intervention: RecordedIntervention) {
        self.interventions.push(intervention);
    }

    pub fn record_conservation_violation(&mut self) {
        self.conservation_violations += 1;
    }

    pub fn rows(&self) -> &[TimeSeriesRow] {
        &self.rows
    }

    pub fn interventions(&self) -> &[RecordedIntervention] {
        &self.interventions
    }

    pub fn summary(
        &self,
        experiment_id: &str,
        seed: u64,
        shortage_thresholds: &BTreeMap<String, f64>,
    ) -> ExperimentSummary {
        let mut shortage_ticks = BTreeMap::new();
        let mut recovery_ticks = BTreeMap::new();

        for (var, &threshold) in shortage_thresholds {
            let mut count = 0u64;
            let mut first_shortage_tick: Option<u64> = None;
            let mut recovered_after: Option<u64> = None;
            for row in &self.rows {
                if row.tick == 0 {
                    continue;
                }
                if let Some(&val) = row.sd_values.get(var) {
                    if val < threshold {
                        count += 1;
                        if first_shortage_tick.is_none() {
                            first_shortage_tick = Some(row.tick);
                        }
                    } else if let Some(start) = first_shortage_tick
                        && recovered_after.is_none()
                    {
                        recovered_after = Some(row.tick.saturating_sub(start));
                    }
                }
            }
            shortage_ticks.insert(var.clone(), count);
            recovery_ticks.insert(var.clone(), recovered_after);
        }

        let last = self.rows.last();
        ExperimentSummary {
            experiment_id: experiment_id.to_owned(),
            seed,
            total_ticks: last.map_or(0, |r| r.tick),
            shortage_ticks,
            recovery_ticks,
            total_interventions: self.interventions.iter().filter(|i| i.accepted).count(),
            conservation_violations: self.conservation_violations,
            final_sd_values: last.map_or_else(BTreeMap::new, |r| r.sd_values.clone()),
            final_abm_metrics: last.map_or_else(BTreeMap::new, |r| r.abm_metrics.clone()),
        }
    }

    pub fn report(
        &self,
        experiment_id: &str,
        seed: u64,
        shortage_thresholds: &BTreeMap<String, f64>,
    ) -> ExperimentReport {
        ExperimentReport {
            summary: self.summary(experiment_id, seed, shortage_thresholds),
            interventions: self.interventions.clone(),
            series: self.rows.clone(),
        }
    }

    /// Render the collected time series as a deterministic CSV table.
    pub fn to_csv(&self) -> String {
        let mut sd_cols = BTreeSet::new();
        let mut abm_cols = BTreeSet::new();
        for row in &self.rows {
            sd_cols.extend(row.sd_values.keys().cloned());
            abm_cols.extend(row.abm_metrics.keys().cloned());
        }
        let sd_cols: Vec<String> = sd_cols.into_iter().collect();
        let abm_cols: Vec<String> = abm_cols.into_iter().collect();

        fn csv_col(prefix: &str, name: &str) -> String {
            let full = format!("{prefix}{name}");
            if full.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", full.replace('"', "\"\""))
            } else {
                full
            }
        }

        let mut out = String::from("tick,simulation_time_ms,sd_time,interventions_at_tick");
        for col in &sd_cols {
            out.push(',');
            out.push_str(&csv_col("sd.", col));
        }
        for col in &abm_cols {
            out.push(',');
            out.push_str(&csv_col("abm.", col));
        }
        out.push('\n');

        for row in &self.rows {
            out.push_str(&format!(
                "{},{},{:.4},{}",
                row.tick, row.simulation_time_ms, row.sd_time, row.interventions_at_tick
            ));
            for col in &sd_cols {
                out.push(',');
                if let Some(v) = row.sd_values.get(col) {
                    out.push_str(&format!("{v:.4}"));
                }
            }
            for col in &abm_cols {
                out.push(',');
                if let Some(v) = row.abm_metrics.get(col) {
                    out.push_str(&format!("{v:.4}"));
                }
            }
            out.push('\n');
        }
        out
    }

    /// Render the full report as pretty-printed JSON.
    pub fn to_json_pretty(
        &self,
        experiment_id: &str,
        seed: u64,
        shortage_thresholds: &BTreeMap<String, f64>,
    ) -> Result<String, String> {
        serde_json::to_string_pretty(&self.report(experiment_id, seed, shortage_thresholds))
            .map_err(|e| format!("failed to serialize experiment report: {e}"))
    }
}
