//! Deterministic JSON Schema export for `ModelIR` and `VizBundle`.

use schemars::schema_for;

use crate::model::ModelIR;
use crate::viz::VizBundle;

/// Returns the canonical pretty-printed JSON Schema for [`ModelIR`].
pub fn model_ir_json_schema() -> String {
    let schema = schema_for!(ModelIR);
    serde_json::to_string_pretty(&schema).expect("serializing ModelIR JSON Schema cannot fail")
}

/// Returns the canonical pretty-printed JSON Schema for [`VizBundle`].
pub fn viz_bundle_json_schema() -> String {
    let schema = schema_for!(VizBundle);
    serde_json::to_string_pretty(&schema).expect("serializing VizBundle JSON Schema cannot fail")
}
