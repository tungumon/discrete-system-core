//! Stage 1 structural validation tests (TDD RED step for task 3.1).

use std::collections::BTreeMap;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CombinerMode, CompositeBlueprint, EdgeSpec, Expr, ModelIR,
    PortMapping, PortSpec, SCHEMA_VERSION,
};
use des_validator::{validate_model, DiagnosticCode, Severity};

fn empty_model(name: &str) -> ModelIR {
    ModelIR {
        schema_version: SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![],
        edges: vec![],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn rejects_dangling_required_combiner_input_with_actionable_diagnostic() {
    let mut model = empty_model("dangling_combiner");
    let mut recipe = BTreeMap::new();
    recipe.insert("in_a".to_string(), 1);
    recipe.insert("in_b".to_string(), 1);

    model.blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "A".to_string(),
                interarrival: Expr::lit_duration(10),
                max_entities: Some(1),
                initial_attrs: BTreeMap::new(),
                batch_size: 1,
            },
            ports: vec![PortSpec::output("out")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
        BlockSpec {
            id: "comb".to_string(),
            kind: BlockKind::Combiner {
                mode: CombinerMode::Container,
                recipe,
            },
            ports: vec![
                PortSpec::input("in_a"),
                PortSpec::input("in_b"),
                PortSpec::output("out"),
            ],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
        BlockSpec {
            id: "sink".to_string(),
            kind: BlockKind::Sink,
            ports: vec![PortSpec::input("in")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
    ];
    model.edges = vec![
        EdgeSpec {
            boundary_contract: None,
            from_block: "src".to_string(),
            from_port: "out".to_string(),
            to_block: "comb".to_string(),
            to_port: "in_a".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "comb".to_string(),
            from_port: "out".to_string(),
            to_block: "sink".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
    ];

    let report = validate_model(&model);
    assert!(!report.is_valid());
    let d = report
        .diagnostics
        .iter()
        .find(|d| d.code == DiagnosticCode::DanglingRequiredPort)
        .expect("expected DanglingRequiredPort");
    assert_eq!(d.severity, Severity::Error);
    assert!(d.path.contains("comb"));
    assert!(d.path.contains("in_b"));
    assert!(!d.hint.is_empty());
}

#[test]
fn reports_multiple_structural_errors_together() {
    let mut model = empty_model("multi_errors");
    model.blocks = vec![
        BlockSpec {
            id: "dup".to_string(),
            kind: BlockKind::Sink,
            ports: vec![PortSpec::input("in")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
        BlockSpec {
            id: "dup".to_string(),
            kind: BlockKind::Sink,
            ports: vec![PortSpec::input("in")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
    ];
    model.edges = vec![EdgeSpec {
        boundary_contract: None,
        from_block: "dup".to_string(),
        from_port: "in".to_string(),
        to_block: "missing".to_string(),
        to_port: "in".to_string(),
        active: true,
    }];

    let report = validate_model(&model);
    assert!(!report.is_valid());
    assert!(report.error_count() >= 2, "must return all errors together: {:?}", report.diagnostics);
}

#[test]
fn rejects_wrong_edge_direction_and_invalid_blueprint_mapping() {
    let mut model = empty_model("bad_dir_and_bp");
    model.blueprints.insert(
        "BadBp".to_string(),
        CompositeBlueprint {
            name: "BadBp".to_string(),
            domain: None,
            global_imports: vec![],
            pool_imports: vec![],
            variables: vec![],
            pools: vec![],
            schedules: vec![],
            blocks: vec![],
            edges: vec![],
            external_ports: vec![PortSpec::input("in")],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "ghost".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![],
        },
    );
    model.blocks = vec![
        BlockSpec {
            id: "a".to_string(),
            kind: BlockKind::Sink,
            ports: vec![PortSpec::input("in")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
        BlockSpec {
            id: "b".to_string(),
            kind: BlockKind::Sink,
            ports: vec![PortSpec::input("in")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
    ];
    model.edges = vec![EdgeSpec {
        boundary_contract: None,
        from_block: "a".to_string(),
        from_port: "in".to_string(),
        to_block: "b".to_string(),
        to_port: "in".to_string(),
        active: true,
    }];

    let report = validate_model(&model);
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::InvalidPortDirection));
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::InvalidPortMapping));
}

#[test]
fn warns_on_unreachable_and_dead_end_blocks() {
    let mut model = empty_model("unreachable_and_dead_end");
    model.blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "P".to_string(),
                interarrival: Expr::lit_duration(10),
                max_entities: None,
                initial_attrs: BTreeMap::new(),
                batch_size: 1,
            },
            ports: vec![PortSpec::output("out")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
        BlockSpec {
            id: "q_dead".to_string(),
            kind: BlockKind::Queue {
                capacity: None,
                discipline: Default::default(),
                timeout: None,
            },
            ports: vec![PortSpec::input("in"), PortSpec::output("out").with_required(false)],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
        BlockSpec {
            id: "orphan".to_string(),
            kind: BlockKind::Sink,
            ports: vec![PortSpec::input("in").with_required(false)],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
    ];
    model.edges = vec![EdgeSpec {
        boundary_contract: None,
        from_block: "src".to_string(),
        from_port: "out".to_string(),
        to_block: "q_dead".to_string(),
        to_port: "in".to_string(),
        active: true,
    }];

    let report = validate_model(&model);
    assert!(report.is_valid(), "warnings must not fail validation: {:?}", report.diagnostics);
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::UnreachableBlock && d.severity == Severity::Warning));
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::DeadEndPath && d.severity == Severity::Warning));
}
