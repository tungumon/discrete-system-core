//! Dependency graph diagnostics on canonical model paths.
use des_ir::ModelIR;
use des_validator::{validate_model, DiagnosticCode};
use serde_json::json;

#[test]
fn identifies_cycles_missing_prerequisites_bad_thresholds_and_nonboolean_guards() {
    let model: ModelIR = serde_json::from_value(json!({
        "name": "invalid graph",
        "blocks": [
            {"id": "a", "kind": {"kind": "sink"}, "ports": []},
            {"id": "b", "kind": {"kind": "sink"}, "ports": []}
        ],
        "edges": [],
        "dependencies": [
            {"id": "wait_a", "target": "a", "requires": {"kind": "step_completed", "path": "b"}},
            {"id": "wait_b", "target": "b", "requires": {"kind": "step_completed", "path": "a"}},
            {"id": "broken", "target": "missing", "requires": {"kind": "all_of", "rules": [
                {"kind": "step_completed", "path": "missing2"},
                {"kind": "signal_received", "channel": "missing3"}
            ]}},
            {"id": "invalid", "target": "a", "requires": {"kind": "at_least", "k": 2, "of": [
                {"kind": "expr_guard", "expr": {"op": "lit", "value": {"type": "int", "value": 1}}}
            ]}}
        ]
    }))
    .expect("parse dependency graph");
    let report = validate_model(&model);
    for (code, message) in [
        (DiagnosticCode::DependencyCycle, "a -> b -> a"),
        (DiagnosticCode::UnknownBlock, "'missing'"),
        (DiagnosticCode::UnknownBlock, "'missing2'"),
        (DiagnosticCode::UnknownSignalChannel, "'missing3'"),
        (DiagnosticCode::InvalidQuantity, "Threshold 2"),
        (DiagnosticCode::ExpressionTypeError, "Boolean"),
    ] {
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == code && d.message.contains(message)),
            "{code:?}: {report:?}"
        );
    }
}
