//! Local execution plans, progress, and immutable provenance receipts.

use crate::{
    ExperimentReport, RecordedIntervention,
    templates::{Artifacts, ExperimentDefinition, ExperimentTemplate, Parameters},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::Instant,
};

pub const RUN_SCHEMA: &str = "digitalrust.experiment-run/1";
pub const SIMLIN_REVISION: &str = "40ae5e95f3b9a421405d26eb3cce257b33c19b4f";

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn artifact_hashes(artifacts: &Artifacts) -> BTreeMap<String, String> {
    artifacts
        .iter()
        .map(|(name, bytes)| (name.clone(), sha256(bytes)))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionState {
    Draft,
    Validated,
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionProvider {
    pub id: String,
    pub version: String,
    pub weight_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeIdentity {
    pub digitalrust_revision: String,
    pub executable_sha256: String,
    pub simlin_revision: String,
    pub decision_providers: Vec<DecisionProvider>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunManifest {
    pub schema_version: String,
    pub batch_id: String,
    pub run_id: String,
    pub definition: ExperimentDefinition,
    pub definition_sha256: String,
    pub runtime: RuntimeIdentity,
    pub interventions: Vec<RecordedIntervention>,
    pub elapsed_ms: u64,
    pub status: ExecutionState,
    pub report_sha256: Option<String>,
    pub failure: Option<String>,
}

impl RunManifest {
    pub fn verify(&self, artifacts: &Artifacts, runtime: &RuntimeIdentity) -> Result<(), String> {
        if self.schema_version != RUN_SCHEMA {
            return Err("unsupported run manifest version".into());
        }
        if self.status != ExecutionState::Completed {
            return Err("only completed runs can be reproduced".into());
        }
        if self.definition.artifact_hashes != artifact_hashes(artifacts) {
            return Err("run artifacts do not match the immutable manifest".into());
        }
        if sha256(&serde_json::to_vec(&self.definition).map_err(|error| error.to_string())?)
            != self.definition_sha256
        {
            return Err("experiment definition does not match the recorded digest".into());
        }
        if &self.runtime != runtime {
            return Err("current engine or provider identity differs from the manifest".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResourceLimits {
    pub max_runs: usize,
    pub max_ticks_per_run: u64,
    pub max_total_ticks: u64,
    pub max_workers: usize,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            max_runs: 64,
            max_ticks_per_run: 1_000,
            max_total_ticks: 16_000,
            max_workers: 2,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SweepValues {
    Discrete { values: Vec<Value> },
    Integers { start: i64, end: i64, step: u64 },
    Decimals { start: f64, end: f64, step: f64 },
}

impl SweepValues {
    fn expand(&self, limit: usize) -> Result<Vec<Value>, String> {
        fn bounded(count: u128, limit: usize) -> Result<usize, String> {
            if count == 0 || count > limit as u128 {
                return Err(format!(
                    "sweep axis must contain between 1 and {limit} values"
                ));
            }
            Ok(count as usize)
        }
        match self {
            Self::Discrete { values } => {
                bounded(values.len() as u128, limit)?;
                Ok(values.clone())
            }
            Self::Integers { start, end, step } => {
                if start > end || *step == 0 {
                    return Err("invalid integer sweep interval".into());
                }
                let distance = i128::from(*end) - i128::from(*start);
                let count = bounded((distance / i128::from(*step) + 1) as u128, limit)?;
                Ok((0..count)
                    .map(|i| {
                        Value::from((i128::from(*start) + i as i128 * i128::from(*step)) as i64)
                    })
                    .collect())
            }
            Self::Decimals { start, end, step } => {
                if ![start, end, step].into_iter().all(|v| v.is_finite())
                    || start > end
                    || *step <= 0.0
                {
                    return Err("invalid decimal sweep interval".into());
                }
                let intervals = (end - start) / step;
                if !intervals.is_finite() || intervals.floor() >= limit as f64 {
                    return Err(format!("sweep axis exceeds {limit} values"));
                }
                let nearest = intervals.round();
                let at_integer =
                    (intervals - nearest).abs() <= 8.0 * f64::EPSILON * intervals.abs().max(1.0);
                let count = bounded(
                    if at_integer {
                        nearest
                    } else {
                        intervals.floor()
                    } as u128
                        + 1,
                    limit,
                )?;
                let results: Vec<_> = (0..count)
                    .map(|i| {
                        if at_integer && i > 0 && i + 1 == count {
                            *end
                        } else {
                            step.mul_add(i as f64, *start)
                        }
                    })
                    .collect();
                if results.windows(2).any(|pair| pair[0] >= pair[1]) {
                    return Err(
                        "decimal sweep step does not change the parameter at this magnitude".into(),
                    );
                }
                Ok(results.into_iter().map(Value::from).collect())
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SweepAxis {
    pub parameter: String,
    pub values: SweepValues,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParameterSweep {
    pub axes: Vec<SweepAxis>,
}

impl ParameterSweep {
    pub fn expand(
        &self,
        base: &Parameters,
        limits: ResourceLimits,
    ) -> Result<Vec<Parameters>, String> {
        if self.axes.is_empty() || limits.max_runs == 0 {
            return Err("sweep needs at least one axis and a positive run limit".into());
        }
        let mut seen = BTreeSet::new();
        let mut total = 1;
        let mut axes = Vec::new();
        for axis in &self.axes {
            if !seen.insert(&axis.parameter) {
                return Err(format!("duplicate sweep parameter '{}'", axis.parameter));
            }
            let values = axis.values.expand(limits.max_runs / total)?;
            total *= values.len();
            axes.push((&axis.parameter, values));
        }
        let mut parameters = vec![base.clone()];
        for (id, values) in axes {
            parameters = parameters
                .into_iter()
                .flat_map(|row| {
                    values.iter().map(move |value| {
                        let mut next = row.clone();
                        next.insert(id.clone(), value.clone());
                        next
                    })
                })
                .collect();
        }
        Ok(parameters)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExecutionMode {
    Single,
    Repeated { seeds: Vec<u64> },
    Sweep { sweep: ParameterSweep },
    Comparative,
}

#[derive(Clone, Debug)]
pub struct ExperimentRun {
    pub definition: ExperimentDefinition,
    pub artifacts: Arc<Artifacts>,
    pub replay: Option<Vec<RecordedIntervention>>,
}

pub fn prepare_runs(
    template: &ExperimentTemplate,
    artifacts: Arc<Artifacts>,
    parameters: &Parameters,
    mode: &ExecutionMode,
    limits: ResourceLimits,
) -> Result<Vec<ExperimentRun>, String> {
    let mut variants = match mode {
        ExecutionMode::Single | ExecutionMode::Repeated { .. } => vec![parameters.clone()],
        ExecutionMode::Sweep { sweep } => sweep.expand(parameters, limits)?,
        ExecutionMode::Comparative => {
            return Err("comparative execution requires multiple resolved definitions".into());
        }
    };
    if let ExecutionMode::Repeated { seeds } = mode {
        if seeds.is_empty()
            || seeds.len() > limits.max_runs
            || seeds.iter().collect::<BTreeSet<_>>().len() != seeds.len()
        {
            return Err("repeat seeds must be distinct, non-empty and within the run limit".into());
        }
        let base = variants.pop().unwrap();
        let mut definition = template.instantiate(&artifacts, &base)?;
        let mut runs = Vec::with_capacity(seeds.len());
        for &seed in seeds {
            definition.config.seed = seed;
            runs.push(ExperimentRun {
                definition: definition.clone(),
                artifacts: Arc::clone(&artifacts),
                replay: None,
            });
        }
        return Ok(runs);
    }
    variants
        .into_iter()
        .map(|values| {
            let definition = template.instantiate(&artifacts, &values)?;
            Ok(ExperimentRun {
                definition,
                artifacts: Arc::clone(&artifacts),
                replay: None,
            })
        })
        .collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunProgress {
    pub id: String,
    pub state: ExecutionState,
    pub tick: u64,
    pub total_ticks: u64,
    pub error: Option<String>,
    pub elapsed_ms: Option<u64>,
}

#[derive(Clone)]
pub struct RunControl(Arc<(Mutex<RunProgress>, Condvar)>);

impl RunControl {
    pub fn progress(&self) -> RunProgress {
        self.0.0.lock().unwrap().clone()
    }

    fn change(&self, from: &[ExecutionState], to: ExecutionState) {
        let mut status = self.0.0.lock().unwrap();
        if from.contains(&status.state) {
            status.state = to;
            self.0.1.notify_all();
        }
    }

    pub fn cancel(&self) {
        self.change(
            &[
                ExecutionState::Queued,
                ExecutionState::Running,
                ExecutionState::Paused,
            ],
            ExecutionState::Cancelled,
        );
    }

    pub fn pause(&self) {
        self.change(&[ExecutionState::Running], ExecutionState::Paused);
    }

    pub fn resume(&self) {
        self.change(&[ExecutionState::Paused], ExecutionState::Running);
    }

    /// Advance reported progress and wait at a safe pause boundary.
    pub fn checkpoint(&self, tick: u64) -> bool {
        let mut status = self.0.0.lock().unwrap();
        status.tick = tick.min(status.total_ticks);
        let status = self
            .0
            .1
            .wait_while(status, |s| s.state == ExecutionState::Paused)
            .unwrap();
        status.state != ExecutionState::Cancelled
    }
}

/// Check the admission envelope before enqueueing or presenting a batch preview.
pub fn validate_batch(
    plans: &[ExperimentRun],
    comparison: bool,
    limits: ResourceLimits,
) -> Result<u64, String> {
    if plans.is_empty() || plans.len() > limits.max_runs || limits.max_workers == 0 {
        return Err("batch exceeds configured run or worker limits".into());
    }
    let mut total = 0u64;
    for plan in plans {
        let config = &plan.definition.config;
        config.validate()?;
        let bindings: crate::BindingSet =
            serde_json::from_slice(crate::templates::artifact(&plan.artifacts, "bindings")?)
                .map_err(|error| format!("invalid batch binding set: {error}"))?;
        if config.sync_interval_ticks != 1
            || bindings
                .bindings
                .iter()
                .any(|binding| binding.sync_every_ticks != 1)
        {
            return Err(
                "batch admission requires one-tick coordinator and binding intervals (ADR-029)"
                    .into(),
            );
        }
        let tick_count = config.duration_ticks;
        total = total
            .checked_add(tick_count)
            .ok_or("total tick count overflow")?;
        if tick_count > limits.max_ticks_per_run || total > limits.max_total_ticks {
            return Err("batch exceeds configured tick limits".into());
        }
    }
    if comparison {
        for other in &plans[1..] {
            crate::analysis::validate_comparison(&plans[0].definition, &other.definition, true)?;
        }
    }
    Ok(total)
}

pub struct ExperimentBatch {
    pub id: String,
    pub runs: Vec<RunControl>,
    workers: Vec<thread::JoinHandle<()>>,
}

pub type RunOutput = Result<Option<ExperimentReport>, String>;

impl ExperimentBatch {
    pub fn start(
        id: String,
        plans: Vec<ExperimentRun>,
        comparison: bool,
        limits: ResourceLimits,
        execute: impl Fn(&ExperimentRun, &RunControl) -> RunOutput + Send + Sync + 'static,
        persist: impl Fn(&str, &ExperimentRun, &RunProgress, RunOutput) -> Result<(), String>
        + Send
        + Sync
        + 'static,
    ) -> Result<Self, String> {
        validate_batch(&plans, comparison, limits)?;

        let runs: Vec<_> = plans
            .iter()
            .enumerate()
            .map(|(index, plan)| {
                RunControl(Arc::new((
                    Mutex::new(RunProgress {
                        id: format!("{id}-{}", index + 1),
                        state: ExecutionState::Queued,
                        tick: 0,
                        total_ticks: plan.definition.config.duration_ticks,
                        error: None,
                        elapsed_ms: None,
                    }),
                    Condvar::new(),
                )))
            })
            .collect();
        let queue = Arc::new(Mutex::new(
            plans
                .into_iter()
                .zip(runs.iter().cloned())
                .collect::<VecDeque<_>>(),
        ));
        let execute = Arc::new(execute);
        let persist = Arc::new(persist);
        let mut workers = Vec::new();
        for _ in 0..limits.max_workers.min(runs.len()) {
            let (queue, execute, persist, id) = (
                Arc::clone(&queue),
                Arc::clone(&execute),
                Arc::clone(&persist),
                id.clone(),
            );
            workers.push(thread::spawn(move || {
                loop {
                    let Some((plan, control)) = queue.lock().unwrap().pop_front() else {
                        break;
                    };
                    let started = Instant::now();
                    control.change(&[ExecutionState::Queued], ExecutionState::Running);
                    let output = if !control.checkpoint(0) {
                        Ok(None)
                    } else {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            execute(&plan, &control)
                        }))
                        .unwrap_or_else(|_| Err("experiment worker panicked".into()))
                    };
                    // Serialize cancel/completion with persistence. Polling sees the terminal state
                    // after the terminal receipt has either been written or failed.
                    let mut state = control.0.0.lock().unwrap();
                    let mut terminal = state.clone();
                    terminal.elapsed_ms =
                        Some(started.elapsed().as_millis().min(u64::MAX as u128) as u64);
                    terminal.state = match (&output, terminal.state) {
                        (_, ExecutionState::Cancelled) | (Ok(None), _) => ExecutionState::Cancelled,
                        (Ok(Some(_)), _) => ExecutionState::Completed,
                        (Err(error), _) => {
                            terminal.error = Some(error.clone());
                            ExecutionState::Failed
                        }
                    };
                    if let Err(error) = persist(&id, &plan, &terminal, output) {
                        terminal.error = Some(format!("terminal receipt failed: {error}"));
                        terminal.state = ExecutionState::Failed;
                    }
                    *state = terminal;
                }
            }));
        }
        Ok(Self { id, runs, workers })
    }

    pub fn wait(mut self) -> Vec<RunProgress> {
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
        self.runs.iter().map(RunControl::progress).collect()
    }
}
