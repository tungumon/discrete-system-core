//! Integration tests for zero-polling TaktLine execution, carryover, PERT constraints, and Takt KPIs.

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    AccessLockConstraint, BlockKind, BlockSpec, CarryoverPolicy, EdgeSpec, EndOfLineReworkSpec,
    Expr, ModelIR, PortSpec, PrecedenceEdge, TaktLineSpec, TaktMode, TaktStationSpec,
    TaskGraphSpec, TaskSpec, Value, ViolationPolicy,
};

fn build_takt_model(
    interarrival: u64,
    max_entities: u64,
    takt_spec: TaktLineSpec,
    with_exception_sink: bool,
) -> ModelIR {
    let mut line_ports = vec![PortSpec::input("in"), PortSpec::output("out")];
    if with_exception_sink {
        line_ports.push(PortSpec::exception("exception"));
    }
    let mut blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "Unit".to_string(),
                interarrival: Expr::Lit {
                    value: Value::Duration(interarrival),
                },
                max_entities: Some(max_entities),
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
        BlockSpec {
            id: "q_in".to_string(),
            kind: BlockKind::Queue {
                capacity: None,
                discipline: Default::default(),
                timeout: None,
            },
            ports: vec![PortSpec::input("in"), PortSpec::output("out")],
            hooks: Default::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
        BlockSpec {
            id: "line".to_string(),
            kind: BlockKind::TaktLine(takt_spec),
            ports: line_ports,
            hooks: Default::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        },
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
    ];
    let mut edges = vec![
        EdgeSpec {
            boundary_contract: None,
            from_block: "src".to_string(),
            from_port: "out".to_string(),
            to_block: "q_in".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "q_in".to_string(),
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
    ];
    if with_exception_sink {
        blocks.push(BlockSpec {
            id: "scrap".to_string(),
            kind: BlockKind::Sink,
            ports: vec![PortSpec::input("in")],
            hooks: Default::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        });
        edges.push(EdgeSpec {
            boundary_contract: None,
            from_block: "line".to_string(),
            from_port: "exception".to_string(),
            to_block: "scrap".to_string(),
            to_port: "in".to_string(),
            active: true,
        });
    }
    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "takt_sim_test".to_string(),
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
fn takt_synchronized_pulse_and_zero_polling() {
    // 3 stations, takt = 60, each station takes 40 ticks -> 1 entity exits at tick 180.
    let spec = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::StopAndFix,
        stations: vec![
            TaktStationSpec {
                id: "s1".to_string(),
                duration: Some(Expr::Lit { value: Value::Duration(40) }),
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "s2".to_string(),
                duration: Some(Expr::Lit { value: Value::Duration(40) }),
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "s3".to_string(),
                duration: Some(Expr::Lit { value: Value::Duration(40) }),
                schedule: None,
                failures: vec![],
            },
        ],
        task_graph: None,
        eol_rework: None,
    };
    let model = build_takt_model(60, 1, spec, false);
    let mut sim = Simulation::from_model(&model, 1).expect("compile takt model");
    sim.run_until(des_ir::Tick(300));

    assert_eq!(sim.polling_events_count(), 0);
    assert_eq!(sim.sink_count("sink"), Some(1));
    let exited = sim.sink_entities("sink").expect("sink exited");
    assert_eq!(exited[0].exited_at, des_ir::Tick(180));

    let kpis = sim.all_kpis();
    let tk = kpis.takt_lines.get("line").expect("line takt KPI");
    assert_eq!(tk.takt_cycles, 3);
    assert_eq!(tk.andon_stop_count, 0);
    assert_eq!(tk.andon_stop_ticks, 0);
    assert_eq!(tk.traveled_work_ticks, 0);
}

#[test]
fn takt_stop_and_fix_holds_line_and_records_andon_time() {
    // 2 stations, takt = 60, s1 = 40, s2 = 75 -> pulse 1 at 60, pulse 2 held until 60+75=135 (andon +15).
    let spec = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::StopAndFix,
        stations: vec![
            TaktStationSpec {
                id: "s1".to_string(),
                duration: Some(Expr::Lit { value: Value::Duration(40) }),
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "s2".to_string(),
                duration: Some(Expr::Lit { value: Value::Duration(75) }),
                schedule: None,
                failures: vec![],
            },
        ],
        task_graph: None,
        eol_rework: None,
    };
    let model = build_takt_model(60, 1, spec, false);
    let mut sim = Simulation::from_model(&model, 1).expect("compile stop_and_fix");
    sim.run_until(des_ir::Tick(300));

    assert_eq!(sim.polling_events_count(), 0);
    let exited = sim.sink_entities("sink").expect("sink exited");
    assert_eq!(exited.len(), 1);
    assert_eq!(exited[0].exited_at, des_ir::Tick(135));

    let kpis = sim.all_kpis();
    let tk = kpis.takt_lines.get("line").expect("line takt KPI");
    assert_eq!(tk.andon_stop_count, 1);
    assert_eq!(tk.andon_stop_ticks, 15);
    assert_eq!(tk.traveled_work_ticks, 0);
}

