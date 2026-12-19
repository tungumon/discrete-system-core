//! Composite blueprint flattening compiler preserving `ModuleTree` and lexical scopes.

use std::collections::BTreeMap;

use des_ir::{
    BlockKind, BlockSpec, EdgeSpec, ModelIR, ModuleId, PoolId, ResourcePoolSpec, ScheduleSpec,
};
use des_validator::{validate_model, ValidationReport};

use crate::variables::VariableStore;

/// Metadata record for one compiled module instance in [`ModuleTree`].
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleEntry {
    /// Opaque module identifier (`ModuleId(0)` is model root).
    pub id: ModuleId,
    /// Full slash-delimited instance path (e.g., `"line_a/ws_1"`).
    pub path: String,
    /// Blueprint name, or `"root"` for the top-level model.
    pub blueprint: String,
    /// Parent module ID (`None` for root).
    pub parent: Option<ModuleId>,
    /// Direct child module paths.
    pub child_modules: Vec<String>,
    /// Direct primitive block paths owned by this module.
    pub direct_blocks: Vec<String>,
    /// Optional human-readable description from the composite `BlockSpec`.
    pub description: Option<String>,
    /// Optional source-code reference from the composite `BlockSpec`.
    pub code_ref: Option<des_ir::CodeRef>,
    /// Effective domain of this module instance.
    pub domain: Option<des_ir::SystemDomain>,
    /// Effective reality binding of this module instance.
    pub reality_binding: Option<des_ir::RealityBinding>,
}

/// Immutable hierarchy metadata retained after flattening composites for scopes and KPI rollups.
#[derive(Clone, Debug, Default)]
pub struct ModuleTree {
    entries: Vec<ModuleEntry>,
    by_path: BTreeMap<String, ModuleId>,
}

impl ModuleTree {
    /// Creates a tree initialized with the `"root"` module (`ModuleId(0)`).
    pub fn new() -> Self {
        let mut by_path = BTreeMap::new();
        by_path.insert("root".to_string(), ModuleId(0));
        Self {
            entries: vec![ModuleEntry {
                id: ModuleId(0),
                path: "root".to_string(),
                blueprint: "root".to_string(),
                parent: None,
                child_modules: Vec::new(),
                direct_blocks: Vec::new(),
                description: None,
                domain: None,
                code_ref: None,
                reality_binding: None,
            }],
            by_path,
        }
    }

    /// Registers a child module instance and returns its opaque [`ModuleId`].
    pub(crate) fn add_module(
        &mut self,
        parent: ModuleId,
        path: String,
        blueprint: String,
        block: &BlockSpec,
        domain: Option<des_ir::SystemDomain>,
    ) -> ModuleId {
        let id = ModuleId(self.entries.len() as u32);
        if let Some(p) = self.entries.get_mut(parent.0 as usize) {
            p.child_modules.push(path.clone());
        }
        self.by_path.insert(path.clone(), id);
        self.entries.push(ModuleEntry {
            id,
            path,
            blueprint,
            parent: Some(parent),
            child_modules: Vec::new(),
            direct_blocks: Vec::new(),
            description: block.description.clone(),
            code_ref: block.code_ref.clone(),
            reality_binding: block.effective_binding(),
            domain,
        });
        id
    }

    pub(crate) fn add_block(&mut self, module: ModuleId, block_path: String) {
        if let Some(entry) = self.entries.get_mut(module.0 as usize) {
            entry.direct_blocks.push(block_path);
        }
    }

    /// Returns `true` if a module exists at `path`.
    pub fn contains(&self, path: &str) -> bool {
        self.by_path.contains_key(path)
    }

    /// Resolves `path` to its opaque [`ModuleId`].
    pub fn id_of(&self, path: &str) -> Option<ModuleId> {
        self.by_path.get(path).copied()
    }

    /// Returns the module entry for `path`.
    pub fn get(&self, path: &str) -> Option<&ModuleEntry> {
        let id = self.by_path.get(path)?;
        self.entries.get(id.0 as usize)
    }

    /// Returns all module entries in deterministic creation order.
    pub fn entries(&self) -> &[ModuleEntry] {
        &self.entries
    }

    /// Returns all primitive block paths directly or indirectly contained inside `module_path`.
    pub fn child_blocks(&self, module_path: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.collect_blocks(module_path, &mut out);
        out
    }

    fn collect_blocks(&self, module_path: &str, out: &mut Vec<String>) {
        let Some(entry) = self.get(module_path) else {
            return;
        };
        out.extend(entry.direct_blocks.iter().cloned());
        for child in &entry.child_modules {
            self.collect_blocks(child, out);
        }
    }
}

/// Flattened primitive block ready for insertion into the kernel arena.
#[derive(Clone, Debug)]
pub(crate) struct CompiledBlock {
    pub(crate) path: String,
    pub(crate) module: ModuleId,
    pub(crate) spec: BlockSpec,
}

