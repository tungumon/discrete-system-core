//! Asynchronous `MessageBrokerBuilder` with consumer concurrency, bounded retries, and Dead-Letter Queue (DLQ).

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, ConditionalRoute, Effect, Expr,
    InterruptPolicy, PortMapping, PortSpec, QueueDiscipline, RoutingPolicy, Value,
};

use crate::edge;

/// Kafka/SQS-style `MessageBroker` with consumer group, retry loop, and Dead-Letter Queue (`dlq` port).
#[derive(Clone, Debug)]
pub struct MessageBrokerBuilder {
    name: String,
    consumers: u32,
    process_latency: Expr,
    failure_prob: f64,
    max_retries: i64,
    queue_capacity: Option<u32>,
    message_timeout: Option<Expr>,
    entity_type: Option<String>,
}

impl MessageBrokerBuilder {
    /// Creates a `MessageBrokerBuilder` with `consumers` parallel workers and `process_latency`.
    pub fn new(name: impl Into<String>, consumers: u32, process_latency: Expr) -> Self {
        Self {
            name: name.into(),
            consumers: consumers.max(1),
            process_latency,
            failure_prob: 0.0,
            max_retries: 3,
            queue_capacity: None,
            message_timeout: None,
            entity_type: None,
        }
    }

    /// Sets per-attempt consumer failure probability in `[0.0, 1.0]` and `max_retries` before DLQ routing.
    pub fn retry_policy(mut self, failure_prob: f64, max_retries: i64) -> Self {
        self.failure_prob = failure_prob;
        self.max_retries = max_retries.max(0);
        self
    }

    /// Sets broker queue capacity (`None` for unbounded).
    pub fn queue_capacity(mut self, capacity: Option<u32>) -> Self {
        self.queue_capacity = capacity;
        self
    }

    /// Attaches a message visibility/TTL timeout on the broker queue (evicts to `timeout` port).
    pub fn message_timeout(mut self, timeout: Option<Expr>) -> Self {
        self.message_timeout = timeout;
        self
    }

    /// Constrains all ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a [`CompositeBlueprint`] exposing `in`, `out`, `dlq`, and optional `timeout`.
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

        let has_timeout = self.message_timeout.is_some();
        let mut q_ports = vec![make_in("in"), make_out("out", true)];
        if has_timeout {
            let mut tp = PortSpec::exception("timeout");
            if let Some(et) = &self.entity_type {
                tp = tp.with_entity_type(et.clone());
            }
            q_ports.push(tp);
        }

        // Edge 0: ack_q (success), Edge 1: retry -> topic_q, Edge 2: dlq_q
        let consumer_routing = RoutingPolicy::Conditional {
            routes: vec![
                ConditionalRoute {
                    cond: Expr::Binary {
                        binary_op: BinaryOp::Eq,
                        left: Box::new(Expr::EntityAttr {
                            name: "attempt_failed".to_string(),
                        }),
                        right: Box::new(Expr::Lit {
                            value: Value::Bool(false),
                        }),
                    },
                    target_edge_index: 0,
                },
                ConditionalRoute {
                    cond: Expr::Binary {
                        binary_op: BinaryOp::Le,
                        left: Box::new(Expr::EntityAttr {
                            name: "retries".to_string(),
                        }),
                        right: Box::new(Expr::Lit {
                            value: Value::Int(self.max_retries),
                        }),
                    },
                    target_edge_index: 1,
                },
            ],
            fallback: Some(2),
        };

        let mut external_ports = vec![
            make_in("in"),
            make_out("out", true),
            make_out("dlq", false),
        ];
        let mut output_mappings = vec![
            PortMapping {
                external_port: "out".to_string(),
                internal_block: "ack_q".to_string(),
                internal_port: "out".to_string(),
            },
            PortMapping {
                external_port: "dlq".to_string(),
                internal_block: "dlq_q".to_string(),
                internal_port: "out".to_string(),
            },
        ];
        if has_timeout {
            let mut tp = PortSpec::exception("timeout");
            if let Some(et) = &self.entity_type {
                tp = tp.with_entity_type(et.clone());
            }
            external_ports.push(tp);
            output_mappings.push(PortMapping {
                external_port: "timeout".to_string(),
                internal_block: "topic_q".to_string(),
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
            blocks: vec![
                BlockSpec {
                    id: "topic_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: self.queue_capacity,
                        discipline: QueueDiscipline::Fifo,
                        timeout: self.message_timeout,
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
                    id: "consumers".to_string(),
                    kind: BlockKind::Processor {
                        capacity: self.consumers,
                        duration: self.process_latency,
                        schedule: None,
                        failures: Vec::new(),
                        interrupt_policy: InterruptPolicy::PauseAndResume,
                    },
                    ports: vec![
                        make_in("in"),
                        make_out("out", true).with_routing(consumer_routing),
                    ],
                    hooks: BlockHooks {
                        on_complete: vec![
                            Effect::SetEntityAttr {
                                name: "attempt_failed".to_string(),
                                value: Expr::Bernoulli {
                                    p: Box::new(Expr::Lit {
                                        value: Value::Float(self.failure_prob),
                                    }),
                                },
                            },
                            Effect::Conditional {
                                cond: Expr::Binary {
                                    binary_op: BinaryOp::Eq,
                                    left: Box::new(Expr::EntityAttr {
                                        name: "attempt_failed".to_string(),
                                    }),
                                    right: Box::new(Expr::Lit {
                                        value: Value::Bool(true),
                                    }),
                                },
                                then_effects: vec![Effect::SetEntityAttr {
                                    name: "retries".to_string(),
                                    value: Expr::Binary {
                                        binary_op: BinaryOp::Add,
                                        left: Box::new(Expr::EntityAttr {
                                            name: "retries".to_string(),
                                        }),
                                        right: Box::new(Expr::Lit {
                                            value: Value::Int(1),
                                        }),
                                    },
                                }],
                                else_effects: vec![],
                            },
                        ],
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
                    id: "ack_q".to_string(),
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
                    id: "dlq_q".to_string(),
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
                edge("topic_q", "out", "consumers", "in"),
                edge("consumers", "out", "ack_q", "in"),
                edge("consumers", "out", "topic_q", "in"),
                edge("consumers", "out", "dlq_q", "in"),
            ],
            external_ports,
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "topic_q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}
