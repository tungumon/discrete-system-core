//! Encapsulated, zero-polling Rust discrete-event simulation engine.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub(crate) mod arena;
pub mod availability;
pub mod clock;
pub mod command;
pub mod compiler;
pub mod entity;
pub mod expr_vm;
pub mod fel;
pub mod observability;
pub mod pool;
pub mod ports;
pub mod reactive;
pub mod rng;
pub mod routing;
mod signal_broker;
pub mod simulation;
pub mod stats;
pub(crate) mod takt;
pub mod variables;
pub mod viz_recorder;

pub use compiler::{ModuleEntry, ModuleTree};
pub use des_ir::{
    AllKpisSnapshot, BlockKpiSnapshot, ModuleKpiSnapshot, PoolKpiSnapshot, TaktLineKpi, TraceEvent,
    TraceEventKind,
};
pub use entity::EntitySnapshot;
pub use observability::{Observability, TraceFilter};
pub use simulation::Simulation;
pub use viz_recorder::VizConfig;
