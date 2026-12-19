//! End-to-end process design & formal verification examples across 11 diverse systems:
//!
//! 1. **Cloud Web API & Database Stack** (`des-software`: `CacheLayer`, `AppService`, `Database`)
//! 2. **LLM Inference Serving Pipeline** (`des-software` + `ResourcePool` GPU right-sizing via `parameter_sweep`)
//! 3. **Contract Approval & Compliance Workflow** (`des-workflow`: `HumanTask`, `ApprovalGate` with rework loop)
//! 4. **Precision Manufacturing & Quality Line** (`des-manufacturing`: `Workstation`, `Buffer`, `QualityGate` with rework loop)
//! 5. **API Gateway, Rate Limiter & Load-Balanced Cluster** (`des-software`: `RateLimiter`, `LoadBalancer`)
//! 6. **Event-Driven Message Broker with Retries & DLQ** (`des-software`: `MessageBroker` retry storm & consumer scaling)
//! 7. **Real-Time Telemetry Stream Processor** (`des-software`: `StreamProcessor` micro-batching & worker scaling)
//! 8. **Customer Support Priority Triage Desk** (`des-workflow`: `PriorityTriage` + VIP/Standard `HumanTask` SLAs)
//! 9. **Hospital Emergency Room Doctor Pool Right-Sizing** (healthcare operations + `parameter_sweep`)
//! 10. **Warehouse Order-Fulfillment & Pallet Batching** (`des-manufacturing`: `ParallelStation` + `des-workflow`: `BatchStep`)
//! 11. **Login & MFA Authentication Workflow** (`code_ref` traceability + `SinkAttrInvariant` security verification + `VizBundle`/Mermaid export)
//!
//! Every test builds a realistic system, defines explicit user requirements (`RequirementsSpec`),
//! verifies the baseline, diagnoses bottlenecks, tests redesigns, and asserts formal verdicts.
//! Run `cargo test -p des-verify --test e2e_systems -- --nocapture` to inspect all verification scorecards.

use std::collections::BTreeMap;

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CodeRef, ComparisonOp, CompositeBlueprint, EdgeSpec,
    Effect, Expr, ModelIR, PortSpec, ReplicationRule, Requirement, RequirementMetric,
    RequirementSeverity, RequirementTarget, RequirementsSpec, ResourcePoolSpec, RoutingPolicy,
    SweepTarget, TransitionPolicy, VerificationReport, VerificationStatus,
};
use des_manufacturing::{
    BufferBuilder, ParallelStationBuilder, QualityGateBuilder, WorkstationBuilder,
};
use des_software::{
    AppServiceBuilder, CacheLayerBuilder, DatabaseBuilder, LoadBalancerBuilder,
    MessageBrokerBuilder, RateLimiterBuilder, StreamProcessorBuilder,
};
use des_verify::{
    compare_scenarios, parameter_sweep, render_mermaid_diagram, verify_requirements,
    verify_requirements_with_viz, ScenarioCandidate, VerificationConfig,
};
use des_workflow::{
    ApprovalGateBuilder, BatchStepBuilder, HumanTaskBuilder, PriorityTriageBuilder,
};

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

fn edge(from_block: &str, from_port: &str, to_block: &str, to_port: &str) -> EdgeSpec {
    EdgeSpec {
        boundary_contract: None,
        from_block: from_block.to_string(),
        from_port: from_port.to_string(),
        to_block: to_block.to_string(),
        to_port: to_port.to_string(),
        active: true,
    }
}

fn print_report(title: &str, rep: &VerificationReport) {
    println!("\n=== {title} ({}) ===", rep.model_name);
    println!(
        "Verdict: {:?} | Must: {}/{} passed | Should: {}/{} passed | Seeds: {:?}",
        rep.overall_status,
        rep.summary.must_passed,
        rep.summary.must_passed + rep.summary.must_failed,
        rep.summary.should_passed,
        rep.summary.should_passed + rep.summary.should_failed,
        rep.seeds
    );
    if let Some(lt) = &rep.lead_time_summary {
        println!(
            "Lead Time: avg={:.2}, p50={:.2}, p95={:.2}, max={:?} | VA={:.1}%, Wait={:.1}%, Blocked={:.1}% | Exits/seed={:.1}",
            lt.lead_time_avg.unwrap_or(0.0),
            lt.lead_time_p50.unwrap_or(0.0),
            lt.lead_time_p95.unwrap_or(0.0),
            lt.lead_time_max,
            lt.value_add_ratio.unwrap_or(0.0) * 100.0,
            lt.wait_ratio.unwrap_or(0.0) * 100.0,
            lt.blocked_ratio.unwrap_or(0.0) * 100.0,
            lt.avg_exits_per_seed
        );
    }
    for r in &rep.results {
        println!(
            "  [{}] {:?} {} -> obs={:?} target={} | {}",
            r.id, r.status, r.description, r.observed_mean, r.target_value, r.explanation
        );
    }
    for b in rep.bottlenecks.iter().take(3) {
        println!(
            "  Bottleneck ({:?}): {} [severity={:.0}%, {}] -> {}",
            b.kind,
            b.path,
            b.severity_score * 100.0,
            b.primary_symptom,
            b.recommendation
        );
    }
}

// ============================================================================
// System 1: Software System — Cloud Web API + Redis Cache + AppService + DB
// ============================================================================

