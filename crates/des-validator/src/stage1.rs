//! Stage 1 structural validation: IDs, ports, edges, composite mappings, and reachability.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use des_ir::{BlockKind, BlockSpec, CompositeBlueprint, EdgeSpec, ModelIR, PortDirection, PortSpec};

use crate::diagnostic::{Diagnostic, DiagnosticCode, ValidationReport};

/// Validates structural integrity across the model root, all blueprints, and flattened reachability.
pub(crate) fn run_stage1(model: &ModelIR, report: &mut ValidationReport) {
    validate_scope_ids(
        "root",
        &model.variables.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        &model.pools.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        &model.schedules.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        &model.blocks,
        report,
    );
    validate_edges("root", &model.blocks, &model.edges, report);

    for (bp_name, bp) in &model.blueprints {
        let scope_path = format!("blueprint:{bp_name}");
        validate_scope_ids(
            &scope_path,
            &bp.variables.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
            &bp.pools.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            &bp.schedules.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            &bp.blocks,
            report,
        );
        validate_edges(&scope_path, &bp.blocks, &bp.edges, report);
        validate_blueprint_mappings(&scope_path, bp, report);
    }

    // Check composite references and recursion.
    for block in &model.blocks {
        if let BlockKind::Composite { blueprint } = &block.kind {
            if !model.blueprints.contains_key(blueprint) {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownBlueprint,
                    format!("root.{}", block.id),
                    format!("Composite block '{}' references unknown blueprint '{blueprint}'", block.id),
                ));
            }
        }
    }
    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    for bp_name in model.blueprints.keys() {
        check_blueprint_cycles(bp_name, model, &mut visiting, &mut visited, report);
    }

    // Check required ports on root blocks (and blueprint internal blocks unless exposed externally).
    validate_required_ports("root", &model.blocks, &model.edges, &BTreeSet::new(), report);
    for (bp_name, bp) in &model.blueprints {
        let mut mapped_internal = BTreeSet::new();
        for m in &bp.input_mappings {
            mapped_internal.insert((m.internal_block.clone(), m.internal_port.clone()));
        }
        for m in &bp.output_mappings {
            mapped_internal.insert((m.internal_block.clone(), m.internal_port.clone()));
        }
        validate_required_ports(
            &format!("blueprint:{bp_name}"),
            &bp.blocks,
            &bp.edges,
            &mapped_internal,
            report,
        );
    }

    // Check reachability and dead-end paths on the expanded root graph (only if blueprints are acyclic).
    let has_cycle = report
        .diagnostics
        .iter()
        .any(|d| d.code == DiagnosticCode::RecursiveBlueprint);
    if !has_cycle {
        let (flat_blocks, flat_edges) = flatten_for_reachability(model);
        check_reachability(&flat_blocks, &flat_edges, report);
    }
}

fn validate_scope_ids(
    scope_path: &str,
    vars: &[&str],
    pools: &[&str],
    schedules: &[&str],
    blocks: &[BlockSpec],
    report: &mut ValidationReport,
) {
    check_duplicates(vars, &format!("{scope_path}.var"), "variable", report);
    check_duplicates(pools, &format!("{scope_path}.pool"), "resource pool", report);
    check_duplicates(schedules, &format!("{scope_path}.schedule"), "schedule", report);
    let block_ids: Vec<&str> = blocks.iter().map(|b| b.id.as_str()).collect();
    check_duplicates(&block_ids, scope_path, "block", report);

    for block in blocks {
        let port_names: Vec<&str> = block.ports.iter().map(|p| p.name.as_str()).collect();
        check_duplicates(
            &port_names,
            &format!("{scope_path}.{}", block.id),
            "port",
            report,
        );
    }
}

fn check_duplicates(names: &[&str], prefix: &str, kind: &str, report: &mut ValidationReport) {
    let mut seen = BTreeSet::new();
    for name in names {
        if !seen.insert(*name) {
            report.push(Diagnostic::new(
                DiagnosticCode::DuplicateId,
                format!("{prefix}.{name}"),
                format!("Duplicate {kind} identifier '{name}' in {prefix}"),
            ));
        }
    }
}

fn block_port_map(blocks: &[BlockSpec]) -> BTreeMap<&str, BTreeMap<&str, &PortSpec>> {
    let mut map: BTreeMap<&str, BTreeMap<&str, &PortSpec>> = BTreeMap::new();
    for block in blocks {
        let ports = map.entry(block.id.as_str()).or_default();
        for port in &block.ports {
            ports.entry(port.name.as_str()).or_insert(port);
        }
    }
    map
}

