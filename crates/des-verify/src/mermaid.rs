//! Deterministic Mermaid `flowchart LR` renderer for `ModelIR` + optional `VerificationReport`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use des_ir::{
    BlockKind, BlockSpec, CodeRef, ModelIR, RequirementStatus, RequirementTarget,
    VerificationReport,
};

/// Renders a deterministic Mermaid `flowchart LR` diagram directly from `model`.
///
/// Identical `(model, verification, include_code_refs)` inputs always produce
/// byte-for-byte identical Mermaid output. When `verification` is provided,
/// bottleneck blocks and passing/failing sinks are styled with Mermaid `classDef` classes.
pub fn render_mermaid_diagram(
    model: &ModelIR,
    verification: Option<&VerificationReport>,
    include_code_refs: bool,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "flowchart LR");

    let mut bottleneck_blocks: BTreeSet<String> = BTreeSet::new();
    let mut pass_sinks: BTreeSet<String> = BTreeSet::new();
    let mut fail_sinks: BTreeSet<String> = BTreeSet::new();

    if let Some(rep) = verification {
        for b in &rep.bottlenecks {
            if b.severity_score >= 0.6 {
                // Match both exact path and top-level composite prefix.
                bottleneck_blocks.insert(b.path.clone());
                if let Some(top) = b.path.split('/').next() {
                    bottleneck_blocks.insert(top.to_string());
                }
            }
        }
        // Track sink requirement verdicts by matching target sink path in explanations/results.
        let mut sink_status: BTreeMap<String, bool> = BTreeMap::new();
        for block in &model.blocks {
            if matches!(block.kind, BlockKind::Sink) {
                let matching: Vec<_> = rep
                    .results
                    .iter()
                    .filter(|r| {
                        r.explanation.contains(&block.id)
                            || r.description.to_lowercase().contains(&block.id.to_lowercase())
                    })
                    .collect();
                if !matching.is_empty() {
                    let all_pass = matching
                        .iter()
                        .all(|r| r.status == RequirementStatus::Pass);
                    sink_status.insert(block.id.clone(), all_pass);
                }
            }
        }
        for (sink_id, ok) in sink_status {
            if ok {
                pass_sinks.insert(sink_id);
            } else {
                fail_sinks.insert(sink_id);
            }
        }
    }

    // Emit nodes in deterministic ModelIR order.
    for block in &model.blocks {
        let node_id = sanitize_id(&block.id);
        let label = format_block_label(block, include_code_refs);
        let (open, close) = match &block.kind {
            BlockKind::Source { .. } => ("([\"", "\"])"),
            BlockKind::Sink => ("(((\"", "\")))"),
            BlockKind::Queue { .. } => ("[[\"", "\"]]"),
            BlockKind::Composite { .. } => ("[\"", "\"]"),
            _ => ("[\"", "\"]"),
        };
        let _ = writeln!(out, "    {node_id}{open}{label}{close}");
    }

    // Emit edges in deterministic ModelIR order.
    for edge in &model.edges {
        if !edge.active {
            continue;
        }
        let from = sanitize_id(&edge.from_block);
        let to = sanitize_id(&edge.to_block);
        if edge.from_port == "out" && edge.to_port == "in" {
            let _ = writeln!(out, "    {from} --> {to}");
        } else if edge.to_port == "in" {
            let lbl = escape_label(&edge.from_port);
            let _ = writeln!(out, "    {from} -->|\"{lbl}\"| {to}");
        } else {
            let lbl = escape_label(&format!("{} -> {}", edge.from_port, edge.to_port));
            let _ = writeln!(out, "    {from} -->|\"{lbl}\"| {to}");
        }
    }

    // Emit deterministic class definitions & assignments when verification is present.
    let mut styled_bottlenecks: Vec<String> = Vec::new();
    let mut styled_pass: Vec<String> = Vec::new();
    let mut styled_fail: Vec<String> = Vec::new();

    for block in &model.blocks {
        let nid = sanitize_id(&block.id);
        if bottleneck_blocks.contains(&block.id) {
            styled_bottlenecks.push(nid);
        } else if fail_sinks.contains(&block.id) {
            styled_fail.push(nid);
        } else if pass_sinks.contains(&block.id) {
            styled_pass.push(nid);
        }
    }

    if !styled_bottlenecks.is_empty() || !styled_pass.is_empty() || !styled_fail.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "    classDef bottleneck fill:#fee2e2,stroke:#dc2626,stroke-width:2px,color:#7f1d1d"
        );
        let _ = writeln!(
            out,
            "    classDef pass fill:#dcfce7,stroke:#16a34a,stroke-width:2px,color:#14532d"
        );
        let _ = writeln!(
            out,
            "    classDef fail fill:#fef3c7,stroke:#d97706,stroke-width:2px,color:#78350f"
        );
        if !styled_bottlenecks.is_empty() {
            let _ = writeln!(out, "    class {} bottleneck", styled_bottlenecks.join(","));
        }
        if !styled_pass.is_empty() {
            let _ = writeln!(out, "    class {} pass", styled_pass.join(","));
        }
        if !styled_fail.is_empty() {
            let _ = writeln!(out, "    class {} fail", styled_fail.join(","));
        }
    }

    // Touch RequirementTarget so import stays used if extended later.
    let _ = std::marker::PhantomData::<RequirementTarget>;
    out
}

