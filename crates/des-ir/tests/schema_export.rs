//! JSON Schema export tests for ModelIR (TDD RED step for task 2.3).

use std::path::Path;

use des_ir::{model_ir_json_schema, BlockKind, BlockSpec, EdgeSpec, Expr, ModelIR, PortSpec, SCHEMA_VERSION};

#[test]
fn exported_model_ir_schema_matches_file_and_contains_core_definitions() {
    let schema_json = model_ir_json_schema();
    let parsed: serde_json::Value =
        serde_json::from_str(&schema_json).expect("schema must be valid JSON");

    assert_eq!(parsed.get("title").and_then(|v| v.as_str()), Some("ModelIR"));
    let defs = parsed
        .get("definitions")
        .and_then(|v| v.as_object())
        .expect("schema must include definitions");

    for required_def in ["BlockSpec", "BlockKind", "Expr", "Effect", "CompositeBlueprint", "ScheduleSpec", "FailureModelSpec"] {
        assert!(
            defs.contains_key(required_def),
            "missing definition {required_def} in ModelIR schema"
        );
    }

    let sample = ModelIR {
        schema_version: SCHEMA_VERSION.to_string(),
        name: "schema_sample".to_string(),
        calendar_anchor: None,
        entity_schemas: Default::default(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: Default::default(),
        blocks: vec![
            BlockSpec {
                id: "s".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Item".to_string(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: Some(5),
                    initial_attrs: Default::default(),
                    batch_size: 1,
                },
                ports: vec![PortSpec::output("out")],
                hooks: Default::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "k".to_string(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in")],
                hooks: Default::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
        ],
        edges: vec![EdgeSpec {
            boundary_contract: None,
            from_block: "s".to_string(),
            from_port: "out".to_string(),
            to_block: "k".to_string(),
            to_port: "in".to_string(),
            active: true,
        }],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let sample_val = serde_json::to_value(&sample).expect("serialize sample");
    assert_eq!(sample_val["name"], "schema_sample");

    let schema_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/schema/model-ir.schema.json");
    assert!(
        schema_path.exists(),
        "expected docs/schema/model-ir.schema.json at {}",
        schema_path.display()
    );
    let on_disk = std::fs::read_to_string(&schema_path).expect("read schema file");
    assert_eq!(
        on_disk, schema_json,
        "docs/schema/model-ir.schema.json is out of sync with model_ir_json_schema()"
    );
}
