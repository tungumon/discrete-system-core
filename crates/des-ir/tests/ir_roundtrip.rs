//! Round-trip serialization tests for ModelIR (TDD RED step for task 2.1).

use std::collections::BTreeMap;

use des_ir::{
    BlockHooks, BlockId, BlockKind, BlockSpec, CalendarAnchor, CombinerMode, CompositeBlueprint,
    DisassembleOutput, EdgeId, EdgeSpec, EntityId, EntitySchema, Expr, FailureModelSpec,
    FailureTrigger, InterruptPolicy, LayoutHint, ModelIR, ModuleId, PoolId, PortDirection, PortId,
    PortMapping, PortSpec, QueueDiscipline, ResourcePoolSpec, RoutingPolicy, RuntimeCommandSpec,
    ScheduleId, ScheduleRule, ScheduleSpec, ScheduledCommandSpec, SplitterMode, Tick, TickUnit,
    TransitionPolicy, Value, ValueType, VarId, VariableSpec, Weekday, SCHEMA_VERSION,
};

#[test]
fn opaque_ids_round_trip_and_order() {
    assert!(Tick(5) < Tick(10));
    assert_eq!(BlockId(1), BlockId(1));
    assert_ne!(PortId(0), PortId(1));
    let _ = (EdgeId(0), VarId(0), PoolId(0), ScheduleId(0), ModuleId(0), EntityId(42));
}

