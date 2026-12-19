//! Exports deterministic JSON Schema files from `des-ir` into `docs/schema/`.

use std::fs;
use std::path::Path;

fn main() {
    let out_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/schema");
    fs::create_dir_all(&out_dir).expect("create docs/schema");
    fs::write(
        out_dir.join("model-ir.schema.json"),
        des_ir::model_ir_json_schema(),
    )
    .expect("write model-ir.schema.json");
    fs::write(
        out_dir.join("viz-bundle.schema.json"),
        des_ir::viz_bundle_json_schema(),
    )
    .expect("write viz-bundle.schema.json");
    fs::write(
        out_dir.join("conformance-report.schema.json"),
        des_ir::conformance_report_json_schema(),
    )
    .expect("write conformance-report.schema.json");
}
