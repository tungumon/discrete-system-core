//! End-to-end process design & formal verification examples across 4 domains:
//!
//! 1. **Cloud Web API & Database Stack** (`des-software`: `CacheLayer`, `AppService`, `Database`)
//! 2. **LLM Inference Serving Pipeline** (`des-software` + `ResourcePool` GPU right-sizing via `parameter_sweep`)
//! 3. **Contract Approval & Compliance Workflow** (`des-workflow`: `HumanTask`, `ApprovalGate` with rework loop)
//! 4. **Precision Manufacturing & Quality Line** (`des-manufacturing`: `Workstation`, `Buffer`, `QualityGate` with rework loop)
//!
//! Every test builds a realistic system, defines explicit user requirements (`RequirementsSpec`),
//! verifies the baseline, diagnoses bottlenecks, tests redesigns, and asserts formal verdicts.
//! Run `cargo test -p des-verify --test e2e_systems -- --nocapture` to inspect all verification scorecards.

use std::collections::BTreeMap;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, ComparisonOp, CompositeBlueprint, EdgeSpec, Expr, ModelIR,
    PortSpec, ReplicationRule, Requirement, RequirementMetric, RequirementSeverity,
    RequirementTarget, RequirementsSpec, ResourcePoolSpec, SweepTarget, TransitionPolicy,
    VerificationReport, VerificationStatus,
};
use des_manufacturing::{BufferBuilder, QualityGateBuilder, WorkstationBuilder};
use des_software::{AppServiceBuilder, CacheLayerBuilder, DatabaseBuilder};
use des_verify::{
    compare_scenarios, parameter_sweep, verify_requirements, ScenarioCandidate, VerificationConfig,
};
use des_workflow::{ApprovalGateBuilder, HumanTaskBuilder};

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
    }
}

fn edge(from_block: &str, from_port: &str, to_block: &str, to_port: &str) -> EdgeSpec {
    EdgeSpec {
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
            },
            BlockSpec {
                id: "responses".to_string(),
                kind: BlockKind::Sink,
                ports: vec![PortSpec::input("in")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
            },
        ],
        edges: vec![
            edge("prompts", "out", "prompt_queue", "in"),
            edge("prompt_queue", "out", "acquire_gpu", "in"),
            edge("acquire_gpu", "out", "infer", "in"),
            edge("infer", "out", "release_gpu", "in"),
            edge("release_gpu", "out", "responses", "in"),
        ],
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
            },
        ],
        edges: vec![
            edge("intake", "out", "draft", "in"),
            edge("draft", "out", "approval", "in"),
            edge("approval", "approved", "signed", "in"),
            edge("approval", "rejected", "draft", "in"),
        ],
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
