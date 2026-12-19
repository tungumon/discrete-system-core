//! Tests for keyframe-indexed and scoped `VizRecorder` in `des-core` (TDD RED for task 9.2).

use std::collections::BTreeMap;

use des_core::viz_recorder::VizConfig;
use des_core::Simulation;
use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, EdgeSpec, Expr, ModelIR, PortMapping,
    PortSpec, RuntimeCommandSpec, ScheduledCommandSpec, Tick, VizEventDelta, SCHEMA_VERSION,
};

fn build_scoped_model() -> ModelIR {
    let ws = CompositeBlueprint {
        name: "WS".into(),
        domain: None,
        global_imports: vec![],
        pool_imports: vec![],
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blocks: vec![
            BlockSpec {
                id: "q".into(),
                kind: BlockKind::Queue {
                    capacity: Some(10),
                    discipline: Default::default(),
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
                id: "p".into(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::lit_duration(20),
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
        input_mappings: vec![PortMapping {
            external_port: "in".into(),
            internal_block: "q".into(),
            internal_port: "in".into(),
        }],
        output_mappings: vec![PortMapping {
            external_port: "out".into(),
            internal_block: "p".into(),
            internal_port: "out".into(),
        }],
    };
    let mut blueprints = BTreeMap::new();
    blueprints.insert("WS".into(), ws);

    ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "viz_demo".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "Part".into(),
                    interarrival: Expr::lit_duration(30),
                    max_entities: Some(6),
                    initial_attrs: BTreeMap::new(),
                    batch_size: 1,
                },
                ports: vec![PortSpec::output("out")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: Some(des_ir::LayoutHint { x: 0.0, y: 0.0 }),
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "ws1".into(),
                kind: BlockKind::Composite {
                    blueprint: "WS".into(),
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
                id: "ws2".into(),
                kind: BlockKind::Composite {
                    blueprint: "WS".into(),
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
                to_block: "ws1".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "ws1".into(),
                from_port: "out".into(),
                to_block: "ws2".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "ws2".into(),
                from_port: "out".into(),
                to_block: "sink".into(),
                to_port: "in".into(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![ScheduledCommandSpec {
            at_tick: 100,
            command: RuntimeCommandSpec::SetCapacity {
                target: "ws1/q".into(),
                is_pool: false,
                capacity: 5,
                transition_policy: Default::default(),
            },
        }],
    }
}

#[test]
fn viz_recorder_captures_keyframes_deltas_and_scoped_window() {
    let model = build_scoped_model();
    let mut sim = Simulation::from_model(&model, 1).expect("valid model");
    sim.enable_viz_recording(VizConfig {
        keyframe_interval: 50,
        start_tick: Some(50),
        end_tick: Some(160),
        module_prefix: Some("ws1".into()),
    });
    sim.run_until(Tick(300));

    let bundle = sim.export_viz_bundle().expect("bundle exported");
    assert_eq!(bundle.model_name, "viz_demo");
    assert_eq!(bundle.end_tick, 300);
    assert_eq!(bundle.scope.start_tick, 50);
    assert_eq!(bundle.scope.end_tick, 160);
    assert_eq!(bundle.scope.module_prefix.as_deref(), Some("ws1"));

    // Detailed blocks restricted to ws1 subtree.
    assert!(bundle.topology.blocks.iter().all(|b| b.path.starts_with("ws1/")));
    assert!(!bundle.keyframes.is_empty());
    assert!(bundle.keyframes.iter().all(|k| k.tick >= 50 && k.tick <= 160));
    assert!(bundle.events.iter().all(|e| {
        let t = match e {
            VizEventDelta::EntityCreated { tick, .. }
            | VizEventDelta::EntityTransfer { tick, .. }
            | VizEventDelta::EntityExited { tick, .. }
            | VizEventDelta::StateChanged { tick, .. }
            | VizEventDelta::EdgeToggled { tick, .. }
            | VizEventDelta::PoolChanged { tick, .. }
            | VizEventDelta::ExceptionRaised { tick, .. }
            | VizEventDelta::CapacityChanged { tick, .. } => *tick,
        };
        (50..=160).contains(&t)
    }));
    // Full-run KPI series spans beyond the detailed window.
    assert!(bundle.kpi_series.iter().any(|p| p.tick >= 200));
    assert!(bundle.events.iter().any(|e| matches!(e, VizEventDelta::CapacityChanged { block, capacity: Some(5), .. } if block == "ws1/q")));
}

#[test]
fn viz_recorder_captures_transfers_and_edge_toggles() {
    let model = build_scoped_model();
    let mut sim = Simulation::from_model(&model, 7).expect("valid model");
    sim.enable_viz_recording(VizConfig {
        keyframe_interval: 50,
        start_tick: None,
        end_tick: None,
        module_prefix: None,
    });
    sim.run_until(Tick(300));
    let bundle = sim.export_viz_bundle().expect("bundle");
    assert!(bundle.events.iter().any(|e| matches!(e, VizEventDelta::EntityCreated { .. })));
    assert!(bundle.events.iter().any(|e| matches!(e, VizEventDelta::EntityTransfer { .. })));
    assert!(bundle.events.iter().any(|e| matches!(e, VizEventDelta::EntityExited { .. })));
    assert!(bundle.keyframes.first().map(|k| k.tick) == Some(0));
}

#[test]
fn viz_bundle_propagates_code_ref_and_evaluates_sink_invariants() {
    let mut model = build_scoped_model();
    for b in &mut model.blocks {
        if b.id == "sink" {
            b.description = Some("Authenticated sessions".to_string());
            b.code_ref = Some(des_ir::CodeRef {
                file: Some("src/auth/session.ts".to_string()),
                symbol: Some("issueSession".to_string()),
                route_or_event: Some("POST /api/login".to_string()),
                notes: None,
            });
        }
        if b.id == "ws1" {
            b.description = Some("Credential verification module".to_string());
            b.code_ref = Some(des_ir::CodeRef {
                file: Some("src/auth/verify.ts".to_string()),
                symbol: Some("verifyCredentials".to_string()),
                route_or_event: None,
                notes: None,
            });
        }
        if let des_ir::BlockKind::Source { initial_attrs, .. } = &mut b.kind {
            initial_attrs.insert("mfa_verified".to_string(), des_ir::Expr::lit_bool(true));
        }
    }

    let mut sim = Simulation::from_model(&model, 1).expect("valid model");
    sim.register_sink_invariant(
        "sink",
        "mfa_ok",
        des_ir::Expr::binary(
            des_ir::BinaryOp::Eq,
            des_ir::Expr::entity_attr("mfa_verified"),
            des_ir::Expr::lit_bool(true),
        ),
    );
    sim.register_sink_invariant(
        "sink",
        "always_false",
        des_ir::Expr::binary(
            des_ir::BinaryOp::Eq,
            des_ir::Expr::entity_attr("mfa_verified"),
            des_ir::Expr::lit_bool(false),
        ),
    );
    sim.enable_viz_recording(VizConfig {
        keyframe_interval: 50,
        start_tick: None,
        end_tick: None,
        module_prefix: None,
    });
    sim.run_until(Tick(200));

    assert_eq!(sim.polling_events_count(), 0);
    assert_eq!(sim.sink_invariant_ratio("sink", "mfa_ok"), Some(1.0));
    assert_eq!(sim.sink_invariant_ratio("sink", "always_false"), Some(0.0));

    let bundle = sim.export_viz_bundle().expect("bundle");
    let sink_topo = bundle
        .topology
        .blocks
        .iter()
        .find(|b| b.path == "sink")
        .expect("sink topology");
    assert_eq!(sink_topo.description.as_deref(), Some("Authenticated sessions"));
    assert_eq!(
        sink_topo.code_ref.as_ref().and_then(|c| c.symbol.as_deref()),
        Some("issueSession")
    );
    let ws1_mod = bundle
        .module_tree
        .iter()
        .find(|m| m.path == "ws1")
        .expect("ws1 module");
    assert_eq!(
        ws1_mod.code_ref.as_ref().and_then(|c| c.file.as_deref()),
        Some("src/auth/verify.ts")
    );
}
