//! Ingress & traffic-control blueprints: `LoadBalancerBuilder`, `RateLimiterBuilder`, `CircuitBreakerBuilder`, `ApiGatewayBuilder`.

use std::collections::BTreeMap;

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CombinerMode, CompositeBlueprint,
    ConditionalRoute, DisassembleOutput, Effect, Expr, InterruptPolicy, PortMapping, PortSpec,
    QueueDiscipline, RoutingPolicy, SplitterMode, Value, ValueType, VarScope, VariableSpec,
};

use crate::edge;

/// Composition-only L4/L7 `LoadBalancer` routing requests across `N` backend service instances.
#[derive(Clone, Debug)]
pub struct LoadBalancerBuilder {
    name: String,
    backends: usize,
    backend_latency: Expr,
    backend_concurrency: u32,
    routing: RoutingPolicy,
    queue_capacity: Option<u32>,
    request_timeout: Option<Expr>,
    entity_type: Option<String>,
}

impl LoadBalancerBuilder {
    /// Creates a `LoadBalancerBuilder` fanning out across `backends` parallel instances.
    pub fn new(name: impl Into<String>, backends: usize, backend_latency: Expr) -> Self {
        Self {
            name: name.into(),
            backends: backends.max(1),
            backend_latency,
            backend_concurrency: 1,
            routing: RoutingPolicy::ShortestQueue,
            queue_capacity: None,
            request_timeout: None,
            entity_type: None,
        }
    }

    /// Sets per-backend concurrency capacity.
    pub fn backend_concurrency(mut self, concurrency: u32) -> Self {
        self.backend_concurrency = concurrency;
        self
    }

    /// Sets the load-balancing policy (`RoundRobin`, `ShortestQueue`, `Weighted`, `ByEntityAttr`, etc.).
    pub fn routing(mut self, routing: RoutingPolicy) -> Self {
        self.routing = routing;
        self
    }

    /// Sets the shared ingress queue capacity (`None` for unbounded).
    pub fn queue_capacity(mut self, capacity: Option<u32>) -> Self {
        self.queue_capacity = capacity;
        self
    }

