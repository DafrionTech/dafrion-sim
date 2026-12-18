//! Replaceable System Dynamics engine boundary and Simlin XMILE adapter (ADR-029).
use simlin_engine::common::Ident;
use simlin_engine::db::{LtmOverlay, SimlinDb};
use simlin_engine::queue_compile::{SimBuild, compile_sim};
use simlin_engine::{Result as SimlinResult, Vm};
use std::collections::{BTreeMap, BTreeSet};
use std::io::BufReader;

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
    /// The whole build: the compiled simulation and the conveyor and queue plans every VM needs.
    build: SimBuild,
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
        let mut vm = new_vm(&build).map_err(|e| format!("failed to initialize Simlin VM: {e}"))?;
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
        // The probe carries the plans too: with them the VM refuses an override of a slot the
        // conveyor or queue pass writes, so such a slot is not reported as an overridable input.
        let mut probe =
            new_vm(&build).map_err(|e| format!("failed to initialize Simlin probe VM: {e}"))?;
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
            build,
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

/// A fresh VM with the build's conveyor and queue plans attached, as simlin's own `build_vm`
/// does. `Vm::new` alone leaves them out: a conveyor then loads but never discharges, and the
/// override gate admits the slots the conveyor pass writes.
fn new_vm(build: &SimBuild) -> SimlinResult<Vm> {
    let mut vm = Vm::new(build.compiled.clone())?;
    vm.set_conveyor_plans(build.conveyor_plans.clone());
    vm.set_queue_plans(build.queue_plans.clone());
    Ok(vm)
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
        self.vm = new_vm(&self.build)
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
        self.vm = new_vm(&self.build).map_err(|e| format!("failed to reset Simlin VM: {e}"))?;
        self.vm
            .run_initials()
            .map_err(|e| format!("failed to re-run Simlin initials: {e}"))?;
        self.current_time = self.start_time;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One conveyor (`belt`, transit `life` = 3) fed by a single purchase at `t = 1`; `opening` is
    /// the belt's scalar initial content, spread evenly over the transit time.
    const CONVEYOR_XMILE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<xmile version="1.0" xmlns="http://docs.oasis-open.org/xmile/ns/XMILE/v1.0">
  <header>
    <name>conveyor_probe</name>
    <vendor>DigitalRust</vendor>
    <product version="0.1">digitalrust-simulation-hybrid</product>
    <options><uses_conveyor/></options>
  </header>
  <sim_specs method="Euler"><start>0</start><stop>10</stop><dt>1</dt></sim_specs>
  <model name="main">
    <variables>
      <aux name="purchase"><eqn>10</eqn></aux>
      <aux name="life"><eqn>3</eqn></aux>
      <aux name="opening"><eqn>0</eqn></aux>
      <stock name="belt">
        <eqn>opening</eqn>
        <inflow>buy</inflow>
        <outflow>leave</outflow>
        <conveyor><len>life</len></conveyor>
      </stock>
      <flow name="buy"><eqn>IF TIME &gt;= 1 AND TIME &lt; 1 + DT THEN purchase / DT ELSE 0</eqn></flow>
      <flow name="leave"><eqn>0</eqn></flow>
    </variables>
  </model>
</xmile>"#;

    /// `(time, belt, leave)` at every step from the adapter's current time to the stop time.
    fn trace(sd: &mut SimlinAdapter) -> Vec<(f64, f64, f64)> {
        let mut rows = vec![(
            sd.current_time(),
            sd.read("belt").unwrap(),
            sd.read("leave").unwrap(),
        )];
        while sd.current_time() < sd.stop_time() {
            sd.advance_to(sd.current_time() + sd.dt()).unwrap();
            rows.push((
                sd.current_time(),
                sd.read("belt").unwrap(),
                sd.read("leave").unwrap(),
            ));
        }
        rows
    }

    /// The belt's content at each whole time and the largest outflow seen over the run.
    fn belt_and_peak(sd: &mut SimlinAdapter) -> (Vec<f64>, f64) {
        let rows = trace(sd);
        let peak = rows.iter().map(|r| r.2).fold(0.0, f64::max);
        (rows.iter().map(|r| r.1).collect(), peak)
    }

    /// One purchase of 10 at `t = 1` rides the belt for 3 steps and then leaves in full.
    const BASE_BELT: [f64; 11] = [0.0, 0.0, 10.0, 10.0, 10.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

    #[test]
    fn conveyor_discharges() {
        let mut sd = SimlinAdapter::from_xmile(CONVEYOR_XMILE).unwrap();
        let (belt, peak) = belt_and_peak(&mut sd);
        assert_eq!(belt, BASE_BELT);
        assert_eq!(peak, 10.0);
    }

    #[test]
    fn conveyor_discharges_after_reset() {
        let mut sd = SimlinAdapter::from_xmile(CONVEYOR_XMILE).unwrap();
        sd.advance_to(3.0).unwrap();
        sd.reset().unwrap();
        assert_eq!(sd.current_time(), 0.0);
        let (belt, peak) = belt_and_peak(&mut sd);
        assert_eq!(belt, BASE_BELT);
        assert_eq!(peak, 10.0);
    }

    #[test]
    fn conveyor_discharges_after_initial_inputs() {
        let mut sd = SimlinAdapter::from_xmile(CONVEYOR_XMILE).unwrap();
        sd.advance_to(3.0).unwrap();
        // Opening content 6 leaves evenly over the transit time (2 a step); the purchase, now 20,
        // enters at t = 1 and leaves three steps later.
        let inputs = BTreeMap::from([("opening".to_owned(), 6.0), ("purchase".to_owned(), 20.0)]);
        sd.apply_initial_inputs(&inputs).unwrap();
        let (belt, peak) = belt_and_peak(&mut sd);
        assert_eq!(
            belt,
            [6.0, 4.0, 22.0, 20.0, 20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        );
        assert_eq!(peak, 20.0);
        // A later reset drops the overrides and the conveyor still runs.
        sd.reset().unwrap();
        assert_eq!(belt_and_peak(&mut sd).0, BASE_BELT);
    }

    #[test]
    fn probe_does_not_admit_conveyor_slots() {
        let mut sd = SimlinAdapter::from_xmile(CONVEYOR_XMILE).unwrap();
        // The conveyor pass writes the outflow and the stock; neither is an input.
        assert!(!sd.is_overridable("leave"));
        assert!(!sd.is_overridable("belt"));
        assert!(!sd.is_overridable("buy"));
        // Constants stay inputs, including the transit time.
        for name in ["purchase", "life", "opening"] {
            assert!(sd.is_overridable(name), "{name}");
        }
        assert!(sd.write_input("leave", 1.0).is_err());
        assert!(sd.write_input("belt", 1.0).is_err());
    }
}
