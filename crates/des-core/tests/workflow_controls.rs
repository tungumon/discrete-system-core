//! End-to-end execution of the workflow control primitives.

use des_core::Simulation;
use des_ir::{ModelIR, SystemDomain, Tick, Value};
use serde_json::{json, Value as Json};

fn block(id: &str, kind: Json, outputs: &[&str]) -> Json {
    let ports: Vec<_> =
        std::iter::once(json!({"name": "in", "direction": "input", "required": false}))
            .chain(
                outputs
                    .iter()
                    .map(|name| json!({"name": name, "direction": "output"})),
            )
            .collect();
    json!({"id": id, "kind": kind, "ports": ports})
}

fn edge(from: &str, port: &str, to: &str) -> Json {
    json!({"from_block": from, "from_port": port, "to_block": to, "to_port": "in"})
}

fn lit(ty: &str, value: Json) -> Json {
    json!({"op": "lit", "value": {"type": ty, "value": value}})
}

#[test]
fn ordered_decision_routes_a_timed_action_without_polling() {
    let model: ModelIR = serde_json::from_value(json!({
        "name": "authorization",
        "blocks": [
            block("source", json!({"kind": "source", "entity_type": "Order", "interarrival": lit("duration", json!(1)), "max_entities": 1}), &["out"]),
            block("action", json!({"kind": "action", "duration": lit("duration", json!(3)), "effects": [
                {"action": "set_entity_attr", "name": "approved", "value": lit("bool", json!(true))}
            ]}), &["out"]),
            block("decision", json!({"kind": "decision", "branches": [
                {"port": "approved", "condition": {"op": "entity_attr", "name": "approved"}},
                {"port": "fallback", "condition": lit("bool", json!(true))}
            ], "default_port": "fallback"}), &["approved", "fallback"]),
            block("approved", json!({"kind": "sink"}), &[]),
            block("fallback", json!({"kind": "sink"}), &[])
        ],
        "edges": [edge("source", "out", "action"), edge("action", "out", "decision"),
            edge("decision", "approved", "approved"), edge("decision", "fallback", "fallback")]
    })).expect("parse authorization flow");
    let mut sim = Simulation::from_model(&model, 1).expect("compile authorization flow");
    sim.run_until(Tick(2));
    assert_eq!(sim.sink_count("approved"), Some(0));
    sim.run_until(Tick(3));
    assert_eq!(sim.sink_count("approved"), Some(1));
    assert_eq!(sim.sink_count("fallback"), Some(0));
    assert_eq!(sim.polling_events_count(), 0);
}

#[test]
fn crane_signal_correlates_and_merges_payload_while_unmatched_waiter_times_out() {
    let key = lit("str", json!("order-1"));
    let source = json!({"kind": "source", "entity_type": "Order", "interarrival": lit("duration", json!(1)), "max_entities": 1});
    let mut crane = block(
        "crane",
        json!({"kind": "await", "channel": "command",
        "correlation_key": key, "merge_payload": true,
        "timeout": lit("duration", json!(5))}),
        &["out", "exception"],
    );
    crane["domain"] = json!("physical");
    let model: ModelIR = serde_json::from_value(json!({
        "name": "crane",
        "blocks": [
            block("order", source.clone(), &["out"]),
            block("signal", json!({"kind": "signal", "channel": "command",
                "correlation_key": key, "payload": {"load": lit("int", json!(7))},
                "delivery_latency": lit("duration", json!(3))}), &["out"]),
            block("orders", json!({"kind": "sink"}), &[]),
            block("pallet", source.clone(), &["out"]), crane,
            block("done", json!({"kind": "sink"}), &[]),
            block("unmatched", source, &["out"]),
            block("await_wrong", json!({"kind": "await", "channel": "command",
                "correlation_key": lit("str", json!("order-2")), "timeout": lit("duration", json!(5))}), &["out", "exception"]),
            block("timeout", json!({"kind": "sink"}), &[])
        ],
        "edges": [edge("order", "out", "signal"), edge("signal", "out", "orders"),
            edge("pallet", "out", "crane"), edge("crane", "out", "done"),
            edge("crane", "exception", "timeout"), edge("unmatched", "out", "await_wrong"),
            edge("await_wrong", "out", "done"), edge("await_wrong", "exception", "timeout")]
    })).expect("parse crane flow");
    let mut sim = Simulation::from_model(&model, 1).expect("compile crane flow");
    sim.enable_viz_recording(Default::default());
    sim.run_until(Tick(2));
    assert_eq!(sim.sink_count("orders"), Some(1));
    assert_eq!(sim.sink_count("done"), Some(0));
    sim.run_until(Tick(3));
    let pallets = sim.sink_entities("done").expect("done sink");
    assert_eq!(pallets[0].attrs["load"], Value::Int(7));
    sim.run_until(Tick(7));
    assert_eq!(sim.sink_count("timeout"), Some(1));
    assert_eq!(sim.exception_events_count(), 1);
    assert_eq!(sim.polling_events_count(), 0);
    let viz = sim.export_viz_bundle().expect("recorded topology");
    assert!(viz
        .topology
        .blocks
        .iter()
        .any(|b| b.path == "crane" && b.domain == Some(SystemDomain::Physical)));
}