fn format_block_label(block: &BlockSpec, include_code_refs: bool) -> String {
    let kind_tag = match &block.kind {
        BlockKind::Source { entity_type, .. } => format!("Source: {entity_type}"),
        BlockKind::Queue { capacity, .. } => match capacity {
            Some(c) => format!("Queue cap={c}"),
            None => "Queue".to_string(),
        },
        BlockKind::Processor { capacity, .. } => format!("Processor cap={capacity}"),
        BlockKind::Sink => "Sink".to_string(),
        BlockKind::Combiner { .. } => "Combiner".to_string(),
        BlockKind::Splitter { .. } => "Splitter".to_string(),
        BlockKind::Seize { pool, units, .. } => format!("Seize {units}x {pool}"),
        BlockKind::Release { pool, units } => format!("Release {units}x {pool}"),
        BlockKind::Action { .. } => "Action".into(),
        BlockKind::Decision { .. } => "Decision".into(),
        BlockKind::Signal { channel, .. } => format!("Signal {channel}"),
        BlockKind::Await { channel, .. } => format!("Await {channel}"),
        BlockKind::Composite { blueprint } => format!("Composite: {blueprint}"),
        BlockKind::TaktLine(_) => "TaktLine".to_string(),
    };

    let mut parts = vec![format!("{} ({})", block.id, kind_tag)];
    if let Some(desc) = &block.description {
        if !desc.trim().is_empty() {
            parts.push(desc.trim().to_string());
        }
    }
    if include_code_refs {
        if let Some(cr) = &block.code_ref {
            if let Some(formatted) = format_code_ref(cr) {
                parts.push(formatted);
            }
        }
    }
    escape_label(&parts.join(" | "))
}

fn format_code_ref(cr: &CodeRef) -> Option<String> {
    let mut segs = Vec::new();
    match (&cr.file, &cr.symbol) {
        (Some(f), Some(s)) => segs.push(format!("{f}::{s}")),
        (Some(f), None) => segs.push(f.clone()),
        (None, Some(s)) => segs.push(s.clone()),
        (None, None) => {}
    }
    if let Some(route) = &cr.route_or_event {
        segs.push(route.clone());
    }
    if segs.is_empty() {
        None
    } else {
        Some(segs.join(" @ "))
    }
}

fn sanitize_id(raw: &str) -> String {
    let mut s = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            s.push(ch);
        } else {
            s.push('_');
        }
    }
    if s.is_empty() || s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("n_{s}")
    } else {
        s
    }
}

fn escape_label(raw: &str) -> String {
    raw.replace('"', "'").replace('\n', " ")
}
