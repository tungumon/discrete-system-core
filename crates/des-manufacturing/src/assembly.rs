//! Reusable `AssemblyStation` blueprint composing a `Combiner` with an assembly `Processor`.

use std::collections::{BTreeMap, BTreeSet};

use des_ir::{
    BlockHooks, BlockKind, BlockSpec, CombinerMode, CompositeBlueprint, Expr, FailureModelSpec,
    InterruptPolicy, PortMapping, PortSpec,
};

use crate::workstation::edge;

/// Composition-only builder for a multi-input `AssemblyStation` [`CompositeBlueprint`].
#[derive(Clone, Debug)]
pub struct AssemblyStationBuilder {
    name: String,
    recipe: BTreeMap<String, u32>,
    duration: Expr,
    mode: CombinerMode,
    capacity: u32,
    schedule: Option<String>,
    failures: Vec<FailureModelSpec>,
    interrupt_policy: InterruptPolicy,
}

impl AssemblyStationBuilder {
    /// Creates a new `AssemblyStationBuilder` with the given `name`, input `recipe`, and `duration`.
    pub fn new(
        name: impl Into<String>,
        recipe: BTreeMap<String, u32>,
        duration: Expr,
        mode: CombinerMode,
    ) -> Self {
        Self {
            name: name.into(),
            recipe,
            duration,
            mode,
            capacity: 1,
            schedule: None,
            failures: Vec::new(),
            interrupt_policy: InterruptPolicy::PauseAndResume,
        }
    }

    /// Sets the assembly processor concurrency capacity.
    pub fn capacity(mut self, capacity: u32) -> Self {
        self.capacity = capacity;
        self
    }

    /// Attaches an availability schedule ID to the assembly processor.
    pub fn schedule(mut self, schedule: Option<String>) -> Self {
        self.schedule = schedule;
        self
    }

    /// Attaches failure models to the assembly processor.
    pub fn failures(mut self, failures: Vec<FailureModelSpec>) -> Self {
        self.failures = failures;
        self
    }

    /// Sets the processor interrupt policy.
    pub fn interrupt_policy(mut self, policy: InterruptPolicy) -> Self {
        self.interrupt_policy = policy;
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

        let out_entity_type = match &self.mode {
            CombinerMode::Transform { output_entity_type, .. } => Some(output_entity_type.clone()),
            CombinerMode::Container => None,
        };

        let mut comb_ports: Vec<PortSpec> = self.recipe.keys().map(PortSpec::input).collect();
        let mut comb_out = PortSpec::output("out");
        let mut proc_in = PortSpec::input("in");
        let mut proc_out = PortSpec::output("out");
        let mut ext_out = PortSpec::output("out");
        if let Some(et) = &out_entity_type {
            comb_out = comb_out.with_entity_type(et.clone());
            proc_in = proc_in.with_entity_type(et.clone());
            proc_out = proc_out.with_entity_type(et.clone());
            ext_out = ext_out.with_entity_type(et.clone());
        }
        comb_ports.push(comb_out);

        let mut external_ports: Vec<PortSpec> = self.recipe.keys().map(PortSpec::input).collect();
        external_ports.push(ext_out);

        let input_mappings: Vec<PortMapping> = self
            .recipe
            .keys()
            .map(|p| PortMapping {
                external_port: p.clone(),
                internal_block: "comb".to_string(),
                internal_port: p.clone(),
            })
            .collect();

        CompositeBlueprint {
            name: self.name,
            domain: None,
            global_imports: Vec::new(),
            pool_imports: pool_imports.into_iter().collect(),
            variables: Vec::new(),
            pools: Vec::new(),
            schedules: Vec::new(),
            blocks: vec![
                BlockSpec {
                    id: "comb".to_string(),
                    kind: BlockKind::Combiner {
                        mode: self.mode,
                        recipe: self.recipe,
                    },
                    ports: comb_ports,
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
                        capacity: self.capacity,
                        duration: self.duration,
                        schedule: self.schedule,
                        failures: self.failures,
                        interrupt_policy: self.interrupt_policy,
                    },
                    ports: vec![proc_in, proc_out],
                    hooks: BlockHooks::default(),
                    enabled: true,
                    layout: None,
                    description: None,
                    domain: None,
                    reality_binding: None,
                    code_ref: None,
                },
            ],
            edges: vec![edge("comb", "out", "proc", "in")],
            external_ports,
            input_mappings,
            output_mappings: vec![PortMapping {
                external_port: "out".to_string(),
                internal_block: "proc".to_string(),
                internal_port: "out".to_string(),
            }],
        }
    }
}
