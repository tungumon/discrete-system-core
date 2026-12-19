//! `ParallelStationBuilder` (Pattern A): 1 input routed across `N` parallel lanes and merged to 1 output.

use std::collections::BTreeSet;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, Expr, FailureModelSpec, InterruptPolicy,
    PortMapping, PortSpec, QueueDiscipline, RoutingPolicy,
};

use crate::workstation::edge;

/// Configuration for a single parallel workstation lane inside [`ParallelStationBuilder`].
#[derive(Clone, Debug)]
pub struct ParallelLaneSpec {
    /// Processing duration expression for this lane.
    pub duration: Expr,
    /// Optional per-lane processor concurrency capacity (default `1`).
    pub capacity: u32,
    /// Optional availability schedule ID for this lane.
    pub schedule: Option<String>,
    /// Optional failure/repair models for this lane.
    pub failures: Vec<FailureModelSpec>,
    /// Interrupt policy for this lane.
    pub interrupt_policy: InterruptPolicy,
    /// Optional operator resource pool required while processing on this lane.
    pub operator_pool: Option<String>,
    /// Number of operator units seized per entity on this lane.
    pub operator_units: u32,
}

impl ParallelLaneSpec {
    /// Creates a standard single-capacity lane with the given `duration`.
    pub fn new(duration: Expr) -> Self {
        Self {
            duration,
            capacity: 1,
            schedule: None,
            failures: Vec::new(),
            interrupt_policy: InterruptPolicy::PauseAndResume,
            operator_pool: None,
            operator_units: 1,
        }
    }
}

/// Composition-only builder for a Pattern A `ParallelStation` [`CompositeBlueprint`].
///
/// Routes each incoming entity from a shared input `Queue` to one of `N` parallel lanes
/// via a configurable [`RoutingPolicy`] (defaulting to [`RoutingPolicy::ShortestQueue`])
/// and merges all lane outputs into a single exposed `out` port.
#[derive(Clone, Debug)]
pub struct ParallelStationBuilder {
    name: String,
    lanes: Vec<ParallelLaneSpec>,
    queue_capacity: Option<u32>,
    discipline: QueueDiscipline,
    routing: RoutingPolicy,
    exception_port: bool,
    entity_type: Option<String>,
}

