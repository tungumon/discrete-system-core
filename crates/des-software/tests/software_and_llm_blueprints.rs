//! End-to-end simulation tests for `des-software` distributed systems, streaming, GPU, and LLM blueprints.

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, EdgeSpec, Effect, Expr, ModelIR,
    PortSpec, Tick, Value,
};
use des_software::{
    ApiGatewayBuilder, AppServiceBuilder, CacheLayerBuilder, CircuitBreakerBuilder,
    DatabaseBuilder, GpuClusterBuilder, LlmInferenceEngineBuilder, LoadBalancerBuilder,
    MessageBrokerBuilder, RateLimiterBuilder, ReplicatedDatabaseBuilder, StreamProcessorBuilder,
};
use des_validator::validate_model;

fn composite_block(id: &str, bp: &CompositeBlueprint) -> BlockSpec {
    BlockSpec {
        id: id.to_string(),
        kind: BlockKind::Composite {
            blueprint: bp.name.clone(),
        },
        ports: bp.external_ports.clone(),
        hooks: BlockHooks::default(),
        enabled: true,
        layout: None,
        description: None,
        domain: None,
        reality_binding: None,
        code_ref: None,
    }
}

fn edge(fb: &str, fp: &str, tb: &str, tp: &str) -> EdgeSpec {
    EdgeSpec {
        boundary_contract: None,
        from_block: fb.to_string(),
        from_port: fp.to_string(),
        to_block: tb.to_string(),
        to_port: tp.to_string(),
        active: true,
    }
}