#[test]
fn takt_push_through_end_of_line_only_accumulates_traveled_work() {
    // s1 takes 80 ticks (overruns 60 by 20), s2 takes 30 ticks.
    // Under EndOfLineOnly, s2 does NOT work off s1's 20 ticks; EOL bay finishes the 20 ticks -> exits at 120 + 20 = 140.
    let spec = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::PushThrough {
            carryover: CarryoverPolicy::EndOfLineOnly,
        },
        stations: vec![
            TaktStationSpec {
                id: "s1".to_string(),
                duration: Some(Expr::Lit { value: Value::Duration(80) }),
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "s2".to_string(),
                duration: Some(Expr::Lit { value: Value::Duration(30) }),
                schedule: None,
                failures: vec![],
            },
        ],
        task_graph: None,
        eol_rework: Some(EndOfLineReworkSpec {
            capacity: 1,
            schedule: None,
        }),
    };
    let model = build_takt_model(60, 1, spec, false);
    let mut sim = Simulation::from_model(&model, 1).expect("compile push_through eol");
    sim.run_until(des_ir::Tick(300));

    let exited = sim.sink_entities("sink").expect("sink exited");
    assert_eq!(exited.len(), 1);
    assert_eq!(exited[0].exited_at, des_ir::Tick(140));

    let kpis = sim.all_kpis();
    let tk = kpis.takt_lines.get("line").expect("line takt KPI");
    assert_eq!(tk.andon_stop_count, 0);
    assert_eq!(tk.traveled_work_ticks, 20);
    assert_eq!(tk.traveled_work_entities, 1);
    assert_eq!(tk.eol_rework_ticks, 20);
}

#[test]
fn takt_push_through_downstream_if_eligible_absorbs_work_in_slack() {
    // t1 at s1 takes 75 ticks (15 remaining), eligible at s2.
    // t2 at s2 takes 35 ticks. Spare slack at s2 is 25 >= 15 -> finishes at s2, 0 EOL rework, exits at 120!
    let spec = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::PushThrough {
            carryover: CarryoverPolicy::DownstreamIfEligible,
        },
        stations: vec![
            TaktStationSpec {
                id: "s1".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "s2".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
        ],
        task_graph: Some(TaskGraphSpec {
            tasks: vec![
                TaskSpec {
                    id: "t1".to_string(),
                    assigned_station: "s1".to_string(),
                    duration: Expr::Lit { value: Value::Duration(75) },
                    eligible_stations: vec!["s2".to_string()],
                    can_do_at_eol: true,
                },
                TaskSpec {
                    id: "t2".to_string(),
                    assigned_station: "s2".to_string(),
                    duration: Expr::Lit { value: Value::Duration(35) },
                    eligible_stations: vec![],
                    can_do_at_eol: true,
                },
            ],
            precedences: vec![PrecedenceEdge {
                prerequisite: "t1".to_string(),
                dependent: "t2".to_string(),
                on_violation: None,
            }],
            access_locks: vec![],
        }),
        eol_rework: Some(EndOfLineReworkSpec {
            capacity: 1,
            schedule: None,
        }),
    };
    let model = build_takt_model(60, 1, spec, false);
    let mut sim = Simulation::from_model(&model, 1).expect("compile downstream absorption");
    sim.run_until(des_ir::Tick(300));

    let exited = sim.sink_entities("sink").expect("sink exited");
    assert_eq!(exited.len(), 1);
    assert_eq!(exited[0].exited_at, des_ir::Tick(120));

    let kpis = sim.all_kpis();
    let tk = kpis.takt_lines.get("line").expect("line takt KPI");
    assert_eq!(tk.traveled_work_ticks, 15);
    assert_eq!(tk.eol_rework_ticks, 0);
}

