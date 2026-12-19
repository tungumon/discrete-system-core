//! Integration tests for TaktLineSpec, TaskGraphSpec, and TaktLineKpi IR contracts.

use des_ir::{
    AccessLockConstraint, AllKpisSnapshot, BlockKind, BlockSpec, CarryoverPolicy,
    EndOfLineReworkSpec, Expr, ModelIR, PortSpec, PrecedenceEdge, TaktLineKpi, TaktLineSpec,
    TaktMode, TaktStationSpec, TaskGraphSpec, TaskSpec, Value, ViolationPolicy,
    model_ir_json_schema,
};
use std::collections::BTreeMap;

#[test]
fn takt_line_spec_roundtrips_json_and_schema() {
    let spec = TaktLineSpec {
        takt_time: 60,
        mode: TaktMode::PushThrough {
            carryover: CarryoverPolicy::DownstreamIfEligible,
        },
        stations: vec![
            TaktStationSpec {
                id: "stn_1".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
            TaktStationSpec {
                id: "stn_2".to_string(),
                duration: None,
                schedule: None,
                failures: vec![],
            },
        ],
        task_graph: Some(TaskGraphSpec {
            tasks: vec![
                TaskSpec {
                    id: "wiring".to_string(),
                    assigned_station: "stn_1".to_string(),
                    duration: Expr::Lit { value: Value::Duration(75) },
                    eligible_stations: vec!["stn_2".to_string()],
                    can_do_at_eol: true,
                },
                TaskSpec {
                    id: "panel".to_string(),
                    assigned_station: "stn_2".to_string(),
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
                on_violation: ViolationPolicy::TeardownPenalty {
                    penalty: Expr::Lit { value: Value::Duration(30) },
                },
            }],
        }),
        eol_rework: Some(EndOfLineReworkSpec {
            capacity: 2,
            schedule: None,
        }),
    };

    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "takt_roundtrip".to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![BlockSpec {
            id: "line_1".to_string(),
            kind: BlockKind::TaktLine(spec.clone()),
            ports: vec![
                PortSpec::input("in"),
                PortSpec::output("out"),
                PortSpec::exception("exception"),
            ],
            hooks: Default::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        }],
        edges: vec![],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let json = serde_json::to_string(&model).expect("serialize model");
    let decoded: ModelIR = serde_json::from_str(&json).expect("deserialize model");
    assert_eq!(decoded, model);

    // Default carryover policy is EndOfLineOnly.
    assert_eq!(CarryoverPolicy::default(), CarryoverPolicy::EndOfLineOnly);

    // StopAndFix roundtrip.
    let stop_mode = TaktMode::StopAndFix;
    let stop_json = serde_json::to_string(&stop_mode).expect("serialize StopAndFix");
    let stop_dec: TaktMode = serde_json::from_str(&stop_json).expect("deserialize StopAndFix");
    assert_eq!(stop_dec, stop_mode);

    // Schema contains TaktLineSpec definitions.
    let schema = model_ir_json_schema();
    assert!(schema.contains("TaktLineSpec"));
    assert!(schema.contains("TaskGraphSpec"));
    assert!(schema.contains("CarryoverPolicy"));
}

#[test]
fn takt_line_kpi_backwards_compatible_on_all_kpis_snapshot() {
    let legacy_json = r#"{
        "at_tick": 100,
        "polling_events": 0,
        "blocks": {},
        "modules": {},
        "pools": {}
    }"#;
    let snap: AllKpisSnapshot =
        serde_json::from_str(legacy_json).expect("deserialize legacy AllKpisSnapshot");
    assert!(snap.takt_lines.is_empty());

    let kpi = TaktLineKpi {
        line_path: "line_1".to_string(),
        at_tick: 120,
        takt_cycles: 2,
        andon_stop_ticks: 15,
        andon_stop_count: 1,
        blocked_takt_ticks: 0,
        traveled_work_ticks: 20,
        traveled_work_entities: 1,
        constraint_violations: 1,
        eol_rework_ticks: 50,
    };
    let kpi_json = serde_json::to_string(&kpi).expect("serialize TaktLineKpi");
    let kpi_dec: TaktLineKpi = serde_json::from_str(&kpi_json).expect("deserialize TaktLineKpi");
    assert_eq!(kpi_dec, kpi);
}
