//! End-to-end tests validating, simulating, and formally verifying `des-workflow` blueprints.

use std::collections::BTreeMap;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, ComparisonOp, EdgeSpec, Expr, ModelIR, PortSpec,
    ReplicationRule, Requirement, RequirementMetric, RequirementSeverity, RequirementTarget,
    RequirementsSpec, ResourcePoolSpec, TransitionPolicy, Value, VerificationStatus,
};
use des_validator::validate_model;
use des_verify::{verify_requirements, VerificationConfig};
use des_workflow::{
    ApprovalGateBuilder, BatchStepBuilder, HumanTaskBuilder, PriorityTriageBuilder,
};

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

#[test]
fn human_task_and_approval_gate_simulate_and_verify_with_rework_loop() {
    let draft_bp = HumanTaskBuilder::new(
        "DraftTask",
        Expr::Lit {
            value: Value::Duration(8),
        },
    )
    .concurrency(2)
    .role_pool("analysts", 1)
    .build();

    let approve_bp = ApprovalGateBuilder::new(
        "ComplianceApproval",
        0.2,
        Expr::Lit {
            value: Value::Duration(5),
        },
    )
    .concurrency(2)
    .reviewer_pool("reviewers")
    .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(draft_bp.name.clone(), draft_bp);
    blueprints.insert(approve_bp.name.clone(), approve_bp);

    let model = ModelIR {
        schema_version: "1.0.0".to_string(),
        name: "contract_approval_process".to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: Vec::new(),
        pools: vec![
            ResourcePoolSpec {
                name: "analysts".to_string(),
                capacity: 2,
                schedule: None,
                failures: Vec::new(),
                transition_policy: TransitionPolicy::default(),
            },
            ResourcePoolSpec {
                name: "reviewers".to_string(),
                capacity: 2,
                schedule: None,
                failures: Vec::new(),
                transition_policy: TransitionPolicy::default(),
            },
        ],
        schedules: Vec::new(),
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "intake".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Contract".to_string(),
                    interarrival: Expr::Lit {
                        value: Value::Duration(10),
                    },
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
                id: "draft".to_string(),
                kind: BlockKind::Composite {
                    blueprint: "DraftTask".to_string(),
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
                id: "approval".to_string(),
                kind: BlockKind::Composite {
                    blueprint: "ComplianceApproval".to_string(),
                },
                ports: vec![
                    PortSpec::input("in"),
                    PortSpec::output("approved"),
                    PortSpec::output("rejected").with_required(false),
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
            // Rework loop: rejected contracts return to draft!
            edge("approval", "rejected", "draft", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: Vec::new(),
    };

    let val = validate_model(&model);
    assert!(val.is_valid(), "expected valid workflow model: {:?}", val.diagnostics);

    let spec = RequirementsSpec {
        name: "contract_sla".to_string(),
        description: None,
        requirements: vec![
            Requirement {
                id: "REQ-EXITS".to_string(),
                description: "At least 40 contracts signed in 500 ticks".to_string(),
                target: RequirementTarget::Sink {
                    path: "signed".to_string(),
                },
                metric: RequirementMetric::Exits,
                op: ComparisonOp::Gte,
                target_value: 40.0,
                tolerance: None,
                replication: ReplicationRule::Mean,
                severity: RequirementSeverity::Must,
            },
            Requirement {
                id: "REQ-LT".to_string(),
                description: "Mean end-to-end lead time <= 35 ticks".to_string(),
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
        ],
    };

    let rep = verify_requirements(&model, &spec, &VerificationConfig::multi_seed(500, 3));
    assert_eq!(rep.overall_status, VerificationStatus::Pass, "report: {rep:?}");
}

#[test]
fn batch_step_and_priority_triage_validate_and_simulate() {
    let triage_bp = PriorityTriageBuilder::new(
        "TicketTriage",
        Expr::Lit {
            value: Value::Duration(2),
        },
    )
    .build();
    let batch_bp = BatchStepBuilder::new(
        "NightlyBatch",
        3,
        Expr::Lit {
            value: Value::Duration(6),
        },
    )
    .build();

    let mut blueprints = BTreeMap::new();
    blueprints.insert(triage_bp.name.clone(), triage_bp);
    blueprints.insert(batch_bp.name.clone(), batch_bp);

    let mut init_attrs = BTreeMap::new();
    init_attrs.insert(
        "urgent".to_string(),
        Expr::Bernoulli {
            p: Box::new(Expr::Lit {
                value: Value::Float(0.3),
            }),
        },
    );

    let model = ModelIR {
        schema_version: "1.0.0".to_string(),
        name: "triage_and_batch".to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: Vec::new(),
        pools: Vec::new(),
        schedules: Vec::new(),
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "src".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Request".to_string(),
                    interarrival: Expr::Lit {
                        value: Value::Duration(5),
                    },
                    max_entities: Some(30),
                    batch_size: 1,
                    initial_attrs: init_attrs,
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
                id: "triage".to_string(),
                kind: BlockKind::Composite {
                    blueprint: "TicketTriage".to_string(),
                },
                ports: vec![
                    PortSpec::input("in"),
                    PortSpec::output("expedite"),
                    PortSpec::output("standard"),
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
                id: "batch".to_string(),
                kind: BlockKind::Composite {
                    blueprint: "NightlyBatch".to_string(),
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
                id: "done_fast".to_string(),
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
                id: "done_std".to_string(),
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
            edge("src", "out", "triage", "in"),
            edge("triage", "expedite", "done_fast", "in"),
            edge("triage", "standard", "batch", "in"),
            edge("batch", "out", "done_std", "in"),
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: Vec::new(),
    };

    let val = validate_model(&model);
    assert!(val.is_valid(), "expected valid triage/batch model: {:?}", val.diagnostics);

    let mut sim = des_core::Simulation::from_model(&model, 42).expect("compile");
    sim.run_until(des_ir::Tick(300));
    let fast = sim.sink_count("done_fast").unwrap_or(0);
    let std = sim.sink_count("done_std").unwrap_or(0);
    assert!(fast > 0 && std > 0, "expected exits on both fast ({fast}) and standard ({std}) lanes");
}
