//! Micro-batching `StreamProcessorBuilder` for Kafka/Flink/Spark-Streaming pipelines.

use std::collections::BTreeMap;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CombinerMode, CompositeBlueprint, Expr, InterruptPolicy,
    PortMapping, PortSpec, QueueDiscipline, SplitterMode,
};

use crate::edge;

/// Micro-batching `StreamProcessor` composing `Queue(timeout?) -> Combiner(Container, batch_size) -> Processor -> Splitter(Unpack)`.
///
/// Preserves every event's original attributes losslessly through container micro-batching.
#[derive(Clone, Debug)]
pub struct StreamProcessorBuilder {
    name: String,
    batch_size: u32,
    batch_latency: Expr,
    concurrency: u32,
    queue_capacity: Option<u32>,
    event_timeout: Option<Expr>,
    entity_type: Option<String>,
}

impl StreamProcessorBuilder {
    /// Creates a `StreamProcessorBuilder` grouping `batch_size` events per compute micro-batch.
    pub fn new(name: impl Into<String>, batch_size: u32, batch_latency: Expr) -> Self {
        Self {
            name: name.into(),
            batch_size: batch_size.max(1),
            batch_latency,
            concurrency: 1,
            queue_capacity: None,
            event_timeout: None,
            entity_type: None,
        }
    }

    /// Sets the number of concurrent stream partitions / micro-batch workers.
    pub fn concurrency(mut self, concurrency: u32) -> Self {
        self.concurrency = concurrency.max(1);
        self
    }

    /// Sets the ingestion buffer capacity (`None` for unbounded).
    pub fn queue_capacity(mut self, capacity: Option<u32>) -> Self {
        self.queue_capacity = capacity;
        self
    }

    /// Attaches a zero-polling ingestion deadline timeout (evicts stale events to `timeout` port).
    pub fn event_timeout(mut self, timeout: Option<Expr>) -> Self {
        self.event_timeout = timeout;
        self
    }

    /// Constrains ingress/egress ports to `entity_type`.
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

        let has_timeout = self.event_timeout.is_some();
        let mut q_ports = vec![make_in("in"), make_out("out")];
        if has_timeout {
            let mut tp = PortSpec::exception("timeout");
            if let Some(et) = &self.entity_type {
                tp = tp.with_entity_type(et.clone());
            }
            q_ports.push(tp);
        }

        let mut recipe = BTreeMap::new();
        recipe.insert("in".to_string(), self.batch_size);

        let mut external_ports = vec![make_in("in"), make_out("out")];
        let mut output_mappings = vec![PortMapping {
            external_port: "out".to_string(),
            internal_block: "unpack".to_string(),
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
                internal_block: "ingest_q".to_string(),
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
                    id: "ingest_q".to_string(),
                    kind: BlockKind::Queue {
                        capacity: self.queue_capacity,
                        discipline: QueueDiscipline::Fifo,
                        timeout: self.event_timeout,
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
                    id: "batcher".to_string(),
                    kind: BlockKind::Combiner {
                        mode: CombinerMode::Container,
                        recipe,
                    },
                    ports: vec![make_in("in"), PortSpec::output("out")],
                    hooks: BlockHooks::default(),
                    enabled: true,
                    layout: None,
                    description: None,
                    domain: None,
                    reality_binding: None,
                    code_ref: None,
                },
                BlockSpec {
                    id: "compute".to_string(),
                    kind: BlockKind::Processor {
                        capacity: self.concurrency,
                        duration: self.batch_latency,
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
                    ports: vec![PortSpec::input("in"), make_out("out")],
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
                edge("ingest_q", "out", "batcher", "in"),
                edge("batcher", "out", "compute", "in"),
                edge("compute", "out", "unpack", "in"),
            ],
            external_ports,
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "ingest_q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}
