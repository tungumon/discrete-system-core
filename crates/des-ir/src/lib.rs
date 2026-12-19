//! Language-agnostic ModelIR, Expression AST, KPI snapshots, VizBundle, and JSON Schema contracts.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod availability;
pub mod conformance;
pub mod dependency;
pub mod expr;
pub mod ids;
pub mod kpi;
pub mod model;
pub mod schema;
pub mod takt;
pub mod types;
pub mod verify;
pub mod viz;

pub use availability::*;
pub use conformance::*;
pub use dependency::*;
pub use expr::*;
pub use ids::*;
pub use kpi::*;
pub use model::*;
pub use schema::*;
pub use takt::*;
pub use types::*;
pub use verify::*;
pub use viz::*;
