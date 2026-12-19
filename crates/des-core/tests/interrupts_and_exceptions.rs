//! InterruptPolicy (all 4 modes) and Exception routing/signaling tests (TDD RED step for task 6.3).

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BlockHooks, BlockKind, BlockSpec, BlockStateKind, EdgeSpec, Expr, FailureModelSpec,
    FailureTrigger, InterruptPolicy, ModelIR, PortSpec, ScheduleRule, ScheduleSpec, Tick,
    SCHEMA_VERSION,
};

fn make_single_proc_model(
    policy: InterruptPolicy,
    proc_dur: u64,
    mtbf: u64,
    mttr: u64,
    with_exception_sink: bool,
) -> ModelIR {
    let mut ports = vec![PortSpec::input("in"), PortSpec::output("out")];
    if with_exception_sink {
        ports.push(PortSpec::exception("exception"));
    }
    let mut blocks = vec![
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
                duration: Expr::lit_duration(proc_dur),
                schedule: None,
                failures: vec![FailureModelSpec {
                    id: "bd".into(),
                    trigger: FailureTrigger::BusyTime {
                        mtbf: Expr::lit_duration(mtbf),
                    },
                    mttr: Expr::lit_duration(mttr),
                    maintenance_pool: None,
                    maintenance_units: 1,
                }],
                interrupt_policy: policy,
            },
            ports,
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
    let mut edges = vec![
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
    if with_exception_sink {
        blocks.push(BlockSpec {
            id: "exc_sink".into(),
            kind: BlockKind::Sink,
            ports: vec![PortSpec::input("in")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        });
        edges.push(EdgeSpec {
            boundary_contract: None,
            from_block: "proc".into(),
            from_port: "exception".into(),
            to_block: "exc_sink".into(),
            to_port: "in".into(),
            active: true,
        });
    }
    ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "interrupt_test".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks,
        edges,
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn pause_and_resume_preserves_exact_remaining_time() {
    let model = make_single_proc_model(InterruptPolicy::PauseAndResume, 100, 60, 30, false);
    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    sim.run_until(Tick(200));
    // 60 elapsed + 30 down + 40 remaining = 130!
    assert_eq!(sim.sink_entities("sink").unwrap()[0].exited_at, Tick(130));
}

#[test]
fn finish_current_defers_off_shift_until_active_job_completes() {
    let mut model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "finish_current".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![ScheduleSpec {
            id: "s".into(),
            default_available: false,
            rules: vec![ScheduleRule::PeriodicInterval {
                active_ticks: 50,
                off_ticks: 40,
                offset_ticks: 0,
            }],
        }],
        blueprints: BTreeMap::new(),
        blocks: vec![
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
                    duration: Expr::lit_duration(70),
                    schedule: Some("s".into()),
                    failures: vec![],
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
        ],
        edges: vec![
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
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    // Break starts at t=50 while job (0..70) is active: must stay Busy until 70, then enter OffShift!
    sim.run_until(Tick(60));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::Busy));
    sim.run_until(Tick(75));
    assert_eq!(sim.sink_count("sink"), Some(1));
    assert_eq!(sim.sink_entities("sink").unwrap()[0].exited_at, Tick(70));
    assert_eq!(sim.block_state("proc"), Some(BlockStateKind::OffShift));
    let _ = &mut model;
}

#[test]
fn abort_and_requeue_restarts_entity_after_recovery() {
    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "abort_requeue".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![ScheduleSpec {
            id: "maint_window".into(),
            default_available: true,
            rules: vec![ScheduleRule::BlackoutRange {
                start_tick: 60,
                end_tick: 90,
            }],
        }],
        blueprints: BTreeMap::new(),
        blocks: vec![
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
                    duration: Expr::lit_duration(100),
                    schedule: Some("maint_window".into()),
                    failures: vec![],
                    interrupt_policy: InterruptPolicy::AbortAndRequeue,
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
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };
    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    sim.run_until(Tick(250));
    // Aborted at 60 by maintenance blackout [60, 90), requeued and restarted fresh for 100 ticks -> exits at 190!
    let exited = sim.sink_entities("sink").unwrap();
    assert_eq!(exited.len(), 1);
    assert_eq!(exited[0].exited_at, Tick(190));
}

#[test]
fn abort_to_exception_routes_entity_to_exception_port_and_emits_signal() {
    let model = make_single_proc_model(InterruptPolicy::AbortToException, 100, 60, 30, true);
    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    sim.run_until(Tick(150));

    assert_eq!(sim.sink_count("sink"), Some(0));
    assert_eq!(sim.sink_count("exc_sink"), Some(1));
    assert_eq!(sim.sink_entities("exc_sink").unwrap()[0].exited_at, Tick(60));
    assert!(sim.exception_events_count() >= 1);
}
