//! Unit and edge-case tests for `des-core` expression VM, clock errors, and runtime commands.

use std::collections::BTreeMap;

use des_core::clock::SimClock;
use des_core::command::RuntimeCommand;
use des_core::expr_vm::{as_bool, as_duration_ticks, as_f64, eval_expr, EvalCtx, EvalError};
use des_core::rng::RngStreams;
use des_core::variables::VariableStore;
use des_core::Simulation;
use des_ir::{
    BinaryOp, BlockHooks, BlockId, BlockKind, BlockSpec, BlockStateKind, CalendarAnchor, EdgeSpec,
    Effect, Expr, ModelIR, ModuleId, PortSpec, QueueDiscipline, RoutingPolicy, ScheduleRule,
    ScheduleSpec, Tick, TickUnit, TransitionPolicy, UnaryOp, Value, ValueType, VarScope,
    VariableSpec, SCHEMA_VERSION,
};

#[test]
fn expr_vm_handles_all_operators_and_runtime_errors() {
    let mut vars = VariableStore::new();
    let _g = vars.define_global("g", Value::Float(10.5));
    let _l = vars.define_local(ModuleId(0), "x", Value::Int(7));

    let mut attrs = BTreeMap::new();
    attrs.insert("weight".to_string(), Value::Float(2.5));
    attrs.insert("flag".to_string(), Value::Bool(true));
    attrs.insert("tag".to_string(), Value::Str("A".to_string()));

    let mut pools = BTreeMap::new();
    pools.insert("ops".to_string(), (3_u32, 1_u32, 4_u32)); // avail, in_use, cap
    let mut pr = BTreeMap::new();
    pr.insert(("p1".to_string(), "in".to_string()), true);
    let mut occ = BTreeMap::new();
    occ.insert("p1".to_string(), 2_u32);
    let mut states = BTreeMap::new();
    states.insert("p1".to_string(), BlockStateKind::Busy);

    let ctx = EvalCtx {
        now: Tick(123),
        module: ModuleId(0),
        vars: &vars,
        entity_attrs: Some(&attrs),
        pool_stats: &pools,
        port_ready: &pr,
        block_occupancy: &occ,
        block_states: &states,
    };
    let mut rngs = RngStreams::new(99);
    let rng = rngs.stream_for(BlockId(0));

    // All unary ops.
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Neg, Expr::lit_int(5)), &ctx, rng), Ok(Value::Int(-5)));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Abs, Expr::lit_int(-9)), &ctx, rng), Ok(Value::Int(9)));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Not, Expr::lit_bool(false)), &ctx, rng), Ok(Value::Bool(true)));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Floor, Expr::lit_float(3.9)), &ctx, rng), Ok(Value::Int(3)));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Ceil, Expr::lit_float(3.1)), &ctx, rng), Ok(Value::Int(4)));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Round, Expr::lit_float(3.6)), &ctx, rng), Ok(Value::Int(4)));

    // Context queries: Now, Pool*, PortReady, BlockOccupancy, BlockStateIs.
    assert_eq!(eval_expr(&Expr::Now, &ctx, rng), Ok(Value::Duration(123)));
    assert_eq!(eval_expr(&Expr::PoolAvailable { pool: "ops".into() }, &ctx, rng), Ok(Value::Int(3)));
    assert_eq!(eval_expr(&Expr::PoolInUse { pool: "ops".into() }, &ctx, rng), Ok(Value::Int(1)));
    assert_eq!(eval_expr(&Expr::PoolCapacity { pool: "ops".into() }, &ctx, rng), Ok(Value::Int(4)));
    assert_eq!(eval_expr(&Expr::PortReady { block: "p1".into(), port: "in".into() }, &ctx, rng), Ok(Value::Bool(true)));
    assert_eq!(eval_expr(&Expr::BlockOccupancy { block: "p1".into() }, &ctx, rng), Ok(Value::Int(2)));
    assert_eq!(
        eval_expr(&Expr::BlockStateIs { block: "p1".into(), state: BlockStateKind::Busy }, &ctx, rng),
        Ok(Value::Bool(true))
    );

    // Min, Max, Clamp, If, Mod, Ne, Le, Ge, Or.
    assert_eq!(
        eval_expr(&Expr::Min { left: Box::new(Expr::lit_int(10)), right: Box::new(Expr::lit_int(4)) }, &ctx, rng),
        Ok(Value::Float(4.0))
    );
    assert_eq!(
        eval_expr(&Expr::Max { left: Box::new(Expr::lit_int(10)), right: Box::new(Expr::lit_int(4)) }, &ctx, rng),
        Ok(Value::Float(10.0))
    );
    assert_eq!(
        eval_expr(
            &Expr::Clamp {
                value: Box::new(Expr::lit_int(50)),
                min: Box::new(Expr::lit_int(0)),
                max: Box::new(Expr::lit_int(20)),
            },
            &ctx,
            rng,
        ),
        Ok(Value::Float(20.0))
    );
    assert_eq!(
        eval_expr(&Expr::binary(BinaryOp::Mod, Expr::lit_int(10), Expr::lit_int(3)), &ctx, rng),
        Ok(Value::Int(1))
    );
    assert_eq!(
        eval_expr(&Expr::binary(BinaryOp::Ne, Expr::lit_int(1), Expr::lit_int(2)), &ctx, rng),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        eval_expr(&Expr::binary(BinaryOp::Or, Expr::lit_bool(false), Expr::lit_bool(true)), &ctx, rng),
        Ok(Value::Bool(true))
    );

    // Distributions evaluate cleanly within bounds.
    let norm = eval_expr(
        &Expr::Normal { mean: Box::new(Expr::lit_float(10.0)), std_dev: Box::new(Expr::lit_float(0.0)) },
        &ctx,
        rng,
    )
    .expect("normal");
    assert_eq!(as_f64(&norm), Ok(10.0));
    let exp_v = eval_expr(&Expr::Exponential { mean: Box::new(Expr::lit_float(5.0)) }, &ctx, rng).expect("exp");
    assert!(as_f64(&exp_v).expect("f64") >= 0.0);
    let tri_v = eval_expr(
        &Expr::Triangular {
            min: Box::new(Expr::lit_float(2.0)),
            mode: Box::new(Expr::lit_float(5.0)),
            max: Box::new(Expr::lit_float(8.0)),
        },
        &ctx,
        rng,
    )
    .expect("tri");
    let tv = as_f64(&tri_v).expect("f64");
    assert!((2.0..=8.0).contains(&tv));

    // Error paths: division/mod by zero, type mismatches, missing var/attr.
    assert!(matches!(
        eval_expr(&Expr::binary(BinaryOp::Div, Expr::lit_int(10), Expr::lit_int(0)), &ctx, rng),
        Err(EvalError::DivisionByZero)
    ));
    assert!(matches!(
        eval_expr(&Expr::binary(BinaryOp::Mod, Expr::lit_int(10), Expr::lit_int(0)), &ctx, rng),
        Err(EvalError::DivisionByZero)
    ));
    assert!(matches!(
        eval_expr(&Expr::unary(UnaryOp::Neg, Expr::lit_str("bad")), &ctx, rng),
        Err(EvalError::TypeError(_))
    ));
    assert!(matches!(
        eval_expr(&Expr::var(VarScope::Local, "missing"), &ctx, rng),
        Err(EvalError::UnboundVariable(_))
    ));
    assert!(matches!(
        eval_expr(&Expr::entity_attr("missing"), &ctx, rng),
        Err(EvalError::MissingAttribute(_))
    ));
    assert!(as_bool(&Value::Int(1)).is_err());
    assert!(as_f64(&Value::Bool(true)).is_err());
    assert!(as_duration_ticks(&Value::Int(-5)).is_err());
    assert!(as_duration_ticks(&Value::Str("x".into())).is_err());
}

