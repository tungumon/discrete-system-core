//! Observability KPIs, effective efficiency vs utilization, composite rollups, and trace tests (TDD RED step for task 7.2).

use std::collections::BTreeMap;

use des_core::observability::TraceFilter;
use des_core::Simulation;
use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, EdgeSpec, Expr, ModelIR, PortMapping,
    PortSpec, ScheduleRule, ScheduleSpec, Tick, SCHEMA_VERSION,
};

#[test]
fn effective_efficiency_excludes_off_shift_while_utilization_includes_full_elapsed() {
    // 24h run (1440 min): shift is 8h (480 min), processor processes 1 job of 360 min (6h).
    // Utilization = 360 / 1440 = 0.25, Effective Efficiency = 360 / 480 = 0.75!
    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "eff_vs_util".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![ScheduleSpec {
            id: "one_shift".into(),
            default_available: false,
            rules: vec![ScheduleRule::PeriodicInterval {
                active_ticks: 480,
                off_ticks: 960,
                offset_ticks: 0,
            }],
        }],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "P".into(),
                    interarrival: Expr::lit_duration(2000),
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
                    duration: Expr::lit_duration(360),
                    schedule: Some("one_shift".into()),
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
    sim.enable_tracing(true);
    sim.run_until(Tick(1440));

    let kpi = sim.observability().block_kpis(&sim, "proc").expect("proc kpis");
    assert!((kpi.utilization - 0.25).abs() < 1e-6, "got {}", kpi.utilization);
    assert!((kpi.effective_efficiency - 0.75).abs() < 1e-6, "got {}", kpi.effective_efficiency);
    assert!((kpi.availability - 1.0).abs() < 1e-6, "got {}", kpi.availability);
    assert!((kpi.yield_rate - 1.0).abs() < 1e-6);
    assert!(kpi.oee > 0.0 && kpi.oee <= 1.0);
    assert_eq!(kpi.exits, 1);

    let trace = sim.trace_events(&TraceFilter {
        block_prefix: Some("proc".into()),
        from_tick: None,
        to_tick: None,
    });
    assert!(!trace.is_empty());
}

#[test]
fn composite_rollup_kpis_aggregate_child_blocks() {
    let cell = CompositeBlueprint {
        name: "Cell".into(),
        domain: None,
        global_imports: vec![],
        pool_imports: vec![],
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blocks: vec![
            BlockSpec {
                id: "q".into(),
                kind: BlockKind::Queue { capacity: Some(10), discipline: Default::default(), timeout: None },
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
                kind: BlockKind::Processor { capacity: 1, duration: Expr::lit_duration(20), schedule: None, failures: vec![], interrupt_policy: Default::default() },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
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
            from_block: "q".into(),
            from_port: "out".into(),
            to_block: "p".into(),
            to_port: "in".into(),
            active: true,
        }],
        external_ports: vec![PortSpec::input("in"), PortSpec::output("out")],
        input_mappings: vec![PortMapping { external_port: "in".into(), internal_block: "q".into(), internal_port: "in".into() }],
        output_mappings: vec![PortMapping { external_port: "out".into(), internal_block: "p".into(), internal_port: "out".into() }],
    };
    let mut blueprints = BTreeMap::new();
    blueprints.insert("Cell".into(), cell);

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "rollup".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source { entity_type: "P".into(), interarrival: Expr::lit_duration(50), max_entities: Some(4), initial_attrs: BTreeMap::new(), batch_size: 1 },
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
                id: "c1".into(),
                kind: BlockKind::Composite { blueprint: "Cell".into() },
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
                to_block: "c1".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "c1".into(),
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

    let mod_kpi = sim.observability().module_kpis(&sim, "c1").expect("c1 kpis");
    assert_eq!(mod_kpi.module_path, "c1");
    assert_eq!(mod_kpi.block_count, 2);
    assert_eq!(mod_kpi.total_exits, 4);
    assert!(mod_kpi.avg_utilization > 0.0);
}
