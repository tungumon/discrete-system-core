//! Canonical composition-only general process and business workflow blueprints
//! (`HumanTask`, `ApprovalGate`, `BatchStep`, `PriorityTriage`).

#![deny(missing_docs)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CombinerMode, CompositeBlueprint, ConditionalRoute,
    EdgeSpec, Effect, Expr, InterruptPolicy, PortMapping, PortSpec, QueueDiscipline, RoutingPolicy,
    SplitterMode, Value,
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

/// Composition-only builder for a `HumanTask` [`CompositeBlueprint`]
/// (`Queue` -> optional `Seize(role_pool)` -> `Processor(duration)` -> optional `Release(role_pool)`).
#[derive(Clone, Debug)]
pub struct HumanTaskBuilder {
    name: String,
    duration: Expr,
    queue_capacity: Option<u32>,
    concurrency: u32,
    discipline: QueueDiscipline,
    role_pool: Option<String>,
    role_units: u32,
    schedule: Option<String>,
    entity_type: Option<String>,
}

impl HumanTaskBuilder {
    /// Creates a new `HumanTaskBuilder` with blueprint `name` and processing `duration`.
    pub fn new(name: impl Into<String>, duration: Expr) -> Self {
        Self {
            name: name.into(),
            duration,
            queue_capacity: None,
            concurrency: 1,
            discipline: QueueDiscipline::default(),
            role_pool: None,
            role_units: 1,
            schedule: None,
            entity_type: None,
        }
    }

    /// Sets the inbox queue capacity (`None` for unbounded).
    pub fn queue_capacity(mut self, capacity: Option<u32>) -> Self {
        self.queue_capacity = capacity;
        self
    }

    /// Sets the maximum parallel tasks this step can execute concurrently.
    pub fn concurrency(mut self, concurrency: u32) -> Self {
        self.concurrency = concurrency.max(1);
        self
    }

    /// Sets the inbox queue discipline (e.g. FIFO or priority).
    pub fn discipline(mut self, discipline: QueueDiscipline) -> Self {
        self.discipline = discipline;
        self
    }

    /// Binds this task to a shared role `ResourcePool` (imported from root).
    pub fn role_pool(mut self, pool: impl Into<String>, units: u32) -> Self {
        self.role_pool = Some(pool.into());
        self.role_units = units.max(1);
        self
    }

    /// Attaches a shift/business-hours availability schedule ID to the task processor.
    pub fn schedule(mut self, schedule: Option<String>) -> Self {
        self.schedule = schedule;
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
        let make_out = |name: &str| {
            let mut p = PortSpec::output(name);
            if let Some(et) = &self.entity_type {
                p = p.with_entity_type(et.clone());
            }
            p
        };

        let mut blocks = vec![BlockSpec {
            id: "inbox".to_string(),
            kind: BlockKind::Queue {
                capacity: self.queue_capacity,
                discipline: self.discipline,
                timeout: None,
            },
            ports: vec![make_in("in"), make_out("out")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        }];

        let mut edges = Vec::new();
        let mut pool_imports = BTreeSet::new();

        let proc_block = BlockSpec {
            id: "work".to_string(),
            kind: BlockKind::Processor {
                capacity: self.concurrency,
                duration: self.duration,
                schedule: self.schedule,
                failures: Vec::new(),
                interrupt_policy: InterruptPolicy::PauseAndResume,
            },
            ports: vec![make_in("in"), make_out("out")],
            hooks: BlockHooks::default(),
            enabled: true,
            layout: None,
            description: None,
            domain: None,
            reality_binding: None,
            code_ref: None,
        };

        let exit_block = if let Some(pool) = self.role_pool {
            pool_imports.insert(pool.clone());
            blocks.push(BlockSpec {
                id: "seize".to_string(),
                kind: BlockKind::Seize {
                    pool: pool.clone(),
                    units: self.role_units,
                    priority: 0,
                },
                ports: vec![make_in("in"), make_out("out")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
            blocks.push(proc_block);
            blocks.push(BlockSpec {
                id: "release".to_string(),
                kind: BlockKind::Release {
                    pool,
                    units: self.role_units,
                },
                ports: vec![make_in("in"), make_out("out")],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
            edges.push(edge("inbox", "out", "seize", "in"));
            edges.push(edge("seize", "out", "work", "in"));
            edges.push(edge("work", "out", "release", "in"));
            "release"
        } else {
            blocks.push(proc_block);
            edges.push(edge("inbox", "out", "work", "in"));
            "work"
        };

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: pool_imports.into_iter().collect(),
            variables: Vec::new(),
            pools: Vec::new(),
            schedules: Vec::new(),
            blocks,
            edges,
            external_ports: vec![make_in("in"), make_out("out")],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "inbox".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![PortMapping {
                external_port: "out".to_string(),
                internal_block: exit_block.to_string(),
                internal_port: "out".to_string(),
            }],
        }
    }
}

/// Composition-only builder for an `ApprovalGate` [`CompositeBlueprint`] exposing
/// `in`, `approved`, and optional `rejected` ports with configurable rejection probability
/// and optional shared reviewer pool.
#[derive(Clone, Debug)]
pub struct ApprovalGateBuilder {
    name: String,
    reject_prob: f64,
    review_duration: Expr,
    concurrency: u32,
    reviewer_pool: Option<String>,
    entity_type: Option<String>,
}

impl ApprovalGateBuilder {
    /// Creates a new `ApprovalGateBuilder` with `reject_prob` in `[0.0, 1.0]`.
    pub fn new(name: impl Into<String>, reject_prob: f64, review_duration: Expr) -> Self {
        Self {
            name: name.into(),
            reject_prob: reject_prob.clamp(0.0, 1.0),
            review_duration,
            concurrency: 1,
            reviewer_pool: None,
            entity_type: None,
        }
    }

    /// Sets concurrent review capacity.
    pub fn concurrency(mut self, concurrency: u32) -> Self {
        self.concurrency = concurrency.max(1);
        self
    }

    /// Binds review execution to a shared reviewer `ResourcePool` (imported from root).
    pub fn reviewer_pool(mut self, pool: impl Into<String>) -> Self {
        self.reviewer_pool = Some(pool.into());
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
                        name: "is_rejected".to_string(),
                    }),
                    right: Box::new(Expr::Lit {
                        value: Value::Bool(true),
                    }),
                },
                target_edge_index: 1,
            }],
            fallback: Some(0),
        };

