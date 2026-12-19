//! Control primitive and boundary metadata serialization.

use des_ir::{BlockKind, ModelIR, SystemDomain};
use serde_json::{json, Value};

#[test]
fn workflow_control_metadata_round_trips_and_defaults() {
    let source = json!({
        "name": "control",
        "blocks": [
            {"id": "action", "kind": {"kind": "action"}, "ports": [], "domain": "workflow"},
            {"id": "decision", "kind": {"kind": "decision", "branches": [],
                "default_port": "out"}, "ports": []},
            {"id": "signal", "kind": {"kind": "signal", "channel": "order"}, "ports": []},
            {"id": "await", "kind": {"kind": "await", "channel": "order"}, "ports": []}
        ],
        "edges": [{"from_block": "action", "from_port": "out",
            "to_block": "decision", "to_port": "in",
            "boundary_contract": {"protocol": "http"}}],
        "signal_contracts": {"order": {"sla": "one tick", "failure_semantics": "timeout"}}
    });
    let model: ModelIR = serde_json::from_value(source).expect("parse workflow model");
    assert_eq!(model.blocks[0].domain, Some(SystemDomain::Workflow));
    assert_eq!(model.blocks[1].domain, None);
    assert!(matches!(
        model.blocks[0].kind,
        BlockKind::Action { duration: None, .. }
    ));
    assert!(matches!(
        model.blocks[3].kind,
        BlockKind::Await { timeout: None, .. }
    ));
    let encoded = serde_json::to_value(&model).expect("serialize workflow model");
    assert_eq!(encoded["signal_contracts"]["order"]["sla"], "one tick");
    assert_eq!(encoded["edges"][0]["boundary_contract"]["protocol"], "http");
    assert_eq!(encoded["blocks"][1]["domain"], Value::Null);
    assert_eq!(
        serde_json::from_value::<ModelIR>(encoded).expect("read encoded model"),
        model
    );
}

#[test]
fn nested_dependency_graph_and_reality_bindings_round_trip() {
    let model: ModelIR = serde_json::from_value(json!({
        "name": "reality",
        "blocks": [
            {"id": "start", "kind": {"kind": "action"}, "ports": [],
                "code_ref": {"file": "controller.rs", "symbol": "authorize"}},
            {"id": "lift", "kind": {"kind": "action"}, "ports": [], "domain": "physical",
                "reality_binding": {"kind": "physical", "asset_id": "LIFT-1"}}
        ],
        "edges": [],
        "dependencies": [{"id": "permit", "target": "lift", "requires":
            {"kind": "all_of", "rules": [
                {"kind": "step_completed", "path": "start"},
                {"kind": "at_least", "k": 1, "of": [
                    {"kind": "signal_received", "channel": "interlock"},
                    {"kind": "not", "rule": {"kind": "conflicts_with", "path": "start"}}
                ]}
            ]}}]
    }))
    .expect("parse model");
    assert!(matches!(
        model.blocks[0].effective_binding(),
        Some(des_ir::RealityBinding::Code(_))
    ));
    assert!(matches!(
        model.blocks[1].effective_binding(),
        Some(des_ir::RealityBinding::Physical(_))
    ));
    let serialized = serde_json::to_string(&model).expect("serialize model");
    assert_eq!(
        serde_json::from_str::<ModelIR>(&serialized).expect("parse again"),
        model
    );
}
