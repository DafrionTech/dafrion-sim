//! Deterministic hybrid System Dynamics + Agent-Based Simulation coordinator (ADR-029).
use crate::bindings::{BindingDirection, BindingSet};
use crate::experiment::{
    ExperimentConfig, HumanIntervention, InterventionCommand, RecordedIntervention,
};
use crate::metrics::{ExperimentReport, ExperimentSummary, TimeSeriesRecorder, TimeSeriesRow};
use crate::sd::SystemDynamicsEngine;
use digitalrust_simulation::{
    Behaviour, Engine, Event, Lifecycle, Metamodel, Publisher, Rules, Scenario, Simulation, World,
};
use serde_json::json;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Scalar measurement or committed event signal extracted from ABM for SD aggregation.
#[derive(Clone, Debug, PartialEq)]
pub struct AbmSignal {
    pub key: String,
    pub value: f64,
    pub entity_id: Option<String>,
}

/// Domain-owned bridge connecting a specific ABM domain to the generic hybrid coordinator.
/// Keeps `digitalrust-simulation-hybrid` completely independent of GroundSim or Dafrion types.
pub trait HybridDomainBridge {
    /// Expose current (authoritative) and delayed (observed) SD variables to the ABM world.
    fn expose_sd_state(
        &mut self,
        world: &mut World,
        sd_state: &BTreeMap<String, f64>,
        delayed_sd_state: &BTreeMap<String, f64>,
    );

    /// Extract committed resource withdrawals, service completions, new requests, and aggregate
    /// participant conditions from the ABM world and committed tick events.
    fn collect_abm_signals(&mut self, world: &World, events: &[Event]) -> Vec<AbmSignal>;

    /// Collect domain-specific ABM metrics for time-series recording (independent of game score).
    fn collect_abm_metrics(&self, world: &World) -> BTreeMap<String, f64>;
}

/// Per-cycle stock reservation guard ensuring concurrent ABM requests cannot withdraw more
/// than the available SD stock.
#[derive(Clone, Debug, Default)]
pub struct StockReservationLedger {
    available: BTreeMap<String, f64>,
    reserved: BTreeMap<String, f64>,
}

impl StockReservationLedger {
    pub fn reset_from_snapshot(&mut self, sd_state: &BTreeMap<String, f64>) {
        self.available = sd_state.clone();
        self.reserved.clear();
    }

    /// Reserve up to `requested` units from `stock`, returning the granted non-negative amount.
    pub fn reserve(&mut self, stock: &str, requested: f64) -> f64 {
        if !requested.is_finite() || requested <= 0.0 {
            return 0.0;
        }
        let avail = self.available.get(stock).copied().unwrap_or(0.0).max(0.0);
        let already = self.reserved.get(stock).copied().unwrap_or(0.0);
        let remaining = (avail - already).max(0.0);
        let granted = requested.min(remaining);
        *self.reserved.entry(stock.to_owned()).or_insert(0.0) += granted;
        granted
    }

    pub fn remaining(&self, stock: &str) -> f64 {
        let avail = self.available.get(stock).copied().unwrap_or(0.0).max(0.0);
        let already = self.reserved.get(stock).copied().unwrap_or(0.0);
        (avail - already).max(0.0)
    }
}

struct TapInner<P> {
    publisher: P,
    captured: Vec<Event>,
    last_sequence: u64,
}

/// Shared publisher wrapper that taps committed ABM events while forwarding all events
/// to the consumer's `Publisher` (e.g., Fabric or console).
pub struct EventTapPublisher<P>(Arc<Mutex<TapInner<P>>>);

impl<P> Clone for EventTapPublisher<P> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<P: Publisher> EventTapPublisher<P> {
    pub fn new(publisher: P) -> Self {
        Self(Arc::new(Mutex::new(TapInner {
            publisher,
            captured: Vec::new(),
            last_sequence: 0,
        })))
    }

    fn drain_captured(&self) -> Vec<Event> {
        let mut guard = self.0.lock().expect("tap lock poisoned");
        std::mem::take(&mut guard.captured)
    }

    fn publish_hybrid(
        &self,
        simulation_id: &str,
        simulation_time_ms: u64,
        event_type: &str,
        entity_id: Option<String>,
        payload: serde_json::Value,
    ) -> Result<(), String> {
        let mut guard = self.0.lock().expect("tap lock poisoned");
        guard.last_sequence += 1;
        let event = Event {
            simulation_id: simulation_id.to_owned(),
            entity_id,
            event_type: event_type.to_owned(),
            simulation_time_ms,
            sequence: guard.last_sequence,
            synthetic_exercise: true,
            payload,
        };
        guard.publisher.publish(&event)
    }
}

