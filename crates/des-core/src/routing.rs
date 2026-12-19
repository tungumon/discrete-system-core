//! Deterministic output port routing policy selection.

use std::collections::BTreeMap;

use des_ir::{RoutingPolicy, Value};
use rand::Rng;
use rand_chacha::ChaCha8Rng;

use crate::expr_vm::{as_bool, eval_expr, EvalCtx};

/// Candidate outgoing edge inspected during routing selection.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RouteCandidate {
    /// Zero-based index into the output port's active outgoing edge list.
    pub edge_idx: usize,
    /// Whether the downstream input port is currently ready to accept.
    pub ready: bool,
    /// Current entity occupancy of the downstream block.
    pub occupancy: u32,
}

/// Mutable per-output-port routing state (e.g., round-robin cursor).
#[derive(Clone, Debug, Default)]
pub struct RoutingState {
    rr_cursor: usize,
}

/// Selects a ready outgoing edge index using `policy` without a full evaluation context.
pub fn select_route(
    policy: &RoutingPolicy,
    candidates: &[RouteCandidate],
    state: &mut RoutingState,
    entity_attrs: Option<&BTreeMap<String, Value>>,
    rng: &mut ChaCha8Rng,
) -> Option<usize> {
    select_route_with_ctx(policy, candidates, state, entity_attrs, None, rng)
}

/// Selects a ready outgoing edge index using `policy` and optional [`EvalCtx`] for conditional rules.
pub fn select_route_with_ctx(
    policy: &RoutingPolicy,
    candidates: &[RouteCandidate],
    state: &mut RoutingState,
    entity_attrs: Option<&BTreeMap<String, Value>>,
    eval_ctx: Option<&EvalCtx<'_>>,
    rng: &mut ChaCha8Rng,
) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }

    match policy {
        RoutingPolicy::FirstAvailable => candidates.iter().find(|c| c.ready).map(|c| c.edge_idx),
        RoutingPolicy::RoundRobin => {
            let len = candidates.len();
            let start = state.rr_cursor % len;
            for offset in 0..len {
                let idx = (start + offset) % len;
                if candidates[idx].ready {
                    state.rr_cursor = (idx + 1) % len;
                    return Some(candidates[idx].edge_idx);
                }
            }
            None
        }
        RoutingPolicy::ShortestQueue => candidates
            .iter()
            .filter(|c| c.ready)
            .min_by_key(|c| (c.occupancy, c.edge_idx))
            .map(|c| c.edge_idx),
        RoutingPolicy::Weighted { weights } => {
            let eligible: Vec<(usize, f64)> = candidates
                .iter()
                .filter(|c| c.ready)
                .map(|c| {
                    let w = weights.get(c.edge_idx).copied().unwrap_or(0.0).max(0.0);
                    (c.edge_idx, w)
                })
                .filter(|(_, w)| *w > 0.0)
                .collect();
            let total: f64 = eligible.iter().map(|(_, w)| *w).sum();
            if total <= 0.0 {
                return None;
            }
            let mut r = rng.gen::<f64>() * total;
            for (edge_idx, w) in &eligible {
                if r < *w {
                    return Some(*edge_idx);
                }
                r -= *w;
            }
            eligible.last().map(|(idx, _)| *idx)
        }
        RoutingPolicy::Conditional { routes, fallback } => {
            for route in routes {
                let matched = match eval_ctx {
                    Some(ctx) => eval_expr(&route.cond, ctx, rng)
                        .ok()
                        .and_then(|v| as_bool(&v).ok())
                        .unwrap_or(false),
                    None => matches!(
                        route.cond,
                        des_ir::Expr::Lit {
                            value: Value::Bool(true)
                        }
                    ),
                };
                if matched {
                    if let Some(c) = candidates
                        .iter()
                        .find(|c| c.edge_idx == route.target_edge_index)
                    {
                        return if c.ready { Some(c.edge_idx) } else { None };
                    }
                }
            }
            if let Some(fb) = fallback {
                return candidates
                    .iter()
                    .find(|c| c.edge_idx == *fb && c.ready)
                    .map(|c| c.edge_idx);
            }
            None
        }
        RoutingPolicy::ByEntityAttr {
            attr,
            mapping,
            fallback,
        } => {
            let target = entity_attrs
                .and_then(|m| m.get(attr))
                .map(value_key)
                .and_then(|k| mapping.get(&k).copied())
                .or(*fallback);
            let target_idx = target?;
            candidates
                .iter()
                .find(|c| c.edge_idx == target_idx && c.ready)
                .map(|c| c.edge_idx)
        }
    }
}

fn value_key(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Duration(d) => d.to_string(),
    }
}
