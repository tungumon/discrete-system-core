//! GPU Cluster and Two-Phase LLM Inference Serving blueprints (`GpuClusterBuilder`, `LlmInferenceEngineBuilder`).

use std::collections::BTreeSet;

use des_ir::{
    BinaryOp, BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, ConditionalRoute, Effect, Expr,
    FailureModelSpec, InterruptPolicy, PortMapping, PortSpec, QueueDiscipline, ResourcePoolSpec,
    RoutingPolicy, TransitionPolicy, Value,
};

use crate::edge;

/// Builder for a multi-GPU serving cluster pairing GPU compute & KV-cache `ResourcePool`s with replica routing.
#[derive(Clone, Debug)]
pub struct GpuClusterBuilder {
    name: String,
    gpu_replicas: usize,
    kv_cache_slots: u32,
    replica_concurrency: u32,
    inference_latency: Expr,
    routing: RoutingPolicy,
    request_timeout: Option<Expr>,
    failures: Vec<FailureModelSpec>,
    entity_type: Option<String>,
}

impl GpuClusterBuilder {
    /// Creates a `GpuClusterBuilder` with `gpu_replicas` GPU worker nodes and `kv_cache_slots` total KV-cache slots.
    pub fn new(
        name: impl Into<String>,
        gpu_replicas: usize,
        kv_cache_slots: u32,
        inference_latency: Expr,
    ) -> Self {
        Self {
            name: name.into(),
            gpu_replicas: gpu_replicas.max(1),
            kv_cache_slots: kv_cache_slots.max(1),
            replica_concurrency: 4,
            inference_latency,
            routing: RoutingPolicy::ShortestQueue,
            request_timeout: None,
            failures: Vec::new(),
            entity_type: None,
        }
    }

    /// Sets per-GPU continuous-batching concurrency capacity.
    pub fn replica_concurrency(mut self, concurrency: u32) -> Self {
        self.replica_concurrency = concurrency.max(1);
        self
    }

    /// Sets the GPU router policy (default `ShortestQueue`).
    pub fn routing(mut self, routing: RoutingPolicy) -> Self {
        self.routing = routing;
        self
    }

    /// Attaches a zero-polling ingress request timeout (evicts to `timeout` port).
    pub fn request_timeout(mut self, timeout: Option<Expr>) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Attaches GPU OOM/thermal/XID failure models to each GPU replica.
    pub fn failures(mut self, failures: Vec<FailureModelSpec>) -> Self {
        self.failures = failures;
        self
    }