#[test]
fn sim_clock_rejects_invalid_anchor_without_panic() {
    let bad = CalendarAnchor {
        start_utc: "not-a-timestamp".into(),
        tick_unit: TickUnit::Second,
    };
    assert!(SimClock::new(Some(&bad)).is_err());

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "bad_clock".into(),
        calendar_anchor: Some(bad),
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "s".into(),
                kind: BlockKind::Source {
                    entity_type: "P".into(),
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
                id: "k".into(),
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
        edges: vec![EdgeSpec {
            boundary_contract: None,
            from_block: "s".into(),
            from_port: "out".into(),
            to_block: "k".into(),
            to_port: "in".into(),
            active: true,
        }],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };
    match Simulation::from_model(&model, 1) {
        Ok(_) => panic!("invalid anchor should return Err"),
        Err(err) => assert!(!err.is_valid()),
    }
}

#[test]
fn runtime_commands_swap_schedule_routing_discipline_and_enabled_state() {
    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "cmd_matrix".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![VariableSpec {
            name: "flag".into(),
            var_type: ValueType::Int,
            initial: Value::Int(0),
        }],
        pools: vec![],
        schedules: vec![ScheduleSpec {
            id: "off_win".into(),
            rules: vec![ScheduleRule::BlackoutRange {
                start_tick: 50,
                end_tick: 80,
            }],
            default_available: true,
        }],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "P".into(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: Some(6),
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
                id: "q".into(),
                kind: BlockKind::Queue {
                    capacity: Some(10),
                    discipline: QueueDiscipline::Fifo,
                    timeout: None,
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
                id: "p1".into(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::lit_duration(10),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: BlockHooks {
                    on_complete: vec![Effect::Conditional {
                        cond: Expr::binary(BinaryOp::Eq, Expr::var(VarScope::Local, "flag"), Expr::lit_int(0)),
                        then_effects: vec![Effect::SetVar {
                            scope: VarScope::Local,
                            name: "flag".into(),
                            value: Expr::lit_int(1),
                        }],
                        else_effects: vec![Effect::RaiseException {
                            code: "REPEAT".into(),
                            message: "flag already set".into(),
                        }],
                    }],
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
                id: "p2".into(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::lit_duration(10),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: Default::default(),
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
                to_block: "q".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "q".into(),
                from_port: "out".into(),
                to_block: "p1".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "q".into(),
                from_port: "out".into(),
                to_block: "p2".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "p1".into(),
                from_port: "out".into(),
                to_block: "sink".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "p2".into(),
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

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    sim.enqueue_command(RuntimeCommand::SwapDiscipline {
        block: "q".into(),
        discipline: QueueDiscipline::Lifo,
    });
    sim.enqueue_command(RuntimeCommand::SwapRouting {
        block: "q".into(),
        port: "out".into(),
        routing: RoutingPolicy::RoundRobin,
    });
    sim.enqueue_command(RuntimeCommand::SwapSchedule {
        target: "p1".into(),
        is_pool: false,
        schedule: Some("off_win".into()),
    });
    sim.enqueue_command(RuntimeCommand::SetEnabled {
        block: "p2".into(),
        enabled: false,
        transition_policy: TransitionPolicy::Drain,
    });
    sim.run_until(Tick(30));
    assert_eq!(sim.block_state("p2"), Some(BlockStateKind::Disabled));

    sim.enqueue_command(RuntimeCommand::SetEnabled {
        block: "p2".into(),
        enabled: true,
        transition_policy: TransitionPolicy::Drain,
    });
    sim.enqueue_command(RuntimeCommand::SwapSchedule {
        target: "p1".into(),
        is_pool: false,
        schedule: None,
    });
    // Invalid dynamic connect (unknown block) must be rejected cleanly without panicking.
    sim.enqueue_command(RuntimeCommand::Connect(EdgeSpec {
        boundary_contract: None,
        from_block: "nope".into(),
        from_port: "out".into(),
        to_block: "sink".into(),
        to_port: "in".into(),
        active: true,
    }));
    sim.run_until(Tick(200));

    assert_eq!(sim.sink_count("sink"), Some(6));
    assert_eq!(sim.rejected_commands().len(), 1);
    assert!(sim.exception_events_count() >= 1);
    assert_eq!(sim.polling_events_count(), 0);
}