fn validate_edges(
    scope_path: &str,
    blocks: &[BlockSpec],
    edges: &[EdgeSpec],
    report: &mut ValidationReport,
) {
    let port_map = block_port_map(blocks);
    for edge in edges {
        let edge_path = format!(
            "{scope_path}.{}.{}->{}.{}",
            edge.from_block, edge.from_port, edge.to_block, edge.to_port
        );
        let from_port = match port_map.get(edge.from_block.as_str()) {
            Some(ports) => match ports.get(edge.from_port.as_str()) {
                Some(p) => Some(*p),
                None => {
                    report.push(Diagnostic::new(
                        DiagnosticCode::UnknownPort,
                        &edge_path,
                        format!("Unknown port '{}' on block '{}'", edge.from_port, edge.from_block),
                    ));
                    None
                }
            },
            None => {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownBlock,
                    &edge_path,
                    format!("Unknown source block '{}'", edge.from_block),
                ));
                None
            }
        };

        let to_port = match port_map.get(edge.to_block.as_str()) {
            Some(ports) => match ports.get(edge.to_port.as_str()) {
                Some(p) => Some(*p),
                None => {
                    report.push(Diagnostic::new(
                        DiagnosticCode::UnknownPort,
                        &edge_path,
                        format!("Unknown port '{}' on block '{}'", edge.to_port, edge.to_block),
                    ));
                    None
                }
            },
            None => {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownBlock,
                    &edge_path,
                    format!("Unknown target block '{}'", edge.to_block),
                ));
                None
            }
        };

        if let (Some(fp), Some(tp)) = (from_port, to_port) {
            if fp.direction != PortDirection::Output || tp.direction != PortDirection::Input {
                report.push(Diagnostic::new(
                    DiagnosticCode::InvalidPortDirection,
                    &edge_path,
                    format!(
                        "Edge connects {:?} port '{}.{}' to {:?} port '{}.{}'",
                        fp.direction, edge.from_block, edge.from_port, tp.direction, edge.to_block, edge.to_port
                    ),
                ));
            }
        }
    }
}

fn validate_blueprint_mappings(
    scope_path: &str,
    bp: &CompositeBlueprint,
    report: &mut ValidationReport,
) {
    let ext_map: BTreeMap<&str, &PortSpec> = bp
        .external_ports
        .iter()
        .map(|p| (p.name.as_str(), p))
        .collect();
    let int_map = block_port_map(&bp.blocks);

    for m in &bp.input_mappings {
        let path = format!("{scope_path}.in_map.{}", m.external_port);
        let ext = ext_map.get(m.external_port.as_str());
        let internal = int_map
            .get(m.internal_block.as_str())
            .and_then(|ps| ps.get(m.internal_port.as_str()));
        match (ext, internal) {
            (Some(ep), Some(ip))
                if ep.direction == PortDirection::Input && ip.direction == PortDirection::Input => {}
            _ => {
                report.push(Diagnostic::new(
                    DiagnosticCode::InvalidPortMapping,
                    path,
                    format!(
                        "Input mapping '{}' -> '{}.{}' must bind an external input port to an internal input port",
                        m.external_port, m.internal_block, m.internal_port
                    ),
                ));
            }
        }
    }

    for m in &bp.output_mappings {
        let path = format!("{scope_path}.out_map.{}", m.external_port);
        let ext = ext_map.get(m.external_port.as_str());
        let internal = int_map
            .get(m.internal_block.as_str())
            .and_then(|ps| ps.get(m.internal_port.as_str()));
        match (ext, internal) {
            (Some(ep), Some(ip))
                if ep.direction == PortDirection::Output && ip.direction == PortDirection::Output => {}
            _ => {
                report.push(Diagnostic::new(
                    DiagnosticCode::InvalidPortMapping,
                    path,
                    format!(
                        "Output mapping '{}.{}' -> '{}' must bind an internal output port to an external output port",
                        m.internal_block, m.internal_port, m.external_port
                    ),
                ));
            }
        }
    }
}

