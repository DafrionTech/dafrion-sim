//! Replaceable System Dynamics engine boundary and Simlin XMILE adapter (ADR-029).
use simlin_engine::common::Ident;
use simlin_engine::db::{LtmOverlay, SimlinDb};
use simlin_engine::queue_compile::compile_sim;
use simlin_engine::{CompiledSimulation, Vm};
use std::collections::{BTreeMap, BTreeSet};
use std::io::BufReader;
use std::sync::Arc;

/// Replaceable system dynamics engine contract. No Simlin types cross this trait boundary.
pub trait SystemDynamicsEngine {
    /// Sorted list of all non-internal model variable names.
    fn variable_names(&self) -> Vec<String>;
    /// Current simulation time in the SD model's units.
    fn current_time(&self) -> f64;
    /// Model integration time step (DT).
    fn dt(&self) -> f64;
    /// Stop time declared by the SD model.
    fn stop_time(&self) -> f64;
    /// Read the current value of a stock, flow, or auxiliary variable.
    fn read(&self, name: &str) -> Result<f64, String>;
    /// Return whether `name` is an overridable constant input variable.
    fn is_overridable(&self, _name: &str) -> bool {
        true
    }
    /// Write an external or ABM-derived input to a constant auxiliary variable.
    fn write_input(&mut self, name: &str, value: f64) -> Result<(), String>;
    /// Apply initial constant overrides (including initial stock parameters) and evaluate `t = start`.
    fn apply_initial_inputs(&mut self, inputs: &BTreeMap<String, f64>) -> Result<(), String> {
        for (k, &v) in inputs {
            self.write_input(k, v)?;
        }
        Ok(())
    }
    /// Advance the SD model to `next_time`, integrating stocks with current inputs.
    fn advance_to(&mut self, next_time: f64) -> Result<(), String>;
    /// Read a deterministic snapshot of the requested variables (or all variables if empty).
    fn snapshot(&self, names: &[String]) -> Result<BTreeMap<String, f64>, String> {
        let mut out = BTreeMap::new();
        let keys: Vec<String> = if names.is_empty() {
            self.variable_names()
        } else {
            names.to_vec()
        };
        for name in keys {
            out.insert(name.clone(), self.read(&name)?);
        }
        Ok(out)
    }
    /// Reset the engine to its initial time (`t = start`) and clear runtime overrides.
    fn reset(&mut self) -> Result<(), String>;
}

/// Simlin XMILE adapter using incremental `Vm` stepping (`run_initials`, `set_value`, `run_until`).
pub struct SimlinAdapter {
    compiled: Arc<CompiledSimulation>,
    vm: Vm,
    offsets: BTreeMap<String, usize>,
    overridable: BTreeSet<String>,
    current_time: f64,
    start_time: f64,
    stop_time: f64,
    dt: f64,
}

impl SimlinAdapter {
    /// Load and compile an XMILE document's `main` model, initializing `t = start`.
    pub fn from_xmile(xmile: &str) -> Result<Self, String> {
        let mut reader = BufReader::new(xmile.as_bytes());
        let datamodel = simlin_engine::open_xmile(&mut reader)
            .map_err(|e| format!("failed to parse XMILE: {e}"))?;
        if datamodel.sim_specs.sim_method != simlin_engine::datamodel::SimMethod::Euler {
            return Err(
                "unsupported XMILE integration method; ADR-029 requires Euler integration".into(),
            );
        }
        let mut db = SimlinDb::default();
        let source = db.sync(&datamodel);
        let build = compile_sim(&mut db, source, &datamodel, "main", LtmOverlay::Off)
            .map_err(|e| format!("failed to compile XMILE model: {e}"))?;
        let compiled = build.compiled;
        let mut vm = Vm::new(compiled.clone())
            .map_err(|e| format!("failed to initialize Simlin VM: {e}"))?;
        let start_time = datamodel.sim_specs.start;
        let stop_time = datamodel.sim_specs.stop;
        let dt = match datamodel.sim_specs.dt {
            simlin_engine::datamodel::Dt::Dt(v) => v,
            simlin_engine::datamodel::Dt::Reciprocal(r) => 1.0 / r,
        };
        if !dt.is_finite() || dt <= 0.0 {
            return Err(format!("invalid XMILE dt: {dt}"));
        }
        vm.run_initials()
            .map_err(|e| format!("failed to evaluate Simlin initials: {e}"))?;

        let mut offsets = BTreeMap::new();
        let mut overridable = BTreeSet::new();
        let mut probe = Vm::new(compiled.clone())
            .map_err(|e| format!("failed to initialize Simlin probe VM: {e}"))?;
        for name in vm.names_as_strs() {
            if !name.starts_with('$')
                && let Some(off) = vm.get_offset(&Ident::new(&name))
            {
                if probe.set_value_by_offset(off, 0.0).is_ok() {
                    overridable.insert(name.clone());
                }
                offsets.insert(name, off);
            }
        }

        Ok(Self {
            compiled,
            vm,
            offsets,
            overridable,
            current_time: start_time,
            start_time,
            stop_time,
            dt,
        })
    }