/// Flattened pool specification with unique resolved key.
#[derive(Clone, Debug)]
pub(crate) struct CompiledPool {
    pub(crate) key: String,
    pub(crate) module: ModuleId,
    pub(crate) spec: ResourcePoolSpec,
}

/// Flattened schedule specification with unique resolved key.
#[derive(Clone, Debug)]
pub(crate) struct CompiledSchedule {
    pub(crate) key: String,
    #[allow(dead_code)]
    pub(crate) module: ModuleId,
    pub(crate) spec: ScheduleSpec,
}

/// Fully validated and flattened model representation produced by [`compile_model`].
#[derive(Clone, Debug)]
pub(crate) struct CompiledModel {
    pub(crate) module_tree: ModuleTree,
    pub(crate) vars: VariableStore,
    pub(crate) pools: Vec<CompiledPool>,
    pub(crate) pool_name_map: BTreeMap<(ModuleId, String), PoolId>,
    pub(crate) schedules: Vec<CompiledSchedule>,
    pub(crate) schedule_name_map: BTreeMap<(ModuleId, String), String>,
    pub(crate) blocks: Vec<CompiledBlock>,
    pub(crate) edges: Vec<EdgeSpec>,
    pub(crate) ext_in: BTreeMap<(String, String), Vec<(String, String)>>,
    pub(crate) ext_out: BTreeMap<(String, String), Vec<(String, String)>>,
}

/// Validates `model` and flattens all nested `CompositeBlueprint`s into primitive blocks and edges.
pub(crate) fn compile_model(model: &ModelIR) -> Result<CompiledModel, ValidationReport> {
    let report = validate_model(model);
    if !report.is_valid() {
        return Err(report);
    }

    let mut module_tree = ModuleTree::new();
    let mut vars = VariableStore::new();
    let mut global_vars = BTreeMap::new();
    for v in &model.variables {
        let vid = vars.define_global(&v.name, v.initial.clone());
        global_vars.insert(v.name.clone(), vid);
    }

    let mut pools = Vec::new();
    let mut pool_name_map = BTreeMap::new();
    let mut global_pools = BTreeMap::new();
    for p in &model.pools {
        let pid = PoolId(pools.len() as u32);
        let key = format!("global::{}", p.name);
        pools.push(CompiledPool {
            key,
            module: ModuleId(0),
            spec: p.clone(),
        });
        pool_name_map.insert((ModuleId(0), p.name.clone()), pid);
        global_pools.insert(p.name.clone(), pid);
    }

    let mut schedules = Vec::new();
    let mut schedule_name_map = BTreeMap::new();
    for s in &model.schedules {
        let key = format!("global::{}", s.id);
        schedules.push(CompiledSchedule {
            key: key.clone(),
            module: ModuleId(0),
            spec: s.clone(),
        });
        schedule_name_map.insert((ModuleId(0), s.id.clone()), key);
    }

    let mut blocks = Vec::new();
    let mut raw_edges: Vec<EdgeSpec> = Vec::new();
    let mut ext_in: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
    let mut ext_out: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();

    let mut env = ExpandEnv {
        model,
        module_tree: &mut module_tree,
        vars: &mut vars,
        global_vars: &global_vars,
        pools: &mut pools,
        pool_name_map: &mut pool_name_map,
        global_pools: &global_pools,
        schedules: &mut schedules,
        schedule_name_map: &mut schedule_name_map,
        blocks: &mut blocks,
        raw_edges: &mut raw_edges,
        ext_in: &mut ext_in,
        ext_out: &mut ext_out,
    };

    expand_scope(ModuleId(0), "", &model.blocks, &model.edges, &mut env);

    let edges = resolve_edges(&raw_edges, &ext_in, &ext_out);
    Ok(CompiledModel {
        module_tree,
        vars,
        pools,
        pool_name_map,
        schedules,
        schedule_name_map,
        blocks,
        edges,
        ext_in,
        ext_out,
    })
}

struct ExpandEnv<'a> {
    model: &'a ModelIR,
    module_tree: &'a mut ModuleTree,
    vars: &'a mut VariableStore,
    global_vars: &'a BTreeMap<String, des_ir::VarId>,
    pools: &'a mut Vec<CompiledPool>,
    pool_name_map: &'a mut BTreeMap<(ModuleId, String), PoolId>,
    global_pools: &'a BTreeMap<String, PoolId>,
    schedules: &'a mut Vec<CompiledSchedule>,
    schedule_name_map: &'a mut BTreeMap<(ModuleId, String), String>,
    blocks: &'a mut Vec<CompiledBlock>,
    raw_edges: &'a mut Vec<EdgeSpec>,
    ext_in: &'a mut BTreeMap<(String, String), Vec<(String, String)>>,
    ext_out: &'a mut BTreeMap<(String, String), Vec<(String, String)>>,
}