#[test]
fn takt_geometric_lock_teardown_penalty_and_route_to_exception_and_force_stop() {
    // Case 1: TeardownPenalty(40) when panel (s2) closes over unfinished wiring (s1, 80 ticks -> 20 left).
    // At EOL: wiring remaining 20 + teardown 40 = 60 ticks -> exits at 120 + 60 = 180.
    let spec_teardown = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::PushThrough {
            carryover: CarryoverPolicy::EndOfLineOnly,
        },
        stations: vec![
            TaktStationSpec {
                id: "s1".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "s2".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
        ],
        task_graph: Some(TaskGraphSpec {
            tasks: vec![
                TaskSpec {
                    id: "wiring".to_string(),
                    assigned_station: "s1".to_string(),
                    duration: Expr::Lit { value: Value::Duration(80) },
                    eligible_stations: vec![],
                    can_do_at_eol: true,
                },
                TaskSpec {
                    id: "panel".to_string(),
                    assigned_station: "s2".to_string(),
                    duration: Expr::Lit { value: Value::Duration(30) },
                    eligible_stations: vec![],
                    can_do_at_eol: true,
                },
            ],
            precedences: vec![],
            access_locks: vec![AccessLockConstraint {
                closing_task: "panel".to_string(),
                target_task: "wiring".to_string(),
                on_violation: ViolationPolicy::TeardownPenalty {
                    penalty: Expr::Lit { value: Value::Duration(40) },
                },
            }],
        }),
        eol_rework: Some(EndOfLineReworkSpec {
            capacity: 1,
            schedule: None,
        }),
    };
    let model1 = build_takt_model(60, 1, spec_teardown, false);
    let mut sim1 = Simulation::from_model(&model1, 1).expect("compile teardown");
    sim1.run_until(des_ir::Tick(300));
    assert_eq!(
        sim1.sink_entities("sink").expect("sink")[0].exited_at,
        des_ir::Tick(180)
    );
    let tk1 = sim1.all_kpis().takt_lines.get("line").expect("kpi").clone();
    assert_eq!(tk1.constraint_violations, 1);
    assert_eq!(tk1.eol_rework_ticks, 60);

    // Case 2: RouteToException when panel closes over unfinished wiring -> routed to scrap sink.
    let spec_exc = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::PushThrough {
            carryover: CarryoverPolicy::EndOfLineOnly,
        },
        stations: vec![
            TaktStationSpec {
                id: "s1".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "s2".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
        ],
        task_graph: Some(TaskGraphSpec {
            tasks: vec![
                TaskSpec {
                    id: "wiring".to_string(),
                    assigned_station: "s1".to_string(),
                    duration: Expr::Lit { value: Value::Duration(80) },
                    eligible_stations: vec![],
                    can_do_at_eol: true,
                },
                TaskSpec {
                    id: "panel".to_string(),
                    assigned_station: "s2".to_string(),
                    duration: Expr::Lit { value: Value::Duration(30) },
                    eligible_stations: vec![],
                    can_do_at_eol: true,
                },
            ],
            precedences: vec![],
            access_locks: vec![AccessLockConstraint {
                closing_task: "panel".to_string(),
                target_task: "wiring".to_string(),
                on_violation: ViolationPolicy::RouteToException,
            }],
        }),
        eol_rework: None,
    };
    let model2 = build_takt_model(60, 1, spec_exc, true);
    let mut sim2 = Simulation::from_model(&model2, 1).expect("compile route_to_exception");
    sim2.run_until(des_ir::Tick(300));
    assert_eq!(sim2.sink_count("sink"), Some(0));
    assert_eq!(sim2.sink_count("scrap"), Some(1));
    assert_eq!(
        sim2.all_kpis().takt_lines.get("line").expect("kpi").constraint_violations,
        1
    );

    // Case 3: ForceStopAndFix overrides PushThrough so wiring finishes at tick 80 (andon +20), then panel at s2 exits at 140.
    let spec_force = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::PushThrough {
            carryover: CarryoverPolicy::EndOfLineOnly,
        },
        stations: vec![
            TaktStationSpec {
                id: "s1".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "s2".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
        ],
        task_graph: Some(TaskGraphSpec {
            tasks: vec![
                TaskSpec {
                    id: "wiring".to_string(),
                    assigned_station: "s1".to_string(),
                    duration: Expr::Lit { value: Value::Duration(80) },
                    eligible_stations: vec![],
                    can_do_at_eol: true,
                },
                TaskSpec {
                    id: "panel".to_string(),
                    assigned_station: "s2".to_string(),
                    duration: Expr::Lit { value: Value::Duration(30) },
                    eligible_stations: vec![],
                    can_do_at_eol: true,
                },
            ],
            precedences: vec![],
            access_locks: vec![AccessLockConstraint {
                closing_task: "panel".to_string(),
                target_task: "wiring".to_string(),
                on_violation: ViolationPolicy::ForceStopAndFix,
            }],
        }),
        eol_rework: None,
    };
    let model3 = build_takt_model(60, 1, spec_force, false);
    let mut sim3 = Simulation::from_model(&model3, 1).expect("compile force_stop");
    sim3.run_until(des_ir::Tick(300));
    assert_eq!(
        sim3.sink_entities("sink").expect("sink")[0].exited_at,
        des_ir::Tick(140)
    );
    let tk3 = sim3.all_kpis().takt_lines.get("line").expect("kpi").clone();
    assert_eq!(tk3.andon_stop_count, 1);
    assert_eq!(tk3.andon_stop_ticks, 20);
    assert_eq!(tk3.traveled_work_ticks, 0);
}