        let mut blocks = vec![BlockSpec {
            id: "inbox".to_string(),
            kind: BlockKind::Queue {
                capacity: None,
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
        }];
        let mut edges = Vec::new();
        let mut pool_imports = Vec::new();

        let review_hooks = BlockHooks {
            on_complete: vec![Effect::SetEntityAttr {
                name: "is_rejected".to_string(),
                value: Expr::Bernoulli {
                    p: Box::new(Expr::Lit {
                        value: Value::Float(self.reject_prob),
                    }),
                },
            }],
            ..BlockHooks::default()
        };

        let router_block = if let Some(pool) = self.reviewer_pool {
            pool_imports.push(pool.clone());
            blocks.push(BlockSpec {
                id: "seize".to_string(),
                kind: BlockKind::Seize {
                    pool: pool.clone(),
                    units: 1,
                    priority: 0,
                },
                ports: vec![make_in("in"), make_out("out", true)],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
            blocks.push(BlockSpec {
                id: "review".to_string(),
                kind: BlockKind::Processor {
                    capacity: self.concurrency,
                    duration: self.review_duration,
                    schedule: None,
                    failures: Vec::new(),
                    interrupt_policy: InterruptPolicy::PauseAndResume,
                },
                ports: vec![make_in("in"), make_out("out", true)],
                hooks: review_hooks,
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
            blocks.push(BlockSpec {
                id: "release".to_string(),
                kind: BlockKind::Release { pool, units: 1 },
                ports: vec![make_in("in"), make_out("out", true).with_routing(routing)],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
            edges.push(edge("inbox", "out", "seize", "in"));
            edges.push(edge("seize", "out", "review", "in"));
            edges.push(edge("review", "out", "release", "in"));
            "release"
        } else {
            blocks.push(BlockSpec {
                id: "review".to_string(),
                kind: BlockKind::Processor {
                    capacity: self.concurrency,
                    duration: self.review_duration,
                    schedule: None,
                    failures: Vec::new(),
                    interrupt_policy: InterruptPolicy::PauseAndResume,
                },
                ports: vec![make_in("in"), make_out("out", true).with_routing(routing)],
                hooks: review_hooks,
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
            edges.push(edge("inbox", "out", "review", "in"));
            "review"
        };

        blocks.push(BlockSpec {
            id: "approved_q".to_string(),
            kind: BlockKind::Queue {
                capacity: None,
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
        });
        blocks.push(BlockSpec {
            id: "rejected_q".to_string(),
            kind: BlockKind::Queue {
                capacity: None,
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
        });

        edges.push(edge(router_block, "out", "approved_q", "in"));
        edges.push(edge(router_block, "out", "rejected_q", "in"));

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports,
            variables: Vec::new(),
            pools: Vec::new(),
            schedules: Vec::new(),
            blocks,
            edges,
            external_ports: vec![
                make_in("in"),
                make_out("approved", true),
                make_out("rejected", false),
            ],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "inbox".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![
                PortMapping {
                    external_port: "approved".to_string(),
                    internal_block: "approved_q".to_string(),
                    internal_port: "out".to_string(),
                },
                PortMapping {
                    external_port: "rejected".to_string(),
                    internal_block: "rejected_q".to_string(),
                    internal_port: "out".to_string(),
                },
            ],
        }
    }
}

/// Composition-only builder for a `BatchStep` [`CompositeBlueprint`]
/// (`Combiner(batch_size)` -> `Processor(duration)` -> `Splitter(Unpack)`).
#[derive(Clone, Debug)]
pub struct BatchStepBuilder {
    name: String,
    batch_size: u32,
    duration: Expr,
    concurrency: u32,
}

impl BatchStepBuilder {
    /// Creates a new `BatchStepBuilder` accumulating `batch_size` items per batch.
    pub fn new(name: impl Into<String>, batch_size: u32, duration: Expr) -> Self {
        Self {
            name: name.into(),
            batch_size: batch_size.max(1),
            duration,
            concurrency: 1,
        }
    }

    /// Sets how many batches can be processed concurrently.
    pub fn concurrency(mut self, concurrency: u32) -> Self {
        self.concurrency = concurrency.max(1);
        self
    }

    /// Compiles this builder into a deterministic [`CompositeBlueprint`].
    pub fn build(self) -> CompositeBlueprint {
        let mut recipe = BTreeMap::new();
        recipe.insert("in".to_string(), self.batch_size);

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
                    id: "batch".to_string(),
                    kind: BlockKind::Combiner {
                        mode: CombinerMode::Container,
                        recipe,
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
                    id: "proc".to_string(),
                    kind: BlockKind::Processor {
                        capacity: self.concurrency,
                        duration: self.duration,
                        schedule: None,
                        failures: Vec::new(),
                        interrupt_policy: InterruptPolicy::PauseAndResume,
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
                    id: "unpack".to_string(),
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
            ],
            edges: vec![
                edge("batch", "out", "proc", "in"),
                edge("proc", "out", "unpack", "in"),
            ],
            external_ports: vec![PortSpec::input("in"), PortSpec::output("out")],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "batch".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![PortMapping {
                external_port: "out".to_string(),
                internal_block: "unpack".to_string(),
                internal_port: "out".to_string(),
            }],
        }
    }
}

/// Composition-only builder for a `PriorityTriage` [`CompositeBlueprint`]
/// routing items where boolean entity attribute `urgent_attr` is `true` to `expedite`
/// and all other items to `standard`.
#[derive(Clone, Debug)]
pub struct PriorityTriageBuilder {
    name: String,
    triage_duration: Expr,
    urgent_attr: String,
    entity_type: Option<String>,
}

impl PriorityTriageBuilder {
    /// Creates a new `PriorityTriageBuilder` checking `urgent_attr` (default `"urgent"`).
    pub fn new(name: impl Into<String>, triage_duration: Expr) -> Self {
        Self {
            name: name.into(),
            triage_duration,
            urgent_attr: "urgent".to_string(),
            entity_type: None,
        }
    }

    /// Sets the boolean entity attribute inspected to route to `expedite`.
    pub fn urgent_attr(mut self, attr: impl Into<String>) -> Self {
        self.urgent_attr = attr.into();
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
                        name: self.urgent_attr,
                    }),
                    right: Box::new(Expr::Lit {
                        value: Value::Bool(true),
                    }),
                },
                target_edge_index: 0,
            }],
            fallback: Some(1),
        };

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
                    id: "triage".to_string(),
                    kind: BlockKind::Processor {
                        capacity: 1,
                        duration: self.triage_duration,
                        schedule: None,
                        failures: Vec::new(),
                        interrupt_policy: InterruptPolicy::PauseAndResume,
                    },
                    ports: vec![make_in("in"), make_out("out", true).with_routing(routing)],
                    hooks: BlockHooks::default(),
                    enabled: true,
                    layout: None,
                    description: None,
                    domain: None,
                    reality_binding: None,
                    code_ref: None,
                },
                BlockSpec {
                    id: "expedite_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: None,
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
                    id: "standard_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: None,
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
            ],
            edges: vec![
                edge("triage", "out", "expedite_q", "in"),
                edge("triage", "out", "standard_q", "in"),
            ],
            external_ports: vec![
                make_in("in"),
                make_out("expedite", true),
                make_out("standard", true),
            ],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "triage".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![
                PortMapping {
                    external_port: "expedite".to_string(),
                    internal_block: "expedite_q".to_string(),
                    internal_port: "out".to_string(),
                },
                PortMapping {
                    external_port: "standard".to_string(),
                    internal_block: "standard_q".to_string(),
                    internal_port: "out".to_string(),
                },
            ],
        }
    }
}