fn check_blueprint_cycles(
    bp_name: &str,
    model: &ModelIR,
    visiting: &mut BTreeSet<String>,
    visited: &mut BTreeSet<String>,
    report: &mut ValidationReport,
) {
    if visited.contains(bp_name) {
        return;
    }
    if !visiting.insert(bp_name.to_string()) {
        report.push(Diagnostic::new(
            DiagnosticCode::RecursiveBlueprint,
            format!("blueprint:{bp_name}"),
            format!("Blueprint '{bp_name}' recursively references itself"),
        ));
        return;
    }
    if let Some(bp) = model.blueprints.get(bp_name) {
        for block in &bp.blocks {
            if let BlockKind::Composite { blueprint } = &block.kind {
                if !model.blueprints.contains_key(blueprint) {
                    report.push(Diagnostic::new(
                        DiagnosticCode::UnknownBlueprint,
                        format!("blueprint:{bp_name}.{}", block.id),
                        format!("Composite block '{}' references unknown blueprint '{blueprint}'", block.id),
                    ));
                } else {
                    check_blueprint_cycles(blueprint, model, visiting, visited, report);
                }
            }
        }
    }
    visiting.remove(bp_name);
    visited.insert(bp_name.to_string());
}

fn validate_required_ports(
    scope_path: &str,
    blocks: &[BlockSpec],
    edges: &[EdgeSpec],
    exempt_mapped: &BTreeSet<(String, String)>,
    report: &mut ValidationReport,
) {
    let mut connected_in: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut connected_out: BTreeSet<(&str, &str)> = BTreeSet::new();
    for edge in edges {
        connected_out.insert((edge.from_block.as_str(), edge.from_port.as_str()));
        connected_in.insert((edge.to_block.as_str(), edge.to_port.as_str()));
    }

    for block in blocks {
        let outputs: Vec<&str> = match &block.kind {
            BlockKind::Decision {
                branches,
                default_port,
            } => branches
                .iter()
                .map(|branch| branch.port.as_str())
                .chain(std::iter::once(default_port.as_str()))
                .collect(),
            BlockKind::Await {
                timeout: Some(_), ..
            } => vec!["out", "exception"],
            BlockKind::Action { .. } | BlockKind::Signal { .. } | BlockKind::Await { .. } => {
                vec!["out"]
            }
            _ => Vec::new(),
        };
        for output in outputs {
            if !block
                .ports
                .iter()
                .any(|port| port.name == output && port.direction == PortDirection::Output)
            {
                report.push(Diagnostic::new(
                    DiagnosticCode::UnknownPort,
                    format!("{scope_path}.{}.{}", block.id, output),
                    format!("Control block requires an output port named '{output}'"),
                ));
            }
        }
        for port in &block.ports {
            if !port.required {
                continue;
            }
            if exempt_mapped.contains(&(block.id.clone(), port.name.clone())) {
                continue;
            }
            let ok = match port.direction {
                PortDirection::Input => connected_in.contains(&(block.id.as_str(), port.name.as_str())),
                PortDirection::Output => connected_out.contains(&(block.id.as_str(), port.name.as_str())),
            };
            if !ok {
                report.push(Diagnostic::new(
                    DiagnosticCode::DanglingRequiredPort,
                    format!("{scope_path}.{}.{}", block.id, port.name),
                    format!(
                        "Required {:?} port '{}' on block '{}' has no connected edge",
                        port.direction, port.name, block.id
                    ),
                ));
            }
        }
    }
}

/// Flattened primitive view used by validator stages 1, 2, and 3.
#[derive(Clone, Debug)]
pub(crate) struct FlatBlock {
    pub(crate) path: String,
    pub(crate) module_path: String,
    pub(crate) scope: String,
    pub(crate) spec: BlockSpec,
}

pub(crate) type FlatEdge = (String, String, String, String);
pub(crate) type FlatGraph = (Vec<FlatBlock>, Vec<FlatEdge>);

pub(crate) fn flatten_for_reachability(model: &ModelIR) -> FlatGraph {
    let mut flat_blocks = Vec::new();
    let mut flat_edges = Vec::new();
    let mut ext_in: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
    let mut ext_out: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();

    expand_blocks(
        "",
        "root",
        &model.blocks,
        &model.edges,
        model,
        &mut flat_blocks,
        &mut flat_edges,
        &mut ext_in,
        &mut ext_out,
    );

    // Resolve composite boundary hops.
    let resolved_edges = resolve_composite_edges(&flat_edges, &ext_in, &ext_out);
    (flat_blocks, resolved_edges)
}

