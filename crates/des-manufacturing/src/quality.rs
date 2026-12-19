//! Reusable `QualityGate` blueprint routing entities to `pass` or `rework` outputs.

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, ConditionalRoute, Effect, Expr,
    InterruptPolicy, PortMapping, PortSpec, QueueDiscipline, RoutingPolicy, Value,
};

use crate::workstation::edge;

/// Composition-only builder for a `QualityGate` [`CompositeBlueprint`] exposing `in`, `pass`, and `rework`.
#[derive(Clone, Debug)]
pub struct QualityGateBuilder {
    name: String,
    defect_prob: f64,
    inspection_duration: Expr,
    pass_capacity: Option<u32>,
    rework_capacity: Option<u32>,
    entity_type: Option<String>,
}

impl QualityGateBuilder {
    /// Creates a new `QualityGateBuilder` with `defect_prob` in `[0.0, 1.0]`.
    pub fn new(name: impl Into<String>, defect_prob: f64) -> Self {
        Self {
            name: name.into(),
            defect_prob,
            inspection_duration: Expr::Lit {
                value: Value::Duration(1),
            },
            pass_capacity: None,
            rework_capacity: None,
            entity_type: None,
        }
    }

    /// Sets the inspection processing duration expression.
    pub fn inspection_duration(mut self, duration: Expr) -> Self {
        self.inspection_duration = duration;
        self
    }

    /// Sets the pass output queue capacity (`None` for unbounded).
    pub fn pass_capacity(mut self, capacity: Option<u32>) -> Self {
        self.pass_capacity = capacity;
        self
    }

    /// Sets the rework output queue capacity (`None` for unbounded).
    pub fn rework_capacity(mut self, capacity: Option<u32>) -> Self {
        self.rework_capacity = capacity;
        self
    }

    /// Constrains all boundary and internal ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a deterministic [`CompositeBlueprint`].
    pub fn build(self) -> CompositeBlueprint {
        let make_in = |name: &str| {
            let mut p = PortSpec::input(name);
            if let Some(et) = &self.entity_type {
                p = p.with_entity_type(et.clone());
            }
            p
        };
        let make_out = |name: &str, required: bool| {
            let mut p = PortSpec::output(name).with_required(required);
            if let Some(et) = &self.entity_type {
                p = p.with_entity_type(et.clone());
            }
            p
        };

        let routing = RoutingPolicy::Conditional {
            routes: vec![ConditionalRoute {
                cond: Expr::Binary {
                    binary_op: BinaryOp::Eq,
                    left: Box::new(Expr::EntityAttr {
                        name: "is_defect".to_string(),
                    }),
                    right: Box::new(Expr::Lit {
                        value: Value::Bool(true),
                    }),
                },
                target_edge_index: 1,
            }],
            fallback: Some(0),
        };

        let insp_out = make_out("out", true).with_routing(routing);

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: Vec::new(),
            variables: Vec::new(),
            pools: Vec::new(),
            schedules: Vec::new(),
            blocks: vec![
                BlockSpec {
                    id: "insp".to_string(),
                    kind: BlockKind::Processor {
                        capacity: 1,
                        duration: self.inspection_duration,
                        schedule: None,
                        failures: Vec::new(),
                        interrupt_policy: InterruptPolicy::PauseAndResume,
                    },
                    ports: vec![make_in("in"), insp_out],
                    hooks: BlockHooks {
                        on_complete: vec![Effect::SetEntityAttr {
                            name: "is_defect".to_string(),
                            value: Expr::Bernoulli {
                                p: Box::new(Expr::Lit {
                                    value: Value::Float(self.defect_prob),
                                }),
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
                    id: "pass_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: self.pass_capacity,
                        discipline: QueueDiscipline::default(),
                        timeout: None,
                    },
                    ports: vec![make_in("in"), make_out("out", true)],
                    hooks: BlockHooks::default(),
                    enabled: true,
                    layout: None,
                    description: None,
                    domain: None,
                    reality_binding: None,
                    code_ref: None,
                },
                BlockSpec {
                    id: "rework_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: self.rework_capacity,
                        discipline: QueueDiscipline::default(),
                        timeout: None,
                    },
                    ports: vec![make_in("in"), make_out("out", false)],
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
                edge("insp", "out", "pass_q", "in"),
                edge("insp", "out", "rework_q", "in"),
            ],
            external_ports: vec![
                make_in("in"),
                make_out("pass", true),
                make_out("rework", false),
            ],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "insp".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![
                PortMapping {
                    external_port: "pass".to_string(),
                    internal_block: "pass_q".to_string(),
                    internal_port: "out".to_string(),
                },
                PortMapping {
                    external_port: "rework".to_string(),
                    internal_block: "rework_q".to_string(),
                    internal_port: "out".to_string(),
                },
            ],
        }
    }
}