    /// Attaches a zero-polling ingress queue timeout (evicts to `timeout` port).
    pub fn request_timeout(mut self, timeout: Option<Expr>) -> Self {
        self.request_timeout = timeout;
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

        let has_timeout = self.request_timeout.is_some();
        let mut lb_ports = vec![make_in("in"), make_out("out").with_routing(self.routing)];
        if has_timeout {
            let mut tp = PortSpec::exception("timeout");
            if let Some(et) = &self.entity_type {
                tp = tp.with_entity_type(et.clone());
            }
            lb_ports.push(tp);
        }

        let mut blocks = vec![
            BlockSpec {
                id: "lb_q".to_string(),
                kind: BlockKind::Queue {
                    capacity: self.queue_capacity,
                    discipline: QueueDiscipline::Fifo,
                    timeout: self.request_timeout,
                },
                ports: lb_ports,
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

        let mut edges = Vec::new();
        for idx in 0..self.backends {
            let bid = format!("backend_{idx}");
            blocks.push(BlockSpec {
                id: bid.clone(),
                kind: BlockKind::Processor {
                    capacity: self.backend_concurrency,
                    duration: self.backend_latency.clone(),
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
            edges.push(edge("lb_q", "out", &bid, "in"));
            edges.push(edge(&bid, "out", "merge_q", "in"));
        }

        let mut external_ports = vec![make_in("in"), make_out("out")];
        let mut output_mappings = vec![PortMapping {
            external_port: "out".to_string(),
            internal_block: "merge_q".to_string(),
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
                internal_block: "lb_q".to_string(),
                internal_port: "timeout".to_string(),
            });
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
            external_ports,
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "lb_q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}

/// Admission-control `RateLimiter` shedding requests when concurrency/backlog exceeds `max_in_flight`.
#[derive(Clone, Debug)]
pub struct RateLimiterBuilder {
    name: String,
    max_in_flight: u32,
    check_latency: Expr,
    entity_type: Option<String>,
}

impl RateLimiterBuilder {
    /// Creates a `RateLimiterBuilder` admitting up to `max_in_flight` concurrent requests and shedding excess to `rejected`.
    pub fn new(name: impl Into<String>, max_in_flight: u32) -> Self {
        Self {
            name: name.into(),
            max_in_flight: max_in_flight.max(1),
            check_latency: Expr::Lit {
                value: Value::Duration(1),
            },
            entity_type: None,
        }
    }

    /// Sets the admission check latency expression.
    pub fn check_latency(mut self, latency: Expr) -> Self {
        self.check_latency = latency;
        self
    }

    /// Constrains all ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a [`CompositeBlueprint`] exposing `in`, `accepted`, and `rejected` (HTTP 429).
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

        // Route to accepted_q (edge 0) if occupancy < max_in_flight, else rejected_q (edge 1).
        let routing = RoutingPolicy::Conditional {
            routes: vec![ConditionalRoute {
                cond: Expr::Binary {
                    binary_op: BinaryOp::Lt,
                    left: Box::new(Expr::BlockOccupancy {
                        block: "accepted_q".to_string(),
                    }),
                    right: Box::new(Expr::Lit {
                        value: Value::Int(i64::from(self.max_in_flight)),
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
                    id: "gate".to_string(),
                    kind: BlockKind::Processor {
                        capacity: self.max_in_flight,
                        duration: self.check_latency,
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
                    id: "accepted_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: Some(self.max_in_flight),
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
                    id: "rejected_q".to_string(),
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
                edge("gate", "out", "accepted_q", "in"),
                edge("gate", "out", "rejected_q", "in"),
            ],
            external_ports: vec![
                make_in("in"),
                make_out("accepted", true),
                make_out("rejected", false),
            ],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "gate".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![
                PortMapping {
                    external_port: "accepted".to_string(),
                    internal_block: "accepted_q".to_string(),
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

/// Composition-only `CircuitBreaker` fast-failing to `open_fallback` when consecutive failures reach `failure_threshold`.
#[derive(Clone, Debug)]
pub struct CircuitBreakerBuilder {
    name: String,
    failure_threshold: i64,
    entity_type: Option<String>,
}

impl CircuitBreakerBuilder {
    /// Creates a `CircuitBreakerBuilder` tripping open once `consecutive_failures >= failure_threshold`.
    pub fn new(name: impl Into<String>, failure_threshold: i64) -> Self {
        Self {
            name: name.into(),
            failure_threshold: failure_threshold.max(1),
            entity_type: None,
        }
    }

    /// Constrains all ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a [`CompositeBlueprint`] exposing `in`, `out`, and `open_fallback`.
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
                    binary_op: BinaryOp::Ge,
                    left: Box::new(Expr::Var {
                        scope: VarScope::Local,
                        name: "consecutive_failures".to_string(),
                    }),
                    right: Box::new(Expr::Lit {
                        value: Value::Int(self.failure_threshold),
                    }),
                },
                target_edge_index: 1,
            }],
            fallback: Some(0),
        };

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: Vec::new(),
            variables: vec![VariableSpec {
                name: "consecutive_failures".to_string(),
                var_type: ValueType::Int,
                initial: Value::Int(0),
            }],
            pools: Vec::new(),
            schedules: Vec::new(),
            blocks: vec![
                BlockSpec {
                    id: "router".to_string(),
                    kind: BlockKind::Queue {
                        capacity: None,
                        discipline: QueueDiscipline::Fifo,
                        timeout: None,
                    },
                    ports: vec![make_in("in"), make_out("out", true).with_routing(routing)],
                    hooks: BlockHooks {
                        on_enter: vec![Effect::Conditional {
                            cond: Expr::Binary {
                                binary_op: BinaryOp::Eq,
                                left: Box::new(Expr::EntityAttr {
                                    name: "trip_failure".to_string(),
                                }),
                                right: Box::new(Expr::Lit {
                                    value: Value::Bool(true),
                                }),
                            },
                            then_effects: vec![Effect::IncVar {
                                scope: VarScope::Local,
                                name: "consecutive_failures".to_string(),
                                delta: Expr::Lit {
                                    value: Value::Int(1),
                                },
                            }],
                            else_effects: vec![],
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
                    id: "closed_q".to_string(),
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
                    id: "fallback_q".to_string(),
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
                edge("router", "out", "closed_q", "in"),
                edge("router", "out", "fallback_q", "in"),
            ],
            external_ports: vec![
                make_in("in"),
                make_out("out", true),
                make_out("open_fallback", false),
            ],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "router".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![
                PortMapping {
                    external_port: "out".to_string(),
                    internal_block: "closed_q".to_string(),
                    internal_port: "out".to_string(),
                },
                PortMapping {
                    external_port: "open_fallback".to_string(),
                    internal_block: "fallback_q".to_string(),
                    internal_port: "out".to_string(),
                },
            ],
        }
    }
}

/// `ApiGatewayBuilder` supporting ingress queue timeouts and attribute-preserving Scatter-Gather RPC fan-out/join.
#[derive(Clone, Debug)]
pub struct ApiGatewayBuilder {
    name: String,
    gateway_latency: Expr,
    concurrency: u32,
    request_timeout: Option<Expr>,
    scatter_branches: Vec<String>,
    output_entity_type: String,
    entity_type: Option<String>,
}

impl ApiGatewayBuilder {
    /// Creates a new `ApiGatewayBuilder` with ingress overhead `gateway_latency`.
    pub fn new(name: impl Into<String>, gateway_latency: Expr) -> Self {
        Self {
            name: name.into(),
            gateway_latency,
            concurrency: 8,
            request_timeout: None,
            scatter_branches: Vec::new(),
            output_entity_type: "ApiResponse".to_string(),
            entity_type: None,
        }
    }

    /// Sets the gateway concurrency capacity.
    pub fn concurrency(mut self, concurrency: u32) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Attaches a zero-polling ingress queue timeout (evicts to `timeout` port).
    pub fn request_timeout(mut self, timeout: Option<Expr>) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Configures attribute-preserving scatter-gather fan-out/join across named downstream branches.
    ///
    /// For each branch `<bname>`, exposes output port `call_<bname>` and input port `resp_<bname>`,
    /// rejoining all branch responses into `out` with `merge_attrs = true`.
    pub fn scatter_gather(mut self, branches: Vec<String>, output_entity_type: impl Into<String>) -> Self {
        self.scatter_branches = branches;
        self.output_entity_type = output_entity_type.into();
        self
    }

    /// Constrains ingress/non-scatter ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a deterministic [`CompositeBlueprint`].
    pub fn build(self) -> CompositeBlueprint {
        let has_timeout = self.request_timeout.is_some();
        let mut q_ports = vec![PortSpec::input("in"), PortSpec::output("out")];
        if has_timeout {
            q_ports.push(PortSpec::exception("timeout"));
        }

        let mut blocks = vec![
            BlockSpec {
                id: "ingress_q".to_string(),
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
                id: "gw_proc".to_string(),
                kind: BlockKind::Processor {
                    capacity: self.concurrency,
                    duration: self.gateway_latency,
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
        ];

        let mut edges = vec![edge("ingress_q", "out", "gw_proc", "in")];
        let mut external_ports = vec![PortSpec::input("in")];
        let mut input_mappings = vec![PortMapping {
            external_port: "in".to_string(),
            internal_block: "ingress_q".to_string(),
            internal_port: "in".to_string(),
        }];
        let mut output_mappings = Vec::new();

        if self.scatter_branches.is_empty() {
            external_ports.push(PortSpec::output("out"));
            output_mappings.push(PortMapping {
                external_port: "out".to_string(),
                internal_block: "gw_proc".to_string(),
                internal_port: "out".to_string(),
            });
        } else {
            let mut split_ports = vec![PortSpec::input("in")];
            let mut split_outputs = Vec::new();
            let mut join_ports = Vec::new();
            let mut recipe = BTreeMap::new();

            for branch in &self.scatter_branches {
                let call_port = format!("call_{branch}");
                let resp_port = format!("resp_{branch}");
                split_ports.push(PortSpec::output(&call_port));
                split_outputs.push(DisassembleOutput {
                    port: call_port.clone(),
                    entity_type: self
                        .entity_type
                        .clone()
                        .unwrap_or_else(|| "RpcRequest".to_string()),
                    count: 1,
                });
                join_ports.push(PortSpec::input(&resp_port));
                recipe.insert(resp_port.clone(), 1);

                external_ports.push(PortSpec::output(&call_port));
                output_mappings.push(PortMapping {
                    external_port: call_port.clone(),
                    internal_block: "scatter".to_string(),
                    internal_port: call_port,
                });

                external_ports.push(PortSpec::input(&resp_port));
                input_mappings.push(PortMapping {
                    external_port: resp_port.clone(),
                    internal_block: "gather".to_string(),
                    internal_port: resp_port,
                });
            }
            join_ports.push(PortSpec::output("out"));
            external_ports.push(PortSpec::output("out"));
            output_mappings.push(PortMapping {
                external_port: "out".to_string(),
                internal_block: "gather".to_string(),
                internal_port: "out".to_string(),
            });

            blocks.push(BlockSpec {
                id: "scatter".to_string(),
                kind: BlockKind::Splitter {
                    mode: SplitterMode::Disassemble {
                        outputs: split_outputs,
                        preserve_attrs: true,
                    },
                },
                ports: split_ports,
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
            blocks.push(BlockSpec {
                id: "gather".to_string(),
                kind: BlockKind::Combiner {
                    mode: CombinerMode::Transform {
                        output_entity_type: self.output_entity_type,
                        merge_attrs: true,
                    },
                    recipe,
                },
                ports: join_ports,
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
            edges.push(edge("gw_proc", "out", "scatter", "in"));
        }

        if has_timeout {
            external_ports.push(PortSpec::exception("timeout"));
            output_mappings.push(PortMapping {
                external_port: "timeout".to_string(),
                internal_block: "ingress_q".to_string(),
                internal_port: "timeout".to_string(),
            });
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
            external_ports,
            input_mappings,
            output_mappings,
        }
    }
}
