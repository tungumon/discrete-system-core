use std::fs;
use std::io;
use std::path::{Component, Path};

use des_ir::{
    AgentAuditItem, BlockKind, CodeRef, ConformanceFinding, ConformanceReport, ConformanceStatus,
    ConformanceSummary, ConformanceTier, ModelIR, RealityBinding, SystemDomain, Tick, VizBundle,
};

use crate::model_nodes::model_nodes;

/// Records the model's initial visualization state with an embedded conformance report.
pub fn conformance_viz_bundle(
    model: &ModelIR,
    report: &ConformanceReport,
) -> io::Result<VizBundle> {
    let mut simulation = des_core::Simulation::from_model(model, 0)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, format!("{error:?}")))?;
    simulation.enable_viz_recording(Default::default());
    simulation.run_until(Tick(0));
    let mut bundle = simulation
        .export_viz_bundle()
        .ok_or_else(|| io::Error::other("no visualization bundle recorded"))?;
    bundle.conformance = Some(report.clone());
    Ok(bundle)
}

/// Checks repository anchors and combines static findings with supplied review evidence.
///
/// The coverage denominator is the number of atomic workflow and software blocks. An empty
/// denominator yields zero coverage. Missing or drifted anchors are included in findings.
pub fn check_codebase_conformance(
    model: &ModelIR,
    repo_root: impl AsRef<Path>,
    agent_audits: &[AgentAuditItem],
) -> io::Result<ConformanceReport> {
    use ConformanceStatus as Status;
    use ConformanceTier as Tier;

    let root = fs::canonicalize(repo_root)?;
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "repository root must be a directory",
        ));
    }
    let nodes = model_nodes(model);
    let mut findings = Vec::new();
    let mut eligible = 0u32;
    let mut anchored = 0u32;
    for (path, node) in &nodes {
        let software = matches!(
            node.domain,
            Some(SystemDomain::Workflow | SystemDomain::Software)
        );
        let counts_toward_coverage =
            software && !matches!(node.block.kind, BlockKind::Composite { .. });
        eligible += u32::from(counts_toward_coverage);
        match node.block.effective_binding() {
            Some(RealityBinding::Code(reference)) => {
                if counts_toward_coverage
                    && reference
                        .file
                        .as_ref()
                        .is_some_and(|file| !file.trim().is_empty())
                {
                    anchored += 1;
                }
                findings.push(check_anchor(&root, path, &reference));
            }
            Some(RealityBinding::Physical(reference)) => {
                findings.push(finding(
                    path,
                    Tier::Static,
                    Status::PendingPhysicalData,
                    format!(
                        "Calibration evidence pending for asset '{}'",
                        reference.asset_id
                    ),
                ));
                if !agent_audits
                    .iter()
                    .any(|audit| audit.target == *path && audit.tier == Tier::HumanVisual)
                {
                    findings.push(finding(
                        path,
                        Tier::HumanVisual,
                        Status::NeedsHumanReview,
                        format!(
                            "Review physical behavior for asset '{}'",
                            reference.asset_id
                        ),
                    ));
                }
            }
            Some(RealityBinding::Human(reference)) => {
                if !agent_audits
                    .iter()
                    .any(|audit| audit.target == *path && audit.tier == Tier::HumanVisual)
                {
                    findings.push(finding(
                        path,
                        Tier::HumanVisual,
                        Status::NeedsHumanReview,
                        format!(
                            "Review role '{}' against '{}'",
                            reference.role, reference.sop_doc
                        ),
                    ));
                }
            }
            None if software => findings.push(finding(
                path,
                Tier::Static,
                Status::Unanchored,
                "No code binding",
            )),
            None => {}
        }
    }
    for audit in agent_audits {
        if !nodes.contains_key(&audit.target) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("unknown audit target '{}'", audit.target),
            ));
        }
        if audit.tier == Tier::Static
            || !matches!(
                audit.status,
                Status::Verified | Status::Failed | Status::NeedsHumanReview
            )
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid review tier or status for '{}'", audit.target),
            ));
        }
        let tier = if audit.status == Status::NeedsHumanReview {
            Tier::HumanVisual
        } else {
            audit.tier
        };
        findings.push(finding(
            &audit.target,
            tier,
            audit.status,
            format!("{} · {}", audit.claim, audit.rationale),
        ));
    }
    let mut summary = ConformanceSummary::default();
    for finding in &findings {
        match (finding.tier, finding.status) {
            (Tier::Static, Status::Verified) => summary.static_verified += 1,
            (Tier::AgentSemantic, Status::Verified) => summary.agent_verified += 1,
            (Tier::HumanVisual, Status::Verified) => summary.human_verified += 1,
            (_, Status::NeedsHumanReview) => summary.needs_human_review += 1,
            (_, Status::PendingPhysicalData) => summary.pending_physical_data += 1,
            (_, Status::Unanchored) => summary.unanchored += 1,
            (
                _,
                Status::MissingFile
                | Status::MissingSymbol
                | Status::Failed
                | Status::DriftDetected,
            ) => summary.drifted += 1,
        }
    }
    let overall_status = if summary.drifted > 0 {
        Status::DriftDetected
    } else if summary.needs_human_review > 0
        || summary.pending_physical_data > 0
        || summary.unanchored > 0
    {
        Status::NeedsHumanReview
    } else {
        Status::Verified
    };
    Ok(ConformanceReport {
        overall_status,
        code_coverage_ratio: if eligible == 0 {
            0.0
        } else {
            f64::from(anchored) / f64::from(eligible)
        },
        summary,
        findings,
        agent_audits: agent_audits.to_vec(),
    })
}

