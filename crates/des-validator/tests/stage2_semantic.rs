//! Stage 2 semantic validation tests (TDD RED step for task 3.2).

use std::collections::BTreeMap;

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CalendarAnchor, CompositeBlueprint, EdgeSpec,
    EntitySchema, Expr, ModelIR, PortMapping, PortSpec, ResourcePoolSpec, TickUnit, Value,
    ValueType, VarScope, VariableSpec, SCHEMA_VERSION,
};
use des_validator::{validate_model, DiagnosticCode, Severity};

fn base_model(name: &str) -> ModelIR {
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
fn rejects_undeclared_global_variable_import_in_composite() {
    let mut model = base_model("bad_global_import");
    model.variables.push(VariableSpec {
        name: "factory_mode".to_string(),
        var_type: ValueType::Bool,
        initial: Value::Bool(true),
    });

    model.blueprints.insert(
        "CellA".to_string(),
        CompositeBlueprint {
            name: "CellA".to_string(),
            domain: None,
            global_imports: vec![], // intentionally missing "factory_mode"
            pool_imports: vec![],
            variables: vec![],
            pools: vec![],
            schedules: vec![],
            blocks: vec![BlockSpec {
                id: "q".to_string(),
                kind: BlockKind::Queue {
                    capacity: Some(5),
                    discipline: Default::default(),
                    timeout: None,
                },
                ports: vec![
                    PortSpec::input("in").with_guard(Expr::var(VarScope::Global, "factory_mode")),
                    PortSpec::output("out"),
                ],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            }],
            edges: vec![],
            external_ports: vec![PortSpec::input("in"), PortSpec::output("out")],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![PortMapping {
                external_port: "out".to_string(),
                internal_block: "q".to_string(),
                internal_port: "out".to_string(),
            }],
        },
    );

    model.blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "P".to_string(),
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
            id: "cell_a".to_string(),
            kind: BlockKind::Composite {
                blueprint: "CellA".to_string(),
            },
            ports: vec![PortSpec::input("in"), PortSpec::output("out")],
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
            to_block: "cell_a".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "cell_a".to_string(),
            from_port: "out".to_string(),
            to_block: "sink".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
    ];

    let report = validate_model(&model);
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::UndeclaredGlobalImport && d.message.contains("factory_mode")));

    // Now declare the import — validation must pass!
    model.blueprints.get_mut("CellA").unwrap().global_imports.push("factory_mode".to_string());
    let report_ok = validate_model(&model);
    assert!(report_ok.is_valid(), "unexpected errors: {:?}", report_ok.diagnostics);
}

#[test]
fn rejects_expression_type_errors_entity_mismatch_and_bad_quantities() {
    let mut model = base_model("semantic_errors");
    model.calendar_anchor = Some(CalendarAnchor {
        start_utc: "not-a-date".to_string(),
        tick_unit: TickUnit::Millisecond,
    });
    model.entity_schemas.insert(
        "Wheel".to_string(),
        EntitySchema {
            name: "Wheel".to_string(),
            attributes: BTreeMap::new(),
        },
    );
    model.entity_schemas.insert(
        "Frame".to_string(),
        EntitySchema {
            name: "Frame".to_string(),
            attributes: BTreeMap::new(),
        },
    );
    model.variables.push(VariableSpec {
        name: "count".to_string(),
        var_type: ValueType::Int,
        initial: Value::Int(0),
    });

    model.blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "Wheel".to_string(),
                interarrival: Expr::lit_int(-5),
                max_entities: Some(1),
                initial_attrs: BTreeMap::new(),
                batch_size: 0,
            },
            ports: vec![PortSpec::output("out").with_entity_type("Wheel")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
        BlockSpec {
            id: "proc".to_string(),
            kind: BlockKind::Processor {
                capacity: 0,
                duration: Expr::binary(BinaryOp::Add, Expr::lit_int(1), Expr::lit_bool(true)),
                schedule: Some("missing_sched".to_string()),
                failures: vec![],
                interrupt_policy: Default::default(),
            },
            ports: vec![
                PortSpec::input("in").with_entity_type("Frame").with_guard(Expr::var(VarScope::Local, "count")),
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
            to_block: "proc".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "proc".to_string(),
            from_port: "out".to_string(),
            to_block: "sink".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
    ];

    let report = validate_model(&model);
    let codes: Vec<DiagnosticCode> = report.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&DiagnosticCode::InvalidCalendarTimestamp), "{codes:?}");
    assert!(codes.contains(&DiagnosticCode::NegativeDuration), "{codes:?}");
    assert!(codes.contains(&DiagnosticCode::InvalidQuantity), "{codes:?}");
    assert!(codes.contains(&DiagnosticCode::EntitySchemaMismatch), "{codes:?}");
    assert!(codes.contains(&DiagnosticCode::ExpressionTypeError), "{codes:?}");
    assert!(codes.contains(&DiagnosticCode::UnknownSchedule), "{codes:?}");
}

#[test]
fn flags_unbalanced_seize_without_reachable_release() {
    let mut model = base_model("resource_leak");
    model.pools.push(ResourcePoolSpec {
        name: "operator".to_string(),
        capacity: 2,
        schedule: None,
        failures: vec![],
        transition_policy: Default::default(),
    });
    model.blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "P".to_string(),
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
            id: "sz".to_string(),
            kind: BlockKind::Seize {
                pool: "operator".to_string(),
                units: 1,
                priority: 1,
            },
            ports: vec![PortSpec::input("in"), PortSpec::output("out")],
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
            to_block: "sz".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "sz".to_string(),
            from_port: "out".to_string(),
            to_block: "sink".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
    ];

    let report = validate_model(&model);
    assert!(
        report.diagnostics.iter().any(|d| d.code == DiagnosticCode::UnbalancedSeizeRelease && d.severity == Severity::Warning),
        "expected UnbalancedSeizeRelease warning: {:?}",
        report.diagnostics
    );
}
