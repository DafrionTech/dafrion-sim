//! Domain-independent System Dynamics engine boundary and Simlin adapter (ADR-029, ADR-032).
//!
//! No `simlin-engine` types cross this crate's public API.

pub mod batch;
pub mod stepwise;

pub use batch::{
    BatchModel, BatchRun, BatchRunner, CausalEdge, FeedbackLoopInfo, IntegrationMethod,
    SimSpecsInfo,
};
pub use stepwise::{SimlinAdapter, SystemDynamicsEngine};
