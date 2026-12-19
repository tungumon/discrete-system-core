//! Reusable `Workstation` blueprint composing an input queue, processor, and optional resource hold.

use std::collections::BTreeSet;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, EdgeSpec, Expr, FailureModelSpec,
    InterruptPolicy, PortMapping, PortSpec, QueueDiscipline,
};

/// Composition-only builder for a manufacturing `Workstation` [`CompositeBlueprint`].
#[derive(Clone, Debug)]
pub struct WorkstationBuilder {
    name: String,
    duration: Expr,
    queue_capacity: Option<u32>,
    processor_capacity: u32,
    discipline: QueueDiscipline,
    schedule: Option<String>,
    failures: Vec<FailureModelSpec>,
    interrupt_policy: InterruptPolicy,
    operator_pool: Option<String>,
    operator_units: u32,
    exception_port: bool,
    entity_type: Option<String>,
}

impl WorkstationBuilder {
    /// Creates a new `WorkstationBuilder` with the given blueprint `name` and processing `duration`.
    pub fn new(name: impl Into<String>, duration: Expr) -> Self {
        Self {
            name: name.into(),
            duration,
            queue_capacity: None,
            processor_capacity: 1,
            discipline: QueueDiscipline::default(),
            schedule: None,
            failures: Vec::new(),
            interrupt_policy: InterruptPolicy::PauseAndResume,
            operator_pool: None,
            operator_units: 1,
            exception_port: false,
            entity_type: None,
        }
    }

    /// Sets the input queue capacity (`None` for unbounded).
    pub fn queue_capacity(mut self, capacity: Option<u32>) -> Self {
        self.queue_capacity = capacity;
        self
    }

    /// Sets the processor concurrency capacity.
    pub fn processor_capacity(mut self, capacity: u32) -> Self {
        self.processor_capacity = capacity;
        self
    }

    /// Sets the input queue dequeue discipline.
    pub fn discipline(mut self, discipline: QueueDiscipline) -> Self {
        self.discipline = discipline;
        self
    }

    /// Attaches an availability schedule ID to the processor.
    pub fn schedule(mut self, schedule: Option<String>) -> Self {
        self.schedule = schedule;
        self
    }

    /// Attaches breakdown/repair failure models to the processor.
    pub fn failures(mut self, failures: Vec<FailureModelSpec>) -> Self {
        self.failures = failures;
        self
    }

    /// Sets the processor interrupt policy.
    pub fn interrupt_policy(mut self, policy: InterruptPolicy) -> Self {
        self.interrupt_policy = policy;
        self
    }

    /// Wraps the processor in `Seize` and `Release` blocks for `operator_pool`.
    pub fn operator_pool(mut self, pool: Option<String>, units: u32) -> Self {
        self.operator_pool = pool;
        self.operator_units = units;
        self
    }

    /// Exposes an optional `exception` output port from the processor.
    pub fn exception_port(mut self, enabled: bool) -> Self {
        self.exception_port = enabled;
        self
    }

    /// Constrains all boundary and internal ports to `entity_type`.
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
        if let Some(op) = &self.operator_pool {
            pool_imports.insert(op.clone());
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

        let mut proc_ports = vec![make_in("in"), make_out("out")];
        if self.exception_port {
            let mut ep = PortSpec::exception("exception");
            if let Some(et) = &self.entity_type {
                ep = ep.with_entity_type(et.clone());
            }
            proc_ports.push(ep);
        }

        let mut blocks = vec![
            BlockSpec {
                id: "q".to_string(),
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
            },
            BlockSpec {
                id: "proc".to_string(),
                kind: BlockKind::Processor {
                    capacity: self.processor_capacity,
                    duration: self.duration,
                    schedule: self.schedule,
                    failures: self.failures,
                    interrupt_policy: self.interrupt_policy,
                },
                ports: proc_ports,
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
        let mut external_ports = vec![make_in("in"), make_out("out")];
        let input_mappings = vec![PortMapping {
            external_port: "in".to_string(),
            internal_block: "q".to_string(),
            internal_port: "in".to_string(),
        }];
        let mut output_mappings = Vec::new();

        if let Some(op_pool) = self.operator_pool {
            blocks.push(BlockSpec {
                id: "seize_op".to_string(),
                kind: BlockKind::Seize {
                    pool: op_pool.clone(),
                    units: self.operator_units,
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
                id: "release_op".to_string(),
                kind: BlockKind::Release {
                    pool: op_pool,
                    units: self.operator_units,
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
            edges.push(edge("q", "out", "seize_op", "in"));
            edges.push(edge("seize_op", "out", "proc", "in"));
            edges.push(edge("proc", "out", "release_op", "in"));
            output_mappings.push(PortMapping {
                external_port: "out".to_string(),
                internal_block: "release_op".to_string(),
                internal_port: "out".to_string(),
            });
        } else {
            edges.push(edge("q", "out", "proc", "in"));
            output_mappings.push(PortMapping {
                external_port: "out".to_string(),
                internal_block: "proc".to_string(),
                internal_port: "out".to_string(),
            });
        }

        if self.exception_port {
            let mut ep = PortSpec::exception("exception");
            if let Some(et) = &self.entity_type {
                ep = ep.with_entity_type(et.clone());
            }
            external_ports.push(ep);
            output_mappings.push(PortMapping {
                external_port: "exception".to_string(),
                internal_block: "proc".to_string(),
                internal_port: "exception".to_string(),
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
            input_mappings,
            output_mappings,
        }
    }
}

pub(crate) fn edge(from_block: &str, from_port: &str, to_block: &str, to_port: &str) -> EdgeSpec {
    EdgeSpec {
        boundary_contract: None,
        from_block: from_block.to_string(),
        from_port: from_port.to_string(),
        to_block: to_block.to_string(),
        to_port: to_port.to_string(),
        active: true,
    }
}