    /// Return whether `name` is an overridable constant auxiliary in the compiled XMILE model.
    pub fn is_overridable(&self, name: &str) -> bool {
        self.overridable.contains(name)
    }
}

impl SystemDynamicsEngine for SimlinAdapter {
    fn variable_names(&self) -> Vec<String> {
        self.offsets.keys().cloned().collect()
    }

    fn current_time(&self) -> f64 {
        self.current_time
    }

    fn dt(&self) -> f64 {
        self.dt
    }

    fn stop_time(&self) -> f64 {
        self.stop_time
    }

    fn read(&self, name: &str) -> Result<f64, String> {
        let &off = self
            .offsets
            .get(name)
            .ok_or_else(|| format!("unknown SD variable '{name}'"))?;
        let val = self.vm.get_value_now(off);
        if !val.is_finite() {
            return Err(format!("non-finite SD value for '{name}': {val}"));
        }
        Ok(val)
    }

    fn is_overridable(&self, name: &str) -> bool {
        self.overridable.contains(name)
    }

    fn write_input(&mut self, name: &str, value: f64) -> Result<(), String> {
        if !value.is_finite() {
            return Err(format!("cannot write non-finite value {value} to '{name}'"));
        }
        let &off = self
            .offsets
            .get(name)
            .ok_or_else(|| format!("unknown SD input variable '{name}'"))?;
        self.vm
            .set_value_by_offset(off, value)
            .map_err(|e| format!("failed to set SD input '{name}' = {value}: {e}"))
    }

    fn apply_initial_inputs(&mut self, inputs: &BTreeMap<String, f64>) -> Result<(), String> {
        self.vm = Vm::new(self.compiled.clone())
            .map_err(|e| format!("failed to initialize Simlin VM for initial inputs: {e}"))?;
        for (name, &value) in inputs {
            self.write_input(name, value)?;
        }
        self.vm
            .run_initials()
            .map_err(|e| format!("failed to evaluate Simlin initials after overrides: {e}"))?;
        self.current_time = self.start_time;
        Ok(())
    }

    fn advance_to(&mut self, next_time: f64) -> Result<(), String> {
        if !next_time.is_finite() || next_time < self.current_time {
            return Err(format!(
                "invalid SD advance target {next_time} from {}",
                self.current_time
            ));
        }
        if next_time > self.stop_time + 1e-9 {
            return Err(format!(
                "SD target time {next_time} exceeds model stop time {}",
                self.stop_time
            ));
        }
        if (next_time - self.current_time).abs() < 1e-12 {
            return Ok(());
        }
        let delta = next_time - self.current_time;
        if delta < self.dt - 1e-9 {
            return Err(format!(
                "sub-dt SD advance ({delta} < dt {}) is not supported",
                self.dt
            ));
        }
        // `Vm::run_to(end)` integrates every step with `t <= end` to `t + dt`.
        // Using `next_time - 0.5 * dt` centers the threshold between `next_time - dt` and
        // `next_time`, preventing 1-ULP floating-point drift from skipping or double-stepping
        // on non-power-of-two `dt` values (e.g. 0.1, 0.2, 0.3).
        self.vm
            .run_to(next_time - 0.5 * self.dt)
            .map_err(|e| format!("Simlin advance_to({next_time}) failed: {e}"))?;
        self.current_time = next_time;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), String> {
        self.vm = Vm::new(self.compiled.clone())
            .map_err(|e| format!("failed to reset Simlin VM: {e}"))?;
        self.vm
            .run_initials()
            .map_err(|e| format!("failed to re-run Simlin initials: {e}"))?;
        self.current_time = self.start_time;
        Ok(())
    }
}
