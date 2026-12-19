//! Deep unit & integration coverage tests for `des-core` modules (`pool`, `command`, `variables`, `expr_vm`, `routing`, `simulation`, `viz_recorder`).

use std::collections::BTreeMap;

use des_core::command::{CommandQueue, RuntimeCommand};
use des_core::expr_vm::{eval_expr, EvalCtx, EvalError};
use des_core::pool::ResourcePoolRuntime;
use des_core::rng::RngStreams;
use des_core::routing::{select_route, select_route_with_ctx, RouteCandidate, RoutingState};
use des_core::variables::VariableStore;
use des_core::viz_recorder::VizConfig;
use des_core::{Simulation, TraceFilter};
use des_ir::{
    BinaryOp, BlockHooks, BlockId, BlockKind, BlockSpec, ConditionalRoute, EdgeSpec, Effect, Expr,
    ModelIR, ModuleId, PoolId, PortSpec, QueueDiscipline, ResourcePoolSpec, RoutingPolicy,
    RuntimeCommandSpec, ScheduleRule, ScheduleSpec, Tick, TransitionPolicy, UnaryOp, Value,
    ValueType, VarScope, VariableSpec, SCHEMA_VERSION,
};

#[test]
fn pool_command_variables_routing_and_expr_vm_unit_branches() {
    // ResourcePoolRuntime helpers.
    let mut pool = ResourcePoolRuntime::new(PoolId(0), "ops", 2, TransitionPolicy::Drain);
    assert_eq!(pool.id(), PoolId(0));
    assert_eq!(pool.name(), "ops");
    assert_eq!(pool.waiter_len(), 0);
    assert!(pool.try_acquire(2, Tick(0)));
    pool.enqueue_waiter(BlockId(1), 1, 10, Tick(5));
    pool.enqueue_maintenance_waiter(BlockId(2), 0, 1, 1, Tick(6));
    assert_eq!(pool.waiter_len(), 2);
    pool.cancel_waiter(BlockId(1));
    assert_eq!(pool.waiter_len(), 1);
    let _ = pool.release(1, Tick(10));
    let _ = pool.grant_waiters(Tick(10));

    // CommandQueue & RuntimeCommand::from for all 7 variants.
    let mut cq = CommandQueue::new();
    assert!(cq.is_empty());
    let specs = vec![
        RuntimeCommandSpec::Connect {
            edge: EdgeSpec {
                boundary_contract: None,
                from_block: "a".into(),
                from_port: "out".into(),
                to_block: "b".into(),
                to_port: "in".into(),
                active: true,
            },
        },
        RuntimeCommandSpec::Disconnect {
            from_block: "a".into(),
            from_port: "out".into(),
            to_block: "b".into(),
            to_port: "in".into(),
            transition_policy: TransitionPolicy::Drain,
        },
        RuntimeCommandSpec::SetEnabled { block: "a".into(), enabled: false, transition_policy: TransitionPolicy::Drain },
        RuntimeCommandSpec::SetCapacity { target: "a".into(), is_pool: false, capacity: 3, transition_policy: TransitionPolicy::Drain },
        RuntimeCommandSpec::SwapSchedule { target: "a".into(), is_pool: false, schedule: None },
        RuntimeCommandSpec::SwapRouting { block: "a".into(), port: "out".into(), routing: RoutingPolicy::RoundRobin },
        RuntimeCommandSpec::SwapDiscipline { block: "a".into(), discipline: QueueDiscipline::Lifo },
    ];
    for s in specs {
        cq.push(RuntimeCommand::from(s));
    }
    assert!(!cq.is_empty());
    assert_eq!(cq.drain().len(), 7);
    assert!(cq.is_empty());

    // VariableStore snapshot_module, meta, resolve.
    let mut vars = VariableStore::new();
    let gid = vars.define_global("g", Value::Float(1.5));
    let lid = vars.define_local(ModuleId(1), "l", Value::Int(10));
    assert!(vars.meta(gid).is_some());
    assert_eq!(vars.resolve(ModuleId(0), VarScope::Global, "g"), Some(gid));
    assert_eq!(vars.resolve(ModuleId(1), VarScope::Global, "g"), None);
    assert_eq!(vars.snapshot_module(ModuleId(0)).get("g"), Some(&Value::Float(1.5)));
    assert_eq!(vars.snapshot_module(ModuleId(1)).get("l"), Some(&Value::Int(10)));
    assert!(!vars.set(lid, Value::Int(10))); // unchanged -> false

    // Expr VM float/duration/error/short-circuit/distribution branches.
    let pools = BTreeMap::new();
    let pr = BTreeMap::new();
    let occ = BTreeMap::new();
    let st = BTreeMap::new();
    let ctx = EvalCtx {
        now: Tick(10),
        module: ModuleId(0),
        vars: &vars,
        entity_attrs: None,
        pool_stats: &pools,
        port_ready: &pr,
        block_occupancy: &occ,
        block_states: &st,
    };
    let mut rngs = RngStreams::new(7);
    let rng = rngs.stream_for(BlockId(0));

    assert!(matches!(eval_expr(&Expr::PoolAvailable { pool: "x".into() }, &ctx, rng), Err(EvalError::UnknownPool(_))));
    assert!(matches!(eval_expr(&Expr::PoolInUse { pool: "x".into() }, &ctx, rng), Err(EvalError::UnknownPool(_))));
    assert!(matches!(eval_expr(&Expr::PoolCapacity { pool: "x".into() }, &ctx, rng), Err(EvalError::UnknownPool(_))));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Neg, Expr::lit_float(2.5)), &ctx, rng), Ok(Value::Float(-2.5)));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Neg, Expr::lit_duration(4)), &ctx, rng), Ok(Value::Int(-4)));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Abs, Expr::lit_float(-2.5)), &ctx, rng), Ok(Value::Float(2.5)));
    assert_eq!(eval_expr(&Expr::unary(UnaryOp::Abs, Expr::lit_duration(4)), &ctx, rng), Ok(Value::Duration(4)));
    assert!(eval_expr(&Expr::unary(UnaryOp::Abs, Expr::lit_str("x")), &ctx, rng).is_err());
    assert_eq!(eval_expr(&Expr::binary(BinaryOp::And, Expr::lit_bool(false), Expr::lit_bool(true)), &ctx, rng), Ok(Value::Bool(false)));
    assert_eq!(eval_expr(&Expr::binary(BinaryOp::Or, Expr::lit_bool(true), Expr::lit_bool(false)), &ctx, rng), Ok(Value::Bool(true)));
    assert_eq!(eval_expr(&Expr::binary(BinaryOp::Le, Expr::lit_int(2), Expr::lit_int(2)), &ctx, rng), Ok(Value::Bool(true)));
    assert_eq!(eval_expr(&Expr::binary(BinaryOp::Gt, Expr::lit_int(3), Expr::lit_int(2)), &ctx, rng), Ok(Value::Bool(true)));
    assert_eq!(eval_expr(&Expr::binary(BinaryOp::Add, Expr::lit_duration(5), Expr::lit_duration(3)), &ctx, rng), Ok(Value::Duration(8)));
    assert_eq!(eval_expr(&Expr::binary(BinaryOp::Sub, Expr::lit_duration(5), Expr::lit_int(2)), &ctx, rng), Ok(Value::Int(3)));
    assert_eq!(eval_expr(&Expr::binary(BinaryOp::Div, Expr::lit_float(9.0), Expr::lit_float(3.0)), &ctx, rng), Ok(Value::Float(3.0)));
    assert!(matches!(eval_expr(&Expr::binary(BinaryOp::Div, Expr::lit_float(9.0), Expr::lit_float(0.0)), &ctx, rng), Err(EvalError::DivisionByZero)));
    assert_eq!(eval_expr(&Expr::binary(BinaryOp::Mod, Expr::lit_float(7.5), Expr::lit_float(2.0)), &ctx, rng), Ok(Value::Float(1.5)));
    assert!(matches!(eval_expr(&Expr::binary(BinaryOp::Mod, Expr::lit_float(7.5), Expr::lit_float(0.0)), &ctx, rng), Err(EvalError::DivisionByZero)));
    assert_eq!(
        eval_expr(&Expr::Triangular { min: Box::new(Expr::lit_float(3.0)), mode: Box::new(Expr::lit_float(3.0)), max: Box::new(Expr::lit_float(3.0)) }, &ctx, rng),
        Ok(Value::Float(3.0))
    );
    let _ = eval_expr(&Expr::Bernoulli { p: Box::new(Expr::lit_float(1.0)) }, &ctx, rng).expect("bernoulli");

    // Routing edge cases: empty candidates, conditional with ctx + fallback, by_entity_attr all types, weighted zero total.
    let mut rstate = RoutingState::default();
    assert_eq!(select_route(&RoutingPolicy::FirstAvailable, &[], &mut rstate, None, rng), None);
    let cands = vec![
        RouteCandidate { edge_idx: 0, ready: true, occupancy: 2 },
        RouteCandidate { edge_idx: 1, ready: true, occupancy: 0 },
    ];
    assert_eq!(
        select_route(&RoutingPolicy::Weighted { weights: vec![0.0, 0.0] }, &cands, &mut rstate, None, rng),
        None
    );
    assert_eq!(
        select_route_with_ctx(
            &RoutingPolicy::Conditional {
                routes: vec![ConditionalRoute { cond: Expr::lit_bool(false), target_edge_index: 0 }],
                fallback: Some(1),
            },
            &cands,
            &mut rstate,
            None,
            Some(&ctx),
            rng,
        ),
        Some(1)
    );
    for (val, key) in [
        (Value::Int(7), "7"),
        (Value::Float(1.5), "1.5"),
        (Value::Bool(true), "true"),
        (Value::Duration(9), "9"),
    ] {
        let mut attrs = BTreeMap::new();
        attrs.insert("k".into(), val);
        let mut map = BTreeMap::new();
        map.insert(key.into(), 1);
        assert_eq!(
            select_route(&RoutingPolicy::ByEntityAttr { attr: "k".into(), mapping: map, fallback: None }, &cands, &mut rstate, Some(&attrs), rng),
            Some(1)
        );
    }
}

