//! Lexically scoped variable store with explicit global import bindings.

use std::collections::BTreeMap;

use des_ir::{ModuleId, Value, VarId, VarScope};

/// Encapsulated variable store isolating module locals while sharing explicit global imports.
#[derive(Clone, Debug, Default)]
pub struct VariableStore {
    values: Vec<Value>,
    names: Vec<(ModuleId, String)>,
    globals: BTreeMap<String, VarId>,
    locals: BTreeMap<(ModuleId, String), VarId>,
    global_imports: BTreeMap<(ModuleId, String), VarId>,
}

impl VariableStore {
    /// Creates an empty variable store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares a root-scoped global variable and returns its opaque [`VarId`].
    pub fn define_global(&mut self, name: impl Into<String>, initial: Value) -> VarId {
        let name = name.into();
        let id = VarId(self.values.len() as u32);
        self.values.push(initial);
        self.names.push((ModuleId(0), name.clone()));
        self.globals.insert(name, id);
        id
    }

    /// Declares a private module-local variable and returns its opaque [`VarId`].
    pub fn define_local(
        &mut self,
        module: ModuleId,
        name: impl Into<String>,
        initial: Value,
    ) -> VarId {
        let name = name.into();
        let id = VarId(self.values.len() as u32);
        self.values.push(initial);
        self.names.push((module, name.clone()));
        self.locals.insert((module, name), id);
        id
    }

    /// Binds an explicitly declared global import inside `module` to an existing global [`VarId`].
    pub fn bind_global_import(
        &mut self,
        module: ModuleId,
        name: impl Into<String>,
        global_var: VarId,
    ) {
        self.global_imports.insert((module, name.into()), global_var);
    }

    /// Resolves `(module, scope, name)` respecting lexical scoping and explicit global imports.
    pub fn resolve(&self, module: ModuleId, scope: VarScope, name: &str) -> Option<VarId> {
        match scope {
            VarScope::Local => self.locals.get(&(module, name.to_string())).copied().or_else(|| {
                if module == ModuleId(0) {
                    self.globals.get(name).copied()
                } else {
                    None
                }
            }),
            VarScope::Global => {
                if module == ModuleId(0) {
                    self.globals.get(name).copied()
                } else {
                    self.global_imports.get(&(module, name.to_string())).copied()
                }
            }
        }
    }

    /// Reads the current value of `id`.
    pub fn get(&self, id: VarId) -> Option<&Value> {
        self.values.get(id.0 as usize)
    }

    /// Updates `id` to `value` and returns `true` if the value actually changed.
    pub fn set(&mut self, id: VarId, value: Value) -> bool {
        if let Some(slot) = self.values.get_mut(id.0 as usize) {
            if *slot != value {
                *slot = value;
                return true;
            }
        }
        false
    }

    /// Returns a deterministic snapshot of `(var_name, value)` entries for `module`.
    pub fn snapshot_module(&self, module: ModuleId) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        if module == ModuleId(0) {
            for (name, id) in &self.globals {
                if let Some(val) = self.values.get(id.0 as usize) {
                    out.insert(name.clone(), val.clone());
                }
            }
        } else {
            for ((m, name), id) in &self.locals {
                if *m == module {
                    if let Some(val) = self.values.get(id.0 as usize) {
                        out.insert(name.clone(), val.clone());
                    }
                }
            }
        }
        out
    }

    /// Returns the `(module, name)` metadata for `id`.
    pub fn meta(&self, id: VarId) -> Option<&(ModuleId, String)> {
        self.names.get(id.0 as usize)
    }
}
