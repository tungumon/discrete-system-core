//! Static validation tests for TaktLineSpec and PERT TaskGraphSpec.

use std::collections::BTreeMap;

use des_ir::{
    AccessLockConstraint, BlockKind, BlockSpec, CarryoverPolicy, EdgeSpec, EndOfLineReworkSpec,
    Expr, ModelIR, PortSpec, PrecedenceEdge, TaktLineSpec, TaktMode, TaktStationSpec,
    TaskGraphSpec, TaskSpec, Value, ViolationPolicy,
};
use des_validator::{DiagnosticCode, validate_model};

fn base_takt_model(takt_spec: TaktLineSpec, with_exception_port: bool) -> ModelIR {
    let mut ports = vec![PortSpec::input("in"), PortSpec::output("out")];
    if with_exception_port {
        ports.push(PortSpec::exception("exception"));
    }
    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "takt_val_test".to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "src".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Unit".to_string(),
                    interarrival: Expr::Lit { value: Value::Duration(60) },
                    max_entities: Some(5),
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
                id: "line".to_string(),
                kind: BlockKind::TaktLine(takt_spec),
                ports,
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
    }
}

#[test]
fn rejects_zero_takt_time_and_empty_stations() {
    let model = base_takt_model(
        TaktLineSpec {
            takt_time: 0,
            mode: TaktMode::StopAndFix,
            stations: vec![],
            task_graph: None,
            eol_rework: Some(EndOfLineReworkSpec {
                capacity: 0,
                schedule: None,
            }),
        },
        false,
    );
    let report = validate_model(&model);
    assert!(!report.is_valid());
    let qty_errs = report
        .diagnostics
        .iter()
        .filter(|d| d.code == DiagnosticCode::InvalidQuantity)
        .count();
    assert!(qty_errs >= 3, "expected errors for takt_time, empty stations, eol capacity; got {:?}", report.diagnostics);
}

#[test]
fn rejects_pert_task_graph_cycle() {
    let model = base_takt_model(
        TaktLineSpec {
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
                        id: "t1".to_string(),
                        assigned_station: "s1".to_string(),
                        duration: Expr::Lit { value: Value::Duration(20) },
                        eligible_stations: vec![],
                        can_do_at_eol: true,
                    },
                    TaskSpec {
                        id: "t2".to_string(),
                        assigned_station: "s2".to_string(),
                        duration: Expr::Lit { value: Value::Duration(20) },
                        eligible_stations: vec![],
                        can_do_at_eol: true,
                    },
                ],
                precedences: vec![
                    PrecedenceEdge {
                        prerequisite: "t1".to_string(),
                        dependent: "t2".to_string(),
                        on_violation: None,
                    },
                    PrecedenceEdge {
                        prerequisite: "t2".to_string(),
                        dependent: "t1".to_string(),
                        on_violation: None,
                    },
                ],
                access_locks: vec![],
            }),
            eol_rework: None,
        },
        false,
    );
    let report = validate_model(&model);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::TaskGraphCycle),
        "expected TaskGraphCycle, got {:?}",
        report.diagnostics
    );
}

#[test]
fn rejects_unknown_station_task_and_missing_exception_port_and_bad_expr() {
    let model = base_takt_model(
        TaktLineSpec {
            takt_time: 60,
            mode: TaktMode::PushThrough {
                carryover: CarryoverPolicy::DownstreamIfEligible,
            },
            stations: vec![TaktStationSpec {
                id: "s1".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            }],
            task_graph: Some(TaskGraphSpec {
                tasks: vec![
                    TaskSpec {
                        id: "t1".to_string(),
                        assigned_station: "ghost_station".to_string(),
                        duration: Expr::Lit { value: Value::Bool(true) },
                        eligible_stations: vec!["bad_elig".to_string()],
                        can_do_at_eol: false,
                    },
                ],
                precedences: vec![PrecedenceEdge {
                    prerequisite: "t1".to_string(),
                    dependent: "ghost_task".to_string(),
                    on_violation: Some(ViolationPolicy::RouteToException),
                }],
                access_locks: vec![AccessLockConstraint {
                    closing_task: "ghost_close".to_string(),
                    target_task: "t1".to_string(),
                    on_violation: ViolationPolicy::TeardownPenalty {
                        penalty: Expr::Lit { value: Value::Int(-10) },
                    },
                }],
            }),
            eol_rework: None,
        },
        false, // missing exception port!
    );
    let report = validate_model(&model);
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::UnknownBlock));
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::UnknownPort));
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::ExpressionTypeError));
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::NegativeDuration));
}

#[test]
fn accepts_valid_takt_line_with_pert_constraints_and_exception_port() {
    let model = base_takt_model(
        TaktLineSpec {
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
                        id: "wiring".to_string(),
                        assigned_station: "s1".to_string(),
                        duration: Expr::Lit { value: Value::Duration(50) },
                        eligible_stations: vec!["s2".to_string()],
                        can_do_at_eol: true,
                    },
                    TaskSpec {
                        id: "panel".to_string(),
                        assigned_station: "s2".to_string(),
                        duration: Expr::Lit { value: Value::Duration(40) },
                        eligible_stations: vec![],
                        can_do_at_eol: true,
                    },
                ],
                precedences: vec![PrecedenceEdge {
                    prerequisite: "wiring".to_string(),
                    dependent: "panel".to_string(),
                    on_violation: None,
                }],
                access_locks: vec![AccessLockConstraint {
                    closing_task: "panel".to_string(),
                    target_task: "wiring".to_string(),
                    on_violation: ViolationPolicy::RouteToException,
                }],
            }),
            eol_rework: Some(EndOfLineReworkSpec {
                capacity: 2,
                schedule: None,
            }),
        },
        true,
    );
    let report = validate_model(&model);
    assert!(report.is_valid(), "unexpected errors: {:?}", report.diagnostics);
}
