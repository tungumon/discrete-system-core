//! Three-stage static and incremental logical validator for `ModelIR`.

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod diagnostic;
mod incremental;
mod stage1;
mod stage2;
mod stage3;

pub use diagnostic::{Diagnostic, DiagnosticCode, Severity, ValidationReport};
pub use incremental::{validate_dynamic_connect, TopologyView};

use des_ir::ModelIR;

/// Runs all three validation stages (structural, semantic, liveness) against `model`
/// and returns all collected diagnostics.
pub fn validate_model(model: &ModelIR) -> ValidationReport {
    let mut report = ValidationReport::new();
    stage1::run_stage1(model, &mut report);
    stage2::run_stage2(model, &mut report);
    stage3::run_stage3(model, &mut report);
    report
}
