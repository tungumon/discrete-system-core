//! Multi-level CompositeBlock flattening, ModuleTree, and scoped variable/pool tests (TDD RED step for task 5.4).

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, EdgeSpec, Effect, Expr, ModelIR,
    PortMapping, PortSpec, ResourcePoolSpec, Tick, TransitionPolicy, Value, ValueType, VarScope,
    VariableSpec, SCHEMA_VERSION,
};

#[test]
fn nested_composite_flattens_with_isolated_locals_and_explicit_global_import() {
    let ws_bp = CompositeBlueprint {
        name: "Workstation".into(),
        domain: None,
        global_imports: vec!["line_enabled".into()],
        pool_imports: vec![],
        variables: vec![VariableSpec {
            name: "processed".into(),
            var_type: ValueType::Int,
            initial: Value::Int(0),
        }],
        pools: vec![ResourcePoolSpec {
            name: "local_op".into(),
            capacity: 1,
            schedule: None,
            failures: vec![],
            transition_policy: TransitionPolicy::Drain,
        }],
        schedules: vec![],
        blocks: vec![
            BlockSpec {
                id: "q".into(),
                kind: BlockKind::Queue {
                    capacity: Some(10),
                    discipline: Default::default(),
                    timeout: None,
                },
                ports: vec![
                    PortSpec::input("in").with_guard(Expr::var(VarScope::Global, "line_enabled")),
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
                id: "p".into(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::lit_duration(20),
                    schedule: None,
                    failures: vec![],
                    interrupt_policy: Default::default(),
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out")],
                hooks: BlockHooks {
                    on_complete: vec![Effect::IncVar {
                        scope: VarScope::Local,
                        name: "processed".into(),
                        delta: Expr::lit_int(1),
                    }],
                    ..Default::default()
                },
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

    let line_bp = CompositeBlueprint {
        name: "ProductionLine".into(),
        domain: None,
        global_imports: vec![],
        pool_imports: vec![],
        variables: vec![],
        pools: vec![],
        schedules: vec![],
        blocks: vec![
            BlockSpec {
                id: "ws_1".into(),
                kind: BlockKind::Composite {
                    blueprint: "Workstation".into(),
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
                id: "ws_2".into(),
                kind: BlockKind::Composite {
                    blueprint: "Workstation".into(),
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
            from_block: "ws_1".into(),
            from_port: "out".into(),
            to_block: "ws_2".into(),
            to_port: "in".into(),
            active: true,
        }],
        external_ports: vec![PortSpec::input("in"), PortSpec::output("out")],
        input_mappings: vec![PortMapping {
            external_port: "in".into(),
            internal_block: "ws_1".into(),
            internal_port: "in".into(),
        }],
        output_mappings: vec![PortMapping {
            external_port: "out".into(),
            internal_block: "ws_2".into(),
            internal_port: "out".into(),
        }],
    };

    let mut blueprints = BTreeMap::new();
    blueprints.insert("Workstation".into(), ws_bp);
    blueprints.insert("ProductionLine".into(), line_bp);

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.into(),
        name: "nested_factory".into(),
        calendar_anchor: None,
        entity_schemas: BTreeMap::new(),
        variables: vec![VariableSpec {
            name: "line_enabled".into(),
            var_type: ValueType::Bool,
            initial: Value::Bool(true),
        }],
        pools: vec![],
        schedules: vec![],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "src".into(),
                kind: BlockKind::Source {
                    entity_type: "Part".into(),
                    interarrival: Expr::lit_duration(100),
                    max_entities: Some(2),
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
                id: "line_a".into(),
                kind: BlockKind::Composite {
                    blueprint: "ProductionLine".into(),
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
                to_block: "line_a".into(),
                to_port: "in".into(),
                active: true,
            },
            EdgeSpec {
                boundary_contract: None,
                from_block: "line_a".into(),
                from_port: "out".into(),
                to_block: "sink".into(),
                to_port: "in".into(),
                active: true,
            },
        ],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![],
    };

    let mut sim = Simulation::from_model(&model, 42).expect("valid nested model");
    sim.run_until(Tick(500));

    assert_eq!(sim.sink_count("sink"), Some(2));
    // Isolated sibling locals: both ws_1 and ws_2 independently processed 2 items.
    assert_eq!(sim.variable_value("line_a/ws_1", "processed"), Some(Value::Int(2)));
    assert_eq!(sim.variable_value("line_a/ws_2", "processed"), Some(Value::Int(2)));

    // ModuleTree preserves full hierarchical paths.
    let tree = sim.module_tree();
    assert!(tree.contains("line_a"));
    assert!(tree.contains("line_a/ws_1"));
    assert!(tree.contains("line_a/ws_2"));
    assert_eq!(
        tree.child_blocks("line_a/ws_1"),
        vec!["line_a/ws_1/q".to_string(), "line_a/ws_1/p".to_string()]
    );
}
