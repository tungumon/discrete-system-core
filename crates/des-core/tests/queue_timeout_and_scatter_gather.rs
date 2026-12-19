//! Integration tests for zero-polling Queue timeout eviction and attribute-preserving scatter-gather.

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CombinerMode, DisassembleOutput, EdgeSpec, Effect, Expr,
    ModelIR, PortSpec, SplitterMode, Tick, Value,
};

#[test]
fn queue_timeout_evicts_waiting_request_and_cancels_when_dequeued_early() {
    // 2 entities arrive at t=0 (batch_size=2). Processor takes 100 ticks (cap=1).
    // Queue timeout = 50 ticks -> entity 1 starts immediately & finishes at t=100;
    // entity 2 waits in q, gets evicted at t=50 to timeout_sink!
    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "q_timeout_evict".to_string(),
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
                    entity_type: "Req".to_string(),
                    interarrival: Expr::Lit {
                        value: Value::Duration(500),
                    },
                    max_entities: Some(2),
                    initial_attrs: BTreeMap::new(),
                    batch_size: 2,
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
                id: "q".to_string(),
                kind: BlockKind::Queue {
                    capacity: Some(10),
                    discipline: Default::default(),
                    timeout: Some(Expr::Lit {
                        value: Value::Duration(50),
                    }),
                },
                ports: vec![
                    PortSpec::input("in"),
                    PortSpec::output("out"),
                    PortSpec::exception("timeout"),
                ],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "srv".to_string(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::Lit {
                        value: Value::Duration(100),
                    },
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
            BlockSpec {
                id: "ok_sink".to_string(),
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
            BlockSpec {
                id: "timeout_sink".to_string(),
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
                from_block: "src".to_string(),
                from_port: "out".to_string(),
                to_block: "q".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "q".to_string(),
                from_port: "out".to_string(),
                to_block: "srv".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "q".to_string(),
                from_port: "timeout".to_string(),
                to_block: "timeout_sink".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "srv".to_string(),
                from_port: "out".to_string(),
                to_block: "ok_sink".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let mut sim = Simulation::from_model(&model, 1).expect("compile queue timeout");
    sim.run_until(Tick(200));

    assert_eq!(sim.polling_events_count(), 0);
    assert_eq!(sim.sink_count("ok_sink"), Some(1));
    assert_eq!(sim.sink_count("timeout_sink"), Some(1));
    assert_eq!(sim.sink_entities("timeout_sink").expect("timed out")[0].exited_at, Tick(50));
    assert_eq!(sim.sink_entities("ok_sink").expect("ok")[0].exited_at, Tick(100));
    assert_eq!(sim.exception_events_count(), 1);
}

#[test]
fn scatter_gather_preserves_and_merges_entity_attributes() {
    let mut init = BTreeMap::new();
    init.insert(
        "request_id".to_string(),
        Expr::Lit {
            value: Value::Int(42),
        },
    );
    init.insert(
        "tenant".to_string(),
        Expr::Lit {
            value: Value::Str("acme".to_string()),
        },
    );

    let mut recipe = BTreeMap::new();
    recipe.insert("auth".to_string(), 1);
    recipe.insert("pricing".to_string(), 1);

    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "scatter_gather_attrs".to_string(),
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
                    entity_type: "Req".to_string(),
                    interarrival: Expr::Lit {
                        value: Value::Duration(100),
                    },
                    max_entities: Some(1),
                    initial_attrs: init,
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
                id: "fanout".to_string(),
                kind: BlockKind::Splitter {
                    mode: SplitterMode::Disassemble {
                        outputs: vec![
                            DisassembleOutput {
                                port: "to_auth".to_string(),
                                entity_type: "AuthReq".to_string(),
                                count: 1,
                            },
                            DisassembleOutput {
                                port: "to_pricing".to_string(),
                                entity_type: "PriceReq".to_string(),
                                count: 1,
                            },
                        ],
                        preserve_attrs: true,
                    },
                },
                ports: vec![
                    PortSpec::input("in"),
                    PortSpec::output("to_auth"),
                    PortSpec::output("to_pricing"),
                ],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "auth_svc".to_string(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::Lit {
                        value: Value::Duration(10),
                    },
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: BlockHooks {
                    on_complete: vec![Effect::SetEntityAttr {
                        name: "auth_ok".to_string(),
                        value: Expr::Lit {
                            value: Value::Bool(true),
                        },
                    }],
                    ..BlockHooks::default()
                },
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "price_svc".to_string(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::Lit {
                        value: Value::Duration(20),
                    },
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: BlockHooks {
                    on_complete: vec![Effect::SetEntityAttr {
                        name: "price".to_string(),
                        value: Expr::Lit {
                            value: Value::Int(19),
                        },
                    }],
                    ..BlockHooks::default()
                },
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "join".to_string(),
                kind: BlockKind::Combiner {
                    mode: CombinerMode::Transform {
                        output_entity_type: "Resp".to_string(),
                        merge_attrs: true,
                    },
                    recipe,
                },
                ports: vec![
                    PortSpec::input("auth"),
                    PortSpec::input("pricing"),
                    PortSpec::output("out"),
                ],
                hooks: BlockHooks::default(),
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
                from_block: "src".to_string(),
                from_port: "out".to_string(),
                to_block: "fanout".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "fanout".to_string(),
                from_port: "to_auth".to_string(),
                to_block: "auth_svc".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "fanout".to_string(),
                from_port: "to_pricing".to_string(),
                to_block: "price_svc".to_string(),
                to_port: "in".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "auth_svc".to_string(),
                from_port: "out".to_string(),
                to_block: "join".to_string(),
                to_port: "auth".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "price_svc".to_string(),
                from_port: "out".to_string(),
                to_block: "join".to_string(),
                to_port: "pricing".to_string(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "join".to_string(),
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

    let mut sim = Simulation::from_model(&model, 1).expect("compile scatter gather");
    sim.run_until(Tick(100));
    let exited = sim.sink_entities("sink").expect("sink");
    assert_eq!(exited.len(), 1);
    assert_eq!(exited[0].exited_at, Tick(20));
    assert_eq!(exited[0].attrs.get("request_id"), Some(&Value::Int(42)));
    assert_eq!(
        exited[0].attrs.get("tenant"),
        Some(&Value::Str("acme".to_string()))
    );
    assert_eq!(exited[0].attrs.get("auth_ok"), Some(&Value::Bool(true)));
    assert_eq!(exited[0].attrs.get("price"), Some(&Value::Int(19)));
}
