//! Core 4 flow primitives integration tests (TDD RED step for task 5.2).

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, BlockStateKind, EdgeSpec, Effect, Expr, ModelIR,
    PortSpec, QueueDiscipline, Tick, Value, ValueType, VarScope, VariableSpec, SCHEMA_VERSION,
};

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
fn basic_source_queue_processor_sink_and_dynamic_duration() {
    let mut model = base_model("basic_flow");
    let mut attrs = BTreeMap::new();
    attrs.insert("complexity".to_string(), Expr::lit_int(3));

    model.variables.push(VariableSpec {
        name: "completed".to_string(),
        var_type: ValueType::Int,
        initial: Value::Int(0),
    });

    model.blocks = vec![
        BlockSpec {
            id: "src".into(),
            kind: BlockKind::Source {
                entity_type: "Part".into(),
                interarrival: Expr::lit_duration(100),
                max_entities: Some(3),
                initial_attrs: attrs,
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
            id: "proc".into(),
            kind: BlockKind::Processor {
                capacity: 1,
                duration: Expr::binary(
                    BinaryOp::Mul,
                    Expr::lit_int(10),
                    Expr::entity_attr("complexity"),
                ),
                schedule: None,
                failures: vec![],
                interrupt_policy: Default::default(),
            },
            ports: vec![PortSpec::input("in"), PortSpec::output("out")],
            hooks: BlockHooks {
                on_complete: vec![Effect::IncVar {
                    scope: VarScope::Local,
                    name: "completed".into(),
                    delta: Expr::lit_int(1),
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
    ];
    model.edges = vec![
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
            to_block: "proc".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "proc".into(),
            from_port: "out".into(),
            to_block: "sink".into(),
            to_port: "in".into(),
            active: true,
        },
    ];

    let mut sim = Simulation::from_model(&model, 42).expect("valid model");
    sim.run_until(Tick(1000));

    assert_eq!(sim.sink_count("sink"), Some(3));
    assert_eq!(sim.variable_value("root", "completed"), Some(Value::Int(3)));
    assert_eq!(sim.polling_events_count(), 0);
    let entities = sim.sink_entities("sink").unwrap();
    // Arrivals at 0, 100, 200; duration = 10 * 3 = 30 -> exits at 30, 130, 230.
    assert_eq!(entities.len(), 3);
    assert_eq!(entities[0].exited_at, Tick(30));
    assert_eq!(entities[1].exited_at, Tick(130));
    assert_eq!(entities[2].exited_at, Tick(230));
}

#[test]
fn backpressure_blocks_processor_when_downstream_queue_full_and_resumes() {
    let mut model = base_model("backpressure");
    model.blocks = vec![
        BlockSpec {
            id: "src".into(),
            kind: BlockKind::Source {
                entity_type: "Part".into(),
                interarrival: Expr::lit_duration(10),
                max_entities: Some(4),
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
            id: "p1".into(),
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
            id: "q_mid".into(),
            kind: BlockKind::Queue {
                capacity: Some(1),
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
            id: "p2".into(),
            kind: BlockKind::Processor {
                capacity: 1,
                duration: Expr::lit_duration(100),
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
    ];
    model.edges = vec![
        EdgeSpec {
            boundary_contract: None,
            from_block: "src".into(),
            from_port: "out".into(),
            to_block: "p1".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "p1".into(),
            from_port: "out".into(),
            to_block: "q_mid".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "q_mid".into(),
            from_port: "out".into(),
            to_block: "p2".into(),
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
    ];

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    // At tick 50: entity 0 is inside p2 (0..110), entity 1 is in q_mid (cap 1), entity 2 finishes p1 and blocks!
    sim.run_until(Tick(50));
    assert_eq!(sim.block_state("p1"), Some(BlockStateKind::Blocked));
    assert_eq!(sim.block_occupancy("q_mid"), Some(1));
    assert_eq!(sim.polling_events_count(), 0);

    sim.run_until(Tick(1000));
    assert_eq!(sim.sink_count("sink"), Some(4));
    assert_eq!(sim.polling_events_count(), 0);
}

#[test]
fn queue_priority_discipline_dequeues_highest_priority_first() {
    let mut model = base_model("priority_queue");
    let mut attrs = BTreeMap::new();
    // Alternating priorities via seq var: 10, 1, 5
    model.variables.push(VariableSpec {
        name: "seq".into(),
        var_type: ValueType::Int,
        initial: Value::Int(0),
    });
    attrs.insert(
        "prio".into(),
        Expr::If {
            cond: Box::new(Expr::binary(
                des_ir::BinaryOp::Eq,
                Expr::var(VarScope::Local, "seq"),
                Expr::lit_int(0),
            )),
            then_expr: Box::new(Expr::lit_int(10)),
            else_expr: Box::new(Expr::If {
                cond: Box::new(Expr::binary(
                    des_ir::BinaryOp::Eq,
                    Expr::var(VarScope::Local, "seq"),
                    Expr::lit_int(1),
                )),
                then_expr: Box::new(Expr::lit_int(1)),
                else_expr: Box::new(Expr::lit_int(5)),
            }),
        },
    );
    attrs.insert("order".into(), Expr::var(VarScope::Local, "seq"));

    model.blocks = vec![
        BlockSpec {
            id: "src".into(),
            kind: BlockKind::Source {
                entity_type: "Job".into(),
                interarrival: Expr::lit_duration(1),
                max_entities: Some(4),
                initial_attrs: attrs,
                batch_size: 1,
            },
            ports: vec![PortSpec::output("out")],
            hooks: BlockHooks {
                on_exit: vec![Effect::IncVar {
                    scope: VarScope::Local,
                    name: "seq".into(),
                    delta: Expr::lit_int(1),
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
            id: "q".into(),
            kind: BlockKind::Queue {
                capacity: Some(10),
                discipline: QueueDiscipline::Priority {
                    attr: "prio".into(),
                    ascending: true,
                },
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
            id: "p".into(),
            kind: BlockKind::Processor {
                capacity: 1,
                duration: Expr::lit_duration(100),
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
    ];
    model.edges = vec![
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
            to_block: "p".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "p".into(),
            from_port: "out".into(),
            to_block: "sink".into(),
            to_port: "in".into(),
            active: true,
        },
    ];

    let mut sim = Simulation::from_model(&model, 9).expect("valid");
    sim.run_until(Tick(1000));
    let exited = sim.sink_entities("sink").unwrap();
    // Job 0 (prio 10) enters p immediately at t=0.
    // Waiting in q while p is busy: Job 1 (prio 1), Job 2 (prio 5), Job 3 (prio 5) -> dequeued 1, 2, 3.
    let prios: Vec<Value> = exited.iter().map(|e| e.attrs["prio"].clone()).collect();
    assert_eq!(
        prios,
        vec![Value::Int(10), Value::Int(1), Value::Int(5), Value::Int(5)]
    );
}
