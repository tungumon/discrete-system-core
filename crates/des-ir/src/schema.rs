//! Deterministic JSON Schema export for `ModelIR`, `VizBundle`, and `RequirementsSpec`.

use schemars::schema_for;

use crate::model::ModelIR;
use crate::verify::RequirementsSpec;
use crate::viz::VizBundle;

/// Returns the canonical pretty-printed JSON Schema for the conformance report.
pub fn conformance_report_json_schema() -> String {
    let schema = schema_for!(crate::ConformanceReport);
    serde_json::to_string_pretty(&schema).unwrap_or_else(|_| "{}".to_string())
}

/// Returns the canonical pretty-printed JSON Schema for [`ModelIR`].
pub fn model_ir_json_schema() -> String {
    let schema = schema_for!(ModelIR);
    serde_json::to_string_pretty(&schema).unwrap_or_else(|_| "{}".to_string())
}

/// Returns the canonical pretty-printed JSON Schema for [`VizBundle`].
pub fn viz_bundle_json_schema() -> String {
    let schema = schema_for!(VizBundle);
    serde_json::to_string_pretty(&schema).unwrap_or_else(|_| "{}".to_string())
}

/// Returns the canonical pretty-printed JSON Schema for [`RequirementsSpec`].
pub fn requirements_spec_json_schema() -> String {
    let schema = schema_for!(RequirementsSpec);
    serde_json::to_string_pretty(&schema).unwrap_or_else(|_| "{}".to_string())
}
