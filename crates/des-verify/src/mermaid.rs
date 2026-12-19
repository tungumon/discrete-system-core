//! Deterministic Mermaid `flowchart LR` renderer for `ModelIR` + optional `VerificationReport`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use des_ir::{
    BlockKind, BlockSpec, CodeRef, ConformanceReport, ConformanceStatus, ConformanceTier,
    DependencyExpr, EdgeSpec, ModelIR, RealityBinding, RequirementStatus, RequirementTarget,
    SystemDomain, VerificationReport,
};
use serde::{Deserialize, Serialize};

use crate::model_nodes::{model_nodes, ModelNode};

/// Abstraction selected for a deterministic Mermaid projection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagramView {
    /// Atomic topology grouped by system domain.
    System,
    /// Modules, flows, and resource pools in the selected scope.
    #[default]
    Module,
    /// Atomic parts and resolved flow edges within the selected scope.
    Part,
    /// Executable prerequisite graph.
    Dependency,
}

/// Renders the selected model view with optional verification and conformance evidence.
pub fn render_mermaid_view(
    model: &ModelIR,
    view: DiagramView,
    scope_module: Option<&str>,
    verification: Option<&VerificationReport>,
    conformance: Option<&ConformanceReport>,
    include_bindings: bool,
) -> String {
    let nodes = model_nodes(model);
    let scope = scope_module.filter(|scope| *scope != "root").unwrap_or("");
    let diagram = ViewRenderer {
        model,
        nodes,
        verification,
        conformance,
        include_bindings,
    };
    let mut out = String::from("flowchart LR\n");
    if let Some(report) = verification {
        let _ = writeln!(out, "    %% Verification: {:?}", report.overall_status);
    }
    match view {
        DiagramView::System => diagram.render_parts(&mut out, scope, true),
        DiagramView::Module => diagram.render_modules(&mut out, scope),
        DiagramView::Part => diagram.render_parts(&mut out, scope, false),
        DiagramView::Dependency => diagram.render_dependencies(&mut out, scope),
    }
    out
}

struct ViewRenderer<'a> {
    model: &'a ModelIR,
    nodes: BTreeMap<String, ModelNode<'a>>,
    verification: Option<&'a VerificationReport>,
    conformance: Option<&'a ConformanceReport>,
    include_bindings: bool,
}

