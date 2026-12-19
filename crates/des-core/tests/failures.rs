//! Composable FailureModel tests: calendar-time, busy-time, cycle-count, and maintenance crew seizure (TDD RED step for task 6.2).

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BlockHooks, BlockKind, BlockSpec, BlockStateKind, EdgeSpec, Expr, FailureModelSpec,
    FailureTrigger, InterruptPolicy, ModelIR, PortSpec, ResourcePoolSpec, Tick, TransitionPolicy,
    SCHEMA_VERSION,
};

fn base_model(name: &str) -> ModelIR {
    ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: name.into(),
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
fn busy_time_failure_waits_for_maintenance_pool_and_releases_on_recovery() {
    let mut model = base_model("busy_failure_maint");
    model.pools.push(ResourcePoolSpec {
        name: "maint_crew".into(),
        capacity: 1,
        schedule: None,
        failures: vec![],
        transition_policy: TransitionPolicy::Drain,
    });
    model.blocks = vec![
        BlockSpec {
            id: "src".into(),
            kind: BlockKind::Source {
                entity_type: "P".into(),
                interarrival: Expr::lit_duration(100),
                max_entities: Some(2),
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
            id: "proc".into(),
            kind: BlockKind::Processor {
                capacity: 1,
                duration: Expr::lit_duration(100),
                schedule: None,
                failures: vec![FailureModelSpec {
                    id: "wear".into(),
                    trigger: FailureTrigger::BusyTime {
                        mtbf: Expr::lit_duration(60),
                    },
                    mttr: Expr::lit_duration(30),
                    maintenance_pool: Some("maint_crew".into()),
                    maintenance_units: 1,
                }],
                interrupt_policy: InterruptPolicy::PauseAndResume,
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

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    // Job 0 starts at t=0. At t=60, busy_time reaches 60 -> Down, seizes maint_crew (0/1/1).
    sim.run_until(Tick(70));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::Down));
    assert_eq!(sim.pool_state("global::maint_crew"), Some((0, 1, 1)));

    // At t=90, repair finishes -> releases maint_crew (1/0/1), resumes Job 0 with 40 ticks left -> exits t=130!
    sim.run_until(Tick(95));
    assert_eq!(sim.pool_state("global::maint_crew"), Some((1, 0, 1)));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::Busy));

    sim.run_until(Tick(200));
    let exited = sim.sink_entities("sink").unwrap();
    assert_eq!(exited[0].exited_at, Tick(130));
    assert_eq!(sim.polling_events_count(), 0);
}

#[test]
fn cycle_count_failure_triggers_after_exact_completed_cycles() {
    let mut model = base_model("cycle_failure");
    model.blocks = vec![
        BlockSpec {
            id: "src".into(),
            kind: BlockKind::Source {
                entity_type: "P".into(),
                interarrival: Expr::lit_duration(10),
                max_entities: Some(2),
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
                capacity: Some(5),
                discipline: Default::default(),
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
                duration: Expr::lit_duration(10),
                schedule: None,
                failures: vec![FailureModelSpec {
                    id: "tool_change".into(),
                    trigger: FailureTrigger::CycleCount {
                        cycles_between_failures: Expr::lit_int(1),
                    },
                    mttr: Expr::lit_duration(25),
                    maintenance_pool: None,
                    maintenance_units: 1,
                }],
                interrupt_policy: InterruptPolicy::FinishCurrent,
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

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    // Job 0 finishes at t=10 -> triggers Down [10, 35) -> Job 1 runs [35, 45).
    sim.run_until(Tick(20));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::Down));
    sim.run_until(Tick(100));
    let exited = sim.sink_entities("sink").unwrap();
    assert_eq!(exited.len(), 2);
    assert_eq!(exited[0].exited_at, Tick(10));
    assert_eq!(exited[1].exited_at, Tick(45));
}

#[test]
fn calendar_time_failure_fires_even_when_idle() {
    let mut model = base_model("cal_failure");
    model.blocks = vec![
        BlockSpec {
            id: "src".into(),
            kind: BlockKind::Source {
                entity_type: "P".into(),
                interarrival: Expr::lit_duration(1000),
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
            id: "proc".into(),
            kind: BlockKind::Processor {
                capacity: 1,
                duration: Expr::lit_duration(5),
                schedule: None,
                failures: vec![FailureModelSpec {
                    id: "power_trip".into(),
                    trigger: FailureTrigger::CalendarTime {
                        mtbf: Expr::lit_duration(50),
                    },
                    mttr: Expr::lit_duration(20),
                    maintenance_pool: None,
                    maintenance_units: 1,
                }],
                interrupt_policy: InterruptPolicy::PauseAndResume,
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

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    // Idle after t=5, still trips at t=50..70!
    sim.run_until(Tick(55));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::Down));
    sim.run_until(Tick(75));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::Idle));
}