#[test]
fn core_web_stack_service_lb_cache_ratelimiter_circuitbreaker_and_db() {
    let lb = LoadBalancerBuilder::new("Lb", 2, Expr::lit_duration(10)).build();
    let cache = CacheLayerBuilder::new("Redis", 1.0, Expr::lit_duration(2)).build();
    let app = AppServiceBuilder::new("App", Expr::lit_duration(15))
        .concurrency(2)
        .request_timeout(Some(Expr::lit_duration(100)))
        .build();
    let db = DatabaseBuilder::new("PgDb", 2, Expr::lit_duration(20)).build();
    let rdb = ReplicatedDatabaseBuilder::new(
        "RepDb",
        2,
        Expr::lit_duration(25),
        Expr::lit_duration(8),
    )
    .build();
    let rl = RateLimiterBuilder::new("RateLim", 4).build();
    let cb = CircuitBreakerBuilder::new("Cb", 2).build();

    let mut blueprints = BTreeMap::new();
    for bp in [&lb, &cache, &app, &db, &rdb, &rl, &cb] {
        blueprints.insert(bp.name.clone(), bp.clone());
    }

    let mut init_attrs = BTreeMap::new();
    init_attrs.insert("is_write".to_string(), Expr::lit_bool(false));
    init_attrs.insert("trip_failure".to_string(), Expr::lit_bool(false));

    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "core_web_stack".to_string(),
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
                    entity_type: "HttpReq".to_string(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: Some(4),
                    initial_attrs: init_attrs,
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
            composite_block("rl", &rl),
            composite_block("cb", &cb),
            composite_block("lb", &lb),
            composite_block("cache", &cache),
            composite_block("app", &app),
            composite_block("db", &db),
            composite_block("rdb", &rdb),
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
            edge("src", "out", "rl", "in"),
            edge("rl", "accepted", "cb", "in"),
            edge("cb", "out", "lb", "in"),
            edge("lb", "out", "cache", "in"),
            edge("cache", "hit", "app", "in"),
            edge("app", "out", "db", "in"),
            edge("db", "out", "rdb", "in"),
            edge("rdb", "out", "sink", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let report = validate_model(&model);
    assert!(report.is_valid(), "unexpected errors: {:?}", report.diagnostics);
    let mut sim = Simulation::from_model(&model, 1).expect("compile core web stack");
    sim.run_until(Tick(300));
    assert_eq!(sim.sink_count("sink"), Some(4));
    assert_eq!(sim.polling_events_count(), 0);
}

#[test]
fn api_gateway_scatter_gather_and_message_broker_dlq() {
    let gw = ApiGatewayBuilder::new("ApiGw", Expr::lit_duration(2))
        .scatter_gather(vec!["auth".to_string(), "pricing".to_string()], "GatewayResp")
        .build();
    let broker = MessageBrokerBuilder::new("Kafka", 1, Expr::lit_duration(5))
        .retry_policy(1.0, 2) // always fail -> 1 initial + 2 retries -> DLQ!
        .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(gw.name.clone(), gw.clone());
    blueprints.insert(broker.name.clone(), broker.clone());

    let mut init = BTreeMap::new();
    init.insert("request_id".to_string(), Expr::lit_int(99));
    init.insert("retries".to_string(), Expr::lit_int(0));

    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "gw_and_broker".to_string(),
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
                    entity_type: "Req".to_string(),
                    interarrival: Expr::lit_duration(50),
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
            composite_block("gw", &gw),
            BlockSpec {
                id: "auth_svc".to_string(),
                kind: BlockKind::Processor {
                    capacity: 2,
                    duration: Expr::lit_duration(5),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: BlockHooks {
                    on_complete: vec![Effect::SetEntityAttr {
                        name: "auth_ok".to_string(),
                        value: Expr::lit_bool(true),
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
                    capacity: 2,
                    duration: Expr::lit_duration(8),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: BlockHooks {
                    on_complete: vec![Effect::SetEntityAttr {
                        name: "price".to_string(),
                        value: Expr::lit_int(55),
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
            composite_block("broker", &broker),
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
                id: "dlq_sink".to_string(),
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
            edge("src", "out", "gw", "in"),
            edge("gw", "call_auth", "auth_svc", "in"),
            edge("gw", "call_pricing", "price_svc", "in"),
            edge("auth_svc", "out", "gw", "resp_auth"),
            edge("price_svc", "out", "gw", "resp_pricing"),
            edge("gw", "out", "broker", "in"),
            edge("broker", "out", "ok_sink", "in"),
            edge("broker", "dlq", "dlq_sink", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let report = validate_model(&model);
    assert!(report.is_valid(), "unexpected errors: {:?}", report.diagnostics);
    let mut sim = Simulation::from_model(&model, 7).expect("compile gw+broker");
    sim.run_until(Tick(200));
    assert_eq!(sim.sink_count("ok_sink"), Some(0));
    let dlq = sim.sink_entities("dlq_sink").expect("dlq");
    assert_eq!(dlq.len(), 1);
    assert_eq!(dlq[0].attrs.get("request_id"), Some(&Value::Int(99)));
    assert_eq!(dlq[0].attrs.get("auth_ok"), Some(&Value::Bool(true)));
    assert_eq!(dlq[0].attrs.get("price"), Some(&Value::Int(55)));
}

#[test]
fn stream_processor_micro_batches_and_preserves_attributes() {
    let sp = StreamProcessorBuilder::new("FlinkJob", 4, Expr::lit_duration(10))
        .concurrency(2)
        .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(sp.name.clone(), sp.clone());

    let mut init = BTreeMap::new();
    init.insert("partition".to_string(), Expr::lit_int(3));

    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "stream_microbatch".to_string(),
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
                    entity_type: "Event".to_string(),
                    interarrival: Expr::lit_duration(2),
                    max_entities: Some(8),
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
            composite_block("stream", &sp),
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
            edge("src", "out", "stream", "in"),
            edge("stream", "out", "sink", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    assert!(validate_model(&model).is_valid());
    let mut sim = Simulation::from_model(&model, 1).expect("compile stream");
    sim.run_until(Tick(100));
    let exited = sim.sink_entities("sink").expect("sink");
    assert_eq!(exited.len(), 8);
    assert!(exited
        .iter()
        .all(|e| e.attrs.get("partition") == Some(&Value::Int(3))));
}

#[test]
fn gpu_cluster_and_two_phase_llm_inference_engine_with_ttft_decode_and_timeout() {
    // prefill_duration = prompt_tokens * 1 (TTFT = 20), decode_duration = output_tokens * 2 (Decode = 60).
    let prefill_expr = Expr::Binary {
        binary_op: BinaryOp::Mul,
        left: Box::new(Expr::EntityAttr {
            name: "prompt_tokens".to_string(),
        }),
        right: Box::new(Expr::lit_int(1)),
    };
    let decode_expr = Expr::Binary {
        binary_op: BinaryOp::Mul,
        left: Box::new(Expr::EntityAttr {
            name: "output_tokens".to_string(),
        }),
        right: Box::new(Expr::lit_int(2)),
    };

    let llm = LlmInferenceEngineBuilder::new("VllmNode", prefill_expr, decode_expr, 1)
        .prefill_concurrency(1)
        .max_batch_size(4)
        .request_timeout(Some(Expr::lit_duration(30)))
        .build();

    let gpu = GpuClusterBuilder::new("H100Cluster", 2, 4, Expr::lit_duration(15)).build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(llm.name.clone(), llm.clone());
    blueprints.insert(gpu.name.clone(), gpu.clone());

    let mut init = BTreeMap::new();
    init.insert("prompt_tokens".to_string(), Expr::lit_int(20));
    init.insert("output_tokens".to_string(), Expr::lit_int(30));

    // 2 LLM requests arrive at t=0; kv_cache_slots = 1; request 1 takes 20 + 60 = 80 ticks;
    // request 2 waits in ingress_q and times out at t=30!
    let model = ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: "llm_serving".to_string(),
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
                    entity_type: "Prompt".to_string(),
                    interarrival: Expr::lit_duration(500),
                    max_entities: Some(2),
                    initial_attrs: init,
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
            composite_block("llm", &llm),
            composite_block("gpu", &gpu),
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
            edge("src", "out", "llm", "in"),
            edge("llm", "out", "gpu", "in"),
            edge("llm", "timeout", "timeout_sink", "in"),
            edge("gpu", "out", "ok_sink", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let report = validate_model(&model);
    assert!(report.is_valid(), "unexpected errors: {:?}", report.diagnostics);
    let mut sim = Simulation::from_model(&model, 1).expect("compile llm serving");
    sim.run_until(Tick(200));

    assert_eq!(sim.polling_events_count(), 0);
    assert_eq!(sim.sink_count("ok_sink"), Some(1));
    assert_eq!(sim.sink_count("timeout_sink"), Some(1));
    assert_eq!(
        sim.sink_entities("timeout_sink").expect("timed out")[0].exited_at,
        Tick(30)
    );
    // Request 1: prefill 20 + decode 60 + gpu 15 = 95 ticks.
    assert_eq!(
        sim.sink_entities("ok_sink").expect("ok")[0].exited_at,
        Tick(95)
    );

    // Independent prefill (TTFT) and decode KPIs are inspectable!
    let kpis = sim.all_kpis();
    assert_eq!(kpis.blocks.get("llm/prefill").expect("prefill").latency_avg, Some(20.0));
    assert_eq!(kpis.blocks.get("llm/decode").expect("decode").latency_avg, Some(60.0));
}
