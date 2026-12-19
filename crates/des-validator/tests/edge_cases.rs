//! Edge-case tests covering remaining diagnostic codes across Stages 1-3 in `des-validator`.

use std::collections::BTreeMap;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CalendarAnchor, CombinerMode, CompositeBlueprint, EdgeSpec,
    Expr, ModelIR, PortSpec, ResourcePoolSpec, ScheduleRule, ScheduleSpec, TickUnit, Value,
    ValueType, VariableSpec, SCHEMA_VERSION,
};
use des_validator::{validate_model, DiagnosticCode};

fn has_code(report: &des_validator::ValidationReport, code: DiagnosticCode) -> bool {
    report.diagnostics.iter().any(|d| d.code == code)
}

#[test]
fn detects_duplicate_ids_unknown_blueprint_and_recursive_blueprint() {
    let mut bps = BTreeMap::new();
    bps.insert(
        "A".into(),
        CompositeBlueprint {
            name: "A".into(),
            domain: None,
            global_imports: vec![],
            pool_imports: vec![],
            variables: vec![],
            pools: vec![],
            schedules: vec![],
            blocks: vec![BlockSpec {
                id: "b".into(),
                kind: BlockKind::Composite { blueprint: "B".into() },
                ports: vec![],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            }],
            edges: vec![],
            external_ports: vec![],
            input_mappings: vec![],
            output_mappings: vec![],
        },
    );
    bps.insert(
        "B".into(),
        CompositeBlueprint {
            name: "B".into(),
            domain: None,
            global_imports: vec![],
            pool_imports: vec![],
            variables: vec![],
            pools: vec![],
            schedules: vec![],
            blocks: vec![BlockSpec {
                id: "a".into(),
                kind: BlockKind::Composite { blueprint: "A".into() },
                ports: vec![],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            }],
            edges: vec![],
            external_ports: vec![],
            input_mappings: vec![],
            output_mappings: vec![],
        },
    );

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "dup_and_rec".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![
            VariableSpec { name: "v".into(), var_type: ValueType::Int, initial: Value::Int(1) },
            VariableSpec { name: "v".into(), var_type: ValueType::Int, initial: Value::Int(2) },
        ],
        pools: vec![
            ResourcePoolSpec { name: "p".into(), capacity: 1, schedule: Some("missing_sched".into()), failures: vec![], transition_policy: Default::default() },
            ResourcePoolSpec { name: "p".into(), capacity: 1, schedule: None, failures: vec![], transition_policy: Default::default() },
        ],
        schedules: vec![],
        blueprints: bps,
        blocks: vec![
            BlockSpec {
                id: "dup".into(),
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
                id: "dup".into(),
                kind: BlockKind::Composite { blueprint: "DoesNotExist".into() },
                ports: vec![],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "rec".into(),
                kind: BlockKind::Composite { blueprint: "A".into() },
                ports: vec![],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
        ],
        edges: vec![],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let report = validate_model(&model);
    assert!(has_code(&report, DiagnosticCode::DuplicateId));
    assert!(has_code(&report, DiagnosticCode::UnknownBlueprint));
    assert!(has_code(&report, DiagnosticCode::RecursiveBlueprint));
    assert!(has_code(&report, DiagnosticCode::UnknownSchedule));
}

#[test]
fn detects_negative_duration_invalid_calendar_and_bad_combiner_recipe() {
    let mut recipe = BTreeMap::new();
    recipe.insert("ghost_port".into(), 0);

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "bad_sem".into(),
        calendar_anchor: Some(CalendarAnchor {
            start_utc: "2026-99-99".into(),
            tick_unit: TickUnit::Minute,
        }),
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![ScheduleSpec {
            id: "s1".into(),
            rules: vec![ScheduleRule::BlackoutDate { date: "bad-date".into() }],
            default_available: true,
        }],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "P".into(),
                    interarrival: Expr::lit_int(-5),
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
                id: "comb".into(),
                kind: BlockKind::Combiner {
                    mode: CombinerMode::Container,
                    recipe,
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
                id: "sink".into(),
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
        ],
        edges: vec![
            EdgeSpec {
                boundary_contract: None,
                from_block: "src".into(),
                from_port: "out".into(),
                to_block: "comb".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "comb".into(),
                from_port: "out".into(),
                to_block: "sink".into(),
                to_port: "in".into(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let report = validate_model(&model);
    assert!(has_code(&report, DiagnosticCode::InvalidCalendarTimestamp));
    assert!(has_code(&report, DiagnosticCode::NegativeDuration));
    assert!(has_code(&report, DiagnosticCode::UnknownPort));
    assert!(has_code(&report, DiagnosticCode::InvalidQuantity));
}
