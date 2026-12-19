//! Virtual flush on read, lead-time breakdown, and warm-up reset tests (TDD RED step for task 7.1).

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BlockHooks, BlockKind, BlockSpec, BlockStateKind, EdgeSpec, Expr, ModelIR, PortSpec,
    QueueDiscipline, Tick, SCHEMA_VERSION,
};

fn simple_model(interarrival: u64, proc_dur: u64, max_entities: u64) -> ModelIR {
    ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "stats_test".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "P".into(),
                    interarrival: Expr::lit_duration(interarrival),
                    max_entities: Some(max_entities),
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
                id: "proc".into(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::lit_duration(proc_dur),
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
    }
}

#[test]
fn virtual_flush_reports_exact_busy_ticks_mid_job_without_mutating_state() {
    let model = simple_model(1000, 200, 1);
    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    // Job starts at t=0 for 200 ticks. Query mid-job at t=150 (no event at 150!).
    sim.run_until(Tick(150));
    let snap = sim.block_stats_snapshot("proc", Tick(150)).expect("proc stats");
    assert_eq!(snap.current_state, BlockStateKind::Busy);
    assert_eq!(snap.busy_ticks, 150);
    assert_eq!(snap.exits, 0);

    // State untouched: job completes at exact tick 200.
    sim.run_until(Tick(250));
    let exited = sim.sink_entities("sink").unwrap();
    assert_eq!(exited[0].exited_at, Tick(200));
    let snap_end = sim.block_stats_snapshot("proc", Tick(250)).unwrap();
    assert_eq!(snap_end.busy_ticks, 200);
    assert_eq!(snap_end.idle_ticks, 50);
}

#[test]
fn entity_lead_time_breaks_down_value_add_wait_and_blocked() {
    // src emits at 0 and 0->30: job 0 takes 70 (0..70), job 1 waits 40 (30..70), then p2 blocks job 1 for 10!
    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "lead_time".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "P".into(),
                    interarrival: Expr::lit_duration(30),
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
                kind: BlockKind::Queue { capacity: Some(10), discipline: QueueDiscipline::Fifo, timeout: None },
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
                kind: BlockKind::Processor { capacity: 1, duration: Expr::lit_duration(70), schedule: None, failures: vec![], interrupt_policy: Default::default() },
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
                kind: BlockKind::Processor { capacity: 1, duration: Expr::lit_duration(80), schedule: None, failures: vec![], interrupt_policy: Default::default() },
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
                from_block: "p1".into(),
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
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };
    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    sim.run_until(Tick(400));
    let exited = sim.sink_entities("sink").unwrap();
    let e1 = &exited[1];
    // Created t=30; waits in q [30, 70)=40; value-add in p1 [70, 140)=70; blocked in p1 [140, 150)=10; value-add in p2 [150, 230)=80.
    assert_eq!(e1.wait_ticks, 40);
    assert_eq!(e1.blocked_ticks, 10);
    assert_eq!(e1.value_add_ticks, 150);
    assert_eq!(e1.total_lead_time(), 200);
}

#[test]
fn warmup_reset_clears_stats_mid_job_without_disturbing_entity() {
    let model = simple_model(1000, 200, 1);
    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    sim.run_until(Tick(100));
    sim.reset_stats(Tick(100));
    sim.run_until(Tick(250));

    let snap = sim.block_stats_snapshot("proc", Tick(250)).unwrap();
    // Elapsed strictly from 100..250 = 150: busy 100..200 = 100, idle 200..250 = 50.
    assert_eq!(snap.elapsed_ticks, 150);
    assert_eq!(snap.busy_ticks, 100);
    assert_eq!(snap.idle_ticks, 50);
    assert_eq!(sim.sink_entities("sink").unwrap()[0].exited_at, Tick(200));
}
