//! Structural and semantic diagnostics for workflow controls.

use des_ir::ModelIR;
use des_validator::{validate_model, DiagnosticCode};
use serde_json::json;

#[test]
fn invalid_workflow_controls_report_ports_channels_and_expression_types() {
    let model: ModelIR = serde_json::from_value(json!({
        "name": "invalid-control",
        "blocks": [
            {"id": "action", "kind": {"kind": "action",
                "duration": {"op": "lit", "value": {"type": "bool", "value": true}}}, "ports": []},
            {"id": "decision", "kind": {"kind": "decision", "default_port": "missing",
                "branches": [{"port": "also_missing",
                    "condition": {"op": "lit", "value": {"type": "int", "value": 1}}}]}, "ports": []},
            {"id": "signal", "kind": {"kind": "signal", "channel": " "}, "ports": []},
            {"id": "await", "kind": {"kind": "await", "channel": "order",
                "timeout": {"op": "lit", "value": {"type": "int", "value": -1}}}, "ports": []}
        ],
        "edges": []
    })).expect("parse control model");
    let report = validate_model(&model);
    for (code, suffix) in [
        (DiagnosticCode::ExpressionTypeError, "action.duration"),
        (DiagnosticCode::UnknownPort, "decision.missing"),
        (DiagnosticCode::UnknownPort, "decision.also_missing"),
        (DiagnosticCode::ExpressionTypeError, "decision.branches[0]"),
        (DiagnosticCode::InvalidQuantity, "signal.channel"),
        (DiagnosticCode::UnknownPort, "await.exception"),
        (DiagnosticCode::NegativeDuration, "await.timeout"),
    ] {
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == code && d.path.ends_with(suffix)),
            "{suffix}: {report:?}"
        );
    }
}
