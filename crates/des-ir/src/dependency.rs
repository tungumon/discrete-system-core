//! Executable prerequisite rules shared by simulation, validation, and visualization.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Expr;

/// Scope of step and signal history used by a prerequisite.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DependencyScope {
    /// Any entity can satisfy the prerequisite.
    #[default]
    Global,
    /// Match history by the entering entity's attribute.
    #[serde(rename = "per_correlation_key", alias = "per_correlation_attr")]
    PerCorrelationAttr {
        /// Attribute supplying the canonical correlation key.
        attr: String,
    },
}

/// A Boolean prerequisite evaluated before a block or module accepts an entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DependencyExpr {
    /// The named step has completed.
    StepCompleted {
        /// Canonical block or module path.
        path: String,
    },
    /// At least one matching delivery has occurred on the channel.
    SignalReceived {
        /// Signal channel name.
        channel: String,
    },
    /// A compiled expression evaluates to true.
    ExprGuard {
        /// Boolean expression in the target block's lexical scope.
        expr: Expr,
    },
    /// Every rule must hold.
    AllOf {
        /// Required expressions.
        rules: Vec<DependencyExpr>,
    },
    /// At least one rule must hold.
    AnyOf {
        /// Alternative expressions.
        rules: Vec<DependencyExpr>,
    },
    /// At least a threshold number of rules must hold.
    AtLeast {
        /// Required number of satisfied rules.
        k: u32,
        /// Candidate expressions.
        of: Vec<DependencyExpr>,
    },
    /// The expression must be false.
    Not {
        /// Expression to negate.
        rule: Box<DependencyExpr>,
    },
    /// The other step or module must have no current occupants.
    ConflictsWith {
        /// Canonical block or module path.
        path: String,
    },
}

impl DependencyExpr {
    /// Visits the expression and every child in declared order.
    pub fn visit<'a>(&'a self, visitor: &mut impl FnMut(&'a Self)) {
        visitor(self);
        match self {
            Self::AllOf { rules } | Self::AnyOf { rules } | Self::AtLeast { of: rules, .. } => {
                for rule in rules {
                    rule.visit(visitor);
                }
            }
            Self::Not { rule } => rule.visit(visitor),
            _ => {}
        }
    }
}

/// Named gating rule attached to a canonical block or module path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DependencyRule {
    /// Unique rule identifier.
    pub id: String,
    /// Canonical block or module path whose entry is gated.
    pub target: String,
    /// History used for matching step completions and signal deliveries.
    #[serde(default)]
    pub scope: DependencyScope,
    /// Required prerequisite expression.
    pub requires: DependencyExpr,
    /// Optional explanation for model readers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}
