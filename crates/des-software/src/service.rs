//! Stateless microservice / application server blueprint (`AppServiceBuilder`).

use std::collections::BTreeSet;

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, Expr, FailureModelSpec, InterruptPolicy,
    PortMapping, PortSpec, QueueDiscipline,
};

use crate::edge;

/// Composition-only builder for a stateless `AppService` [`CompositeBlueprint`].
#[derive(Clone, Debug)]
pub struct AppServiceBuilder {
    name: String,
    latency: Expr,
    concurrency: u32,
    queue_capacity: Option<u32>,
    discipline: QueueDiscipline,
    request_timeout: Option<Expr>,
    thread_pool: Option<String>,
    thread_units: u32,
    schedule: Option<String>,
    failures: Vec<FailureModelSpec>,
    interrupt_policy: InterruptPolicy,
    exception_port: bool,
    entity_type: Option<String>,
}

impl AppServiceBuilder {
    /// Creates a new `AppServiceBuilder` with `name` and per-request `latency` expression.
    pub fn new(name: impl Into<String>, latency: Expr) -> Self {
        Self {
            name: name.into(),
            latency,
            concurrency: 1,
            queue_capacity: None,
            discipline: QueueDiscipline::default(),
            request_timeout: None,
            thread_pool: None,
            thread_units: 1,
            schedule: None,
            failures: Vec::new(),
            interrupt_policy: InterruptPolicy::AbortToException,
            exception_port: false,
            entity_type: None,
        }
    }

    /// Sets the service worker concurrency (max simultaneous in-flight requests).
    pub fn concurrency(mut self, concurrency: u32) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Sets the ingress request backlog capacity (`None` for unbounded).
    pub fn queue_capacity(mut self, capacity: Option<u32>) -> Self {
        self.queue_capacity = capacity;
        self
    }

    /// Sets the ingress queue discipline.
    pub fn discipline(mut self, discipline: QueueDiscipline) -> Self {
        self.discipline = discipline;
        self
    }

    /// Attaches a zero-polling ingress queue timeout (evicts waiting requests to `timeout` port).
    pub fn request_timeout(mut self, timeout: Option<Expr>) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Requires acquiring `units` from `pool` (e.g., CPU cores or thread pool) while serving.
    pub fn thread_pool(mut self, pool: Option<String>, units: u32) -> Self {
        self.thread_pool = pool;
        self.thread_units = units;
        self
    }

    /// Attaches an availability schedule ID (e.g., maintenance windows).
    pub fn schedule(mut self, schedule: Option<String>) -> Self {
        self.schedule = schedule;
        self
    }

    /// Attaches crash/GC-pause failure models to the service processor.
    pub fn failures(mut self, failures: Vec<FailureModelSpec>) -> Self {
        self.failures = failures;
        self
    }

    /// Sets the interrupt policy on failure or off-shift transition.
    pub fn interrupt_policy(mut self, policy: InterruptPolicy) -> Self {
        self.interrupt_policy = policy;
        self
    }

    /// Exposes an optional `exception` output port (e.g., HTTP 500 on crash/abort).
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
        if let Some(tp) = &self.thread_pool {
            pool_imports.insert(tp.clone());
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
                id: "ingress_q".to_string(),
                kind: BlockKind::Queue {
                    capacity: self.queue_capacity,
                    discipline: self.discipline,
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
                id: "worker".to_string(),
                kind: BlockKind::Processor {
                    capacity: self.concurrency,
                    duration: self.latency,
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
        let mut output_mappings = Vec::new();

        if let Some(tp) = self.thread_pool {
            blocks.push(BlockSpec {
                id: "seize_thread".to_string(),
                kind: BlockKind::Seize {
                    pool: tp.clone(),
                    units: self.thread_units,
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
                id: "release_thread".to_string(),
                kind: BlockKind::Release {
                    pool: tp,
                    units: self.thread_units,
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
            edges.push(edge("ingress_q", "out", "seize_thread", "in"));
            edges.push(edge("seize_thread", "out", "worker", "in"));
            edges.push(edge("worker", "out", "release_thread", "in"));
            output_mappings.push(PortMapping {
                external_port: "out".to_string(),
                internal_block: "release_thread".to_string(),
                internal_port: "out".to_string(),
            });
        } else {
            edges.push(edge("ingress_q", "out", "worker", "in"));
            output_mappings.push(PortMapping {
                external_port: "out".to_string(),
                internal_block: "worker".to_string(),
                internal_port: "out".to_string(),
            });
        }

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

        if self.exception_port {
            let mut ep = PortSpec::exception("exception");
            if let Some(et) = &self.entity_type {
                ep = ep.with_entity_type(et.clone());
            }
            external_ports.push(ep);
            output_mappings.push(PortMapping {
                external_port: "exception".to_string(),
                internal_block: "worker".to_string(),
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
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "ingress_q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings,
        }
    }
}