impl<P: Publisher> Publisher for EventTapPublisher<P> {
    fn publish(&mut self, event: &Event) -> Result<(), String> {
        let mut guard = self.0.lock().expect("tap lock poisoned");
        let mut adjusted = event.clone();
        guard.last_sequence = guard.last_sequence.max(adjusted.sequence) + 1;
        adjusted.sequence = guard.last_sequence;
        guard.publisher.publish(&adjusted)?;
        guard.captured.push(adjusted);
        Ok(())
    }
}

/// Deterministic hybrid coordinator coupling a `SystemDynamicsEngine` with `digitalrust-simulation`.
pub struct HybridCoordinator<S, E, B, R, P, D>
where
    S: SystemDynamicsEngine,
    E: Engine,
    B: Behaviour,
    R: Rules,
    P: Publisher,
    D: HybridDomainBridge,
{
    pub simulation: Simulation<E, B, R, EventTapPublisher<P>>,
    pub sd: S,
    pub bindings: BindingSet,
    pub config: ExperimentConfig,
    pub bridge: D,
    pub recorder: TimeSeriesRecorder,
    tap: EventTapPublisher<P>,
    simulation_id: String,
    tick_ms: u64,
    pending_interventions: VecDeque<HumanIntervention>,
    delay_buffer: VecDeque<BTreeMap<String, f64>>,
    current_info_delay: u64,
    non_negative_stocks: Vec<String>,
    ledger: StockReservationLedger,
    active_disruptions: BTreeMap<String, bool>,
}

