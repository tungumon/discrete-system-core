//! Unit and end-to-end simulation tests for `des-manufacturing` Rust blueprints.

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BlockKind, BlockSpec, CarryoverPolicy, CombinerMode, CompositeBlueprint, EdgeSpec, Expr,
    ModelIR, PortSpec, RoutingPolicy, Tick, Value, ViolationPolicy,
};
use des_manufacturing::{
    AssemblyStationBuilder, BufferBuilder, EndOfLineReworkBay, ParallelLaneSpec,
    ParallelStationBuilder, QualityGateBuilder, ShiftWorkforceBuilder, TaktLineBuilder,
    TaskGraphBuilder, WorkstationBuilder,
};
use des_validator::validate_model;

fn composite_block(id: &str, bp: &CompositeBlueprint) -> BlockSpec {
    BlockSpec {
        id: id.to_string(),
        kind: BlockKind::Composite {
            blueprint: bp.name.clone(),
        },
        ports: bp.external_ports.clone(),
        hooks: Default::default(),
        enabled: true,
        layout: None,
        description: None,
        domain: None,
        reality_binding: None,
        code_ref: None,
    }
}

#[test]
fn ported_five_blueprints_validate_and_simulate() {
    let (sched, pool) = ShiftWorkforceBuilder::new("ops", 2)
        .shift_minutes(0, 24 * 60)
        .break_minutes(None)
        .build();

    let buf = BufferBuilder::new("Buf")
        .capacity(Some(10))
        .entity_type(Some("Part".to_string()))
        .build();
    let ws = WorkstationBuilder::new(
        "Ws",
        Expr::Lit {
            value: Value::Duration(10),
        },
    )
    .operator_pool(Some("ops".to_string()), 1)
    .entity_type(Some("Part".to_string()))
    .build();
    let qg = QualityGateBuilder::new("Qg", 0.0)
        .inspection_duration(Expr::Lit {
            value: Value::Duration(2),
        })
        .entity_type(Some("Part".to_string()))
        .build();

    let mut recipe = BTreeMap::new();
    recipe.insert("a".to_string(), 1);
    let asm = AssemblyStationBuilder::new(
        "Asm",
        recipe,
        Expr::Lit {
            value: Value::Duration(5),
        },
        CombinerMode::Transform {
            output_entity_type: "Kit".to_string(),
            merge_attrs: false,
        },
    )
    .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(buf.name.clone(), buf.clone());
    blueprints.insert(ws.name.clone(), ws.clone());
    blueprints.insert(qg.name.clone(), qg.clone());
    blueprints.insert(asm.name.clone(), asm.clone());

    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "ported_five".to_string(),
        calendar_anchor: Some(des_ir::CalendarAnchor {
            start_utc: "2026-01-05T09:00:00Z".to_string(),
            tick_unit: des_ir::TickUnit::Minute,
        }),
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![pool],
        schedules: vec![sched],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "src".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Part".to_string(),
                    interarrival: Expr::Lit {
                        value: Value::Duration(15),
                    },
                    max_entities: Some(4),
                    initial_attrs: BTreeMap::new(),
                    batch_size: 1,
                },
                ports: vec![PortSpec::output("out").with_entity_type("Part")],
                hooks: Default::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            composite_block("b1", &buf),
            composite_block("w1", &ws),
            composite_block("q1", &qg),
            composite_block("a1", &asm),
            BlockSpec {
                id: "sink".to_string(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in").with_entity_type("Kit")],
                hooks: Default::default(),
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
                from_block: "src".to_string(),
                from_port: "out".to_string(),
                to_block: "b1".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "b1".to_string(),
                from_port: "out".to_string(),
                to_block: "w1".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "w1".to_string(),
                from_port: "out".to_string(),
                to_block: "q1".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "q1".to_string(),
                from_port: "pass".to_string(),
                to_block: "a1".to_string(),
                to_port: "a".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "a1".to_string(),
                from_port: "out".to_string(),
                to_block: "sink".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let report = validate_model(&model);
    assert!(report.is_valid(), "unexpected errors: {:?}", report.diagnostics);
    let mut sim = Simulation::from_model(&model, 7).expect("compile ported five");
    sim.run_until(Tick(200));
    assert_eq!(sim.sink_count("sink"), Some(4));
}

#[test]
fn parallel_station_scales_throughput_across_lanes() {
    // 3 parallel lanes, each takes 30 ticks; arrivals every 10 ticks -> 6 entities finish in <= 90 ticks.
    let ps = ParallelStationBuilder::uniform(
        "CncBank",
        3,
        Expr::Lit {
            value: Value::Duration(30),
        },
    )
    .routing(RoutingPolicy::ShortestQueue)
    .exception_port(true)
    .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(ps.name.clone(), ps.clone());

    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "parallel_test".to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "src".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Part".to_string(),
                    interarrival: Expr::Lit {
                        value: Value::Duration(10),
                    },
                    max_entities: Some(6),
                    initial_attrs: BTreeMap::new(),
                    batch_size: 1,
                },
                ports: vec![PortSpec::output("out")],
                hooks: Default::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            composite_block("cnc", &ps),
            BlockSpec {
                id: "sink".to_string(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in")],
                hooks: Default::default(),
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
                from_block: "src".to_string(),
                from_port: "out".to_string(),
                to_block: "cnc".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "cnc".to_string(),
                from_port: "out".to_string(),
                to_block: "sink".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    assert!(validate_model(&model).is_valid());
    let mut sim = Simulation::from_model(&model, 1).expect("compile parallel station");
    sim.run_until(Tick(90));
    assert_eq!(sim.sink_count("sink"), Some(6));

    // Also verify heterogeneous lane builder with operator pool imports.
    let hetero = ParallelStationBuilder::new("HeteroBank")
        .add_lane(ParallelLaneSpec {
            operator_pool: Some("ops".to_string()),
            ..ParallelLaneSpec::new(Expr::Lit {
                value: Value::Duration(10),
            })
        })
        .add_lane(ParallelLaneSpec::new(Expr::Lit {
            value: Value::Duration(20),
        }))
        .build();
    assert_eq!(hetero.pool_imports, vec!["ops".to_string()]);
}

#[test]
fn takt_line_builder_with_pert_graph_simulates_end_to_end() {
    let tg = TaskGraphBuilder::new()
        .task(
            "wiring",
            "s1",
            Expr::Lit {
                value: Value::Duration(80),
            },
            vec![],
            true,
        )
        .task(
            "panel",
            "s2",
            Expr::Lit {
                value: Value::Duration(30),
            },
            vec![],
            true,
        )
        .blocks_access(
            "panel",
            "wiring",
            ViolationPolicy::TeardownPenalty {
                penalty: Expr::Lit {
                    value: Value::Duration(25),
                },
            },
        )
        .build();

    let takt_bp = TaktLineBuilder::new("FinalAssembly", 60)
        .push_through(CarryoverPolicy::EndOfLineOnly)
        .station("s1", None, None, vec![])
        .station("s2", None, None, vec![])
        .task_graph(tg)
        .eol_rework(EndOfLineReworkBay::new(2))
        .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(takt_bp.name.clone(), takt_bp.clone());

    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "takt_builder_e2e".to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "src".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Car".to_string(),
                    interarrival: Expr::Lit {
                        value: Value::Duration(60),
                    },
                    max_entities: Some(2),
                    initial_attrs: BTreeMap::new(),
                    batch_size: 1,
                },
                ports: vec![PortSpec::output("out")],
                hooks: Default::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            composite_block("line", &takt_bp),
            BlockSpec {
                id: "sink".to_string(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in")],
                hooks: Default::default(),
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
                from_block: "src".to_string(),
                from_port: "out".to_string(),
                to_block: "line".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "line".to_string(),
                from_port: "out".to_string(),
                to_block: "sink".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let report = validate_model(&model);
    assert!(report.is_valid(), "unexpected errors: {:?}", report.diagnostics);
    let mut sim = Simulation::from_model(&model, 1).expect("compile takt builder e2e");
    sim.run_until(Tick(400));
    assert_eq!(sim.sink_count("sink"), Some(2));
    let tk = sim.all_kpis().takt_lines.get("line/takt").expect("takt KPI").clone();
    assert_eq!(tk.constraint_violations, 2);
    assert_eq!(tk.eol_rework_ticks, 90); // 2 entities * (20 remaining + 25 teardown)
}