fn build_cloud_api_stack(
    name: &str,
    cache_hit_rate: f64,
    app_concurrency: u32,
    db_connections: u32,
) -> ModelIR {
    // Tick unit: 1 tick = 1 millisecond.
    let cache = CacheLayerBuilder::new("RedisCache", cache_hit_rate, Expr::lit_duration(2)).build();
    let app = AppServiceBuilder::new("OrderApi", Expr::lit_duration(12))
        .concurrency(app_concurrency)
        .build();
    let db = DatabaseBuilder::new("PostgresPrimary", db_connections, Expr::lit_duration(30)).build();

    let mut blueprints = BTreeMap::new();
    for bp in [&cache, &app, &db] {
        blueprints.insert(bp.name.clone(), bp.clone());
    }

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "traffic".to_string(),
                kind: BlockKind::Source {
                    entity_type: "HttpRequest".to_string(),
                    // 200 req/sec -> 1 request every 5ms
                    interarrival: Expr::lit_duration(5),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
            composite_block("cache", &cache),
            composite_block("app", &app),
            composite_block("db", &db),
            BlockSpec {
                id: "ok".to_string(),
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
            edge("traffic", "out", "cache", "in"),
            // Cache hits respond immediately; misses go through AppService -> PostgresPrimary.
            edge("cache", "hit", "ok", "in"),
            edge("cache", "miss", "app", "in"),
            edge("app", "out", "db", "in"),
            edge("db", "out", "ok", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_software_cloud_api_stack_verifies_slas_and_compares_redesigns() {
    // Baseline: 70% cache hit rate, 2 app workers, only 1 DB connection (30ms query -> 33 qps max,
    // while 30% of 200 req/s = 60 qps hit the DB -> severe DB saturation!).
    let baseline = build_cloud_api_stack("api_baseline_1db", 0.70, 2, 1);
    let cand_scale_db = build_cloud_api_stack("api_scale_3db", 0.70, 2, 3);
    let cand_cache_and_db = build_cloud_api_stack("api_cache90_2db", 0.90, 2, 2);

    let spec = RequirementsSpec {
        name: "cloud_api_sla".to_string(),
        description: Some(
            "200 req/s API stack: p95 <= 55ms across all seeds, mean <= 25ms, >= 380 reqs served in 2s"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-SW-P95".to_string(),
                description: "p95 end-to-end latency <= 55ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "ok".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 55.0,
                tolerance: None,
                replication: ReplicationRule::AllSeeds,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-SW-AVG".to_string(),
                description: "Mean end-to-end latency <= 25ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "ok".to_string(),
                },
                metric: RequirementMetric::LeadTimeAvg,
                op: ComparisonOp::Lte,
                target_value: 25.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-SW-THRU".to_string(),
                description: "At least 380 HTTP requests completed in 2000ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "ok".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 380.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::multi_seed(2000, 3);
    let base_rep = verify_requirements(&baseline, &spec, &cfg);
    print_report("SYSTEM 1A: Cloud API Stack (Baseline)", &base_rep);

    assert_eq!(base_rep.overall_status, VerificationStatus::Fail);
    assert!(
        base_rep.bottlenecks.iter().any(|b| b.path.starts_with("db/")),
        "expected DB bottleneck in {:?}",
        base_rep.bottlenecks
    );

    let cmp = compare_scenarios(
        "baseline_1db",
        &baseline,
        &[
            ScenarioCandidate {
                name: "scale_3db".to_string(),
                model: cand_scale_db,
            },
            ScenarioCandidate {
                name: "cache90_2db".to_string(),
                model: cand_cache_and_db,
            },
        ],
        &spec,
        &cfg,
    );

    println!(
        "\n>>> SYSTEM 1 Scenario Comparison: recommended = '{}' (baseline={:?}, scale_3db={:?}, cache90_2db={:?})",
        cmp.recommended_scenario,
        cmp.baseline.overall_status,
        cmp.candidates[0].overall_status,
        cmp.candidates[1].overall_status
    );

    assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.candidates[1].overall_status, VerificationStatus::Pass);
    // 90% cache hit rate + 2 DB connections achieves the lowest average latency.
    assert_eq!(cmp.recommended_scenario, "cache90_2db");
}

// ============================================================================
// System 2: Software System — LLM Inference Serving Pool Right-Sizing (Sweep)
// ============================================================================

fn build_llm_serving_system(gpu_workers: u32) -> ModelIR {
    // Tick unit: 1 tick = 1 millisecond.
    // Prompts arrive every 25ms (40 req/s) and each prompt takes 80ms on a GPU worker.
    // Little's Law: need > 80 / 25 = 3.2 GPU workers -> 4 workers minimum!
    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: format!("llm_serving_{gpu_workers}_gpus"),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![ResourcePoolSpec {
            name: "gpu_workers".to_string(),
            capacity: gpu_workers,
            schedule: None,
            failures: vec![],
            transition_policy: TransitionPolicy::default(),
        }],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "prompts".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Prompt".to_string(),
                    interarrival: Expr::lit_duration(25),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
                id: "prompt_queue".to_string(),
                kind: BlockKind::Queue {
                    capacity: None,
                    discipline: des_ir::QueueDiscipline::Fifo,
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
                id: "acquire_gpu".to_string(),
                kind: BlockKind::Seize {
                    pool: "gpu_workers".to_string(),
                    units: 1,
                    priority: 0,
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
                id: "infer".to_string(),
                kind: BlockKind::Processor {
                    // Processor concurrency >= max sweep GPU count so pool capacity governs throughput.
                    capacity: 16,
                    duration: Expr::lit_duration(80),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: des_ir::InterruptPolicy::PauseAndResume,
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
                id: "release_gpu".to_string(),
                kind: BlockKind::Release {
                    pool: "gpu_workers".to_string(),
                    units: 1,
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
                id: "responses".to_string(),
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
            edge("prompts", "out", "prompt_queue", "in"),
            edge("prompt_queue", "out", "acquire_gpu", "in"),
            edge("acquire_gpu", "out", "infer", "in"),
            edge("infer", "out", "release_gpu", "in"),
            edge("release_gpu", "out", "responses", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_software_llm_serving_parameter_sweep_right_sizes_gpu_pool() {
    let baseline = build_llm_serving_system(2);
    let spec = RequirementsSpec {
        name: "llm_serving_sla".to_string(),
        description: Some(
            "40 prompts/s LLM serving: p95 <= 100ms, >= 35 responses/s, GPU utilization <= 85%"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-LLM-P95".to_string(),
                description: "p95 prompt latency <= 100ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "responses".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 100.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-LLM-THRU".to_string(),
                description: "At least 35 responses completed in 1000ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "responses".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 35.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-LLM-UTIL".to_string(),
                description: "GPU pool utilization <= 85% (headroom for bursts)".to_string(),
                target: RequirementTarget::Pool {
                    key: "gpu_workers".to_string(),
                },
                metric: RequirementMetric::Utilization,
                op: ComparisonOp::Lte,
                target_value: 0.85,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::single_seed(1000, 0);
    let sweep = parameter_sweep(
        &baseline,
        &SweepTarget::PoolCapacity {
            pool: "gpu_workers".to_string(),
        },
        &[2, 3, 4, 5],
        &spec,
        &cfg,
    )
    .expect("valid GPU pool sweep");

    println!("\n=== SYSTEM 2: LLM Inference Serving GPU Sweep ===");
    for pt in &sweep.points {
        let p95 = pt
            .lead_time_summary
            .as_ref()
            .and_then(|s| s.lead_time_p95)
            .unwrap_or(0.0);
        println!(
            "  GPUs={} -> {:?} (must passed {}/{}, p95={:.1}ms)",
            pt.value,
            pt.overall_status,
            pt.summary.must_passed,
            pt.summary.must_passed + pt.summary.must_failed,
            p95
        );
    }
    println!(
        "  Minimum GPU workers meeting all SLAs: {:?}",
        sweep.min_passing_value
    );

    assert_eq!(sweep.points[0].overall_status, VerificationStatus::Fail); // 2 GPUs
    assert_eq!(sweep.points[1].overall_status, VerificationStatus::Fail); // 3 GPUs
    assert_eq!(sweep.min_passing_value, Some(4)); // 4 GPUs meets latency, throughput, and <=85% util
}

// ============================================================================
// System 3: Business Workflow — Contract Approval & Compliance Pipeline
// ============================================================================

fn build_contract_workflow(name: &str, analysts: u32, reviewers: u32) -> ModelIR {
    // Tick unit: 1 tick = 1 minute.
    let draft_bp = HumanTaskBuilder::new("DraftTask", Expr::lit_duration(10))
        .concurrency(analysts.max(1))
        .role_pool("analysts", 1)
        .build();
    let approve_bp = ApprovalGateBuilder::new("ComplianceGate", 0.20, Expr::lit_duration(8))
        .concurrency(reviewers.max(1))
        .reviewer_pool("reviewers")
        .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(draft_bp.name.clone(), draft_bp.clone());
    blueprints.insert(approve_bp.name.clone(), approve_bp.clone());

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![
            ResourcePoolSpec {
                name: "analysts".to_string(),
                capacity: analysts,
                schedule: None,
                failures: vec![],
                transition_policy: TransitionPolicy::default(),
            },
            ResourcePoolSpec {
                name: "reviewers".to_string(),
                capacity: reviewers,
                schedule: None,
                failures: vec![],
                transition_policy: TransitionPolicy::default(),
            },
        ],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "intake".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Contract".to_string(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
            composite_block("draft", &draft_bp),
            composite_block("approval", &approve_bp),
            BlockSpec {
                id: "signed".to_string(),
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
            edge("intake", "out", "draft", "in"),
            edge("draft", "out", "approval", "in"),
            edge("approval", "approved", "signed", "in"),
            edge("approval", "rejected", "draft", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_business_workflow_contract_approval_with_rework_loop() {
    // Arrivals every 10 min + 20% rework => effective arrival rate = 12.5/100min -> 1 analyst (10 min/contract)
    // is >100% loaded! Scaling only analysts still leaves 1 reviewer >95% loaded.
    let baseline = build_contract_workflow("contracts_1a_1r", 1, 1);
    let cand_analysts_only = build_contract_workflow("contracts_2a_1r", 2, 1);
    let cand_balanced = build_contract_workflow("contracts_2a_2r", 2, 2);

    let spec = RequirementsSpec {
        name: "contract_ops_sla".to_string(),
        description: Some(
            "Contract approval pipeline with 20% compliance rework: avg turnaround <= 35m, >= 45 signed/shift, reviewer util <= 85%"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-WF-AVG".to_string(),
                description: "Mean contract turnaround <= 35 minutes".to_string(),
                target: RequirementTarget::Sink {
                    path: "signed".to_string(),
                },
                metric: RequirementMetric::LeadTimeAvg,
                op: ComparisonOp::Lte,
                target_value: 35.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-WF-EXITS".to_string(),
                description: "At least 45 contracts signed per 500-minute shift".to_string(),
                target: RequirementTarget::Sink {
                    path: "signed".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 45.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-WF-REV-UTIL".to_string(),
                description: "Reviewer pool utilization <= 85%".to_string(),
                target: RequirementTarget::Pool {
                    key: "reviewers".to_string(),
                },
                metric: RequirementMetric::Utilization,
                op: ComparisonOp::Lte,
                target_value: 0.85,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::multi_seed(500, 4);
    let base_rep = verify_requirements(&baseline, &spec, &cfg);
    print_report("SYSTEM 3A: Contract Approval Workflow (Baseline 1A/1R)", &base_rep);
    assert_eq!(base_rep.overall_status, VerificationStatus::Fail);

    let cmp = compare_scenarios(
        "baseline_1a_1r",
        &baseline,
        &[
            ScenarioCandidate {
                name: "2_analysts_1_reviewer".to_string(),
                model: cand_analysts_only,
            },
            ScenarioCandidate {
                name: "2_analysts_2_reviewers".to_string(),
                model: cand_balanced,
            },
        ],
        &spec,
        &cfg,
    );

    println!(
        "\n>>> SYSTEM 3 Scenario Comparison: recommended = '{}' (baseline={:?}, 2a_1r={:?}, 2a_2r={:?})",
        cmp.recommended_scenario,
        cmp.baseline.overall_status,
        cmp.candidates[0].overall_status,
        cmp.candidates[1].overall_status
    );

    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[1].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.recommended_scenario, "2_analysts_2_reviewers");
}

// ============================================================================
// System 4: Manufacturing System — Precision Machining & Quality Line
// ============================================================================

fn build_machining_line(name: &str, finish_machines: u32) -> ModelIR {
    // Tick unit: 1 tick = 1 second.
    let cnc = WorkstationBuilder::new("CncMill", Expr::lit_duration(8))
        .queue_capacity(Some(12))
        .processor_capacity(1)
        .build();
    let wip_buf = BufferBuilder::new("InterstageBuf").capacity(Some(8)).build();
    let finish = WorkstationBuilder::new("LaserFinish", Expr::lit_duration(16))
        .queue_capacity(Some(10))
        .processor_capacity(finish_machines)
        .build();
    let qc = QualityGateBuilder::new("FinalQc", 0.10)
        .inspection_duration(Expr::lit_duration(4))
        .build();

    let mut blueprints = BTreeMap::new();
    for bp in [&cnc, &wip_buf, &finish, &qc] {
        blueprints.insert(bp.name.clone(), bp.clone());
    }

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "raw_parts".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Housing".to_string(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
            composite_block("cnc", &cnc),
            composite_block("buf", &wip_buf),
            composite_block("finish", &finish),
            composite_block("qc", &qc),
            BlockSpec {
                id: "shipped".to_string(),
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
            edge("raw_parts", "out", "cnc", "in"),
            edge("cnc", "out", "buf", "in"),
            edge("buf", "out", "finish", "in"),
            edge("finish", "out", "qc", "in"),
            edge("qc", "pass", "shipped", "in"),
            // 10% QC defects loop back to LaserFinish for rework.
            edge("qc", "rework", "finish", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_manufacturing_machining_line_diagnoses_bottleneck_and_verifies_upgrade() {
    let baseline = build_machining_line("line_1_laser", 1);
    let upgraded = build_machining_line("line_2_lasers", 2);

    let spec = RequirementsSpec {
        name: "machining_line_targets".to_string(),
        description: Some(
            "Precision housing line with 10% QC rework: >= 42 shipped/500s, mean lead time <= 50s"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-MFG-THRU".to_string(),
                description: "At least 42 housings shipped in 500s".to_string(),
                target: RequirementTarget::Sink {
                    path: "shipped".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 42.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-MFG-LT".to_string(),
                description: "Mean end-to-end lead time <= 50s".to_string(),
                target: RequirementTarget::Sink {
                    path: "shipped".to_string(),
                },
                metric: RequirementMetric::LeadTimeAvg,
                op: ComparisonOp::Lte,
                target_value: 50.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::multi_seed(500, 3);
    let base_rep = verify_requirements(&baseline, &spec, &cfg);
    print_report("SYSTEM 4A: Precision Machining Line (Baseline 1 Laser)", &base_rep);
    assert_eq!(base_rep.overall_status, VerificationStatus::Fail);
    assert!(
        base_rep
            .bottlenecks
            .iter()
            .any(|b| b.path.starts_with("finish/")),
        "expected finish workstation bottleneck in {:?}",
        base_rep.bottlenecks
    );

    let cmp = compare_scenarios(
        "baseline_1_laser",
        &baseline,
        &[ScenarioCandidate {
            name: "upgrade_2_lasers".to_string(),
            model: upgraded,
        }],
        &spec,
        &cfg,
    );
    println!(
        "\n>>> SYSTEM 4 Scenario Comparison: recommended = '{}' (baseline={:?}, upgrade_2_lasers={:?})",
        cmp.recommended_scenario, cmp.baseline.overall_status, cmp.candidates[0].overall_status
    );

    assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.recommended_scenario, "upgrade_2_lasers");
}

// ============================================================================
// System 5: Software — API Gateway, Rate Limiter & Load-Balanced Cluster
// ============================================================================

fn build_gateway_lb_cluster(name: &str, max_in_flight: u32, backends: usize) -> ModelIR {
    // Tick unit: 1 tick = 1 millisecond.
    // Traffic: 250 req/s (1 request every 4ms). Each backend takes 12ms -> needs > 3.0 backends.
    let limiter = RateLimiterBuilder::new("EdgeLimiter", max_in_flight)
        .check_latency(Expr::lit_duration(1))
        .build();
    let lb = LoadBalancerBuilder::new("PaymentCluster", backends, Expr::lit_duration(12))
        .routing(RoutingPolicy::ShortestQueue)
        .build();

    let mut blueprints = BTreeMap::new();
    for bp in [&limiter, &lb] {
        blueprints.insert(bp.name.clone(), bp.clone());
    }

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "traffic".to_string(),
                kind: BlockKind::Source {
                    entity_type: "ApiCall".to_string(),
                    interarrival: Expr::lit_duration(4),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
            composite_block("limiter", &limiter),
            composite_block("lb", &lb),
            BlockSpec {
                id: "served".to_string(),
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
                id: "throttled".to_string(),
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
            edge("traffic", "out", "limiter", "in"),
            edge("limiter", "accepted", "lb", "in"),
            edge("limiter", "rejected", "throttled", "in"),
            edge("lb", "out", "served", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_software_gateway_rate_limiter_and_load_balanced_cluster() {
    // Baseline: 2 backends can only handle 166 req/s against 250 req/s traffic -> saturation.
    let baseline = build_gateway_lb_cluster("gw_baseline_2_backends", 8, 2);
    let scale_4 = build_gateway_lb_cluster("gw_scale_4_backends", 8, 4);
    let scale_5 = build_gateway_lb_cluster("gw_scale_5_backends", 12, 5);

    let spec = RequirementsSpec {
        name: "payment_gateway_sla".to_string(),
        description: Some(
            "250 req/s Payment Gateway: p95 <= 25ms across all seeds, >= 450 served in 2s, <= 5 throttled"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-GW-P95".to_string(),
                description: "p95 served latency <= 25ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "served".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 25.0,
                tolerance: None,
                replication: ReplicationRule::AllSeeds,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-GW-THRU".to_string(),
                description: "At least 450 requests served in 2000ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "served".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 450.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-GW-REJECT".to_string(),
                description: "At most 5 requests throttled by rate limiter".to_string(),
                target: RequirementTarget::Sink {
                    path: "throttled".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Lte,
                target_value: 5.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::multi_seed(2000, 3);
    let base_rep = verify_requirements(&baseline, &spec, &cfg);
    print_report("SYSTEM 5A: API Gateway & Load Balancer (Baseline 2 Backends)", &base_rep);
    assert_eq!(base_rep.overall_status, VerificationStatus::Fail);
    assert!(
        base_rep.bottlenecks.iter().any(|b| b.path.starts_with("lb/")),
        "expected LB backend bottleneck in {:?}",
        base_rep.bottlenecks
    );

    let cmp = compare_scenarios(
        "baseline_2_backends",
        &baseline,
        &[
            ScenarioCandidate {
                name: "scale_4_backends".to_string(),
                model: scale_4,
            },
            ScenarioCandidate {
                name: "scale_5_backends".to_string(),
                model: scale_5,
            },
        ],
        &spec,
        &cfg,
    );
    println!(
        "\n>>> SYSTEM 5 Scenario Comparison: recommended = '{}' (baseline={:?}, scale_4={:?}, scale_5={:?})",
        cmp.recommended_scenario,
        cmp.baseline.overall_status,
        cmp.candidates[0].overall_status,
        cmp.candidates[1].overall_status
    );

    assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.candidates[1].overall_status, VerificationStatus::Pass);
}

// ============================================================================
// System 6: Software — Event-Driven Message Broker with Retries & DLQ
// ============================================================================

fn build_message_broker_pipeline(name: &str, consumers: u32, fail_prob: f64) -> ModelIR {
    // Tick unit: 1 tick = 1 millisecond.
    // 100 msg/s (interarrival 10ms), 25ms per consumer attempt, up to 2 retries.
    // At fail_prob = 0.25, expected attempts = 1.3125 -> effective load ~3.28 consumers.
    let broker = MessageBrokerBuilder::new("OrderEvents", consumers, Expr::lit_duration(25))
        .retry_policy(fail_prob, 2)
        .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(broker.name.clone(), broker.clone());

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "producers".to_string(),
                kind: BlockKind::Source {
                    entity_type: "OrderEvent".to_string(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
            composite_block("broker", &broker),
            BlockSpec {
                id: "acked".to_string(),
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
                id: "dlq".to_string(),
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
            edge("producers", "out", "broker", "in"),
            edge("broker", "out", "acked", "in"),
            edge("broker", "dlq", "dlq", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_software_message_broker_retry_storm_and_dlq_verification() {
    let baseline = build_message_broker_pipeline("mq_baseline_2c_25pct", 2, 0.25);
    let scale_4 = build_message_broker_pipeline("mq_scale_4c_25pct", 4, 0.25);
    let scale_4_fix = build_message_broker_pipeline("mq_scale_4c_5pct", 4, 0.05);

    let spec = RequirementsSpec {
        name: "order_events_broker_sla".to_string(),
        description: Some(
            "100 msg/s OrderEvents broker: p95 <= 120ms across seeds, >= 175 acked in 2s, <= 10 DLQ"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-MQ-P95".to_string(),
                description: "p95 message delivery latency <= 120ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "acked".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 120.0,
                tolerance: None,
                replication: ReplicationRule::AllSeeds,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-MQ-THRU".to_string(),
                description: "At least 175 messages acknowledged in 2000ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "acked".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 175.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-MQ-DLQ".to_string(),
                description: "At most 10 messages sent to DLQ".to_string(),
                target: RequirementTarget::Sink {
                    path: "dlq".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Lte,
                target_value: 10.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::multi_seed(2000, 3);
    let base_rep = verify_requirements(&baseline, &spec, &cfg);
    print_report("SYSTEM 6A: Message Broker with Retries (Baseline 2 Consumers)", &base_rep);
    assert_eq!(base_rep.overall_status, VerificationStatus::Fail);
    assert!(
        base_rep
            .bottlenecks
            .iter()
            .any(|b| b.path.starts_with("broker/")),
        "expected broker bottleneck in {:?}",
        base_rep.bottlenecks
    );

    let cmp = compare_scenarios(
        "baseline_2c_25pct",
        &baseline,
        &[
            ScenarioCandidate {
                name: "scale_4c_25pct".to_string(),
                model: scale_4,
            },
            ScenarioCandidate {
                name: "scale_4c_5pct".to_string(),
                model: scale_4_fix,
            },
        ],
        &spec,
        &cfg,
    );
    println!(
        "\n>>> SYSTEM 6 Scenario Comparison: recommended = '{}' (baseline={:?}, scale_4c_25pct={:?}, scale_4c_5pct={:?})",
        cmp.recommended_scenario,
        cmp.baseline.overall_status,
        cmp.candidates[0].overall_status,
        cmp.candidates[1].overall_status
    );

    assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
    // Scaling consumers alone fixes latency, but 25% failure rate still violates the DLQ budget.
    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[1].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.recommended_scenario, "scale_4c_5pct");
}

// ============================================================================
// System 7: Software — Real-Time Telemetry Stream Processor (Micro-Batching)
// ============================================================================

fn build_telemetry_stream(name: &str, workers: u32, batch_latency_ms: u64) -> ModelIR {
    // Tick unit: 1 tick = 1 millisecond.
    // 200 events/s (1 every 5ms), micro-batch of 4 -> 50 batches/s (1 batch every 20ms).
    let stream = StreamProcessorBuilder::new(
        "TelemetryIngest",
        4,
        Expr::lit_duration(batch_latency_ms),
    )
    .concurrency(workers)
    .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(stream.name.clone(), stream.clone());

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "sensors".to_string(),
                kind: BlockKind::Source {
                    entity_type: "TelemetryEvent".to_string(),
                    interarrival: Expr::lit_duration(5),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
            composite_block("stream", &stream),
            BlockSpec {
                id: "lake".to_string(),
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
            edge("sensors", "out", "stream", "in"),
            edge("stream", "out", "lake", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_software_telemetry_stream_processor_micro_batch_verification() {
    // Baseline: 1 worker @ 30ms/batch -> max 33.3 batches/s < 50 batches/s -> unbounded lag!
    let baseline = build_telemetry_stream("stream_baseline_1w_30ms", 1, 30);
    let scale_2w = build_telemetry_stream("stream_scale_2w_30ms", 2, 30);
    let fast_2w = build_telemetry_stream("stream_fast_2w_15ms", 2, 15);

    let spec = RequirementsSpec {
        name: "telemetry_stream_sla".to_string(),
        description: Some(
            "200 events/s Telemetry Stream: p95 <= 60ms, mean <= 50ms, >= 360 events ingested in 2s"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-STR-P95".to_string(),
                description: "p95 ingestion latency <= 60ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "lake".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 60.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-STR-AVG".to_string(),
                description: "Mean ingestion latency <= 50ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "lake".to_string(),
                },
                metric: RequirementMetric::LeadTimeAvg,
                op: ComparisonOp::Lte,
                target_value: 50.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-STR-THRU".to_string(),
                description: "At least 360 telemetry events ingested in 2000ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "lake".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 360.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::single_seed(2000, 0);
    let base_rep = verify_requirements(&baseline, &spec, &cfg);
    print_report("SYSTEM 7A: Telemetry Stream Processor (Baseline 1 Worker)", &base_rep);
    assert_eq!(base_rep.overall_status, VerificationStatus::Fail);
    assert!(
        base_rep
            .bottlenecks
            .iter()
            .any(|b| b.path.starts_with("stream/")),
        "expected stream processor bottleneck in {:?}",
        base_rep.bottlenecks
    );

    let cmp = compare_scenarios(
        "baseline_1w_30ms",
        &baseline,
        &[
            ScenarioCandidate {
                name: "scale_2w_30ms".to_string(),
                model: scale_2w,
            },
            ScenarioCandidate {
                name: "fast_2w_15ms".to_string(),
                model: fast_2w,
            },
        ],
        &spec,
        &cfg,
    );
    println!(
        "\n>>> SYSTEM 7 Scenario Comparison: recommended = '{}' (baseline={:?}, scale_2w_30ms={:?}, fast_2w_15ms={:?})",
        cmp.recommended_scenario,
        cmp.baseline.overall_status,
        cmp.candidates[0].overall_status,
        cmp.candidates[1].overall_status
    );

    assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.candidates[1].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.recommended_scenario, "fast_2w_15ms");
}

// ============================================================================
// System 8: Business Workflow — Customer Support Priority Triage Desk
// ============================================================================

fn build_support_triage_desk(name: &str, vip_agents: u32, std_agents: u32) -> ModelIR {
    // Tick unit: 1 tick = 1 minute. 8-hour shift = 480 minutes.
    // VIP tickets every 20 min (12 min handle -> 0.6 agent load).
    // Standard tickets every 8 min (18 min handle -> 2.25 agent load -> needs >= 3 agents).
    let triage = PriorityTriageBuilder::new("SupportTriage", Expr::lit_duration(2))
        .urgent_attr("urgent")
        .build();
    let vip_desk = HumanTaskBuilder::new("VipDesk", Expr::lit_duration(12))
        .concurrency(vip_agents)
        .build();
    let std_desk = HumanTaskBuilder::new("StandardDesk", Expr::lit_duration(18))
        .concurrency(std_agents)
        .build();

    let mut blueprints = BTreeMap::new();
    for bp in [&triage, &vip_desk, &std_desk] {
        blueprints.insert(bp.name.clone(), bp.clone());
    }

    let mut vip_attrs = BTreeMap::new();
    vip_attrs.insert("urgent".to_string(), Expr::lit_bool(true));
    let mut std_attrs = BTreeMap::new();
    std_attrs.insert("urgent".to_string(), Expr::lit_bool(false));

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "vip_tickets".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Ticket".to_string(),
                    interarrival: Expr::lit_duration(20),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: vip_attrs,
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
                id: "std_tickets".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Ticket".to_string(),
                    interarrival: Expr::lit_duration(8),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: std_attrs,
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
            composite_block("triage", &triage),
            composite_block("vip_desk", &vip_desk),
            composite_block("std_desk", &std_desk),
            BlockSpec {
                id: "vip_resolved".to_string(),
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
                id: "std_resolved".to_string(),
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
            edge("vip_tickets", "out", "triage", "in"),
            edge("std_tickets", "out", "triage", "in"),
            edge("triage", "expedite", "vip_desk", "in"),
            edge("triage", "standard", "std_desk", "in"),
            edge("vip_desk", "out", "vip_resolved", "in"),
            edge("std_desk", "out", "std_resolved", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_business_support_priority_triage_verifies_tiered_slas() {
    let baseline = build_support_triage_desk("support_1vip_2std", 1, 2);
    let add_1_std = build_support_triage_desk("support_1vip_3std", 1, 3);
    let add_2_std = build_support_triage_desk("support_1vip_4std", 1, 4);

    let spec = RequirementsSpec {
        name: "support_desk_tiered_sla".to_string(),
        description: Some(
            "8-hour Support Shift: VIP p95 <= 25 min, Standard p95 <= 40 min, >= 54 standard tickets resolved"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-SUP-VIP-P95".to_string(),
                description: "VIP ticket p95 resolution <= 25 min".to_string(),
                target: RequirementTarget::Sink {
                    path: "vip_resolved".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 25.0,
                tolerance: None,
                replication: ReplicationRule::AllSeeds,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-SUP-STD-P95".to_string(),
                description: "Standard ticket p95 resolution <= 40 min".to_string(),
                target: RequirementTarget::Sink {
                    path: "std_resolved".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 40.0,
                tolerance: None,
                replication: ReplicationRule::AllSeeds,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-SUP-STD-THRU".to_string(),
                description: "At least 54 standard tickets resolved in 8-hour shift".to_string(),
                target: RequirementTarget::Sink {
                    path: "std_resolved".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 54.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::multi_seed(480, 3);
    let base_rep = verify_requirements(&baseline, &spec, &cfg);
    print_report("SYSTEM 8A: Customer Support Triage (Baseline 1 VIP, 2 Std)", &base_rep);
    assert_eq!(base_rep.overall_status, VerificationStatus::Fail);
    assert!(
        base_rep
            .bottlenecks
            .iter()
            .any(|b| b.path.starts_with("std_desk/")),
        "expected StandardDesk bottleneck in {:?}",
        base_rep.bottlenecks
    );

    let cmp = compare_scenarios(
        "baseline_1vip_2std",
        &baseline,
        &[
            ScenarioCandidate {
                name: "1vip_3std".to_string(),
                model: add_1_std,
            },
            ScenarioCandidate {
                name: "1vip_4std".to_string(),
                model: add_2_std,
            },
        ],
        &spec,
        &cfg,
    );
    println!(
        "\n>>> SYSTEM 8 Scenario Comparison: recommended = '{}' (baseline={:?}, 1vip_3std={:?}, 1vip_4std={:?})",
        cmp.recommended_scenario,
        cmp.baseline.overall_status,
        cmp.candidates[0].overall_status,
        cmp.candidates[1].overall_status
    );

    assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.candidates[1].overall_status, VerificationStatus::Pass);
}

// ============================================================================
// System 9: Healthcare Operations — Hospital ER Doctor Pool Right-Sizing
// ============================================================================

fn build_hospital_er(doctors: u32) -> ModelIR {
    // Tick unit: 1 tick = 1 minute. 12-hour shift = 720 minutes.
    // Patients arrive every 10 min; triage nurse takes 5 min (2 nurses); doctor consult/treatment
    // takes 28 min -> Little's Law: 2.8 doctors needed; <=85% utilization requires 4 doctors.
    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: format!("hospital_er_{doctors}_doctors"),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![ResourcePoolSpec {
            name: "er_doctors".to_string(),
            capacity: doctors,
            schedule: None,
            failures: vec![],
            transition_policy: TransitionPolicy::default(),
        }],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![
            BlockSpec {
                id: "arrivals".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Patient".to_string(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
                id: "triage_nurse".to_string(),
                kind: BlockKind::Processor {
                    capacity: 2,
                    duration: Expr::lit_duration(5),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: des_ir::InterruptPolicy::PauseAndResume,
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
                id: "waiting_room".to_string(),
                kind: BlockKind::Queue {
                    capacity: None,
                    discipline: des_ir::QueueDiscipline::Fifo,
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
                id: "seize_doctor".to_string(),
                kind: BlockKind::Seize {
                    pool: "er_doctors".to_string(),
                    units: 1,
                    priority: 0,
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
                id: "consult_treat".to_string(),
                kind: BlockKind::Processor {
                    capacity: 16,
                    duration: Expr::lit_duration(28),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: des_ir::InterruptPolicy::PauseAndResume,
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
                id: "release_doctor".to_string(),
                kind: BlockKind::Release {
                    pool: "er_doctors".to_string(),
                    units: 1,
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
                id: "discharged".to_string(),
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
            edge("arrivals", "out", "triage_nurse", "in"),
            edge("triage_nurse", "out", "waiting_room", "in"),
            edge("waiting_room", "out", "seize_doctor", "in"),
            edge("seize_doctor", "out", "consult_treat", "in"),
            edge("consult_treat", "out", "release_doctor", "in"),
            edge("release_doctor", "out", "discharged", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_healthcare_hospital_er_doctor_pool_right_sizing_sweep() {
    let baseline = build_hospital_er(2);
    let spec = RequirementsSpec {
        name: "hospital_er_shift_sla".to_string(),
        description: Some(
            "12-hour ER Shift: p95 door-to-discharge <= 45 min, >= 65 patients discharged, doctor util <= 85%"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-ER-P95".to_string(),
                description: "p95 door-to-discharge time <= 45 min".to_string(),
                target: RequirementTarget::Sink {
                    path: "discharged".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 45.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-ER-THRU".to_string(),
                description: "At least 65 patients discharged in 12-hour shift".to_string(),
                target: RequirementTarget::Sink {
                    path: "discharged".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 65.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-ER-UTIL".to_string(),
                description: "ER doctor pool utilization <= 85% (burnout/surge headroom)".to_string(),
                target: RequirementTarget::Pool {
                    key: "er_doctors".to_string(),
                },
                metric: RequirementMetric::Utilization,
                op: ComparisonOp::Lte,
                target_value: 0.85,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::single_seed(720, 0);
    let sweep = parameter_sweep(
        &baseline,
        &SweepTarget::PoolCapacity {
            pool: "er_doctors".to_string(),
        },
        &[2, 3, 4, 5],
        &spec,
        &cfg,
    )
    .expect("valid ER doctor pool sweep");

    println!("\n=== SYSTEM 9: Hospital ER Doctor Staffing Sweep ===");
    for pt in &sweep.points {
        let p95 = pt
            .lead_time_summary
            .as_ref()
            .and_then(|s| s.lead_time_p95)
            .unwrap_or(0.0);
        println!(
            "  Doctors={} -> {:?} (must passed {}/{}, p95={:.1} min)",
            pt.value,
            pt.overall_status,
            pt.summary.must_passed,
            pt.summary.must_passed + pt.summary.must_failed,
            p95
        );
    }
    println!(
        "  Minimum ER doctors meeting all SLAs: {:?}",
        sweep.min_passing_value
    );

    assert_eq!(sweep.points[0].overall_status, VerificationStatus::Fail); // 2 doctors
    assert_eq!(sweep.points[1].overall_status, VerificationStatus::Fail); // 3 doctors (>85% util)
    assert_eq!(sweep.min_passing_value, Some(4)); // 4 doctors passes all SLAs
}

// ============================================================================
// System 10: Logistics — Warehouse Order-Fulfillment & Pallet Batching Line
// ============================================================================

fn build_warehouse_fulfillment(name: &str, pack_lanes: usize) -> ModelIR {
    // Tick unit: 1 tick = 1 minute. 8-hour shift = 480 minutes.
    // Orders arrive every 3 min (~160/shift); packing takes 10 min -> needs > 3.33 lanes.
    // Palletizer batches 4 orders per pallet and wraps in 6 min (1 pallet / 12 min -> 50% util).
    let pack = ParallelStationBuilder::uniform("PackLanes", pack_lanes, Expr::lit_duration(10))
        .routing(RoutingPolicy::ShortestQueue)
        .build();
    let palletize = BatchStepBuilder::new("Palletizer", 4, Expr::lit_duration(6))
        .concurrency(1)
        .build();

    let mut blueprints = BTreeMap::new();
    for bp in [&pack, &palletize] {
        blueprints.insert(bp.name.clone(), bp.clone());
    }

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "orders".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Order".to_string(),
                    interarrival: Expr::lit_duration(3),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs: BTreeMap::new(),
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
            composite_block("pack", &pack),
            composite_block("palletize", &palletize),
            BlockSpec {
                id: "shipped".to_string(),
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
            edge("orders", "out", "pack", "in"),
            edge("pack", "out", "palletize", "in"),
            edge("palletize", "out", "shipped", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_logistics_warehouse_parallel_pack_and_pallet_batching() {
    // Baseline: 3 pack lanes saturate under 20 orders/hr load -> growing pack backlog.
    let baseline = build_warehouse_fulfillment("wh_baseline_3_lanes", 3);
    let scale_4 = build_warehouse_fulfillment("wh_scale_4_lanes", 4);
    let scale_5 = build_warehouse_fulfillment("wh_scale_5_lanes", 5);

    let spec = RequirementsSpec {
        name: "warehouse_fulfillment_sla".to_string(),
        description: Some(
            "8-hour Warehouse Shift: p95 order-to-ship <= 35 min, mean <= 28 min, >= 145 orders shipped"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-WH-P95".to_string(),
                description: "p95 order fulfillment time <= 35 min".to_string(),
                target: RequirementTarget::Sink {
                    path: "shipped".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 35.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-WH-AVG".to_string(),
                description: "Mean order fulfillment time <= 28 min".to_string(),
                target: RequirementTarget::Sink {
                    path: "shipped".to_string(),
                },
                metric: RequirementMetric::LeadTimeAvg,
                op: ComparisonOp::Lte,
                target_value: 28.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-WH-THRU".to_string(),
                description: "At least 145 orders shipped in 8-hour shift".to_string(),
                target: RequirementTarget::Sink {
                    path: "shipped".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 145.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::single_seed(480, 0);
    let base_rep = verify_requirements(&baseline, &spec, &cfg);
    print_report("SYSTEM 10A: Warehouse Fulfillment (Baseline 3 Pack Lanes)", &base_rep);
    assert_eq!(base_rep.overall_status, VerificationStatus::Fail);
    assert!(
        base_rep
            .bottlenecks
            .iter()
            .any(|b| b.path.starts_with("pack/")),
        "expected PackLanes bottleneck in {:?}",
        base_rep.bottlenecks
    );

    let cmp = compare_scenarios(
        "baseline_3_lanes",
        &baseline,
        &[
            ScenarioCandidate {
                name: "scale_4_lanes".to_string(),
                model: scale_4,
            },
            ScenarioCandidate {
                name: "scale_5_lanes".to_string(),
                model: scale_5,
            },
        ],
        &spec,
        &cfg,
    );
    println!(
        "\n>>> SYSTEM 10 Scenario Comparison: recommended = '{}' (baseline={:?}, scale_4_lanes={:?}, scale_5_lanes={:?})",
        cmp.recommended_scenario,
        cmp.baseline.overall_status,
        cmp.candidates[0].overall_status,
        cmp.candidates[1].overall_status
    );

    assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.candidates[1].overall_status, VerificationStatus::Pass);
}

// ============================================================================
// System 11: Software Security Workflow — Login & MFA Auth with Code Traceability
// ============================================================================

fn build_login_mfa_workflow(name: &str, cred_workers: u32, bypass_mfa_bug: bool) -> ModelIR {
    // Tick unit: 1 tick = 1 millisecond.
    // 100 login attempts/s (every 10ms) -> RateLimiter -> CredentialCheck (25ms, needs >= 3 workers)
    // -> MFA Challenge (20ms, sets mfa_verified=true) -> Redis SessionStore (5ms) -> Authenticated.
    let limiter = RateLimiterBuilder::new("LoginRateLimiter", 16)
        .check_latency(Expr::lit_duration(1))
        .build();
    let cred_check = AppServiceBuilder::new("CredentialCheck", Expr::lit_duration(25))
        .concurrency(cred_workers)
        .build();
    let session_store = DatabaseBuilder::new("RedisSessions", 4, Expr::lit_duration(5)).build();

    let mut blueprints = BTreeMap::new();
    for bp in [&limiter, &cred_check, &session_store] {
        blueprints.insert(bp.name.clone(), bp.clone());
    }

    let mut initial_attrs = BTreeMap::new();
    initial_attrs.insert("password_ok".to_string(), Expr::lit_bool(true));
    initial_attrs.insert("mfa_verified".to_string(), Expr::lit_bool(false));

    let mut limiter_block = composite_block("rate_limiter", &limiter);
    limiter_block.description = Some("Brute-force rate limiting at auth edge".to_string());
    limiter_block.code_ref = Some(CodeRef {
        file: Some("src/auth/rate_limit.ts".to_string()),
        symbol: Some("enforceLoginRateLimit".to_string()),
        route_or_event: Some("POST /api/auth/login".to_string()),
        notes: Some("Sheds burst traffic to HTTP 429".to_string()),
    });

    let mut cred_block = composite_block("cred_check", &cred_check);
    cred_block.description = Some("Argon2id password verification worker pool".to_string());
    cred_block.code_ref = Some(CodeRef {
        file: Some("src/auth/password.ts".to_string()),
        symbol: Some("verifyArgon2Hash".to_string()),
        route_or_event: None,
        notes: None,
    });

    let mut session_block = composite_block("session_store", &session_store);
    session_block.description = Some("Issue signed session token in Redis".to_string());
    session_block.code_ref = Some(CodeRef {
        file: Some("src/auth/session.ts".to_string()),
        symbol: Some("issueJwtSession".to_string()),
        route_or_event: None,
        notes: None,
    });

    let mfa_hooks = BlockHooks {
        on_exit: if bypass_mfa_bug {
            vec![]
        } else {
            vec![Effect::SetEntityAttr {
                name: "mfa_verified".to_string(),
                value: Expr::lit_bool(true),
            }]
        },
        ..BlockHooks::default()
    };

    ModelIR {
        schema_version: des_ir::SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "login_traffic".to_string(),
                kind: BlockKind::Source {
                    entity_type: "LoginAttempt".to_string(),
                    interarrival: Expr::lit_duration(10),
                    max_entities: None,
                    batch_size: 1,
                    initial_attrs,
                },
                ports: vec![PortSpec::output("out")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: Some("Incoming user login requests (100 req/s)".to_string()),
                domain: None,
                reality_binding: None,
                code_ref: Some(CodeRef {
                    file: Some("src/routes/auth.ts".to_string()),
                    symbol: Some("loginRoute".to_string()),
                    route_or_event: Some("POST /api/auth/login".to_string()),
                    notes: None,
                }),
            },
            limiter_block,
            cred_block,
            BlockSpec {
                id: "mfa_challenge".to_string(),
                kind: BlockKind::Processor {
                    capacity: 8,
                    duration: Expr::lit_duration(20),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: des_ir::InterruptPolicy::PauseAndResume,
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: mfa_hooks,
                enabled: true,
                layout: None,
                description: Some("Verify TOTP/WebAuthn MFA challenge".to_string()),
                domain: None,
                reality_binding: None,
                code_ref: Some(CodeRef {
                    file: Some("src/auth/mfa.ts".to_string()),
                    symbol: Some("verifyTotpChallenge".to_string()),
                    route_or_event: Some("POST /api/auth/mfa/verify".to_string()),
                    notes: None,
                }),
            },
            session_block,
            BlockSpec {
                id: "authenticated".to_string(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: Some("Authenticated session cookie issued".to_string()),
                domain: None,
                reality_binding: None,
                code_ref: Some(CodeRef {
                    file: Some("src/auth/session.ts".to_string()),
                    symbol: Some("sendAuthCookie".to_string()),
                    route_or_event: Some("200 OK".to_string()),
                    notes: None,
                }),
            },
            BlockSpec {
                id: "throttled_429".to_string(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: Some("Rate-limited login attempts".to_string()),
                domain: None,
                reality_binding: None,
                code_ref: Some(CodeRef {
                    file: Some("src/auth/rate_limit.ts".to_string()),
                    symbol: Some("sendTooManyRequests".to_string()),
                    route_or_event: Some("429 Too Many Requests".to_string()),
                    notes: None,
                }),
            },
        ],
        edges: vec![
            edge("login_traffic", "out", "rate_limiter", "in"),
            edge("rate_limiter", "accepted", "cred_check", "in"),
            edge("rate_limiter", "rejected", "throttled_429", "in"),
            edge("cred_check", "out", "mfa_challenge", "in"),
            edge("mfa_challenge", "out", "session_store", "in"),
            edge("session_store", "out", "authenticated", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn e2e_software_login_mfa_auth_workflow_verifies_security_invariants_and_slas() {
    let buggy_mfa_bypass = build_login_mfa_workflow("auth_buggy_mfa_bypass", 4, true);
    let starved_1_worker = build_login_mfa_workflow("auth_starved_1_worker", 1, false);
    let fixed_4_workers = build_login_mfa_workflow("auth_fixed_4_workers", 4, false);

    let mfa_invariant = Expr::binary(
        BinaryOp::And,
        Expr::binary(
            BinaryOp::Eq,
            Expr::entity_attr("password_ok"),
            Expr::lit_bool(true),
        ),
        Expr::binary(
            BinaryOp::Eq,
            Expr::entity_attr("mfa_verified"),
            Expr::lit_bool(true),
        ),
    );

    let spec = RequirementsSpec {
        name: "login_mfa_security_and_sla".to_string(),
        description: Some(
            "100 logins/s Auth Workflow: 100% MFA+password security invariant, p95 <= 80ms, >= 180 authenticated in 2s"
                .to_string(),
        ),
        requirements: vec![
            Requirement {
                id: "REQ-AUTH-MFA-INV".to_string(),
                description: "100% of authenticated sessions must satisfy password_ok && mfa_verified"
                    .to_string(),
                target: RequirementTarget::Sink {
                    path: "authenticated".to_string(),
                },
                metric: RequirementMetric::SinkAttrInvariant {
                    predicate: mfa_invariant,
                },
                op: ComparisonOp::Gte,
                target_value: 1.0,
                tolerance: None,
                replication: ReplicationRule::AllSeeds,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-AUTH-P95".to_string(),
                description: "p95 login + MFA latency <= 80ms across all seeds".to_string(),
                target: RequirementTarget::Sink {
                    path: "authenticated".to_string(),
                },
                metric: RequirementMetric::LeadTimeP95,
                op: ComparisonOp::Lte,
                target_value: 80.0,
                tolerance: None,
                replication: ReplicationRule::AllSeeds,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-AUTH-THRU".to_string(),
                description: "At least 180 authenticated logins completed in 2000ms".to_string(),
                target: RequirementTarget::Sink {
                    path: "authenticated".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 180.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
        ],
    };

    let cfg = VerificationConfig::multi_seed(2000, 3);

    // 1. Buggy MFA bypass is caught immediately by SinkAttrInvariant (0% pass rate).
    let buggy_rep = verify_requirements(&buggy_mfa_bypass, &spec, &cfg);
    print_report("SYSTEM 11A: Login & MFA Auth (Buggy MFA Bypass)", &buggy_rep);
    assert_eq!(buggy_rep.overall_status, VerificationStatus::Fail);
    assert_eq!(buggy_rep.results[0].observed_mean, Some(0.0));

    // 2. Compare starved baseline vs fixed 4-worker workflow.
    let cmp = compare_scenarios(
        "starved_1_worker",
        &starved_1_worker,
        &[
            ScenarioCandidate {
                name: "buggy_mfa_bypass".to_string(),
                model: buggy_mfa_bypass,
            },
            ScenarioCandidate {
                name: "fixed_4_workers".to_string(),
                model: fixed_4_workers.clone(),
            },
        ],
        &spec,
        &cfg,
    );
    println!(
        "\n>>> SYSTEM 11 Scenario Comparison: recommended = '{}' (starved={:?}, buggy_mfa={:?}, fixed_4={:?})",
        cmp.recommended_scenario,
        cmp.baseline.overall_status,
        cmp.candidates[0].overall_status,
        cmp.candidates[1].overall_status
    );
    assert_eq!(cmp.baseline.overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[0].overall_status, VerificationStatus::Fail);
    assert_eq!(cmp.candidates[1].overall_status, VerificationStatus::Pass);
    assert_eq!(cmp.recommended_scenario, "fixed_4_workers");

    // 3. Emit single-file VizBundle (with embedded VerificationReport + code_ref) & deterministic Mermaid.
    let (fixed_rep, bundle_opt) = verify_requirements_with_viz(&fixed_4_workers, &spec, &cfg, 100);
    assert_eq!(fixed_rep.overall_status, VerificationStatus::Pass);
    let bundle = bundle_opt.expect("VizBundle recorded");
    assert_eq!(bundle.verification, Some(fixed_rep.clone()));
    assert!(bundle
        .topology
        .blocks
        .iter()
        .any(|b| b.path == "mfa_challenge"
            && b.code_ref.as_ref().and_then(|c| c.symbol.as_deref())
                == Some("verifyTotpChallenge")));

    let mermaid_a = render_mermaid_diagram(&fixed_4_workers, Some(&fixed_rep), true);
    let mermaid_b = render_mermaid_diagram(&fixed_4_workers, Some(&fixed_rep), true);
    assert_eq!(mermaid_a, mermaid_b);
    assert!(mermaid_a.contains("src/auth/mfa.ts::verifyTotpChallenge"));
}

#[test]
fn e2e_cyber_physical_smart_warehouse_workflow_crane_dependencies_and_conformance() {
    use des_core::Simulation;
    use des_ir::{AgentAuditItem, ConformanceStatus, ConformanceTier, Tick, Value};
    use des_verify::{check_codebase_conformance, render_mermaid_view, DiagramView};
    use serde_json::{json, Value as Json};
    use std::{fs, io};

    fn block(id: &str, domain: &str, kind: Json, outputs: &[&str]) -> Json {
        let ports: Vec<_> =
            std::iter::once(json!({"name": "in", "direction": "input", "required": false}))
                .chain(
                    outputs
                        .iter()
                        .map(|name| json!({"name": name, "direction": "output"})),
                )
                .collect();
        json!({"id": id, "kind": kind, "domain": domain, "ports": ports})
    }
    fn lit(ty: &str, value: Json) -> Json {
        json!({"op": "lit", "value": {"type": ty, "value": value}})
    }

    let source = |kind| {
        json!({"kind": "source", "entity_type": kind,
        "interarrival": lit("duration", json!(1)), "max_entities": 1,
        "initial_attrs": {"order": lit("int", json!(100))}})
    };
    let key = json!({"op": "entity_attr", "name": "order"});
    let mut authorize = block(
        "authorize",
        "software",
        json!({
            "kind": "action", "effects": [{"action": "set_entity_attr", "name": "approved",
                "value": lit("bool", json!(true))}]
        }),
        &["out"],
    );
    authorize["code_ref"] = json!({"file": "wms.rs", "symbol": "authorize_order"});
    let mut crane = block(
        "crane",
        "physical",
        json!({"kind": "processor", "duration": lit("duration", json!(3))}),
        &["out"],
    );
    crane["reality_binding"] = json!({"kind": "physical", "asset_id": "CRANE-01"});
    let mut model: ModelIR = serde_json::from_value(json!({
        "name": "Smart Warehouse",
        "pools": [{"name": "lift_cell", "capacity": 1}],
        "signal_contracts": {"crane_cmd": {"protocol": "WMS sensor bus", "sla": "one tick"}},
        "blocks": [
            block("orders", "workflow", source("Order"), &["out"]),
            authorize,
            block("approved", "workflow", json!({"kind": "decision", "default_port": "reject",
                "branches": [{"port": "out", "condition": {"op": "entity_attr", "name": "approved"}}]}), &["out", "reject"]),
            block("dispatch", "software", json!({"kind": "signal", "channel": "crane_cmd", "correlation_key": key,
                "delivery_latency": lit("duration", json!(1))}), &["out"]),
            block("wait_complete", "workflow", json!({"kind": "await", "channel": "pallet_placed", "correlation_key": key,
                "merge_payload": true, "timeout": lit("duration", json!(20))}), &["out", "exception"]),
            block("shipped", "workflow", json!({"kind": "sink"}), &[]),
            block("rejected", "workflow", json!({"kind": "sink"}), &[]),
            block("pallets", "physical", source("Pallet"), &["out"]),
            block("wait_cmd", "physical", json!({"kind": "await", "channel": "crane_cmd", "correlation_key": key}), &["out"]),
            block("staging", "physical", json!({"kind": "queue", "capacity": 2}), &["out"]),
            block("reserve", "physical", json!({"kind": "seize", "pool": "lift_cell"}), &["out"]),
            crane,
            block("cnc", "physical", json!({"kind": "processor", "duration": lit("duration", json!(4))}), &["out"]),
            block("free", "physical", json!({"kind": "release", "pool": "lift_cell"}), &["out"]),
            block("pack", "physical", json!({"kind": "combiner", "mode": {"mode": "container"}, "recipe": {"in": 1}}), &["out"]),
            block("unpack", "physical", json!({"kind": "splitter", "mode": {"mode": "unpack"}}), &["out"]),
            block("sensor", "physical", json!({"kind": "signal", "channel": "pallet_placed",
                "correlation_key": key, "payload": {"placed": lit("bool", json!(true))}}), &["out"]),
            block("finished_pallets", "physical", json!({"kind": "sink"}), &[])
        ],
        "edges": [],
        "dependencies": [{
            "id": "safe_lift", "target": "crane", "scope": {"kind": "per_correlation_key", "attr": "order"},
            "requires": {"kind": "all_of", "rules": [
                {"kind": "step_completed", "path": "authorize"},
                {"kind": "any_of", "rules": [
                    {"kind": "signal_received", "channel": "crane_cmd"},
                    {"kind": "step_completed", "path": "rejected"}
                ]}
            ]}
        }]
    })).expect("parse warehouse reference model");

    for path in [
        &[
            "orders",
            "authorize",
            "approved",
            "dispatch",
            "wait_complete",
            "shipped",
        ][..],
        &[
            "pallets",
            "wait_cmd",
            "staging",
            "reserve",
            "crane",
            "cnc",
            "free",
            "pack",
            "unpack",
            "sensor",
            "finished_pallets",
        ][..],
    ] {
        model.edges.extend(
            path.windows(2)
                .map(|pair| edge(pair[0], "out", pair[1], "in")),
        );
    }
    model.edges.extend([
        edge("approved", "reject", "rejected", "in"),
        edge("wait_complete", "exception", "rejected", "in"),
    ]);
    let mut sim = Simulation::from_model(&model, 9).expect("compile warehouse");
    sim.run_until(Tick(7));
    assert_eq!(sim.sink_count("shipped"), Some(0));
    sim.run_until(Tick(8));
    let orders = sim.sink_entities("shipped").expect("shipped orders");
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].attrs["placed"], Value::Bool(true));
    assert_eq!(sim.sink_count("finished_pallets"), Some(1));
    assert_eq!(sim.polling_events_count(), 0);

    let mut invalid = model.clone();
    invalid.dependencies[0].target = "missing_lift".into();
    assert!(Simulation::from_model(&invalid, 9).is_err());

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let repo = std::env::temp_dir().join(format!("des-warehouse-{}-{stamp}", std::process::id()));
    fs::create_dir(&repo).expect("create repository fixture");
    let file = repo.join("wms.rs");
    let audit = AgentAuditItem {
        target: "authorize".into(),
        claim: "Authorization precedes dispatch".into(),
        tier: ConformanceTier::AgentSemantic,
        status: ConformanceStatus::Verified,
        files_checked: vec!["wms.rs".into()],
        rationale: "Reviewed the order handler".into(),
    };
    let run_conformance = || -> io::Result<_> {
        fs::write(&file, "fn authorize_order_backup() {}")?;
        let missing = check_codebase_conformance(&model, &repo, &[])?;
        fs::write(&file, "fn authorize_order() {}")?;
        let passing = check_codebase_conformance(&model, &repo, &[audit])?;
        Ok((missing, passing))
    };
    let reports = run_conformance();
    fs::remove_file(file).expect("remove fixture file");
    fs::remove_dir(repo).expect("remove fixture directory");
    let (missing, passing) = reports.expect("check warehouse conformance");
    assert_eq!(missing.overall_status, ConformanceStatus::DriftDetected);
    assert!(missing
        .findings
        .iter()
        .any(|finding| finding.status == ConformanceStatus::MissingSymbol));
    assert_eq!(passing.summary.drifted, 0);
    assert_eq!(passing.summary.static_verified, 1);
    assert_eq!(passing.summary.agent_verified, 1);

    for (view, expected) in [
        (DiagramView::System, "signal: crane_cmd"),
        (DiagramView::Module, "lift_cell (pool"),
        (DiagramView::Part, "Decision"),
        (DiagramView::Dependency, "AND"),
    ] {
        let render = || render_mermaid_view(&model, view, None, None, Some(&passing), true);
        let diagram = render();
        assert_eq!(diagram, render());
        assert!(diagram.contains(expected), "{view:?}: {diagram}");
        if view == DiagramView::Dependency {
            assert!(diagram.contains("Agent Verified"));
            assert!(diagram.contains("OR"));
        }
    }
}
