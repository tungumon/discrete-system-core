//! Storage and caching blueprints: `CacheLayerBuilder`, `DatabaseBuilder`, `ReplicatedDatabaseBuilder`.

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, ConditionalRoute, Effect, Expr,
    FailureModelSpec, InterruptPolicy, PortMapping, PortSpec, QueueDiscipline, ResourcePoolSpec,
    RoutingPolicy, TransitionPolicy, Value,
};

use crate::edge;

/// Cache-aside (`Redis` / `CDN` / prefix cache) blueprint exposing `in`, `hit`, and `miss`.
#[derive(Clone, Debug)]
pub struct CacheLayerBuilder {
    name: String,
    hit_rate: f64,
    lookup_latency: Expr,
    concurrency: u32,
    entity_type: Option<String>,
}

impl CacheLayerBuilder {
    /// Creates a `CacheLayerBuilder` with `hit_rate` in `[0.0, 1.0]` and `lookup_latency`.
    pub fn new(name: impl Into<String>, hit_rate: f64, lookup_latency: Expr) -> Self {
        Self {
            name: name.into(),
            hit_rate,
            lookup_latency,
            concurrency: 16,
            entity_type: None,
        }
    }

    /// Sets lookup concurrency capacity.
    pub fn concurrency(mut self, concurrency: u32) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Constrains all ports to `entity_type`.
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
                        name: "cache_hit".to_string(),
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
                    id: "lookup".to_string(),
                    kind: BlockKind::Processor {
                        capacity: self.concurrency,
                        duration: self.lookup_latency,
                        schedule: None,
                        failures: Vec::new(),
                        interrupt_policy: InterruptPolicy::PauseAndResume,
                    },
                    ports: vec![make_in("in"), make_out("out", true).with_routing(routing)],
                    hooks: BlockHooks {
                        on_complete: vec![Effect::SetEntityAttr {
                            name: "cache_hit".to_string(),
                            value: Expr::Bernoulli {
                                p: Box::new(Expr::Lit {
                                    value: Value::Float(self.hit_rate),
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
                    id: "hit_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: None,
                        discipline: QueueDiscipline::Fifo,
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
                    id: "miss_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: None,
                        discipline: QueueDiscipline::Fifo,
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
                edge("lookup", "out", "hit_q", "in"),
                edge("lookup", "out", "miss_q", "in"),
            ],
            external_ports: vec![
                make_in("in"),
                make_out("hit", true),
                make_out("miss", false),
            ],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "lookup".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![
                PortMapping {
                    external_port: "hit".to_string(),
                    internal_block: "hit_q".to_string(),
                    internal_port: "out".to_string(),
                },
                PortMapping {
                    external_port: "miss".to_string(),
                    internal_block: "miss_q".to_string(),
                    internal_port: "out".to_string(),
                },
            ],
        }
    }
}

/// Database server blueprint with encapsulated connection-pool contention and optional query timeout.
#[derive(Clone, Debug)]
pub struct DatabaseBuilder {
    name: String,
    query_latency: Expr,
    max_connections: u32,
    io_concurrency: u32,
    request_timeout: Option<Expr>,
    failures: Vec<FailureModelSpec>,
    entity_type: Option<String>,
}

impl DatabaseBuilder {
    /// Creates a `DatabaseBuilder` with `max_connections` pool limit and `query_latency`.
    pub fn new(name: impl Into<String>, max_connections: u32, query_latency: Expr) -> Self {
        let cap = max_connections.max(1);
        Self {
            name: name.into(),
            query_latency,
            max_connections: cap,
            io_concurrency: cap,
            request_timeout: None,
            failures: Vec::new(),
            entity_type: None,
        }
    }

    /// Sets the I/O query concurrency capacity.
    pub fn io_concurrency(mut self, concurrency: u32) -> Self {
        self.io_concurrency = concurrency.max(1);
        self
    }

    /// Attaches a zero-polling connection wait queue timeout (evicts to `timeout` port).
    pub fn request_timeout(mut self, timeout: Option<Expr>) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Attaches failover/lock-stall failure models.
    pub fn failures(mut self, failures: Vec<FailureModelSpec>) -> Self {
        self.failures = failures;
        self
    }

    /// Constrains all ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a deterministic [`CompositeBlueprint`] with a private `db_conns` pool.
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

        let has_timeout = self.request_timeout.is_some();
        let mut q_ports = vec![make_in("in"), make_out("out")];
        if has_timeout {
            let mut tp = PortSpec::exception("timeout");
            if let Some(et) = &self.entity_type {
                tp = tp.with_entity_type(et.clone());
            }
            q_ports.push(tp);
        }

        let mut external_ports = vec![make_in("in"), make_out("out")];
        let mut output_mappings = vec![PortMapping {
            external_port: "out".to_string(),
            internal_block: "rel_conn".to_string(),
            internal_port: "out".to_string(),
        }];
        if has_timeout {
            let mut tp = PortSpec::exception("timeout");
            if let Some(et) = &self.entity_type {
                tp = tp.with_entity_type(et.clone());
            }
            external_ports.push(tp);
            output_mappings.push(PortMapping {
                external_port: "timeout".to_string(),
                internal_block: "conn_q".to_string(),
                internal_port: "timeout".to_string(),
            });
        }

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: Vec::new(),
            variables: Vec::new(),
            pools: vec![ResourcePoolSpec {
                name: "db_conns".to_string(),
                capacity: self.max_connections,
                schedule: None,
                failures: Vec::new(),
                transition_policy: TransitionPolicy::Drain,
            }],
            schedules: Vec::new(),
            blocks: vec![
                BlockSpec {
                    id: "conn_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: None,
                        discipline: QueueDiscipline::Fifo,
                        timeout: self.request_timeout,
                    },
                    ports: q_ports,
                    hooks: BlockHooks::default(),
                    enabled: true,
                    layout: None,
                    description: None,
                    domain: None,
                    reality_binding: None,
                    code_ref: None,
                },
                BlockSpec {
                    id: "seize_conn".to_string(),
                    kind: BlockKind::Seize {
                        pool: "db_conns".to_string(),
                        units: 1,
                        priority: 100,
                    },
                    ports: vec![make_in("in"), make_out("out")],
                    hooks: BlockHooks::default(),
                    enabled: true,
                    layout: None,
                    description: None,
                    domain: None,
                    reality_binding: None,
                    code_ref: None,
                },
                BlockSpec {
                    id: "db_io".to_string(),
                    kind: BlockKind::Processor {
                        capacity: self.io_concurrency,
                        duration: self.query_latency,
                        schedule: None,
                        failures: self.failures,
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
                },
                BlockSpec {
                    id: "rel_conn".to_string(),
                    kind: BlockKind::Release {
                        pool: "db_conns".to_string(),
                        units: 1,
                    },
                    ports: vec![make_in("in"), make_out("out")],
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
                edge("conn_q", "out", "seize_conn", "in"),
                edge("seize_conn", "out", "db_io", "in"),
                edge("db_io", "out", "rel_conn", "in"),
            ],
            external_ports,
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "conn_q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}

/// Primary + `R` Read-Replica database blueprint splitting writes (`entity.attr("is_write") == true`) from reads.
#[derive(Clone, Debug)]
pub struct ReplicatedDatabaseBuilder {
    name: String,
    replicas: usize,
    write_latency: Expr,
    read_latency: Expr,
    node_concurrency: u32,
    entity_type: Option<String>,
}

impl ReplicatedDatabaseBuilder {
    /// Creates a `ReplicatedDatabaseBuilder` with 1 primary and `replicas` read replicas.
    pub fn new(
        name: impl Into<String>,
        replicas: usize,
        write_latency: Expr,
        read_latency: Expr,
    ) -> Self {
        Self {
            name: name.into(),
            replicas: replicas.max(1),
            write_latency,
            read_latency,
            node_concurrency: 4,
            entity_type: None,
        }
    }

    /// Sets per-node query concurrency.
    pub fn node_concurrency(mut self, concurrency: u32) -> Self {
        self.node_concurrency = concurrency.max(1);
        self
    }

    /// Constrains all ports to `entity_type`.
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

        let rw_routing = RoutingPolicy::Conditional {
            routes: vec![ConditionalRoute {
                cond: Expr::Binary {
                    binary_op: BinaryOp::Eq,
                    left: Box::new(Expr::EntityAttr {
                        name: "is_write".to_string(),
                    }),
                    right: Box::new(Expr::Lit {
                        value: Value::Bool(true),
                    }),
                },
                target_edge_index: 0,
            }],
            fallback: Some(1),
        };

        let mut blocks = vec![
            BlockSpec {
                id: "rw_router".to_string(),
                kind: BlockKind::Queue {
                    capacity: None,
                    discipline: QueueDiscipline::Fifo,
                    timeout: None,
                },
                ports: vec![make_in("in"), make_out("out").with_routing(rw_routing)],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            },
            BlockSpec {
                id: "primary".to_string(),
                kind: BlockKind::Processor {
                    capacity: self.node_concurrency,
                    duration: self.write_latency,
                    schedule: None,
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
            },
            BlockSpec {
                id: "read_lb".to_string(),
                kind: BlockKind::Queue {
                    capacity: None,
                    discipline: QueueDiscipline::Fifo,
                    timeout: None,
                },
                ports: vec![
                    make_in("in"),
                    make_out("out").with_routing(RoutingPolicy::ShortestQueue),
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
                id: "merge_q".to_string(),
                kind: BlockKind::Queue {
                    capacity: None,
                    discipline: QueueDiscipline::Fifo,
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
            },
        ];

        let mut edges = vec![
            edge("rw_router", "out", "primary", "in"),
            edge("rw_router", "out", "read_lb", "in"),
            edge("primary", "out", "merge_q", "in"),
        ];

        for idx in 0..self.replicas {
            let rid = format!("replica_{idx}");
            blocks.push(BlockSpec {
                id: rid.clone(),
                kind: BlockKind::Processor {
                    capacity: self.node_concurrency,
                    duration: self.read_latency.clone(),
                    schedule: None,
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
            });
            edges.push(edge("read_lb", "out", &rid, "in"));
            edges.push(edge(&rid, "out", "merge_q", "in"));
        }

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: Vec::new(),
            variables: Vec::new(),
            pools: Vec::new(),
            schedules: Vec::new(),
            blocks,
            edges,
            external_ports: vec![make_in("in"), make_out("out")],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "rw_router".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![PortMapping {
                external_port: "out".to_string(),
                internal_block: "merge_q".to_string(),
                internal_port: "out".to_string(),
            }],
        }
    }
}
