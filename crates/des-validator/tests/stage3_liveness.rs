//! Stage 3 liveness and incremental dynamic edge validation tests (TDD RED step for task 3.3).

use std::collections::BTreeMap;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, EdgeSpec, Expr, ModelIR, PortSpec, ResourcePoolSpec,
    SplitterMode, SCHEMA_VERSION,
};
use des_validator::{validate_dynamic_connect, validate_model, DiagnosticCode, TopologyView};

fn base_model(name: &str) -> ModelIR {
    ModelIR {
        schema_version: SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blueprints: BTreeMap::new(),
        blocks: vec![],
        edges: vec![],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    }
}

#[test]
fn rejects_zero_time_feedback_cycle() {
    let mut model = base_model("zero_time_cycle");
    model.blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "P".to_string(),
                interarrival: Expr::lit_duration(10),
                max_entities: None,
                initial_attrs: BTreeMap::new(),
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
            id: "q".to_string(),
            kind: BlockKind::Queue {
                capacity: None,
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
            id: "sp".to_string(),
            kind: BlockKind::Splitter {
                mode: SplitterMode::Unpack,
            },
            ports: vec![PortSpec::input("in"), PortSpec::output("out"), PortSpec::output("loop")],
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
    ];
    model.edges = vec![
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
            to_block: "sp".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "sp".to_string(),
            from_port: "loop".to_string(),
            to_block: "q".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "sp".to_string(),
            from_port: "out".to_string(),
            to_block: "sink".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
    ];

    let report = validate_model(&model);
    let diag = report
        .diagnostics
        .iter()
        .find(|d| d.code == DiagnosticCode::ZeroTimeCycle)
        .expect("expected ZeroTimeCycle");
    assert!(diag.message.contains("q") && diag.message.contains("sp"));
}

#[test]
fn allows_feedback_cycle_containing_processor() {
    let mut model = base_model("rework_loop");
    model.blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "P".to_string(),
                interarrival: Expr::lit_duration(10),
                max_entities: None,
                initial_attrs: BTreeMap::new(),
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
            id: "q".to_string(),
            kind: BlockKind::Queue {
                capacity: None,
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
            id: "p".to_string(),
            kind: BlockKind::Processor {
                capacity: 1,
                duration: Expr::lit_duration(25),
                schedule: None,
                failures: vec![],
                interrupt_policy: Default::default(),
            },
            ports: vec![PortSpec::input("in"), PortSpec::output("out"), PortSpec::output("rework")],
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
    ];
    model.edges = vec![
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
            to_block: "p".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "p".to_string(),
            from_port: "rework".to_string(),
            to_block: "q".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "p".to_string(),
            from_port: "out".to_string(),
            to_block: "sink".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
    ];

    let report = validate_model(&model);
    assert!(report.is_valid(), "rework loop with Processor must be valid: {:?}", report.diagnostics);
}

#[test]
fn rejects_static_deadlock_when_seize_exceeds_pool_capacity() {
    let mut model = base_model("deadlock");
    model.pools.push(ResourcePoolSpec {
        name: "crane".to_string(),
        capacity: 1,
        schedule: None,
        failures: vec![],
        transition_policy: Default::default(),
    });
    model.blocks = vec![
        BlockSpec {
            id: "src".to_string(),
            kind: BlockKind::Source {
                entity_type: "P".to_string(),
                interarrival: Expr::lit_duration(10),
                max_entities: None,
                initial_attrs: BTreeMap::new(),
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
            id: "sz".to_string(),
            kind: BlockKind::Seize {
                pool: "crane".to_string(),
                units: 2,
                priority: 1,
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
            id: "rl".to_string(),
            kind: BlockKind::Release {
                pool: "crane".to_string(),
                units: 2,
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
    ];
    model.edges = vec![
        EdgeSpec {
            boundary_contract: None,
            from_block: "src".to_string(),
            from_port: "out".to_string(),
            to_block: "sz".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "sz".to_string(),
            from_port: "out".to_string(),
            to_block: "rl".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "rl".to_string(),
            from_port: "out".to_string(),
            to_block: "sink".to_string(),
            to_port: "in".to_string(),
            active: true,
        },
    ];

    let report = validate_model(&model);
    assert!(report.diagnostics.iter().any(|d| d.code == DiagnosticCode::StaticDeadlock));
}

#[test]
fn incremental_validator_rejects_type_mismatch_and_zero_time_cycle() {
    let mut topo = TopologyView::new();
    topo.add_block("q1", true);
    topo.add_port("q1", "in", des_ir::PortDirection::Input, Some("Part".to_string()));
    topo.add_port("q1", "out", des_ir::PortDirection::Output, Some("Part".to_string()));
    topo.add_block("q2", true);
    topo.add_port("q2", "in", des_ir::PortDirection::Input, Some("Part".to_string()));
    topo.add_port("q2", "out", des_ir::PortDirection::Output, Some("Part".to_string()));
    topo.add_block("q3", true);
    topo.add_port("q3", "in", des_ir::PortDirection::Input, Some("Box".to_string()));
    topo.add_edge("q1", "out", "q2", "in");

    let cycle_err = validate_dynamic_connect(&topo, "q2", "out", "q1", "in")
        .expect_err("closing zero-time cycle must fail");
    assert_eq!(cycle_err.code, DiagnosticCode::ZeroTimeCycle);

    let type_err = validate_dynamic_connect(&topo, "q2", "out", "q3", "in")
        .expect_err("mismatched entity type must fail");
    assert_eq!(type_err.code, DiagnosticCode::EntitySchemaMismatch);
}
