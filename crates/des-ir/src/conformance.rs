//! Evidence and findings for code, physical, and human bindings.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::CodeRef;

/// Associates a modeled step with evidence in the system it represents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RealityBinding {
    /// Implementation anchor in a source repository.
    Code(CodeRef),
    /// Physical asset and optional future telemetry anchor.
    Physical(PhysicalRef),
    /// Human operation described in a standard operating procedure.
    Human(HumanSopRef),
}

/// Identity and calibration context for a physical asset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PhysicalRef {
    /// Asset or equipment identifier.
    pub asset_id: String,
    /// Optional topic where the asset exposes measurements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry_topic: Option<String>,
    /// Context recorded for future calibration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration_notes: Option<String>,
}

/// Human role and operating procedure associated with a modeled operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HumanSopRef {
    /// Role responsible for the procedure.
    pub role: String,
    /// Reference to the standard operating procedure.
    pub sop_doc: String,
    /// Optional procedural context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Kind of evidence used for a conformance claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConformanceTier {
    /// Tier 1, deterministic repository anchor checks.
    Static,
    /// Tier 2, review of implementation semantics with explicit evidence.
    AgentSemantic,
    /// Tier 3, visual or domain-expert sign-off.
    HumanVisual,
}

/// Status of a conformance finding or the aggregate report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConformanceStatus {
    /// Evidence supports the claim.
    Verified,
    /// File is missing, inaccessible, or outside the repository.
    MissingFile,
    /// A declared symbol or route/event could not be located.
    MissingSymbol,
    /// A workflow or software block has no usable code anchor.
    Unanchored,
    /// Calibration evidence for a physical binding is pending.
    PendingPhysicalData,
    /// A semantic or visual audit found a discrepancy.
    Failed,
    /// Domain-expert sign-off is pending.
    #[serde(alias = "needs_human")]
    NeedsHumanReview,
    /// Aggregate report includes at least one discrepancy.
    DriftDetected,
}

/// Outcome and supporting evidence for one model path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConformanceFinding {
    /// Canonical block or module path.
    pub target: String,
    /// Evidence tier.
    pub tier: ConformanceTier,
    /// Outcome of the check.
    pub status: ConformanceStatus,
    /// Human-readable finding and evidence.
    pub message: String,
    /// Related repository-relative file when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Symbol or route/event associated with the finding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
}

/// Supplied evidence from a semantic audit or a domain-expert review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AgentAuditItem {
    /// Canonical block or module path.
    pub target: String,
    /// Property reviewed by the agent or domain expert.
    pub claim: String,
    /// Tier 2 or Tier 3 evidence.
    pub tier: ConformanceTier,
    /// Review outcome.
    pub status: ConformanceStatus,
    /// Repository files consulted during review.
    #[serde(default)]
    pub files_checked: Vec<String>,
    /// Explanation connecting the evidence to the claim.
    pub rationale: String,
}

/// Counts of evidence and outstanding discrepancies.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConformanceSummary {
    /// Number of statically verified paths.
    pub static_verified: usize,
    /// Number of verified semantic audit claims.
    pub agent_verified: usize,
    /// Number of verified human review claims.
    pub human_verified: usize,
    /// Number of items awaiting domain-expert review.
    pub needs_human_review: usize,
    /// Number of items awaiting physical evidence.
    pub pending_physical_data: usize,
    /// Number of failed or drifted checks.
    pub drifted: usize,
    /// Number of workflow/software blocks without code anchors.
    pub unanchored: usize,
}

/// Deterministic combined conformance results for a model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConformanceReport {
    /// Overall status derived from findings across all tiers.
    pub overall_status: ConformanceStatus,
    /// Fraction of eligible workflow and software blocks with a code file anchor.
    pub code_coverage_ratio: f64,
    /// Counts by evidence tier and status.
    pub summary: ConformanceSummary,
    /// Evidence and diagnostics by path.
    pub findings: Vec<ConformanceFinding>,
    /// Original semantic and visual audit evidence.
    #[serde(default)]
    pub agent_audits: Vec<AgentAuditItem>,
}
