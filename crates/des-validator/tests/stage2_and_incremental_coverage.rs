//! Comprehensive Stage 2 semantic and incremental dynamic validation coverage tests.

use std::collections::BTreeMap;

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, BlockStateKind, CombinerMode, CompositeBlueprint,
    ConditionalRoute, DisassembleOutput, Effect, Expr, FailureModelSpec, FailureTrigger, ModelIR,
    PortDirection, PortSpec, ResourcePoolSpec, RoutingPolicy, ScheduleRule, ScheduleSpec,
    SplitterMode, UnaryOp, Value, ValueType, VarScope, VariableSpec, Weekday, SCHEMA_VERSION,
};
use des_validator::{validate_dynamic_connect, validate_model, DiagnosticCode, TopologyView};

fn has_code(report: &des_validator::ValidationReport, code: DiagnosticCode) -> bool {
    report.diagnostics.iter().any(|d| d.code == code)
}

#[test]
fn stage2_covers_variables_pools_schedules_failures_blocks_and_effects() {
    let mut blueprints = BTreeMap::new();
    blueprints.insert(
        "BadBP".into(),
        CompositeBlueprint {
            name: "BadBP".into(),
            domain: None,
            global_imports: vec!["missing_global".into()],
            pool_imports: vec!["ops".into(), "missing_pool".into()],
            variables: vec![VariableSpec {
                name: "bad_v".into(),
                var_type: ValueType::Bool,
                initial: Value::Int(1),
            }],
            pools: vec![ResourcePoolSpec {
                name: "lp".into(),
                capacity: 0,
                schedule: Some("missing_sched".into()),
                failures: vec![FailureModelSpec {
                    id: "pf".into(),
                    trigger: FailureTrigger::CycleCount {
                        cycles_between_failures: Expr::lit_bool(true),
                    },
                    mttr: Expr::lit_float(-2.0),
                    maintenance_pool: Some("no_maint".into()),
                    maintenance_units: 0,
                }],
                transition_policy: Default::default(),
            }],
            schedules: vec![ScheduleSpec {
                id: "local_sched".into(),
                rules: vec![
                    ScheduleRule::BlackoutRange { start_tick: 100, end_tick: 50 },
                    ScheduleRule::WeeklyShift { days: vec![Weekday::Mon], start_minute: 500, end_minute: 500, capacity: Some(0) },
                    ScheduleRule::WeeklyBreak { days: vec![Weekday::Mon], start_minute: 1500, end_minute: 1500 },
                    ScheduleRule::PeriodicInterval { active_ticks: 0, off_ticks: 0, offset_ticks: 0 },
                ],
                default_available: false,
            }],
            blocks: vec![],
            edges: vec![],
            external_ports: vec![],
            input_mappings: vec![],
            output_mappings: vec![],
        },
    );

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "stage2_full".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![
            VariableSpec { name: "bad_root_v".into(), var_type: ValueType::Int, initial: Value::Bool(true) },
            VariableSpec { name: "str_v".into(), var_type: ValueType::Str, initial: Value::Str("ok".into()) },
            VariableSpec { name: "num_v".into(), var_type: ValueType::Int, initial: Value::Int(1) },
        ],
        pools: vec![ResourcePoolSpec {
            name: "ops".into(),
            capacity: 2,
            schedule: None,
            failures: vec![FailureModelSpec {
                id: "root_f".into(),
                trigger: FailureTrigger::CalendarTime { mtbf: Expr::lit_bool(false) },
                mttr: Expr::lit_str("bad"),
                maintenance_pool: None,
                maintenance_units: 1,
            }],
            transition_policy: Default::default(),
        }],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "q_zero".into(),
                kind: BlockKind::Queue { capacity: Some(0), discipline: Default::default(), timeout: None },
                ports: vec![
                    PortSpec::input("in").with_guard(Expr::lit_int(1)),
                    PortSpec::output("out").with_routing(RoutingPolicy::Conditional {
                        routes: vec![ConditionalRoute { cond: Expr::lit_int(5), target_edge_index: 0 }],
                        fallback: None,
                    }),
                ],
                hooks: BlockHooks {
                    on_enter: vec![
                        Effect::SetVar { scope: VarScope::Local, name: "num_v".into(), value: Expr::lit_str("wrong") },
                        Effect::IncVar { scope: VarScope::Local, name: "str_v".into(), delta: Expr::lit_int(1) },
                        Effect::IncVar { scope: VarScope::Local, name: "num_v".into(), delta: Expr::lit_bool(true) },
                        Effect::SetEntityAttr {
                            name: "k".into(),
                            value: Expr::If {
                                cond: Box::new(Expr::lit_int(1)),
                                then_expr: Box::new(Expr::Min { left: Box::new(Expr::lit_int(1)), right: Box::new(Expr::lit_str("x")) }),
                                else_expr: Box::new(Expr::Clamp {
                                    value: Box::new(Expr::unary(UnaryOp::Not, Expr::lit_int(1))),
                                    min: Box::new(Expr::Uniform { min: Box::new(Expr::lit_bool(true)), max: Box::new(Expr::lit_int(2)) }),
                                    max: Box::new(Expr::Normal { mean: Box::new(Expr::lit_int(1)), std_dev: Box::new(Expr::lit_str("s")) }),
                                }),
                            },
                        },
                        Effect::Conditional {
                            cond: Box::new(Expr::lit_int(9)).as_ref().clone(),
                            then_effects: vec![Effect::SetEntityAttr {
                                name: "d".into(),
                                value: Expr::Triangular {
                                    min: Box::new(Expr::Exponential { mean: Box::new(Expr::lit_bool(false)) }),
                                    mode: Box::new(Expr::Bernoulli { p: Box::new(Expr::lit_str("p")) }),
                                    max: Box::new(Expr::binary(BinaryOp::And, Expr::lit_int(1), Expr::lit_int(2))),
                                },
                            }],
                            else_effects: vec![Effect::SetEntityAttr {
                                name: "e".into(),
                                value: Expr::binary(BinaryOp::Add, Expr::lit_bool(true), Expr::Now),
                            }],
                        },
                    ],
                    ..Default::default()
                },
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "comb_empty".into(),
                kind: BlockKind::Combiner { mode: CombinerMode::Container, recipe: BTreeMap::new() },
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
                id: "split_zero".into(),
                kind: BlockKind::Splitter {
                    mode: SplitterMode::Disassemble {
                        outputs: vec![DisassembleOutput { port: "a".into(), entity_type: "A".into(), count: 0 }],
                        preserve_attrs: false,
                    },
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("a")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "sz_bad".into(),
                kind: BlockKind::Seize { pool: "ghost".into(), units: 0, priority: 1 },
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
                id: "rl_bad".into(),
                kind: BlockKind::Release { pool: "ghost".into(), units: 0 },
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
                id: "p_exprs".into(),
                kind: BlockKind::Processor {
                    capacity: 0,
                    duration: Expr::lit_bool(true),
                    schedule: Some("no_sched".into()),
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![
                    PortSpec::input("in").with_guard(Expr::binary(
                        BinaryOp::Or,
                        Expr::PortReady { block: "q_zero".into(), port: "in".into() },
                        Expr::BlockStateIs { block: "q_zero".into(), state: BlockStateKind::Idle },
                    )),
                    PortSpec::output("out").with_guard(Expr::binary(
                        BinaryOp::Gt,
                        Expr::BlockOccupancy { block: "q_zero".into() },
                        Expr::PoolAvailable { pool: "ghost_pool".into() },
                    )),
                ],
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
    assert!(has_code(&report, DiagnosticCode::ExpressionTypeError));
    assert!(has_code(&report, DiagnosticCode::UnknownResourcePool));
    assert!(has_code(&report, DiagnosticCode::UnknownSchedule));
    assert!(has_code(&report, DiagnosticCode::InvalidQuantity));
    assert!(has_code(&report, DiagnosticCode::NegativeDuration));
    assert!(report.error_count() >= 10);
    // Exercise Display formatting on Diagnostics.
    assert!(!report.diagnostics[0].to_string().is_empty());
}

#[test]
fn incremental_validator_covers_all_rejection_and_accept_branches() {
    let mut topo = TopologyView::new();
    topo.add_block("q1", true);
    topo.add_port("q1", "in", PortDirection::Input, Some("Part".into()));
    topo.add_port("q1", "out", PortDirection::Output, Some("Part".into()));
    topo.add_block("p1", false);
    topo.add_port("p1", "in", PortDirection::Input, Some("Part".into()));
    topo.add_port("p1", "out", PortDirection::Output, Some("Other".into()));

    // Unknown from_block & to_block.
    assert_eq!(
        validate_dynamic_connect(&topo, "missing", "out", "p1", "in").unwrap_err().code,
        DiagnosticCode::UnknownBlock
    );
    assert_eq!(
        validate_dynamic_connect(&topo, "q1", "out", "missing", "in").unwrap_err().code,
        DiagnosticCode::UnknownBlock
    );
    // Unknown ports.
    assert_eq!(
        validate_dynamic_connect(&topo, "q1", "nope", "p1", "in").unwrap_err().code,
        DiagnosticCode::UnknownPort
    );
    assert_eq!(
        validate_dynamic_connect(&topo, "q1", "out", "p1", "nope").unwrap_err().code,
        DiagnosticCode::UnknownPort
    );
    // Wrong port direction.
    assert_eq!(
        validate_dynamic_connect(&topo, "q1", "in", "p1", "out").unwrap_err().code,
        DiagnosticCode::InvalidPortDirection
    );
    // Self-loop on zero-time block.
    assert_eq!(
        validate_dynamic_connect(&topo, "q1", "out", "q1", "in").unwrap_err().code,
        DiagnosticCode::ZeroTimeCycle
    );
    // Entity type mismatch.
    assert_eq!(
        validate_dynamic_connect(&topo, "p1", "out", "q1", "in").unwrap_err().code,
        DiagnosticCode::EntitySchemaMismatch
    );
    // Valid connection.
    assert!(validate_dynamic_connect(&topo, "q1", "out", "p1", "in").is_ok());
}
