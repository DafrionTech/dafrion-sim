//! krABMaga scheduling adapter; no krABMaga types cross the simulation interface.
use digitalrust_simulation::Engine;
use krabmaga::engine::{
    agent::Agent, fields::sparse_object_grid_2d::SparseGrid2D, location::Int2D, schedule::Schedule,
    state::State,
};
use std::{any::Any, collections::BTreeSet};

#[derive(Clone)]
struct Scheduled(String);
impl Agent for Scheduled {
    fn step(&mut self, state: &mut dyn State) {
        if let Some(state) = state.as_any_mut().downcast_mut::<ScheduledState>()
            && state.active.contains(&self.0)
        {
            state.ready.push(self.0.clone());
        }
    }
    fn is_stopped(&mut self, state: &mut dyn State) -> bool {
        state
            .as_any()
            .downcast_ref::<ScheduledState>()
            .is_none_or(|s| !s.active.contains(&self.0))
    }
}
#[derive(Default)]
struct ScheduledState {
    ready: Vec<String>,
    active: BTreeSet<String>,
}
impl State for ScheduledState {
    fn init(&mut self, _: &mut Schedule) {}
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_state_mut(&mut self) -> &mut dyn State {
        self
    }
    fn as_state(&self) -> &dyn State {
        self
    }
    fn reset(&mut self) {
        self.ready.clear();
    }
    fn update(&mut self, _: u64) {}
}
pub struct Krabmaga {
    schedule: Schedule,
    state: ScheduledState,
    scheduled: BTreeSet<String>,
    grid: Option<SparseGrid2D<usize>>,
    cached_positions: Vec<(String, i32, i32)>,
}
impl Krabmaga {
    pub fn new(mut ids: Vec<String>) -> Self {
        ids.sort();
        ids.dedup();
        let mut schedule = Schedule::new();
        let scheduled: BTreeSet<_> = ids.into_iter().collect();
        for (order, id) in scheduled.iter().enumerate() {
            schedule.schedule_repeating(Box::new(Scheduled(id.clone())), 0.0, order as i32);
        }
        Self {
            schedule,
            state: ScheduledState::default(),
            scheduled,
            grid: None,
            cached_positions: Vec::new(),
        }
    }
}
impl Engine for Krabmaga {
    fn co_located(&mut self, positions: &[(String, i32, i32)], entity: &str) -> Vec<String> {
        let Some((_, x, y)) = positions.iter().find(|(id, _, _)| id == entity) else {
            return Vec::new();
        };
        if self.grid.is_none() || self.cached_positions != positions {
            let max_x = positions
                .iter()
                .map(|(_, px, _)| (*px).unsigned_abs())
                .max()
                .unwrap_or(0)
                .min((i32::MAX - 1) as u32) as i32
                + 1;
            let max_y = positions
                .iter()
                .map(|(_, _, py)| (*py).unsigned_abs())
                .max()
                .unwrap_or(0)
                .min((i32::MAX - 1) as u32) as i32
                + 1;
            let grid = SparseGrid2D::<usize>::new(max_x, max_y);
            for (i, (_, px, py)) in positions.iter().enumerate() {
                grid.set_object_location(i, &Int2D { x: *px, y: *py });
            }
            self.grid = Some(grid);
            self.cached_positions.clear();
            self.cached_positions.extend_from_slice(positions);
        }
        let grid = self
            .grid
            .as_ref()
            .expect("spatial grid was just initialized");
        let mut ids: Vec<String> = grid
            .get_objects_unbuffered(&Int2D { x: *x, y: *y })
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| positions.get(i))
            .map(|(id, _, _)| id.clone())
            .filter(|id| id != entity)
            .collect();
        ids.sort();
        ids
    }
    fn step(&mut self, active: &[String]) -> Vec<String> {
        let desired: BTreeSet<String> = active.iter().cloned().collect();
        if desired.is_empty() && self.scheduled.is_empty() {
            self.schedule.step += 1;
            return Vec::new();
        }
        for id in desired.difference(&self.scheduled) {
            self.schedule.schedule_repeating(
                Box::new(Scheduled(id.clone())),
                self.schedule.step as f32,
                0,
            );
        }
        self.state.active = desired.clone();
        self.schedule.step(&mut self.state);
        self.scheduled = desired;
        let mut ids = std::mem::take(&mut self.state.ready);
        ids.sort();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schedules_lifecycle_and_uses_spatial_index() {
        let mut engine = Krabmaga::new(vec!["a".into()]);
        assert_eq!(engine.step(&["a".into()]), vec!["a"]);
        assert_eq!(engine.step(&["b".into()]), vec!["b"]);
        assert_eq!(engine.step(&["a".into(), "b".into()]), vec!["a", "b"]);
        let positions = vec![("a".into(), 2, 3), ("b".into(), 2, 3), ("c".into(), 4, 3)];
        assert_eq!(engine.co_located(&positions, "a"), vec!["b"]);
        assert!(engine.co_located(&positions, "missing").is_empty());

        // Empty active steps must not panic or fail
        assert!(engine.step(&[]).is_empty());
        assert!(engine.step(&[]).is_empty());

        // Cache invalidates when positions change
        let moved = vec![("a".into(), 4, 3), ("b".into(), 2, 3), ("c".into(), 4, 3)];
        assert_eq!(engine.co_located(&moved, "a"), vec!["c"]);
    }
}
