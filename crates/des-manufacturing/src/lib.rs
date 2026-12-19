//! Canonical composition-only Rust manufacturing blueprints shared across Rust, Python, and MCP.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod assembly;
pub mod buffer;
pub mod parallel;
pub mod quality;
pub mod takt;
pub mod workforce;
pub mod workstation;

pub use assembly::AssemblyStationBuilder;
pub use buffer::BufferBuilder;
pub use parallel::{ParallelLaneSpec, ParallelStationBuilder};
pub use quality::QualityGateBuilder;
pub use takt::{EndOfLineReworkBay, TaktLineBuilder, TaskGraphBuilder};
pub use workforce::ShiftWorkforceBuilder;
pub use workstation::WorkstationBuilder;