impl<S, E, B, R, P, D> HybridCoordinator<S, E, B, R, P, D>
where
    S: SystemDynamicsEngine,
    E: Engine,
    B: Behaviour,
    R: Rules,
    P: Publisher,
    D: HybridDomainBridge,
{
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        model: &Metamodel,
        scenario: Scenario,
        engine: E,
        behaviour: B,
        rules: R,
        publisher: P,
        mut sd: S,
        bindings: BindingSet,
        config: ExperimentConfig,
        bridge: D,
        non_negative_stocks: Vec<String>,
    ) -> Result<Self, String> {
        config.validate()?;
        let sd_vars = sd.variable_names();
        bindings.validate(&sd_vars)?;

        if !config.initial_inputs.is_empty() {
            sd.apply_initial_inputs(&config.initial_inputs)?;
        }

        let simulation_id = scenario.id.clone();
        let tick_ms = scenario.tick_ms;
        let tap = EventTapPublisher::new(publisher);
        let simulation = Simulation::new(model, scenario, engine, behaviour, rules, tap.clone())?;

        let mut pending_interventions = VecDeque::new();
        let mut scheduled = config.scheduled_interventions.clone();
        scheduled.sort_by_key(|i| i.tick);
        for item in scheduled {
            pending_interventions.push_back(item);
        }

        let current_info_delay = config.information_delay_ticks;

        Ok(Self {
            simulation,
            sd,
            bindings,
            config,
            bridge,
            recorder: TimeSeriesRecorder::new(),
            tap,
            simulation_id,
            tick_ms,
            pending_interventions,
            delay_buffer: VecDeque::new(),
            current_info_delay,
            non_negative_stocks,
            ledger: StockReservationLedger::default(),
            active_disruptions: BTreeMap::new(),
        })
    }

    /// Enqueue a live human exercise-director intervention to be validated and applied.
    pub fn enqueue_intervention(&mut self, intervention: HumanIntervention) {
        self.pending_interventions.push_back(intervention);
    }

    /// Start the coupled simulation and record the initial `t = 0` snapshot.
    pub fn start(&mut self) -> Result<(), String> {
        self.simulation.start()?;
        let _ = self.tap.drain_captured();
        let initial_sd = self.sd.snapshot(&self.config.monitored_variables)?;
        self.delay_buffer.clear();
        self.delay_buffer.push_back(initial_sd.clone());
        let abm_metrics = self.bridge.collect_abm_metrics(&self.simulation.world);
        self.recorder.record(TimeSeriesRow {
            tick: 0,
            simulation_time_ms: 0,
            sd_time: self.sd.current_time(),
            sd_values: initial_sd.clone(),
            abm_metrics: abm_metrics.clone(),
            interventions_at_tick: 0,
        });
        self.tap.publish_hybrid(
            &self.simulation_id,
            0,
            "hybrid.sd_snapshot",
            None,
            json!({
                "tick": 0,
                "sd_time": self.sd.current_time(),
                "sd_values": initial_sd,
                "abm_metrics": abm_metrics,
            }),
        )?;
        Ok(())
    }

    pub fn lifecycle(&self) -> Lifecycle {
        self.simulation.lifecycle.clone()
    }

    /// Execute one deterministic synchronization cycle (Section 9).
    pub fn step(&mut self) -> Result<(), String> {
        let next_tick = self.simulation.world.tick + 1;
        let sim_time_ms = next_tick * self.tick_ms;

        // 0. Process due human interventions (even if paused, so Resume/Stop work).
        let interventions_at_tick = self.process_interventions(next_tick, sim_time_ms)?;
        if self.simulation.lifecycle != Lifecycle::Running {
            return Ok(());
        }

        // Apply scheduled external disruptions.
        self.apply_disruptions(next_tick, sim_time_ms)?;

        // 1. Read current SD state and update delayed observation buffer.
        let full_sd_state = self.sd.snapshot(&[])?;
        self.delay_buffer.push_back(full_sd_state.clone());
        let max_buf = (self.current_info_delay as usize) + 1;
        while self.delay_buffer.len() > max_buf {
            self.delay_buffer.pop_front();
        }
        let delayed_sd_state = self
            .delay_buffer
            .front()
            .cloned()
            .unwrap_or_else(|| full_sd_state.clone());

        // Reset per-cycle reservation ledger from authoritative SD state.
        self.ledger.reset_from_snapshot(&full_sd_state);

        // 2. Expose SD variables (authoritative + delayed) to the ABM.
        let mut exposed_sd = BTreeMap::new();
        let mut exposed_delayed = BTreeMap::new();
        for b in &self.bindings.bindings {
            if b.direction == BindingDirection::SdToAbm
                && next_tick.is_multiple_of(b.sync_every_ticks)
            {
                if let Some(&v) = full_sd_state.get(&b.source) {
                    exposed_sd.insert(b.target.clone(), v);
                }
                if let Some(&v) = delayed_sd_state.get(&b.source) {
                    exposed_delayed.insert(b.target.clone(), v);
                }
            }
        }
        self.bridge
            .expose_sd_state(&mut self.simulation.world, &exposed_sd, &exposed_delayed);

        // 3. Execute and validate agent actions in ABM.
        self.simulation.tick()?;

        // 4. Collect committed events and extract ABM signals.
        let committed_events = self.tap.drain_captured();
        let signals = self
            .bridge
            .collect_abm_signals(&self.simulation.world, &committed_events);

        // 5. Aggregate signals into SD inputs using external bindings and overdraft protection.
        let mut grouped: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for sig in signals {
            if sig.value.is_finite() {
                grouped.entry(sig.key).or_default().push(sig.value);
            }
        }

        for b in &self.bindings.bindings {
            if b.direction == BindingDirection::AbmToSd
                && next_tick.is_multiple_of(b.sync_every_ticks)
            {
                let raw = grouped
                    .get(&b.source)
                    .map(|vals| b.aggregation.aggregate(vals))
                    .unwrap_or(0.0);
                let safe_val = if let Some(stock) = &b.guarded_stock {
                    self.ledger.reserve(stock, raw)
                } else {
                    raw
                };
                self.sd.write_input(&b.target, safe_val)?;
            }
        }

        // 6. Advance SD model to next synchronization boundary.
        if next_tick.is_multiple_of(self.config.sync_interval_ticks) {
            let next_sd_time = self.sd.current_time()
                + (self.config.sync_interval_ticks as f64) * self.sd.dt();
            self.sd.advance_to(next_sd_time)?;
        }

        // 7. Validate resource consistency (non-negativity & finiteness).
        for stock in &self.non_negative_stocks {
            let val = self.sd.read(stock)?;
            if val < -1e-6 {
                self.recorder.record_conservation_violation();
                return Err(format!(
                    "resource consistency violation: stock '{stock}' became negative ({val}) at tick {next_tick}"
                ));
            }
        }

        // 8. Record time-series measurements and publish resulting state.
        let monitored = self.sd.snapshot(&self.config.monitored_variables)?;
        let abm_metrics = self.bridge.collect_abm_metrics(&self.simulation.world);
        self.recorder.record(TimeSeriesRow {
            tick: next_tick,
            simulation_time_ms: sim_time_ms,
            sd_time: self.sd.current_time(),
            sd_values: monitored.clone(),
            abm_metrics: abm_metrics.clone(),
            interventions_at_tick,
        });

        self.tap.publish_hybrid(
            &self.simulation_id,
            sim_time_ms,
            "hybrid.sd_snapshot",
            None,
            json!({
                "tick": next_tick,
                "sd_time": self.sd.current_time(),
                "sd_values": monitored,
                "delayed_observation_ticks": self.current_info_delay,
                "abm_metrics": abm_metrics,
            }),
        )?;

        Ok(())
    }

    fn apply_disruptions(&mut self, tick: u64, sim_time_ms: u64) -> Result<(), String> {
        let disruptions = self.config.disruptions.clone();
        for d in &disruptions {
            let should_be_active = tick >= d.start_tick && tick <= d.end_tick;
            let was_active = self.active_disruptions.get(&d.id).copied().unwrap_or(false);
            if should_be_active != was_active {
                let val = if should_be_active {
                    d.override_value
                } else {
                    d.restore_value
                };
                self.sd.write_input(&d.target_variable, val)?;
                self.active_disruptions
                    .insert(d.id.clone(), should_be_active);
                self.tap.publish_hybrid(
                    &self.simulation_id,
                    sim_time_ms,
                    "hybrid.disruption",
                    None,
                    json!({
                        "disruption_id": d.id,
                        "target_variable": d.target_variable,
                        "active": should_be_active,
                        "value": val,
                        "description": d.description,
                    }),
                )?;
            }
        }
        Ok(())
    }

    fn process_interventions(&mut self, tick: u64, sim_time_ms: u64) -> Result<usize, String> {
        let mut count = 0usize;
        let mut deferred = VecDeque::new();
        while let Some(item) = self.pending_interventions.pop_front() {
            if item.tick > tick {
                deferred.push_back(item);
                continue;
            }
            let outcome = self.apply_single_intervention(&item);
            let (accepted, reason) = match outcome {
                Ok(()) => {
                    count += 1;
                    (true, None)
                }
                Err(err) => (false, Some(err)),
            };
            let recorded = RecordedIntervention {
                id: item.id,
                tick,
                simulation_time_ms: sim_time_ms,
                actor: item.actor,
                command: item.command,
                note: item.note,
                accepted,
                reason,
            };
            self.recorder.record_intervention(recorded.clone());
            self.tap.publish_hybrid(
                &self.simulation_id,
                sim_time_ms,
                "hybrid.intervention",
                None,
                serde_json::to_value(&recorded).map_err(|e| e.to_string())?,
            )?;
        }
        self.pending_interventions = deferred;
        Ok(count)
    }

    fn apply_single_intervention(&mut self, item: &HumanIntervention) -> Result<(), String> {
        if item.actor.is_empty() {
            return Err("intervention actor must not be empty".into());
        }
        match &item.command {
            InterventionCommand::Pause => self.simulation.pause(),
            InterventionCommand::Resume => self.simulation.resume(),
            InterventionCommand::Stop => self.simulation.stop(),
            InterventionCommand::SetInput { variable, value } => {
                if !value.is_finite() || *value < 0.0 {
                    return Err(format!(
                        "intervention value for '{variable}' must be finite and non-negative"
                    ));
                }
                self.sd.write_input(variable, *value)
            }
            InterventionCommand::SetDisruption {
                variable,
                active,
                override_value,
                restore_value,
            } => {
                let target = if *active {
                    *override_value
                } else {
                    *restore_value
                };
                self.sd.write_input(variable, target)
            }
            InterventionCommand::SetInformationDelay { ticks } => {
                self.current_info_delay = *ticks;
                Ok(())
            }
        }
    }

    /// Run all configured ticks in accelerated (as-fast-as-possible) mode.
    pub fn run_accelerated(&mut self) -> Result<ExperimentSummary, String> {
        if self.simulation.lifecycle == Lifecycle::Ready {
            self.start()?;
        }
        for _ in 0..self.config.duration_ticks {
            if self.simulation.lifecycle == Lifecycle::Stopped {
                break;
            }
            self.step()?;
        }
        if self.simulation.lifecycle != Lifecycle::Stopped {
            self.simulation.stop()?;
        }
        Ok(self.summary())
    }

    /// Run all configured ticks paced by `tick_interval` (real-time mode).
    pub fn run_realtime(&mut self, tick_interval: Duration) -> Result<ExperimentSummary, String> {
        if self.simulation.lifecycle == Lifecycle::Ready {
            self.start()?;
        }
        let mut next_deadline = Instant::now() + tick_interval;
        for _ in 0..self.config.duration_ticks {
            if self.simulation.lifecycle == Lifecycle::Stopped {
                break;
            }
            let now = Instant::now();
            if now < next_deadline {
                thread::sleep(next_deadline - now);
            }
            self.step()?;
            next_deadline += tick_interval;
        }
        if self.simulation.lifecycle != Lifecycle::Stopped {
            self.simulation.stop()?;
        }
        Ok(self.summary())
    }

    pub fn summary(&self) -> ExperimentSummary {
        self.recorder.summary(
            &self.config.id,
            self.config.seed,
            &self.config.shortage_thresholds,
        )
    }

    pub fn report(&self) -> ExperimentReport {
        self.recorder.report(
            &self.config.id,
            self.config.seed,
            &self.config.shortage_thresholds,
        )
    }

    pub fn current_info_delay(&self) -> u64 {
        self.current_info_delay
    }
}
