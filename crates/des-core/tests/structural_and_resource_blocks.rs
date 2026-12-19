//! Structural assembly/splitting and Seize/Release integration tests (TDD RED step for task 5.3).

use std::collections::BTreeMap;

use des_core::Simulation;
use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CombinerMode, DisassembleOutput, EdgeSpec, Expr, ModelIR,
    PortSpec, QueueDiscipline, ResourcePoolSpec, SplitterMode, Tick, TransitionPolicy, Value,
    SCHEMA_VERSION,
};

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
fn combiner_container_kitting_and_splitter_unpack_preserves_attributes() {
    let mut model = base_model("kit_and_unpack");
    let mut box_attrs = BTreeMap::new();
    box_attrs.insert("sku".to_string(), Expr::lit_str("BOLT-9"));
    let mut pallet_attrs = BTreeMap::new();
    pallet_attrs.insert("pallet_no".to_string(), Expr::lit_int(7));

    let mut recipe = BTreeMap::new();
    recipe.insert("in_pallet".to_string(), 1);
    recipe.insert("in_box".to_string(), 2);

    model.blocks = vec![
        BlockSpec {
            id: "src_pallet".into(),
            kind: BlockKind::Source {
                entity_type: "Pallet".into(),
                interarrival: Expr::lit_duration(100),
                max_entities: Some(1),
                initial_attrs: pallet_attrs,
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
            id: "src_box".into(),
            kind: BlockKind::Source {
                entity_type: "Box".into(),
                interarrival: Expr::lit_duration(10),
                max_entities: Some(2),
                initial_attrs: box_attrs,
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
            id: "kit".into(),
            kind: BlockKind::Combiner {
                mode: CombinerMode::Container,
                recipe,
            },
            ports: vec![
                PortSpec::input("in_pallet"),
                PortSpec::input("in_box"),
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
            id: "transit".into(),
            kind: BlockKind::Processor {
                capacity: 1,
                duration: Expr::lit_duration(50),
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
            id: "unpack".into(),
            kind: BlockKind::Splitter {
                mode: SplitterMode::Unpack,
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
    ];
    model.edges = vec![
        EdgeSpec {
            boundary_contract: None,
            from_block: "src_pallet".into(),
            from_port: "out".into(),
            to_block: "kit".into(),
            to_port: "in_pallet".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "src_box".into(),
            from_port: "out".into(),
            to_block: "kit".into(),
            to_port: "in_box".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "kit".into(),
            from_port: "out".into(),
            to_block: "transit".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "transit".into(),
            from_port: "out".into(),
            to_block: "unpack".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "unpack".into(),
            from_port: "out".into(),
            to_block: "sink".into(),
            to_port: "in".into(),
            active: true,
        },
    ];

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    sim.run_until(Tick(200));

    // 1 pallet + 2 boxes packed at t=10, transported 10..60, unpacked to 3 original entities at t=60.
    assert_eq!(sim.sink_count("sink"), Some(3));
    let items = sim.sink_entities("sink").unwrap();
    assert!(items.iter().any(|e| e.entity_type == "Pallet" && e.attrs.get("pallet_no") == Some(&Value::Int(7))));
    let boxes: Vec<_> = items
        .iter()
        .filter(|e| e.entity_type == "Box" && e.attrs.get("sku") == Some(&Value::Str("BOLT-9".into())))
        .collect();
    assert_eq!(boxes.len(), 2);
}

#[test]
fn combiner_transform_recipe_assembly_and_splitter_disassemble() {
    let mut model = base_model("transform_and_disassemble");
    let mut recipe = BTreeMap::new();
    recipe.insert("in_frame".into(), 1);
    recipe.insert("in_wheel".into(), 4);

    model.blocks = vec![
        BlockSpec {
            id: "frames".into(),
            kind: BlockKind::Source {
                entity_type: "Frame".into(),
                interarrival: Expr::lit_duration(10),
                max_entities: Some(1),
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
            id: "wheels".into(),
            kind: BlockKind::Source {
                entity_type: "Wheel".into(),
                interarrival: Expr::lit_duration(5),
                max_entities: Some(4),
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
            id: "asm".into(),
            kind: BlockKind::Combiner {
                mode: CombinerMode::Transform {
                    output_entity_type: "Car".into(),
                    merge_attrs: false,
                },
                recipe,
            },
            ports: vec![
                PortSpec::input("in_frame"),
                PortSpec::input("in_wheel"),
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
            id: "dis".into(),
            kind: BlockKind::Splitter {
                mode: SplitterMode::Disassemble {
                    outputs: vec![
                        DisassembleOutput {
                            port: "out_chassis".into(),
                            entity_type: "Chassis".into(),
                            count: 1,
                        },
                        DisassembleOutput {
                            port: "out_sub".into(),
                            entity_type: "SubPart".into(),
                            count: 2,
                        },
                    ],
                    preserve_attrs: false,
                },
            },
            ports: vec![
                PortSpec::input("in"),
                PortSpec::output("out_chassis"),
                PortSpec::output("out_sub"),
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
            id: "sink_c".into(),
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
            id: "sink_s".into(),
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
            from_block: "frames".into(),
            from_port: "out".into(),
            to_block: "asm".into(),
            to_port: "in_frame".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "wheels".into(),
            from_port: "out".into(),
            to_block: "asm".into(),
            to_port: "in_wheel".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "asm".into(),
            from_port: "out".into(),
            to_block: "dis".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "dis".into(),
            from_port: "out_chassis".into(),
            to_block: "sink_c".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "dis".into(),
            from_port: "out_sub".into(),
            to_block: "sink_s".into(),
            to_port: "in".into(),
            active: true,
        },
    ];

    let mut sim = Simulation::from_model(&model, 3).expect("valid");
    sim.run_until(Tick(100));

    assert_eq!(sim.sink_count("sink_c"), Some(1));
    assert_eq!(sim.sink_count("sink_s"), Some(2));
}

#[test]
fn multi_step_seize_holds_operator_across_two_processors_until_release() {
    let mut model = base_model("multi_step_seize");
    model.pools.push(ResourcePoolSpec {
        name: "operator".into(),
        capacity: 1,
        schedule: None,
        failures: vec![],
        transition_policy: TransitionPolicy::Drain,
    });
    model.blocks = vec![
        BlockSpec {
            id: "src".into(),
            kind: BlockKind::Source {
                entity_type: "Job".into(),
                interarrival: Expr::lit_duration(1),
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
            id: "q".into(),
            kind: BlockKind::Queue {
                capacity: Some(10),
                discipline: QueueDiscipline::Fifo,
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
            id: "sz".into(),
            kind: BlockKind::Seize {
                pool: "operator".into(),
                units: 1,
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
            id: "load".into(),
            kind: BlockKind::Processor {
                capacity: 2,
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
        BlockSpec {
            id: "inspect".into(),
            kind: BlockKind::Processor {
                capacity: 2,
                duration: Expr::lit_duration(30),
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
            id: "rel".into(),
            kind: BlockKind::Release {
                pool: "operator".into(),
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
    ];
    model.edges = vec![
        EdgeSpec {
            boundary_contract: None,
            from_block: "src".into(),
            from_port: "out".into(),
            to_block: "q".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "q".into(),
            from_port: "out".into(),
            to_block: "sz".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "sz".into(),
            from_port: "out".into(),
            to_block: "load".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "load".into(),
            from_port: "out".into(),
            to_block: "inspect".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "inspect".into(),
            from_port: "out".into(),
            to_block: "rel".into(),
            to_port: "in".into(),
            active: true,
        },
        EdgeSpec {
            boundary_contract: None,
            from_block: "rel".into(),
            from_port: "out".into(),
            to_block: "sink".into(),
            to_port: "in".into(),
            active: true,
        },
    ];

    let mut sim = Simulation::from_model(&model, 1).expect("valid");
    sim.run_until(Tick(25));
    // Job 0 holds operator across load (0..20) and inspect (20..50); Job 1 must still wait in q at t=25!
    assert_eq!(sim.pool_state("global::operator"), Some((0, 1, 1)));
    assert_eq!(sim.block_occupancy("q"), Some(1));

    sim.run_until(Tick(200));
    let exited = sim.sink_entities("sink").unwrap();
    assert_eq!(exited.len(), 2);
    assert_eq!(exited[0].exited_at, Tick(50));
    assert_eq!(exited[1].exited_at, Tick(100));
    assert_eq!(sim.pool_state("global::operator"), Some((1, 0, 1)));
}
