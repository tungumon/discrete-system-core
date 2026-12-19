//! Bounded or unbounded FIFO/LIFO/priority `Buffer` blueprint.

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CompositeBlueprint, Expr, PortMapping, PortSpec,
    QueueDiscipline, RoutingPolicy,
};

/// Composition-only builder for a manufacturing `Buffer` [`CompositeBlueprint`].
#[derive(Clone, Debug)]
pub struct BufferBuilder {
    name: String,
    capacity: Option<u32>,
    discipline: QueueDiscipline,
    entity_type: Option<String>,
    in_guard: Option<Expr>,
    out_guard: Option<Expr>,
    routing: Option<RoutingPolicy>,
}

impl BufferBuilder {
    /// Creates a new `BufferBuilder` with the given blueprint `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            capacity: None,
            discipline: QueueDiscipline::default(),
            entity_type: None,
            in_guard: None,
            out_guard: None,
            routing: None,
        }
    }

    /// Sets the buffer capacity (`None` for unbounded).
    pub fn capacity(mut self, capacity: Option<u32>) -> Self {
        self.capacity = capacity;
        self
    }

    /// Sets the dequeue ordering discipline.
    pub fn discipline(mut self, discipline: QueueDiscipline) -> Self {
        self.discipline = discipline;
        self
    }

    /// Constrains the buffer ports to `entity_type`.
    pub fn entity_type(mut self, entity_type: Option<String>) -> Self {
        self.entity_type = entity_type;
        self
    }

    /// Attaches an input port guard expression.
    pub fn in_guard(mut self, guard: Option<Expr>) -> Self {
        self.in_guard = guard;
        self
    }

    /// Attaches an output port guard expression.
    pub fn out_guard(mut self, guard: Option<Expr>) -> Self {
        self.out_guard = guard;
        self
    }

    /// Attaches a routing policy to the buffer's output port.
    pub fn routing(mut self, routing: Option<RoutingPolicy>) -> Self {
        self.routing = routing;
        self
    }

    /// Compiles this builder into a deterministic [`CompositeBlueprint`].
    pub fn build(self) -> CompositeBlueprint {
        let mut q_in = PortSpec::input("in");
        let mut q_out = PortSpec::output("out");
        let mut ext_in = PortSpec::input("in");
        let mut ext_out = PortSpec::output("out");
        if let Some(et) = &self.entity_type {
            q_in = q_in.with_entity_type(et.clone());
            q_out = q_out.with_entity_type(et.clone());
            ext_in = ext_in.with_entity_type(et.clone());
            ext_out = ext_out.with_entity_type(et.clone());
        }
        if let Some(g) = self.in_guard {
            q_in = q_in.with_guard(g);
        }
        if let Some(g) = self.out_guard {
            q_out = q_out.with_guard(g);
        }
        if let Some(r) = self.routing {
            q_out = q_out.with_routing(r);
        }

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: Vec::new(),
            variables: Vec::new(),
            pools: Vec::new(),
            schedules: Vec::new(),
            blocks: vec![BlockSpec {
                id: "q".to_string(),
                kind: BlockKind::Queue {
                    capacity: self.capacity,
                    discipline: self.discipline,
                    timeout: None,
                },
                ports: vec![q_in, q_out],
                hooks: BlockHooks::default(),
                enabled: true,
                layout: None,
                description: None,
                domain: None,
                reality_binding: None,
                code_ref: None,
            }],
            edges: Vec::new(),
            external_ports: vec![ext_in, ext_out],
            input_mappings: vec![PortMapping {
                external_port: "in".to_string(),
                internal_block: "q".to_string(),
                internal_port: "in".to_string(),
            }],
            output_mappings: vec![PortMapping {
                external_port: "out".to_string(),
                internal_block: "q".to_string(),
                internal_port: "out".to_string(),
            }],
        }
    }
}