impl ViewRenderer<'_> {
    fn render_parts(&self, out: &mut String, scope: &str, grouped: bool) {
        let visible: BTreeSet<_> = self
            .nodes
            .iter()
            .filter(|(path, node)| {
                in_scope(path, scope) && !matches!(node.block.kind, BlockKind::Composite { .. })
            })
            .map(|(path, _)| path.as_str())
            .collect();
        if grouped {
            let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
            for path in &visible {
                groups
                    .entry(domain_name(self.nodes[*path].domain))
                    .or_default()
                    .push(path);
            }
            for (domain, paths) in groups {
                let id = view_id("domain", domain);
                let _ = writeln!(out, "    subgraph {id}[\"{domain}\"]");
                for path in paths {
                    self.write_node(out, path);
                }
                let _ = writeln!(out, "    end");
            }
        } else {
            for path in &visible {
                self.write_node(out, path);
            }
        }
        let scopes = std::iter::once("").chain(self.nodes.iter().filter_map(|(path, node)| {
            matches!(node.block.kind, BlockKind::Composite { .. }).then_some(path.as_str())
        }));
        for parent in scopes {
            for edge in self
                .edges(parent)
                .into_iter()
                .flatten()
                .filter(|edge| edge.active)
            {
                let from = self.resolve_boundary(parent, &edge.from_block, &edge.from_port, false);
                let to = self.resolve_boundary(parent, &edge.to_block, &edge.to_port, true);
                for (from, _) in from
                    .iter()
                    .filter(|(path, _)| visible.contains(path.as_str()))
                {
                    for (to, _) in to
                        .iter()
                        .filter(|(path, _)| visible.contains(path.as_str()))
                    {
                        let cross_domain =
                            grouped && self.nodes[from].domain != self.nodes[to].domain;
                        write_flow_edge(out, from, to, edge, cross_domain);
                    }
                }
            }
        }
        if grouped {
            for from in &visible {
                let BlockKind::Signal { channel, .. } = &self.nodes[*from].block.kind else {
                    continue;
                };
                for to in &visible {
                    if self.nodes[*from].domain == self.nodes[*to].domain {
                        continue;
                    }
                    if matches!(&self.nodes[*to].block.kind, BlockKind::Await { channel: awaited, .. } if awaited == channel)
                    {
                        let (from, to) = (view_id("node", from), view_id("node", to));
                        let protocol = self
                            .model
                            .signal_contracts
                            .get(channel)
                            .and_then(|contract| contract.protocol.as_deref());
                        let label = protocol.map_or_else(
                            || format!("signal: {channel}"),
                            |protocol| format!("signal: {channel} ({protocol})"),
                        );
                        let _ =
                            writeln!(out, "    {from} -. \"{}\" .-> {to}", escape_label(&label));
                    }
                }
            }
        }
    }

    fn render_modules(&self, out: &mut String, scope: &str) {
        for (path, node) in &self.nodes {
            if node.parent == scope {
                self.write_node(out, path);
            }
        }
        for edge in self
            .edges(scope)
            .into_iter()
            .flatten()
            .filter(|edge| edge.active)
        {
            write_flow_edge(
                out,
                &qualified(scope, &edge.from_block),
                &qualified(scope, &edge.to_block),
                edge,
                false,
            );
        }
        let blueprint = self.blueprint(scope);
        let pools = blueprint.map_or(self.model.pools.as_slice(), |bp| bp.pools.as_slice());
        for pool in pools {
            let id = view_id("pool", &qualified(scope, &pool.name));
            let _ = writeln!(
                out,
                "    {id}[(\"{} (pool, capacity {})\")]",
                escape_label(&pool.name),
                pool.capacity
            );
            for (path, node) in self.nodes.iter().filter(|(_, node)| node.parent == scope) {
                if matches!(&node.block.kind, BlockKind::Seize { pool: name, .. } | BlockKind::Release { pool: name, .. } if name == &pool.name)
                {
                    let _ = writeln!(out, "    {} -.-> {id}", view_id("node", path));
                }
            }
        }
        if let Some(bp) = blueprint {
            for (mappings, input) in [(&bp.input_mappings, true), (&bp.output_mappings, false)] {
                for map in mappings {
                    let ext = view_id(if input { "in" } else { "out" }, &map.external_port);
                    let child = view_id("node", &qualified(scope, &map.internal_block));
                    let _ = writeln!(out, "    {ext}([\"{}\"])", escape_label(&map.external_port));
                    let (from, to) = if input {
                        (&ext, &child)
                    } else {
                        (&child, &ext)
                    };
                    let _ = writeln!(out, "    {from} --> {to}");
                }
            }
        }
    }

    fn render_dependencies(&self, out: &mut String, scope: &str) {
        let mut visible = BTreeSet::new();
        for (index, rule) in self
            .model
            .dependencies
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.target == scope || in_scope(&rule.target, scope))
        {
            visible.insert(rule.target.clone());
            let root = self.write_dependency_expr(
                out,
                &rule.requires,
                &format!("rule_{index}"),
                &mut visible,
            );
            let _ = writeln!(
                out,
                "    {root} -->|\"{}\"| {}",
                escape_label(&rule.id),
                view_id("node", &rule.target)
            );
        }
        for path in visible {
            self.write_node(out, &path);
        }
    }

    fn write_dependency_expr(
        &self,
        out: &mut String,
        expr: &DependencyExpr,
        gate: &str,
        visible: &mut BTreeSet<String>,
    ) -> String {
        let (label, children, prerequisite): (String, &[DependencyExpr], Option<&str>) = match expr
        {
            DependencyExpr::AllOf { rules } => ("AND".into(), rules, None),
            DependencyExpr::AnyOf { rules } => ("OR".into(), rules, None),
            DependencyExpr::AtLeast { k, of } => (format!("≥{k}/{}", of.len()), of, None),
            DependencyExpr::Not { rule } => {
                ("NOT".into(), std::slice::from_ref(rule.as_ref()), None)
            }
            DependencyExpr::ConflictsWith { path } => ("CONFLICTS".into(), &[], Some(path)),
            DependencyExpr::StepCompleted { path } => {
                visible.insert(path.to_owned());
                return view_id("node", path);
            }
            DependencyExpr::SignalReceived { channel } => {
                (format!("Signal received: {channel}"), &[], None)
            }
            DependencyExpr::ExprGuard { .. } => ("Expression guard".into(), &[], None),
        };
        let _ = writeln!(out, "    {gate}{{\"{}\"}}", escape_label(&label));
        if let Some(path) = prerequisite {
            visible.insert(path.to_owned());
            let _ = writeln!(out, "    {} -.-> {gate}", view_id("node", path));
        }
        if let DependencyExpr::SignalReceived { channel } = expr {
            for (path, node) in &self.nodes {
                if matches!(&node.block.kind, BlockKind::Signal { channel: emitted, .. } if emitted == channel)
                {
                    let _ = writeln!(out, "    {} -.-> {gate}", view_id("node", path));
                    self.write_node(out, path);
                }
            }
        }
        for (index, child) in children.iter().enumerate() {
            let child_gate =
                self.write_dependency_expr(out, child, &format!("{gate}_{index}"), visible);
            let _ = writeln!(out, "    {child_gate} --> {gate}");
        }
        gate.to_owned()
    }

    fn write_node(&self, out: &mut String, path: &str) {
        let id = view_id("node", path);
        let Some(node) = self.nodes.get(path) else {
            let _ = writeln!(out, "    {id}[\"{}\"]", escape_label(path));
            return;
        };
        let mut label = format_block_label(node.block, false);
        if self.include_bindings {
            let binding = match node.block.effective_binding() {
                Some(RealityBinding::Code(reference)) => format_code_ref(&reference),
                Some(RealityBinding::Physical(reference)) => Some(reference.asset_id),
                Some(RealityBinding::Human(reference)) => {
                    Some(format!("{} · {}", reference.role, reference.sop_doc))
                }
                None => None,
            };
            if let Some(binding) = binding {
                label.push_str(&format!(" | {}", escape_label(&binding)));
            }
        }
        let statuses: BTreeSet<_> = self
            .conformance
            .into_iter()
            .flat_map(|report| &report.findings)
            .filter(|finding| finding.target == path)
            .map(|finding| conformance_badge(finding.tier, finding.status))
            .collect();
        for status in &statuses {
            label.push_str(&format!(" | {status}"));
        }
        let mut sink_verdict = None;
        if matches!(node.block.kind, BlockKind::Sink) {
            if let Some(report) = self.verification {
                let mut matching = report
                    .results
                    .iter()
                    .filter(|result| {
                        result.explanation.contains(path) || result.description.contains(path)
                    })
                    .peekable();
                if matching.peek().is_some() {
                    let passed = matching.all(|result| result.status == RequirementStatus::Pass);
                    label.push_str(if passed { " | PASS" } else { " | FAIL" });
                    sink_verdict = Some(passed);
                }
            }
        }
        let (open, close) = match node.block.kind {
            BlockKind::Source { .. } => ("([\"", "\"])"),
            BlockKind::Sink => ("(((\"", "\")))"),
            BlockKind::Queue { .. } => ("[[\"", "\"]]"),
            BlockKind::Decision { .. } => ("{\"", "\"}"),
            BlockKind::Signal { .. } => (">\"", "\"]"),
            BlockKind::Await { .. } => ("[/\"", "\"/]"),
            _ => ("[\"", "\"]"),
        };
        let _ = writeln!(out, "    {id}{open}{label}{close}");
        let bottleneck = self.verification.is_some_and(|report| {
            report
                .bottlenecks
                .iter()
                .any(|b| (b.path == path || in_scope(&b.path, path)) && b.severity_score >= 0.6)
        });
        let stroke = if bottleneck || statuses.contains("Drifted / Missing") {
            Some("#dc2626")
        } else if sink_verdict == Some(false)
            || statuses.contains("Needs Human Review")
            || statuses.contains("Physical Data Pending")
        {
            Some("#d97706")
        } else if sink_verdict == Some(true)
            || statuses.contains("Static OK")
            || statuses.contains("Agent Verified")
            || statuses.contains("Human Verified")
        {
            Some("#16a34a")
        } else {
            None
        };
        if let Some(stroke) = stroke {
            let _ = writeln!(out, "    style {id} stroke:{stroke},stroke-width:2px");
        }
    }

    fn blueprint(&self, scope: &str) -> Option<&des_ir::CompositeBlueprint> {
        let BlockKind::Composite { blueprint } = &self.nodes.get(scope)?.block.kind else {
            return None;
        };
        self.model.blueprints.get(blueprint)
    }

    fn edges(&self, scope: &str) -> Option<&[EdgeSpec]> {
        if scope.is_empty() {
            Some(&self.model.edges)
        } else {
            Some(&self.blueprint(scope)?.edges)
        }
    }

    fn resolve_boundary(
        &self,
        scope: &str,
        block: &str,
        port: &str,
        input: bool,
    ) -> Vec<(String, String)> {
        let path = qualified(scope, block);
        let Some(bp) = self.blueprint(&path) else {
            return vec![(path, port.to_owned())];
        };
        let mappings = if input {
            &bp.input_mappings
        } else {
            &bp.output_mappings
        };
        mappings
            .iter()
            .filter(|mapping| mapping.external_port == port)
            .flat_map(|mapping| {
                let child = qualified(&path, &mapping.internal_block);
                if self.nodes.contains_key(&child) {
                    self.resolve_boundary(
                        &path,
                        &mapping.internal_block,
                        &mapping.internal_port,
                        input,
                    )
                } else {
                    Vec::new()
                }
            })
            .collect()
    }
}