impl ParallelStationBuilder {
    /// Creates an empty `ParallelStationBuilder`; add lanes via [`add_lane`](Self::add_lane).
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            lanes: Vec::new(),
            queue_capacity: None,
            discipline: QueueDiscipline::default(),
            routing: RoutingPolicy::ShortestQueue,
            exception_port: false,
            entity_type: None,
        }
    }

    /// Creates a `ParallelStationBuilder` with `count` identical lanes sharing `duration`.
    pub fn uniform(name: impl Into<String>, count: usize, duration: Expr) -> Self {
        let mut builder = Self::new(name);
        for _ in 0..count {
            builder.lanes.push(ParallelLaneSpec::new(duration.clone()));
        }
        builder
    }

    /// Appends a custom lane configuration (supports heterogeneous speeds, schedules, and failures).
    pub fn add_lane(mut self, lane: ParallelLaneSpec) -> Self {
        self.lanes.push(lane);
        self
    }

    /// Sets the shared input queue capacity (`None` for unbounded).
    pub fn queue_capacity(mut self, capacity: Option<u32>) -> Self {
        self.queue_capacity = capacity;
        self
    }

    /// Sets the shared input queue dequeue discipline.
    pub fn discipline(mut self, discipline: QueueDiscipline) -> Self {
        self.discipline = discipline;
        self
    }

    /// Sets the routing policy used to dispatch entities across the parallel lanes.
    pub fn routing(mut self, routing: RoutingPolicy) -> Self {
        self.routing = routing;
        self
    }

    /// Exposes a unified `exception` output port collecting exceptions from all lanes.
    pub fn exception_port(mut self, enabled: bool) -> Self {
        self.exception_port = enabled;
        self
    }

    /// Constrains all boundary and internal ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Compiles this builder into a pure composition-only [`CompositeBlueprint`].
    pub fn build(self) -> CompositeBlueprint {
        let mut pool_imports: BTreeSet<String> = BTreeSet::new();
        for lane in &self.lanes {
            for fm in &lane.failures {
                if let Some(mp) = &fm.maintenance_pool {
                    pool_imports.insert(mp.clone());
                }
            }
            if let Some(op) = &lane.operator_pool {
                pool_imports.insert(op.clone());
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

        let in_q_out = make_out("out").with_routing(self.routing);
        let mut blocks = vec![
            BlockSpec {
                id: "in_q".to_string(),
                kind: BlockKind::Queue {
                    capacity: self.queue_capacity,
                    discipline: self.discipline,
                    timeout: None,
                },
                ports: vec![make_in("in"), in_q_out],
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
        if self.exception_port {
            let mut exc_out = PortSpec::exception("out");
            if let Some(et) = &self.entity_type {
                exc_out = exc_out.with_entity_type(et.clone());
            }
            blocks.push(BlockSpec {
                id: "exc_merge".to_string(),
                kind: BlockKind::Queue {
                    capacity: None,
                    discipline: QueueDiscipline::Fifo,
                    timeout: None,
                },
                ports: vec![make_in("in").with_required(false), exc_out],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });
        }

        for (idx, lane) in self.lanes.into_iter().enumerate() {
            let proc_id = format!("lane_{idx}_proc");
            let mut proc_ports = vec![make_in("in"), make_out("out")];
            if self.exception_port {
                let mut ep = PortSpec::exception("exception");
                if let Some(et) = &self.entity_type {
                    ep = ep.with_entity_type(et.clone());
                }
                proc_ports.push(ep);
            }

            blocks.push(BlockSpec {
                id: proc_id.clone(),
                kind: BlockKind::Processor {
                    capacity: lane.capacity,
                    duration: lane.duration,
                    schedule: lane.schedule,
                    failures: lane.failures,
                    interrupt_policy: lane.interrupt_policy,
                },
                ports: proc_ports,
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            });

            if let Some(op_pool) = lane.operator_pool {
                let seize_id = format!("lane_{idx}_seize");
                let rel_id = format!("lane_{idx}_release");
                blocks.push(BlockSpec {
                    id: seize_id.clone(),
                    kind: BlockKind::Seize {
                        pool: op_pool.clone(),
                        units: lane.operator_units,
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
                    id: rel_id.clone(),
                    kind: BlockKind::Release {
                        pool: op_pool,
                        units: lane.operator_units,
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
                edges.push(edge("in_q", "out", &seize_id, "in"));
                edges.push(edge(&seize_id, "out", &proc_id, "in"));
                edges.push(edge(&proc_id, "out", &rel_id, "in"));
                edges.push(edge(&rel_id, "out", "merge_q", "in"));
            } else {
                edges.push(edge("in_q", "out", &proc_id, "in"));
                edges.push(edge(&proc_id, "out", "merge_q", "in"));
            }

            if self.exception_port {
                edges.push(edge(&proc_id, "exception", "exc_merge", "in"));
            }
        }

        let mut external_ports = vec![make_in("in"), make_out("out")];
        let mut output_mappings = vec![PortMapping {
            external_port: "out".to_string(),
            internal_block: "merge_q".to_string(),
            internal_port: "out".to_string(),
        }];

        if self.exception_port {
            let mut ep = PortSpec::exception("exception");
            if let Some(et) = &self.entity_type {
                ep = ep.with_entity_type(et.clone());
            }
            external_ports.push(ep);
            output_mappings.push(PortMapping {
                external_port: "exception".to_string(),
                internal_block: "exc_merge".to_string(),
                internal_port: "out".to_string(),
            });
        }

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
            external_ports,
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "in_q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}