#[test]
fn full_model_ir_json_round_trip_is_deterministic() {
    let mut part_attrs = BTreeMap::new();
    part_attrs.insert("complexity".to_string(), ValueType::Int);
    part_attrs.insert("priority".to_string(), ValueType::Int);

    let mut entity_schemas = BTreeMap::new();
    entity_schemas.insert(
        "Part".to_string(),
        EntitySchema {
            name: "Part".to_string(),
            attributes: part_attrs,
        },
    );

    let shift = ScheduleSpec {
        id: "day_shift".to_string(),
        default_available: false,
        rules: vec![
            ScheduleRule::WeeklyShift {
                days: vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri],
                start_minute: 9 * 60,
                end_minute: 17 * 60,
                capacity: Some(3),
            },
            ScheduleRule::WeeklyBreak {
                days: vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri],
                start_minute: 12 * 60,
                end_minute: 12 * 60 + 30,
            },
            ScheduleRule::BlackoutDate {
                date: "2026-01-09".to_string(),
            },
            ScheduleRule::PeriodicInterval {
                active_ticks: 1000,
                off_ticks: 200,
                offset_ticks: 0,
            },
        ],
    };

    let failure = FailureModelSpec {
        id: "spindle_wear".to_string(),
        trigger: FailureTrigger::BusyTime {
            mtbf: Expr::lit_duration(10_000),
        },
        mttr: Expr::lit_duration(500),
        maintenance_pool: Some("techs".to_string()),
        maintenance_units: 1,
    };

    let mut recipe = BTreeMap::new();
    recipe.insert("in_frame".to_string(), 1);
    recipe.insert("in_wheel".to_string(), 4);

    let cell_bp = CompositeBlueprint {
        name: "Cell".to_string(),
        domain: None,
        global_imports: vec!["emergency_stop".to_string()],
        pool_imports: vec!["techs".to_string()],
        variables: vec![VariableSpec {
            name: "wip".to_string(),
            var_type: ValueType::Int,
            initial: Value::Int(0),
        }],
        pools: vec![ResourcePoolSpec {
            name: "cell_ops".to_string(),
            capacity: 2,
            schedule: Some("day_shift".to_string()),
            failures: vec![],
            transition_policy: TransitionPolicy::Drain,
        }],
        schedules: vec![],
        blocks: vec![
            BlockSpec {
                id: "q".to_string(),
                kind: BlockKind::Queue {
                    capacity: Some(10),
                    discipline: QueueDiscipline::Fifo,
                    timeout: None,
                },
                ports: vec![
                    PortSpec::input("in"),
                    PortSpec::output("out").with_routing(RoutingPolicy::FirstAvailable),
                ],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: Some(LayoutHint { x: 10.0, y: 20.0 }),
                description: Some("Input queue".to_string()),
                domain: None,
                reality_binding: None,
                code_ref: Some(des_ir::CodeRef {
                    file: Some("src/auth/login.ts".to_string()),
                    symbol: Some("enqueueLogin".to_string()),
                    route_or_event: Some("POST /api/login".to_string()),
                    notes: None,
                }),
            },
            BlockSpec {
                id: "p".to_string(),
                kind: BlockKind::Processor {
                    capacity: 1,
                    duration: Expr::lit_duration(50),
                    schedule: Some("day_shift".to_string()),
                    failures: vec![failure],
                    interrupt_policy: InterruptPolicy::PauseAndResume,
                },
                ports: vec![
                    PortSpec::input("in"),
                    PortSpec::output("out"),
                    PortSpec::exception("exception"),
                ],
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
            from_block: "q".to_string(),
            from_port: "out".to_string(),
            to_block: "p".to_string(),
            to_port: "in".to_string(),
            active: true,
        }],
        external_ports: vec![PortSpec::input("in"), PortSpec::output("out")],
        input_mappings: vec![PortMapping {
            external_port: "in".to_string(),
            internal_block: "q".to_string(),
            internal_port: "in".to_string(),
        }],
        output_mappings: vec![PortMapping {
            external_port: "out".to_string(),
            internal_block: "p".to_string(),
            internal_port: "out".to_string(),
        }],
    };

    let mut blueprints = BTreeMap::new();
    blueprints.insert("Cell".to_string(), cell_bp);

    let model = ModelIR {
        schema_version: SCHEMA_VERSION.to_string(),
        name: "roundtrip_demo".to_string(),
        calendar_anchor: Some(CalendarAnchor {
            start_utc: "2026-01-05T08:00:00Z".to_string(),
            tick_unit: TickUnit::Millisecond,
        }),
        entity_schemas,
        variables: vec![VariableSpec {
            name: "emergency_stop".to_string(),
            var_type: ValueType::Bool,
            initial: Value::Bool(false),
        }],
        pools: vec![ResourcePoolSpec {
            name: "techs".to_string(),
            capacity: 2,
            schedule: None,
            failures: vec![],
            transition_policy: TransitionPolicy::Drain,
        }],
        schedules: vec![shift],
        blueprints,
        blocks: vec![
            BlockSpec {
                id: "src".to_string(),
                kind: BlockKind::Source {
                    entity_type: "Part".to_string(),
                    interarrival: Expr::lit_duration(100),
                    max_entities: Some(10),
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
                id: "cell_1".to_string(),
                kind: BlockKind::Composite {
                    blueprint: "Cell".to_string(),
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
                id: "comb".to_string(),
                kind: BlockKind::Combiner {
                    mode: CombinerMode::Transform {
                        output_entity_type: "Assembly".to_string(),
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
                id: "split".to_string(),
                kind: BlockKind::Splitter {
                    mode: SplitterMode::Disassemble {
                        outputs: vec![DisassembleOutput {
                            port: "out_a".to_string(),
                            entity_type: "Part".to_string(),
                            count: 2,
                        }],
                        preserve_attrs: false,
                    },
                },
                ports: vec![PortSpec::input("in"), PortSpec::output("out_a")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "seize".to_string(),
                kind: BlockKind::Seize {
                    pool: "techs".to_string(),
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
                id: "rel".to_string(),
                kind: BlockKind::Release {
                    pool: "techs".to_string(),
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
        edges: vec![EdgeSpec {
            boundary_contract: None,
            from_block: "src".to_string(),
            from_port: "out".to_string(),
            to_block: "cell_1".to_string(),
            to_port: "in".to_string(),
            active: true,
        }],
        dependencies: Vec::new(),
        signal_contracts: Default::default(),
        scheduled_commands: vec![ScheduledCommandSpec {
            at_tick: 500,
            command: RuntimeCommandSpec::SetCapacity {
                target: "techs".to_string(),
                is_pool: true,
                capacity: 1,
                transition_policy: TransitionPolicy::Drain,
            },
        }],
    };

    let json1 = serde_json::to_string_pretty(&model).expect("serialize");
    let decoded: ModelIR = serde_json::from_str(&json1).expect("deserialize");
    let json2 = serde_json::to_string_pretty(&decoded).expect("re-serialize");

    assert_eq!(json1, json2);
    assert_eq!(decoded, model);
    assert_eq!(decoded.blocks[1].ports[0].direction, PortDirection::Input);
}