    /// Constrains all ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a [`CompositeBlueprint`] with encapsulated `kv_cache` pool and `N` GPU replicas.
    pub fn build(self) -> CompositeBlueprint {
        let mut pool_imports: BTreeSet<String> = BTreeSet::new();
        for fm in &self.failures {
            if let Some(mp) = &fm.maintenance_pool {
                pool_imports.insert(mp.clone());
            }
        }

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
        let mut q_ports = vec![make_in("in"), make_out("out").with_routing(self.routing)];
        if has_timeout {
            let mut tp = PortSpec::exception("timeout");
            if let Some(et) = &self.entity_type {
                tp = tp.with_entity_type(et.clone());
            }
            q_ports.push(tp);
        }

        let mut blocks = vec![
            BlockSpec {
                id: "dispatch_q".to_string(),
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
        for idx in 0..self.gpu_replicas {
            let seize_id = format!("gpu_{idx}_seize_kv");
            let proc_id = format!("gpu_{idx}");
            let rel_id = format!("gpu_{idx}_rel_kv");
            blocks.push(BlockSpec {
                id: seize_id.clone(),
                kind: BlockKind::Seize {
                    pool: "kv_cache".to_string(),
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
            });
            blocks.push(BlockSpec {
                id: proc_id.clone(),
                kind: BlockKind::Processor {
                    capacity: self.replica_concurrency,
                    duration: self.inference_latency.clone(),
                    schedule: None,
                    failures: self.failures.clone(),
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
            blocks.push(BlockSpec {
                id: rel_id.clone(),
                kind: BlockKind::Release {
                    pool: "kv_cache".to_string(),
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
            });
            edges.push(edge("dispatch_q", "out", &seize_id, "in"));
            edges.push(edge(&seize_id, "out", &proc_id, "in"));
            edges.push(edge(&proc_id, "out", &rel_id, "in"));
            edges.push(edge(&rel_id, "out", "merge_q", "in"));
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
                internal_block: "dispatch_q".to_string(),
                internal_port: "timeout".to_string(),
            });
        }

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: pool_imports.into_iter().collect(),
            variables: Vec::new(),
            pools: vec![ResourcePoolSpec {
                name: "kv_cache".to_string(),
                capacity: self.kv_cache_slots,
                schedule: None,
                failures: Vec::new(),
                transition_policy: TransitionPolicy::Drain,
            }],
            schedules: Vec::new(),
            blocks,
            edges,
            external_ports,
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "dispatch_q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}

/// Two-phase LLM inference engine blueprint:
/// `ingress_q(timeout?) -> [optional prefix_cache] -> seize_kv -> prefill (TTFT) -> decode (TPOT / continuous batching) -> release_kv -> out`.
///
/// Separate `prefill` and `decode` `Processor` blocks provide independent TTFT and Decode KPIs.
#[derive(Clone, Debug)]
pub struct LlmInferenceEngineBuilder {
    name: String,
    prefill_duration: Expr,
    decode_duration: Expr,
    kv_cache_slots: u32,
    prefill_concurrency: u32,
    max_batch_size: u32,
    prefix_cache_hit_rate: Option<f64>,
    request_timeout: Option<Expr>,
    failures: Vec<FailureModelSpec>,
    entity_type: Option<String>,
}

impl LlmInferenceEngineBuilder {
    /// Creates a two-phase `LlmInferenceEngineBuilder` with compiled `prefill_duration` (TTFT) and `decode_duration` (TPOT) `Expr`s.
    pub fn new(
        name: impl Into<String>,
        prefill_duration: Expr,
        decode_duration: Expr,
        kv_cache_slots: u32,
    ) -> Self {
        Self {
            name: name.into(),
            prefill_duration,
            decode_duration,
            kv_cache_slots: kv_cache_slots.max(1),
            prefill_concurrency: 1,
            max_batch_size: 8,
            prefix_cache_hit_rate: None,
            request_timeout: None,
            failures: Vec::new(),
            entity_type: None,
        }
    }

    /// Sets prefill phase concurrency (typically `1` for compute-saturated prefill).
    pub fn prefill_concurrency(mut self, concurrency: u32) -> Self {
        self.prefill_concurrency = concurrency.max(1);
        self
    }

    /// Sets decode phase continuous-batching concurrency (`max_batch_size`).
    pub fn max_batch_size(mut self, batch_size: u32) -> Self {
        self.max_batch_size = batch_size.max(1);
        self
    }

    /// Enables an inline prefix / KV-cache check; prefix hits bypass `prefill` straight into `decode`.
    pub fn prefix_cache_hit_rate(mut self, hit_rate: Option<f64>) -> Self {
        self.prefix_cache_hit_rate = hit_rate;
        self
    }

    /// Attaches a zero-polling ingress queue timeout (evicts saturated requests to `timeout` port).
    pub fn request_timeout(mut self, timeout: Option<Expr>) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Attaches GPU OOM/thermal failure models to the decode/prefill engine.
    pub fn failures(mut self, failures: Vec<FailureModelSpec>) -> Self {
        self.failures = failures;
        self
    }

    /// Constrains all ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a deterministic [`CompositeBlueprint`].
    pub fn build(self) -> CompositeBlueprint {
        let mut pool_imports: BTreeSet<String> = BTreeSet::new();
        for fm in &self.failures {
            if let Some(mp) = &fm.maintenance_pool {
                pool_imports.insert(mp.clone());
            }
        }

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
                id: "seize_kv".to_string(),
                kind: BlockKind::Seize {
                    pool: "kv_cache".to_string(),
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
                id: "prefill".to_string(),
                kind: BlockKind::Processor {
                    capacity: self.prefill_concurrency,
                    duration: self.prefill_duration,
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
                id: "decode".to_string(),
                kind: BlockKind::Processor {
                    capacity: self.max_batch_size,
                    duration: self.decode_duration,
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
                id: "release_kv".to_string(),
                kind: BlockKind::Release {
                    pool: "kv_cache".to_string(),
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
        ];

        let mut edges = vec![
            edge("ingress_q", "out", "seize_kv", "in"),
            edge("prefill", "out", "decode", "in"),
            edge("decode", "out", "release_kv", "in"),
        ];

        if let Some(hit_rate) = self.prefix_cache_hit_rate {
            // Route prefix_hit == true -> edge 0 (decode), else edge 1 (prefill).
            let cache_routing = RoutingPolicy::Conditional {
                routes: vec![ConditionalRoute {
                    cond: Expr::Binary {
                        binary_op: BinaryOp::Eq,
                        left: Box::new(Expr::EntityAttr {
                            name: "prefix_hit".to_string(),
                        }),
                        right: Box::new(Expr::Lit {
                            value: Value::Bool(true),
                        }),
                    },
                    target_edge_index: 0,
                }],
                fallback: Some(1),
            };
            blocks.push(BlockSpec {
                id: "prefix_cache".to_string(),
                kind: BlockKind::Queue {
                    capacity: None,
                    discipline: QueueDiscipline::Fifo,
                    timeout: None,
                },
                ports: vec![make_in("in"), make_out("out").with_routing(cache_routing)],
                hooks: BlockHooks {
                    on_enter: vec![Effect::SetEntityAttr {
                        name: "prefix_hit".to_string(),
                        value: Expr::Bernoulli {
                            p: Box::new(Expr::Lit {
                                value: Value::Float(hit_rate),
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
            });
            edges.push(edge("seize_kv", "out", "prefix_cache", "in"));
            edges.push(edge("prefix_cache", "out", "decode", "in"));
            edges.push(edge("prefix_cache", "out", "prefill", "in"));
        } else {
            edges.push(edge("seize_kv", "out", "prefill", "in"));
        }

        let mut external_ports = vec![make_in("in"), make_out("out")];
        let mut output_mappings = vec![PortMapping {
            external_port: "out".to_string(),
            internal_block: "release_kv".to_string(),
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
                internal_block: "ingress_q".to_string(),
                internal_port: "timeout".to_string(),
            });
        }

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: pool_imports.into_iter().collect(),
            variables: Vec::new(),
            pools: vec![ResourcePoolSpec {
                name: "kv_cache".to_string(),
                capacity: self.kv_cache_slots,
                schedule: None,
                failures: Vec::new(),
                transition_policy: TransitionPolicy::Drain,
            }],
            schedules: Vec::new(),
            blocks,
            edges,
            external_ports,
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "ingress_q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}