fn expand_scope(
    module: ModuleId,
    prefix: &str,
    scope_blocks: &[BlockSpec],
    scope_edges: &[EdgeSpec],
    env: &mut ExpandEnv<'_>,
) {
    let qualify = |id: &str| {
        if prefix.is_empty() {
            id.to_string()
        } else {
            format!("{prefix}/{id}")
        }
    };

    let inherited_domain = env.module_tree.entries()[module.0 as usize].domain;
    for block in scope_blocks {
        let qid = qualify(&block.id);
        match &block.kind {
            BlockKind::Composite { blueprint } => {
                let Some(bp) = env.model.blueprints.get(blueprint) else {
                    continue;
                };
                let child_mod = env.module_tree.add_module(
                    module,
                    qid.clone(),
                    blueprint.clone(),
                    block,
                    block.domain.or(bp.domain).or(inherited_domain),
                );

                for v in &bp.variables {
                    env.vars.define_local(child_mod, &v.name, v.initial.clone());
                }
                for imp in &bp.global_imports {
                    if let Some(&gid) = env.global_vars.get(imp) {
                        env.vars.bind_global_import(child_mod, imp, gid);
                    }
                }
                for p in &bp.pools {
                    let pid = PoolId(env.pools.len() as u32);
                    let key = format!("local::{qid}::{}", p.name);
                    env.pools.push(CompiledPool {
                        key,
                        module: child_mod,
                        spec: p.clone(),
                    });
                    env.pool_name_map.insert((child_mod, p.name.clone()), pid);
                }
                for pimp in &bp.pool_imports {
                    if let Some(&gpid) = env.global_pools.get(pimp) {
                        env.pool_name_map.insert((child_mod, pimp.clone()), gpid);
                    }
                }
                for s in &bp.schedules {
                    let key = format!("local::{qid}::{}", s.id);
                    env.schedules.push(CompiledSchedule {
                        key: key.clone(),
                        module: child_mod,
                        spec: s.clone(),
                    });
                    env.schedule_name_map
                        .insert((child_mod, s.id.clone()), key);
                }

                for m in &bp.input_mappings {
                    env.ext_in
                        .entry((qid.clone(), m.external_port.clone()))
                        .or_default()
                        .push((format!("{qid}/{}", m.internal_block), m.internal_port.clone()));
                }
                for m in &bp.output_mappings {
                    env.ext_out
                        .entry((qid.clone(), m.external_port.clone()))
                        .or_default()
                        .push((format!("{qid}/{}", m.internal_block), m.internal_port.clone()));
                }

                expand_scope(child_mod, &qid, &bp.blocks, &bp.edges, env);
            }
            _ => {
                env.module_tree.add_block(module, qid.clone());
                let mut spec = block.clone();
                spec.domain = spec.domain.or(inherited_domain);
                env.blocks.push(CompiledBlock {
                    path: qid,
                    module,
                    spec,
                });
            }
        }
    }

    for edge in scope_edges {
        env.raw_edges.push(EdgeSpec {
            from_block: qualify(&edge.from_block),
            from_port: edge.from_port.clone(),
            to_block: qualify(&edge.to_block),
            to_port: edge.to_port.clone(),
            active: edge.active,
            boundary_contract: edge.boundary_contract.clone(),
        });
    }
}

pub(crate) fn resolve_edges(
    raw_edges: &[EdgeSpec],
    ext_in: &BTreeMap<(String, String), Vec<(String, String)>>,
    ext_out: &BTreeMap<(String, String), Vec<(String, String)>>,
) -> Vec<EdgeSpec> {
    fn resolve_out(
        b: &str,
        p: &str,
        ext_out: &BTreeMap<(String, String), Vec<(String, String)>>,
    ) -> Vec<(String, String)> {
        if let Some(targets) = ext_out.get(&(b.to_string(), p.to_string())) {
            let mut out = Vec::new();
            for (ib, ip) in targets {
                out.extend(resolve_out(ib, ip, ext_out));
            }
            out
        } else {
            vec![(b.to_string(), p.to_string())]
        }
    }

    fn resolve_in(
        b: &str,
        p: &str,
        ext_in: &BTreeMap<(String, String), Vec<(String, String)>>,
    ) -> Vec<(String, String)> {
        if let Some(targets) = ext_in.get(&(b.to_string(), p.to_string())) {
            let mut out = Vec::new();
            for (ib, ip) in targets {
                out.extend(resolve_in(ib, ip, ext_in));
            }
            out
        } else {
            vec![(b.to_string(), p.to_string())]
        }
    }

    let mut resolved = Vec::new();
    for edge in raw_edges {
        let srcs = resolve_out(&edge.from_block, &edge.from_port, ext_out);
        let dsts = resolve_in(&edge.to_block, &edge.to_port, ext_in);
        for (sb, sp) in &srcs {
            for (db, dp) in &dsts {
                resolved.push(EdgeSpec {
                    from_block: sb.clone(),
                    from_port: sp.clone(),
                    to_block: db.clone(),
                    to_port: dp.clone(),
                    active: edge.active,
                    boundary_contract: edge.boundary_contract.clone(),
                });
            }
        }
    }
    resolved
}