#[allow(clippy::too_many_arguments)]
fn expand_blocks(
    prefix: &str,
    scope: &str,
    blocks: &[BlockSpec],
    edges: &[EdgeSpec],
    model: &ModelIR,
    flat_blocks: &mut Vec<FlatBlock>,
    raw_edges: &mut Vec<(String, String, String, String)>,
    ext_in: &mut BTreeMap<(String, String), Vec<(String, String)>>,
    ext_out: &mut BTreeMap<(String, String), Vec<(String, String)>>,
) {
    let qualify = |id: &str| {
        if prefix.is_empty() {
            id.to_string()
        } else {
            format!("{prefix}/{id}")
        }
    };

    for block in blocks {
        let qid = qualify(&block.id);
        match &block.kind {
            BlockKind::Composite { blueprint } => {
                if let Some(bp) = model.blueprints.get(blueprint) {
                    for m in &bp.input_mappings {
                        ext_in
                            .entry((qid.clone(), m.external_port.clone()))
                            .or_default()
                            .push((format!("{qid}/{}", m.internal_block), m.internal_port.clone()));
                    }
                    for m in &bp.output_mappings {
                        ext_out
                            .entry((qid.clone(), m.external_port.clone()))
                            .or_default()
                            .push((format!("{qid}/{}", m.internal_block), m.internal_port.clone()));
                    }
                    expand_blocks(
                        &qid,
                        &format!("blueprint:{blueprint}"),
                        &bp.blocks,
                        &bp.edges,
                        model,
                        flat_blocks,
                        raw_edges,
                        ext_in,
                        ext_out,
                    );
                }
            }
            _ => {
                flat_blocks.push(FlatBlock {
                    path: qid,
                    module_path: if prefix.is_empty() {
                        "root".to_string()
                    } else {
                        prefix.to_string()
                    },
                    scope: scope.to_string(),
                    spec: block.clone(),
                });
            }
        }
    }

    for edge in edges {
        raw_edges.push((
            qualify(&edge.from_block),
            edge.from_port.clone(),
            qualify(&edge.to_block),
            edge.to_port.clone(),
        ));
    }
}

fn resolve_composite_edges(
    raw_edges: &[(String, String, String, String)],
    ext_in: &BTreeMap<(String, String), Vec<(String, String)>>,
    ext_out: &BTreeMap<(String, String), Vec<(String, String)>>,
) -> Vec<(String, String, String, String)> {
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
    for (fb, fp, tb, tp) in raw_edges {
        let srcs = resolve_out(fb, fp, ext_out);
        let dsts = resolve_in(tb, tp, ext_in);
        for (sb, sp) in &srcs {
            for (db, dp) in &dsts {
                resolved.push((sb.clone(), sp.clone(), db.clone(), dp.clone()));
            }
        }
    }
    resolved
}

fn check_reachability(
    flat_blocks: &[FlatBlock],
    edges: &[(String, String, String, String)],
    report: &mut ValidationReport,
) {
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut rev: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (fb, _, tb, _) in edges {
        adj.entry(fb.as_str()).or_default().push(tb.as_str());
        rev.entry(tb.as_str()).or_default().push(fb.as_str());
    }

    let mut reachable_from_src = BTreeSet::new();
    let mut q = VecDeque::new();
    for b in flat_blocks {
        if matches!(b.spec.kind, BlockKind::Source { .. }) {
            reachable_from_src.insert(b.path.as_str());
            q.push_back(b.path.as_str());
        }
    }
    while let Some(curr) = q.pop_front() {
        if let Some(nexts) = adj.get(curr) {
            for n in nexts {
                if reachable_from_src.insert(*n) {
                    q.push_back(*n);
                }
            }
        }
    }

    let mut reaches_sink = BTreeSet::new();
    let mut rq = VecDeque::new();
    for b in flat_blocks {
        if matches!(b.spec.kind, BlockKind::Sink) {
            reaches_sink.insert(b.path.as_str());
            rq.push_back(b.path.as_str());
        }
    }
    while let Some(curr) = rq.pop_front() {
        if let Some(prevs) = rev.get(curr) {
            for p in prevs {
                if reaches_sink.insert(*p) {
                    rq.push_back(*p);
                }
            }
        }
    }

    for b in flat_blocks {
        if !reachable_from_src.contains(b.path.as_str()) {
            report.push(Diagnostic::new(
                DiagnosticCode::UnreachableBlock,
                &b.path,
                format!("Block '{}' is not reachable from any Source", b.path),
            ));
        }
        if !matches!(b.spec.kind, BlockKind::Sink) && !reaches_sink.contains(b.path.as_str()) {
            report.push(Diagnostic::new(
                DiagnosticCode::DeadEndPath,
                &b.path,
                format!("Block '{}' has no reachable path to any Sink", b.path),
            ));
        }
    }
}
