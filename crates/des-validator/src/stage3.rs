//! Stage 3 liveness validation: static deadlocks and zero-time feedback cycles.

use std::collections::{BTreeMap, BTreeSet};

use des_ir::{BlockKind, DependencyExpr, ModelIR};

use crate::diagnostic::{Diagnostic, DiagnosticCode, ValidationReport};
use crate::stage1::{flatten_for_reachability, FlatBlock};

/// Runs Stage 3 liveness checks across the flattened simulation graph.
pub(crate) fn run_stage3(model: &ModelIR, report: &mut ValidationReport) {
    let has_bp_cycle = report
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::RecursiveBlueprint);
    if has_bp_cycle {
        return;
    }

    let (flat_blocks, flat_edges) = flatten_for_reachability(model);
    check_static_deadlocks(model, &flat_blocks, report);
    check_zero_time_cycles(&flat_blocks, &flat_edges, report);
    let mut dependencies: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for rule in &model.dependencies {
        rule.requires.visit(&mut |expr| {
            if let DependencyExpr::StepCompleted { path } = expr {
                dependencies.entry(&rule.target).or_default().push(path);
            }
        });
    }
    report_cycles(&dependencies, DiagnosticCode::DependencyCycle, report);
}

/// Resolves a pool reference to `(is_global, owner_module_path_or_root, pool_name)` and capacity.
pub(crate) fn resolve_pool_capacity(model: &ModelIR, block: &FlatBlock, pool_name: &str) -> Option<u32> {
    if block.scope == "root" {
        return model.pools.iter().find(|p| p.name == pool_name).map(|p| p.capacity);
    }
    let bp_name = block.scope.strip_prefix("blueprint:")?;
    let bp = model.blueprints.get(bp_name)?;
    if let Some(local) = bp.pools.iter().find(|p| p.name == pool_name) {
        return Some(local.capacity);
    }
    if bp.pool_imports.iter().any(|n| n == pool_name) {
        return model.pools.iter().find(|p| p.name == pool_name).map(|p| p.capacity);
    }
    None
}

/// Returns a globally unique resolved pool identity key so sibling composites never collide.
pub(crate) fn resolve_pool_key(model: &ModelIR, block: &FlatBlock, pool_name: &str) -> String {
    if block.scope == "root" {
        return format!("global::{pool_name}");
    }
    if let Some(bp_name) = block.scope.strip_prefix("blueprint:") {
        if let Some(bp) = model.blueprints.get(bp_name) {
            if bp.pools.iter().any(|p| p.name == pool_name) {
                return format!("local::{}::{pool_name}", block.module_path);
            }
            if bp.pool_imports.iter().any(|n| n == pool_name) {
                return format!("global::{pool_name}");
            }
        }
    }
    format!("unresolved::{}::{pool_name}", block.module_path)
}

fn check_static_deadlocks(model: &ModelIR, flat_blocks: &[FlatBlock], report: &mut ValidationReport) {
    for block in flat_blocks {
        if let BlockKind::Seize { pool, units, .. } = &block.spec.kind {
            if let Some(capacity) = resolve_pool_capacity(model, block, pool) {
                if *units > capacity {
                    report.push(Diagnostic::new(
                        DiagnosticCode::StaticDeadlock,
                        &block.path,
                        format!(
                            "Seize '{}' requests {units} units from pool '{pool}', exceeding capacity {capacity}",
                            block.path
                        ),
                    ));
                }
            }
        }
    }
}

fn check_zero_time_cycles(
    flat_blocks: &[FlatBlock],
    edges: &[(String, String, String, String)],
    report: &mut ValidationReport,
) {
    let zero_time_nodes: BTreeSet<&str> = flat_blocks
        .iter()
        .filter(|b| !b.spec.kind.has_timed_processing())
        .map(|b| b.path.as_str())
        .collect();

    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (fb, _, tb, _) in edges {
        if zero_time_nodes.contains(fb.as_str()) && zero_time_nodes.contains(tb.as_str()) {
            adj.entry(fb.as_str()).or_default().push(tb.as_str());
        }
    }

    report_cycles(&adj, DiagnosticCode::ZeroTimeCycle, report);
}

fn report_cycles(
    adj: &BTreeMap<&str, Vec<&str>>,
    code: DiagnosticCode,
    report: &mut ValidationReport,
) {
    let mut state: BTreeMap<&str, u8> = BTreeMap::new(); // 0=unvisited, 1=visiting, 2=done
    let mut stack: Vec<&str> = Vec::new();
    let mut reported_cycles: BTreeSet<String> = BTreeSet::new();

    for node in adj.keys() {
        if state.get(node).copied().unwrap_or(0) == 0 {
            dfs_cycle(
                node,
                adj,
                &mut state,
                &mut stack,
                &mut reported_cycles,
                &mut |path, cycle| {
                    report.push(Diagnostic::new(
                        code,
                        path,
                        format!("{} {cycle}", code.summary()),
                    ));
                },
            );
        }
    }
}

fn dfs_cycle<'a>(
    node: &'a str,
    adj: &BTreeMap<&'a str, Vec<&'a str>>,
    state: &mut BTreeMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
    reported: &mut BTreeSet<String>,
    report: &mut impl FnMut(&str, &str),
) {
    state.insert(node, 1);
    stack.push(node);

    if let Some(nexts) = adj.get(node) {
        for next in nexts {
            match state.get(next).copied().unwrap_or(0) {
                0 => dfs_cycle(next, adj, state, stack, reported, report),
                1 => {
                    if let Some(pos) = stack.iter().position(|n| n == next) {
                        let mut cycle: Vec<&str> = stack[pos..].to_vec();
                        cycle.push(next);
                        let cycle_desc = cycle.join(" -> ");
                        let key = {
                            let mut sorted = stack[pos..].to_vec();
                            sorted.sort_unstable();
                            sorted.join("|")
                        };
                        if reported.insert(key) {
                            report(next, &cycle_desc);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    stack.pop();
    state.insert(node, 2);
}
