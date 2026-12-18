//! Batch System Dynamics execution over a compiled XMILE model (ADR-032).
//!
//! Compiles an XMILE model once, runs it to completion many times with constant overrides
//! (including from multiple threads via [`BatchRunner`]), tracks executed runs and saved steps,
//! and exposes domain-independent causal-graph and SVG diagram helpers without leaking
//! `simlin-engine` types.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::BufReader;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};
use simlin_engine::common::Ident;
use simlin_engine::datamodel::{Dt, Project, SimMethod, View};
use simlin_engine::db::{
    DetectedLoopPolarity, LtmOverlay, SimlinDb, SourceProject, model_causal_edges,
    model_detected_loops,
};
use simlin_engine::queue_compile::{SimBuild, compile_sim};
use simlin_engine::{Results, Vm};

const MAIN_MODEL: &str = "main";

/// Numerical integration method declared in XMILE `<sim_specs>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationMethod {
    Euler,
    RungeKutta2,
    RungeKutta4,
}

/// Summary of the model's XMILE `<sim_specs>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimSpecsInfo {
    pub start: f64,
    pub stop: f64,
    pub dt: f64,
    pub save_step: f64,
    pub method: IntegrationMethod,
    pub time_units: Option<String>,
}

/// Directed causal edge (`from -> to`) extracted from the compiled variable graph.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CausalEdge {
    pub from: String,
    pub to: String,
}

/// Structural feedback loop summary extracted from Simlin's LTM loop detector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedbackLoopInfo {
    pub id: String,
    pub polarity: String,
    pub polarity_confidence: f64,
    pub variables: Vec<String>,
}

/// Compiled XMILE model ready for repeated batch execution, diagnostics, and inspection.
pub struct BatchModel {
    datamodel: Project,
    db: SimlinDb,
    source: SourceProject,
    build: Option<SimBuild>,
    build_error: Option<String>,
    specs: SimSpecsInfo,
    names: Vec<String>,
    constants: HashSet<String>,
    runs: AtomicUsize,
    steps: AtomicUsize,
}

/// Thread-safe (`Send + Sync`) handle for running a compiled [`BatchModel`] in parallel.
pub struct BatchRunner<'a> {
    build: &'a SimBuild,
    runs: &'a AtomicUsize,
    steps: &'a AtomicUsize,
}

/// Saved time series from a single completed batch run.
pub struct BatchRun {
    results: Results,
    cols: HashMap<String, usize>,
    pub time: Vec<f64>,
}

fn fresh_vm(build: &SimBuild) -> Result<Vm, String> {
    let mut vm = Vm::new(build.compiled.clone()).map_err(|e| format!("VM init failed: {e}"))?;
    vm.set_conveyor_plans(build.conveyor_plans.clone());
    vm.set_queue_plans(build.queue_plans.clone());
    Ok(vm)
}

fn dt_to_f64(dt: &Dt) -> f64 {
    match dt {
        Dt::Dt(v) => *v,
        Dt::Reciprocal(r) => 1.0 / *r,
    }
}

impl BatchModel {
    /// Parse an XMILE document and compile its `main` model (without LTM overlay).
    pub fn from_xmile(xmile: &str) -> Result<Self, String> {
        let mut reader = BufReader::new(xmile.as_bytes());
        let datamodel = simlin_engine::open_xmile(&mut reader)
            .map_err(|e| format!("failed to parse XMILE: {e}"))?;

        let dt = dt_to_f64(&datamodel.sim_specs.dt);
        let save_step = datamodel
            .sim_specs
            .save_step
            .as_ref()
            .map(dt_to_f64)
            .unwrap_or(dt);
        let method = match datamodel.sim_specs.sim_method {
            SimMethod::Euler => IntegrationMethod::Euler,
            SimMethod::RungeKutta2 => IntegrationMethod::RungeKutta2,
            SimMethod::RungeKutta4 => IntegrationMethod::RungeKutta4,
        };
        let specs = SimSpecsInfo {
            start: datamodel.sim_specs.start,
            stop: datamodel.sim_specs.stop,
            dt,
            save_step,
            method,
            time_units: datamodel.sim_specs.time_units.clone(),
        };

        let mut db = SimlinDb::default();
        let source = db.sync(&datamodel);
        let (build, build_error) =
            match compile_sim(&mut db, source, &datamodel, MAIN_MODEL, LtmOverlay::Off) {
                Ok(b) => (Some(b), None),
                Err(e) => (None, Some(e.to_string())),
            };

        let mut names = Vec::new();
        let mut constants = HashSet::new();
        if let Some(ref b) = build {
            let mut probe = fresh_vm(b)?;
            for name in probe.names_as_strs() {
                if probe.set_value(&Ident::new(&name), 0.0).is_ok() {
                    constants.insert(name.clone());
                }
                if !name.starts_with('$') {
                    names.push(name);
                }
            }
            names.sort();
        }

        Ok(Self {
            datamodel,
            db,
            source,
            build,
            build_error,
            specs,
            names,
            constants,
            runs: AtomicUsize::new(0),
            steps: AtomicUsize::new(0),
        })
    }