#[test]
fn composed_dependency_gates_wake_from_the_last_trigger() {
    let source = json!({"kind": "source", "entity_type": "Order",
        "initial_attrs": {"order_id": lit("str", json!("A"))},
        "interarrival": lit("duration", json!(1)), "max_entities": 1});
    let action = |ticks| json!({"kind": "action", "duration": lit("duration", json!(ticks))});
    let completed = |path| json!({"kind": "step_completed", "path": path});
    let model: ModelIR = serde_json::from_value(json!({
        "name": "shipping gate",
        "variables": [{"name": "ready", "var_type": "bool", "initial": {"type": "bool", "value": false}}],
        "blocks": [
            block("orders", source.clone(), &["out"]),
            block("authorization", action(2), &["out"]),
            block("validation", action(4), &["out"]),
            block("approve", source.clone(), &["out"]),
            block("interlock", source.clone(), &["out"]),
            block("publish", json!({"kind": "signal", "channel": "interlock",
                "correlation_key": lit("str", json!("A")), "delivery_latency": lit("duration", json!(3))}), &["out"]),
            block("maintenance", source.clone(), &["out"]),
            block("service", json!({"kind": "action", "duration": lit("duration", json!(7)), "effects": [
                {"action": "set_var", "scope": "global", "name": "ready", "value": lit("bool", json!(true))}
            ]}), &["out"]),
            block("service_done", json!({"kind": "sink"}), &[]),
            block("load", source, &["out"]),
            block("shipping", json!({"kind": "action"}), &["out"]),
            block("shipped", json!({"kind": "sink"}), &[])
        ],
        "edges": [
            edge("orders", "out", "authorization"), edge("authorization", "out", "validation"),
            edge("validation", "out", "service_done"), edge("approve", "out", "service_done"),
            edge("interlock", "out", "publish"), edge("publish", "out", "service_done"),
            edge("maintenance", "out", "service"), edge("service", "out", "service_done"),
            edge("load", "out", "shipping"), edge("shipping", "out", "shipped")
        ],
        "dependencies": [{
            "id": "safe-to-ship", "target": "shipping",
            "scope": {"kind": "per_correlation_key", "attr": "order_id"},
            "requires": {"kind": "all_of", "rules": [
                {"kind": "at_least", "k": 2, "of": [completed("approve"), completed("authorization"), completed("validation")]},
                {"kind": "any_of", "rules": [{"kind": "signal_received", "channel": "interlock"}, completed("validation")]},
                {"kind": "expr_guard", "expr": {"op": "var", "scope": "global", "name": "ready"}},
                {"kind": "conflicts_with", "path": "service"},
                {"kind": "not", "rule": {"kind": "expr_guard", "expr": lit("bool", json!(false))}}
            ]}
        }]
    })).expect("parse gated shipping flow");
    let mut sim = Simulation::from_model(&model, 1).expect("compile gated shipping flow");
    sim.run_until(Tick(6));
    assert_eq!(sim.sink_count("shipped"), Some(0));
    sim.run_until(Tick(7));
    assert_eq!(sim.sink_count("shipped"), Some(1));
    assert_eq!(sim.polling_events_count(), 0);
}

#[test]
fn module_completion_wakes_a_successor_waiting_on_the_same_transfer() {
    let model: ModelIR = serde_json::from_value(json!({
        "name": "nested completion",
        "blueprints": {"cell": {
            "name": "cell",
            "blocks": [block("work", json!({"kind": "action", "duration": lit("duration", json!(5))}), &["out"])],
            "edges": [],
            "external_ports": [{"name": "in", "direction": "input"}, {"name": "out", "direction": "output"}],
            "input_mappings": [{"external_port": "in", "internal_block": "work", "internal_port": "in"}],
            "output_mappings": [{"external_port": "out", "internal_block": "work", "internal_port": "out"}]
        }},
        "blocks": [
            block("source", json!({"kind": "source", "entity_type": "Order",
                "interarrival": lit("duration", json!(1)), "max_entities": 1}), &["out"]),
            block("module", json!({"kind": "composite", "blueprint": "cell"}), &["out"]),
            block("done", json!({"kind": "sink"}), &[])
        ],
        "edges": [edge("source", "out", "module"), edge("module", "out", "done")],
        "dependencies": [{"id": "cell_done", "target": "done",
            "requires": {"kind": "step_completed", "path": "module"}}]
    })).expect("parse composite model");
    let mut sim = Simulation::from_model(&model, 1).expect("compile composite model");
    sim.run_until(Tick(4));
    assert_eq!(sim.sink_count("done"), Some(0));
    sim.run_until(Tick(5));
    assert_eq!(sim.sink_count("done"), Some(1));
    assert_eq!(sim.polling_events_count(), 0);
}
