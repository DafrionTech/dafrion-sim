//! Re-export of the shared System Dynamics engine boundary and Simlin adapter (ADR-032).

pub use digitalrust_simulation_sd::{
    BatchModel, BatchRun, BatchRunner, CausalEdge, FeedbackLoopInfo, IntegrationMethod,
    SimSpecsInfo, SimlinAdapter, SystemDynamicsEngine,
};