fn finding(
    target: &str,
    tier: ConformanceTier,
    status: ConformanceStatus,
    message: impl Into<String>,
) -> ConformanceFinding {
    ConformanceFinding {
        target: target.to_owned(),
        tier,
        status,
        message: message.into(),
        file: None,
        anchor: None,
    }
}

fn check_anchor(root: &Path, target: &str, reference: &CodeRef) -> ConformanceFinding {
    use ConformanceStatus as Status;
    let mut result = finding(
        target,
        ConformanceTier::Static,
        Status::Verified,
        "Code anchor verified",
    );
    let Some(file) = reference
        .file
        .as_deref()
        .filter(|file| !file.trim().is_empty())
    else {
        result.status = Status::Unanchored;
        result.message = "Code binding has no file".into();
        return result;
    };
    result.file = Some(file.to_owned());
    let relative = Path::new(file);
    let local = relative
        .components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir));
    let canonical = local
        .then(|| fs::canonicalize(root.join(relative)).ok())
        .flatten();
    let Some(path) = canonical.filter(|path| path.starts_with(root) && path.is_file()) else {
        result.status = Status::MissingFile;
        result.message = format!("File '{file}' is missing or outside the repository");
        return result;
    };
    if reference.symbol.is_none() && reference.route_or_event.is_none() {
        return result;
    }
    let Ok(contents) = fs::read_to_string(path) else {
        result.status = Status::MissingFile;
        result.message = format!("Could not read '{file}' as UTF-8");
        return result;
    };
    let missing = reference
        .symbol
        .as_deref()
        .filter(|symbol| !contains_symbol(&contents, symbol))
        .or_else(|| {
            reference
                .route_or_event
                .as_deref()
                .filter(|route| route.is_empty() || !contents.contains(route))
        });
    if let Some(anchor) = missing {
        result.status = Status::MissingSymbol;
        result.message = format!("Anchor '{anchor}' is missing from '{file}'");
        result.anchor = Some(anchor.to_owned());
    }
    result
}

fn contains_symbol(contents: &str, symbol: &str) -> bool {
    let identifier = |ch: char| ch == '_' || ch.is_alphanumeric();
    !symbol.is_empty()
        && contents.match_indices(symbol).any(|(start, _)| {
            !contents[..start]
                .chars()
                .next_back()
                .is_some_and(identifier)
                && !contents[start + symbol.len()..]
                    .chars()
                    .next()
                    .is_some_and(identifier)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn checks_anchors_and_rejects_references_outside_root() -> io::Result<()> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("des-conformance-{}-{stamp}", std::process::id()));
        fs::create_dir(&root)?;
        let source = root.join("workflow.rs");
        fs::write(&source, "fn authorize() {} // OrderPlaced")?;
        let code = |id, file, symbol, route| {
            json!({"id": id, "kind": {"kind": "action"},
            "ports": [], "domain": "software", "code_ref": {"file": file, "symbol": symbol, "route_or_event": route}})
        };
        let model: ModelIR = serde_json::from_value(json!({
            "name": "workflow",
            "blocks": [
                code("pass", "workflow.rs", "authorize", "OrderPlaced"),
                code("wrong_symbol", "workflow.rs", "author", "OrderPlaced"),
                code("wrong_route", "workflow.rs", "authorize", "LostOrder"),
                code("missing", "missing.rs", "authorize", "OrderPlaced"),
                code("escape", "../workflow.rs", "authorize", "OrderPlaced"),
                {"id": "unanchored", "kind": {"kind": "action"}, "ports": [], "domain": "workflow"},
                {"id": "physical", "kind": {"kind": "action"}, "ports": [], "domain": "physical",
                    "reality_binding": {"kind": "physical", "asset_id": "CRANE-01"}}
            ], "edges": []
        }))?;
        let report = check_codebase_conformance(&model, &root, &[]);
        fs::remove_file(source)?;
        fs::remove_dir(root)?;
        let report = report?;
        for (target, status) in [
            ("pass", ConformanceStatus::Verified),
            ("wrong_symbol", ConformanceStatus::MissingSymbol),
            ("wrong_route", ConformanceStatus::MissingSymbol),
            ("missing", ConformanceStatus::MissingFile),
            ("escape", ConformanceStatus::MissingFile),
            ("unanchored", ConformanceStatus::Unanchored),
            ("physical", ConformanceStatus::PendingPhysicalData),
            ("physical", ConformanceStatus::NeedsHumanReview),
        ] {
            assert!(
                report
                    .findings
                    .iter()
                    .any(|finding| finding.target == target && finding.status == status),
                "{report:?}"
            );
        }
        assert_eq!(report.overall_status, ConformanceStatus::DriftDetected);
        assert_eq!(report.code_coverage_ratio, 5.0 / 6.0);
        Ok(())
    }
}