    /// Return all compiler and equation diagnostics for the loaded project.
    pub fn check(&self) -> Vec<String> {
        let diags =
            simlin_engine::db::collect_all_diagnostics(&self.db, self.source, LtmOverlay::Off);
        let mut issues: Vec<String> =
            simlin_engine::errors::collect_formatted_errors(diags.iter(), &self.datamodel)
                .errors
                .into_iter()
                .map(|e| e.message.unwrap_or_else(|| format!("{:?}", e.code)))
                .collect();
        if let Some(ref err) = self.build_error {
            issues.push(err.clone());
        }
        issues
    }

    /// Return the model's XMILE `<sim_specs>` summary.
    pub fn sim_specs(&self) -> &SimSpecsInfo {
        &self.specs
    }

    fn require_build(&self) -> Result<&SimBuild, String> {
        match (&self.build, &self.build_error) {
            (Some(b), _) => Ok(b),
            (None, Some(e)) => Err(format!("model failed to compile: {e}")),
            (None, None) => Err("model was not compiled".to_owned()),
        }
    }

    /// Execute one run to completion with the given constant overrides.
    pub fn run(&self, overrides: &[(String, f64)]) -> Result<BatchRun, String> {
        self.runner()?.run(overrides)
    }

    /// Return a `Send + Sync` runner sharing this model's run/step ledger.
    pub fn runner(&self) -> Result<BatchRunner<'_>, String> {
        Ok(BatchRunner {
            build: self.require_build()?,
            runs: &self.runs,
            steps: &self.steps,
        })
    }

    /// Return `(completed_runs, total_saved_steps)` executed against this compiled model.
    pub fn executed(&self) -> (usize, usize) {
        (
            self.runs.load(Ordering::Relaxed),
            self.steps.load(Ordering::Relaxed),
        )
    }

    /// Sorted list of all non-internal variable names.
    pub fn names(&self) -> Result<Vec<String>, String> {
        self.require_build()?;
        Ok(self.names.clone())
    }

    /// Whether `name` is an overridable constant accepted by [`BatchModel::run`].
    pub fn is_constant(&self, name: &str) -> Result<bool, String> {
        self.require_build()?;
        Ok(self.constants.contains(Ident::new(name).as_str()))
    }

    /// Sorted variable-level causal edges (`from -> to`) from Simlin's causal graph.
    pub fn causal_edges(&self) -> Result<Vec<CausalEdge>, String> {
        self.require_build()?;
        let source_model = *self
            .source
            .models(&self.db)
            .get(MAIN_MODEL)
            .ok_or_else(|| format!("model '{MAIN_MODEL}' not found in source project"))?;
        let raw = model_causal_edges(&self.db, source_model, self.source);
        let mut edges = Vec::new();
        for (from, targets) in &raw.edges {
            if from.starts_with('$') {
                continue;
            }
            for to in targets {
                if to.starts_with('$') {
                    continue;
                }
                edges.push(CausalEdge {
                    from: from.clone(),
                    to: to.clone(),
                });
            }
        }
        edges.sort();
        edges.dedup();
        Ok(edges)
    }

    /// Structural feedback loops detected by Simlin's LTM circuit analyzer.
    pub fn detected_loops(&self) -> Result<Vec<FeedbackLoopInfo>, String> {
        self.require_build()?;
        let source_model = *self
            .source
            .models(&self.db)
            .get(MAIN_MODEL)
            .ok_or_else(|| format!("model '{MAIN_MODEL}' not found in source project"))?;
        let res = model_detected_loops(&self.db, source_model, self.source);
        let mut out: Vec<FeedbackLoopInfo> = res
            .loops
            .into_iter()
            .map(|l| {
                let polarity = match l.polarity {
                    DetectedLoopPolarity::Reinforcing => "reinforcing",
                    DetectedLoopPolarity::MostlyReinforcing => "mostly_reinforcing",
                    DetectedLoopPolarity::Balancing => "balancing",
                    DetectedLoopPolarity::MostlyBalancing => "mostly_balancing",
                    DetectedLoopPolarity::Undetermined => "undetermined",
                }
                .to_owned();
                FeedbackLoopInfo {
                    id: l.id,
                    polarity,
                    polarity_confidence: l.polarity_confidence,
                    variables: l.variables,
                }
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    /// Generate a deterministic stock-and-flow layout if the model lacks views and render SVG.
    pub fn render_svg(&self) -> Result<String, String> {
        self.require_build()?;
        let mut project = self.datamodel.clone();
        let needs_view = project
            .get_model(MAIN_MODEL)
            .map(|m| m.views.is_empty())
            .ok_or_else(|| format!("model '{MAIN_MODEL}' not found in project"))?;
        if needs_view {
            let layout = simlin_engine::layout::generate_best_layout(
                &project,
                MAIN_MODEL,
                Some((&self.db, self.source)),
            )?;
            let model = project
                .get_model_mut(MAIN_MODEL)
                .ok_or_else(|| format!("model '{MAIN_MODEL}' not found in project"))?;
            model.views.push(View::StockFlow(layout));
        }
        simlin_engine::diagram::render_svg(&project, MAIN_MODEL)
    }
}

impl BatchRunner<'_> {
    /// Execute one run to completion with the given constant overrides.
    pub fn run(&self, overrides: &[(String, f64)]) -> Result<BatchRun, String> {
        let mut vm = fresh_vm(self.build)?;
        for (name, value) in overrides {
            if !value.is_finite() {
                return Err(format!("non-finite override for '{name}': {value}"));
            }
            vm.set_value(&Ident::new(name), *value)
                .map_err(|e| format!("failed to override '{name}' = {value}: {e}"))?;
        }
        vm.run_to_end()
            .map_err(|e| format!("simulation run failed: {e}"))?;
        let run = BatchRun::from_results(vm.into_results())?;
        self.runs.fetch_add(1, Ordering::Relaxed);
        self.steps.fetch_add(run.len(), Ordering::Relaxed);
        Ok(run)
    }
}

impl BatchRun {
    fn from_results(results: Results) -> Result<Self, String> {
        let cols: HashMap<String, usize> = results
            .offsets
            .iter()
            .filter(|(k, _)| !k.as_str().starts_with('$'))
            .map(|(k, &off)| (k.as_str().to_owned(), off))
            .collect();
        let mut run = Self {
            results,
            cols,
            time: Vec::new(),
        };
        run.time = run
            .series("time")
            .ok_or_else(|| "simulation results missing 'time' series".to_owned())?;
        Ok(run)
    }

    /// Sorted list of every saved series name.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.cols.keys().cloned().collect();
        names.sort();
        names
    }

    /// Sorted list of arrayed series names starting with `prefix + "["`.
    pub fn cols(&self, prefix: &str) -> Vec<String> {
        let p = format!("{prefix}[");
        let mut names: Vec<String> = self
            .cols
            .keys()
            .filter(|k| k.starts_with(&p))
            .cloned()
            .collect();
        names.sort();
        names
    }

    pub fn has(&self, name: &str) -> bool {
        self.cols.contains_key(name)
    }

    pub fn len(&self) -> usize {
        self.results.step_count
    }

    pub fn is_empty(&self) -> bool {
        self.results.step_count == 0
    }

    /// Zero-copy iterator over the saved values of `name`.
    pub fn values(&self, name: &str) -> Option<impl ExactSizeIterator<Item = f64> + '_> {
        let &off = self.cols.get(name)?;
        let step = self.results.step_size;
        Some((0..self.results.step_count).map(move |i| self.results.data[i * step + off]))
    }

    pub fn series(&self, name: &str) -> Option<Vec<f64>> {
        Some(self.values(name)?.collect())
    }

    pub fn col(&self, name: &str) -> Result<Vec<f64>, String> {
        self.series(name)
            .ok_or_else(|| format!("series '{name}' not found in run"))
    }

    pub fn value(&self, row: usize, name: &str) -> Result<f64, String> {
        let &off = self
            .cols
            .get(name)
            .ok_or_else(|| format!("series '{name}' not found in run"))?;
        if row >= self.results.step_count {
            return Err(format!(
                "step index {row} out of range (len {})",
                self.results.step_count
            ));
        }
        Ok(self.results.data[row * self.results.step_size + off])
    }

    pub fn first(&self, name: &str) -> Result<f64, String> {
        self.value(0, name)
    }

    pub fn last(&self, name: &str) -> Result<f64, String> {
        let last_row = self
            .results
            .step_count
            .checked_sub(1)
            .ok_or_else(|| "empty simulation run".to_owned())?;
        self.value(last_row, name)
    }

    /// Snapshot of the last saved step for all requested variables (or all non-time variables if empty).
    pub fn final_snapshot(&self, names: &[String]) -> Result<BTreeMap<String, f64>, String> {
        let mut out = BTreeMap::new();
        let keys: Vec<String> = if names.is_empty() {
            self.names().into_iter().filter(|n| n != "time").collect()
        } else {
            names.to_vec()
        };
        for name in keys {
            out.insert(name.clone(), self.last(&name)?);
        }
        Ok(out)
    }

    /// First saved step index whose `time` is not below `t`.
    pub fn searchsorted(&self, t: f64) -> usize {
        self.time.partition_point(|&x| x < t)
    }

    /// Whether every saved value across all steps and variables is finite.
    pub fn all_finite(&self) -> bool {
        self.results.data.iter().all(|v| v.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stepwise::{SimlinAdapter, SystemDynamicsEngine};

    const CONST_RATE_EULER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<xmile version="1.0" xmlns="http://docs.oasis-open.org/xmile/ns/XMILE/v1.0">
  <header><name>const_rate</name><vendor>DafrionTech</vendor><product version="0.1">digitalrust-simulation-sd</product></header>
  <sim_specs method="euler"><start>0</start><stop>10</stop><dt>0.5</dt></sim_specs>
  <model name="main">
    <variables>
      <aux name="init_stock"><eqn>10</eqn></aux>
      <aux name="inflow_rate"><eqn>2</eqn></aux>
      <flow name="inflow"><eqn>inflow_rate</eqn></flow>
      <stock name="level"><eqn>init_stock</eqn><inflow>inflow</inflow></stock>
    </variables>
  </model>
</xmile>"#;

    const DECAY_EULER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<xmile version="1.0" xmlns="http://docs.oasis-open.org/xmile/ns/XMILE/v1.0">
  <header><name>decay_euler</name><vendor>DafrionTech</vendor><product version="0.1">digitalrust-simulation-sd</product></header>
  <sim_specs method="euler"><start>0</start><stop>4</stop><dt>0.25</dt></sim_specs>
  <model name="main">
    <variables>
      <aux name="k"><eqn>0.2</eqn></aux>
      <flow name="drain"><eqn>stock * k</eqn></flow>
      <stock name="stock"><eqn>100</eqn><outflow>drain</outflow></stock>
    </variables>
  </model>
</xmile>"#;

    const DECAY_RK4: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<xmile version="1.0" xmlns="http://docs.oasis-open.org/xmile/ns/XMILE/v1.0">
  <header><name>decay_rk4</name><vendor>DafrionTech</vendor><product version="0.1">digitalrust-simulation-sd</product></header>
  <sim_specs method="rk4"><start>0</start><stop>10</stop><dt>0.25</dt></sim_specs>
  <model name="main">
    <variables>
      <aux name="k"><eqn>0.1</eqn></aux>
      <flow name="drain"><eqn>stock * k</eqn></flow>
      <stock name="stock"><eqn>100</eqn><outflow>drain</outflow></stock>
    </variables>
  </model>
</xmile>"#;

    #[test]
    fn batch_runner_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<BatchRunner<'_>>();
    }

    #[test]
    fn constant_rate_with_overrides_and_ledger() {
        let model = BatchModel::from_xmile(CONST_RATE_EULER).expect("compile");
        assert!(model.check().is_empty());
        assert_eq!(model.sim_specs().method, IntegrationMethod::Euler);
        assert!(model.is_constant("inflow_rate").unwrap());
        assert!(!model.is_constant("level").unwrap());

        let run1 = model.run(&[]).expect("base run");
        assert!((run1.last("level").unwrap() - 30.0).abs() < 1e-12);

        let run2 = model
            .run(&[
                ("init_stock".to_owned(), 5.0),
                ("inflow_rate".to_owned(), 3.0),
            ])
            .expect("override run");
        assert!((run2.last("level").unwrap() - 35.0).abs() < 1e-12);

        let (runs, steps) = model.executed();
        assert_eq!(runs, 2);
        assert_eq!(steps, run1.len() + run2.len());
    }

    #[test]
    fn euler_decay_matches_closed_form_step_recurrence_and_stepwise_adapter() {
        let model = BatchModel::from_xmile(DECAY_EULER).expect("compile");
        let batch_run = model.run(&[]).expect("batch run");
        let batch_series = batch_run.col("stock").unwrap();

        let mut stepwise = SimlinAdapter::from_xmile(DECAY_EULER).expect("stepwise");
        let mut expected = 100.0_f64;
        for (idx, &actual) in batch_series.iter().enumerate() {
            assert!(
                (actual - expected).abs() < 1e-12,
                "step {idx}: batch {actual} vs exact Euler {expected}"
            );
            let sw_val = stepwise.read("stock").unwrap();
            assert!(
                (actual - sw_val).abs() < 1e-12,
                "step {idx}: batch {actual} vs stepwise {sw_val}"
            );
            if idx + 1 < batch_series.len() {
                stepwise.advance_to((idx + 1) as f64 * 0.25).unwrap();
                expected *= 1.0 - 0.2 * 0.25;
            }
        }
    }

    #[test]
    fn rk4_decay_matches_exponential_to_high_precision() {
        let model = BatchModel::from_xmile(DECAY_RK4).expect("compile");
        assert_eq!(model.sim_specs().method, IntegrationMethod::RungeKutta4);
        let run = model.run(&[]).expect("rk4 run");
        let exact = 100.0 * (-0.1_f64 * 10.0).exp();
        let actual = run.last("stock").unwrap();
        let h = -0.1_f64 * 0.25;
        let rk4_step = 1.0 + h + h.powi(2) / 2.0 + h.powi(3) / 6.0 + h.powi(4) / 24.0;
        let expected_rk4 = 100.0 * rk4_step.powi(40);
        assert!(
            (actual - expected_rk4).abs() < 1e-12,
            "RK4 {actual} vs exact RK4 recurrence {expected_rk4}"
        );
        assert!(
            ((actual - exact) / exact).abs() < 1e-8,
            "RK4 {actual} vs exact exponential {exact}"
        );
    }

    #[test]
    fn causal_edges_and_svg_render_succeed() {
        let model = BatchModel::from_xmile(DECAY_RK4).expect("compile");
        let edges = model.causal_edges().expect("causal edges");
        assert!(
            edges.iter().any(|e| e.from == "stock" && e.to == "drain"),
            "expected stock -> drain in {edges:?}"
        );
        let svg = model.render_svg().expect("render svg");
        assert!(svg.contains("<svg") && svg.contains("</svg>"));
        let loops = model.detected_loops().expect("detected loops");
        assert!(
            loops.iter().any(|l| l.polarity == "balancing"),
            "expected balancing decay loop in {loops:?}"
        );
    }
}