fn write_flow_edge(out: &mut String, from: &str, to: &str, edge: &EdgeSpec, boundary: bool) {
    let (from, to) = (view_id("node", from), view_id("node", to));
    let label = edge
        .boundary_contract
        .as_ref()
        .and_then(|contract| contract.protocol.clone())
        .or_else(|| {
            (edge.from_port != "out" || edge.to_port != "in")
                .then(|| format!("{} → {}", edge.from_port, edge.to_port))
        });
    match (boundary, label) {
        (true, Some(label)) => {
            let _ = writeln!(out, "    {from} -. \"{}\" .-> {to}", escape_label(&label));
        }
        (true, None) => {
            let _ = writeln!(out, "    {from} -.-> {to}");
        }
        (false, Some(label)) => {
            let _ = writeln!(out, "    {from} -->|\"{}\"| {to}", escape_label(&label));
        }
        (false, None) => {
            let _ = writeln!(out, "    {from} --> {to}");
        }
    }
}

fn in_scope(path: &str, scope: &str) -> bool {
    scope.is_empty()
        || path
            .strip_prefix(scope)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn qualified(scope: &str, name: &str) -> String {
    if scope.is_empty() {
        name.to_owned()
    } else {
        format!("{scope}/{name}")
    }
}

fn view_id(prefix: &str, path: &str) -> String {
    let mut id = format!("{prefix}_");
    for byte in path.bytes() {
        let _ = write!(id, "{byte:02x}");
    }
    id
}

fn domain_name(domain: Option<SystemDomain>) -> &'static str {
    match domain {
        Some(SystemDomain::Workflow) => "Workflow",
        Some(SystemDomain::Software) => "Software",
        Some(SystemDomain::Physical) => "Physical",
        Some(SystemDomain::Human) => "Human",
        Some(SystemDomain::External) => "External",
        None => "Untagged",
    }
}

fn conformance_badge(tier: ConformanceTier, status: ConformanceStatus) -> &'static str {
    use ConformanceStatus as Status;
    match (tier, status) {
        (ConformanceTier::Static, Status::Verified) => "Static OK",
        (ConformanceTier::AgentSemantic, Status::Verified) => "Agent Verified",
        (ConformanceTier::HumanVisual, Status::Verified) => "Human Verified",
        (_, Status::NeedsHumanReview) => "Needs Human Review",
        (_, Status::PendingPhysicalData) => "Physical Data Pending",
        (_, Status::Unanchored) => "Unanchored",
        _ => "Drifted / Missing",
    }
}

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