#[test]
fn takt_impossible_eol_and_downstream_blocked_hold() {
    // 1. Task with can_do_at_eol = false pushed unfinished -> routed to exception port at end of line.
    let spec_impossible = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::PushThrough {
            carryover: CarryoverPolicy::EndOfLineOnly,
        },
        stations: vec![TaktStationSpec {
            id: "s1".to_string(),
            duration: None,
            schedule: None,
            failures: vec![],
        }],
        task_graph: Some(TaskGraphSpec {
            tasks: vec![TaskSpec {
                id: "internal_weld".to_string(),
                assigned_station: "s1".to_string(),
                duration: Expr::Lit { value: Value::Duration(90) },
                eligible_stations: vec![],
                can_do_at_eol: false,
            }],
            precedences: vec![],
            access_locks: vec![],
        }),
        eol_rework: Some(EndOfLineReworkSpec {
            capacity: 1,
            schedule: None,
        }),
    };
    let model = build_takt_model(60, 1, spec_impossible, true);
    let mut sim = Simulation::from_model(&model, 1).expect("compile impossible eol");
    sim.run_until(des_ir::Tick(200));
    assert_eq!(sim.sink_count("sink"), Some(0));
    assert_eq!(sim.sink_count("scrap"), Some(1));
    assert_eq!(
        sim.all_kpis().takt_lines.get("line").expect("kpi").constraint_violations,
        1
    );

    // 2. Downstream blocked reactive hold: 2 entities enter 1-station takt (takt=50),
    //    followed by a slow Processor (capacity=1, duration=120) -> 2nd entity holds takt until tick 170.
    let spec_simple = TaktLineSpec {
        takt_time: 50,
        mode: TaktMode::StopAndFix,
        stations: vec![TaktStationSpec {
            id: "s1".to_string(),
            duration: Some(Expr::Lit { value: Value::Duration(30) }),
            schedule: None,
            failures: vec![],
        }],
        task_graph: None,
        eol_rework: None,
    };
    let mut m = build_takt_model(10, 3, spec_simple, false);
    // Insert slow processor between line and sink.
    m.blocks.push(BlockSpec {
        id: "slow_out".to_string(),
        kind: BlockKind::Processor {
            capacity: 1,
            duration: Expr::Lit { value: Value::Duration(120) },
            schedule: None,
            failures: vec![],
            interrupt_policy: Default::default(),
        },
        ports: vec![PortSpec::input("in"), PortSpec::output("out")],
        hooks: Default::default(),
        enabled: true,
        layout: None,
        description: None,
        domain: None,
        reality_binding: None,
        code_ref: None,
    });
    m.edges.retain(|e| !(e.from_block == "line" && e.to_block == "sink"));
    m.edges.push(EdgeSpec {
        boundary_contract: None,
        from_block: "line".to_string(),
        from_port: "out".to_string(),
        to_block: "slow_out".to_string(),
        to_port: "in".to_string(),
        active: true,
    });
    m.edges.push(EdgeSpec {
        boundary_contract: None,
        from_block: "slow_out".to_string(),
        from_port: "out".to_string(),
        to_block: "sink".to_string(),
        to_port: "in".to_string(),
        active: true,
    });

    let mut sim_blk = Simulation::from_model(&m, 1).expect("compile blocked takt");
    sim_blk.run_until(des_ir::Tick(600));
    assert_eq!(sim_blk.polling_events_count(), 0);
    assert_eq!(sim_blk.sink_count("sink"), Some(3));
    let tk_blk = sim_blk.all_kpis().takt_lines.get("line").expect("kpi").clone();
    assert!(tk_blk.blocked_takt_ticks > 0, "expected blocked_takt_ticks > 0, got {tk_blk:?}");
}