#[test]
fn simulation_exercises_pools_viz_commands_effects_and_observability() {
    let mut initial_attrs = BTreeMap::new();
    initial_attrs.insert("est".into(), Expr::lit_int(5));

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "deep_sim".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![VariableSpec {
            name: "score".into(),
            var_type: ValueType::Float,
            initial: Value::Float(0.0),
        }],
        pools: vec![ResourcePoolSpec {
            name: "ops".into(),
            capacity: 2,
            schedule: Some("s_pool".into()),
            failures: vec![],
            transition_policy: TransitionPolicy::Drain,
        }],
        schedules: vec![ScheduleSpec {
            id: "s_pool".into(),
            rules: vec![ScheduleRule::PeriodicInterval { active_ticks: 100, off_ticks: 20, offset_ticks: 0 }],
            default_available: false,
        }],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "Part".into(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: Some(6),
                    initial_attrs,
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
                    discipline: QueueDiscipline::ShortestProcessingTime { attr: "est".into() },
                    timeout: None,
                },
                ports: vec![
                    PortSpec::input("in").with_guard(Expr::binary(
                        BinaryOp::Ge,
                        Expr::PoolAvailable { pool: "ops".into() },
                        Expr::lit_int(0),
                    )),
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
                id: "sz".into(),
                kind: BlockKind::Seize { pool: "ops".into(), units: 1, priority: 10 },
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
                    duration: Expr::lit_duration(15),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: BlockHooks {
                    on_complete: vec![
                        Effect::IncVar { scope: VarScope::Local, name: "score".into(), delta: Expr::lit_float(1.5) },
                        Effect::SetEntityAttr { name: "done".into(), value: Expr::lit_bool(true) },
                        Effect::RaiseException { code: "NOTE".into(), message: "info".into() },
                        Effect::Command {
                            command: RuntimeCommandSpec::SetCapacity {
                                target: "p1".into(),
                                is_pool: false,
                                capacity: 2,
                                transition_policy: TransitionPolicy::Drain,
                            },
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
                id: "rl".into(),
                kind: BlockKind::Release { pool: "ops".into(), units: 1 },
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
                to_block: "sz".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "sz".into(),
                from_port: "out".into(),
                to_block: "p1".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "p1".into(),
                from_port: "out".into(),
                to_block: "rl".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "rl".into(),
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

    let mut sim = Simulation::from_model(&model, 12).expect("valid");
    sim.enable_tracing(true);
    sim.enable_viz_recording(VizConfig {
        keyframe_interval: 25,
        start_tick: Some(0),
        end_tick: Some(250),
        module_prefix: None,
    });
    sim.run_until(Tick(40));
    sim.reset_stats(Tick(40));
    sim.enqueue_command(RuntimeCommand::SetCapacity {
        target: "ops".into(),
        is_pool: true,
        capacity: 3,
        transition_policy: TransitionPolicy::Drain,
    });
    sim.enqueue_command(RuntimeCommand::SwapSchedule {
        target: "ops".into(),
        is_pool: true,
        schedule: None,
    });
    sim.enqueue_command(RuntimeCommand::Disconnect {
        from_block: "src".into(),
        from_port: "out".into(),
        to_block: "q".into(),
        to_port: "in".into(),
        transition_policy: TransitionPolicy::Drain,
    });
    sim.enqueue_command(RuntimeCommand::Connect(EdgeSpec {
        boundary_contract: None,
        from_block: "src".into(),
        from_port: "out".into(),
        to_block: "q".into(),
        to_port: "in".into(),
        active: true,
    }));
    sim.run_until(Tick(250));

    assert_eq!(sim.sink_count("sink"), Some(6));
    assert!(sim.sink_entities("sink").unwrap().len() == 6);
    assert!(sim.pool_kpis("global::ops", Tick(250)).is_some());
    assert!(sim.all_kpis().pools.contains_key("global::ops"));
    assert!(sim.variable_value("root", "score").is_some());
    assert!(!sim.trace_events(&TraceFilter { block_prefix: Some("p1".into()), from_tick: Some(0), to_tick: Some(250) }).is_empty());
    let bundle = sim.export_viz_bundle().expect("bundle");
    assert!(!bundle.keyframes.is_empty());
    assert!(!bundle.events.is_empty());
    assert_eq!(sim.polling_events_count(), 0);
}
