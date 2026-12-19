//! Typed Expression AST, deterministic lifecycle effects, and static dependency extraction.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::RuntimeCommandSpec;
use crate::types::{BlockStateKind, Value};

/// Lexical scope selector for variable references and mutations.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VarScope {
    /// Variable declared in the current module or model root scope.
    Local,
    /// Variable declared at model root and explicitly imported by a composite blueprint.
    Global,
}

/// Unary operator supported inside [`Expr`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnaryOp {
    /// Numeric negation.
    Neg,
    /// Logical negation.
    Not,
    /// Absolute value.
    Abs,
    /// Mathematical floor.
    Floor,
    /// Mathematical ceiling.
    Ceil,
    /// Round to nearest integer.
    Round,
}

/// Binary operator supported inside [`Expr`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BinaryOp {
    /// Addition.
    Add,
    /// Subtraction.
    Sub,
    /// Multiplication.
    Mul,
    /// Division.
    Div,
    /// Modulo remainder.
    Mod,
    /// Equality comparison.
    Eq,
    /// Inequality comparison.
    Ne,
    /// Less-than comparison.
    Lt,
    /// Less-than-or-equal comparison.
    Le,
    /// Greater-than comparison.
    Gt,
    /// Greater-than-or-equal comparison.
    Ge,
    /// Logical conjunction.
    And,
    /// Logical disjunction.
    Or,
}

/// Compiled expression tree evaluated natively inside the Rust simulation kernel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Expr {
    /// Constant scalar literal value.
    Lit {
        /// Literal value.
        value: Value,
    },
    /// Reference to a scoped variable.
    Var {
        /// Lexical variable scope.
        scope: VarScope,
        /// Variable identifier within the scope.
        name: String,
    },
    /// Reference to an attribute on the current entity.
    EntityAttr {
        /// Attribute identifier.
        name: String,
    },
    /// Available unit count of a named `ResourcePool`.
    PoolAvailable {
        /// Pool name in scope.
        pool: String,
    },
    /// Currently seized unit count of a named `ResourcePool`.
    PoolInUse {
        /// Pool name in scope.
        pool: String,
    },
    /// Total configured unit capacity of a named `ResourcePool`.
    PoolCapacity {
        /// Pool name in scope.
        pool: String,
    },
    /// Boolean readiness state of a block's port.
    PortReady {
        /// Target block ID or path.
        block: String,
        /// Target port name.
        port: String,
    },
    /// Current entity occupancy of a block.
    BlockOccupancy {
        /// Target block ID or path.
        block: String,
    },
    /// Boolean check comparing a block's active state against `state`.
    BlockStateIs {
        /// Target block ID or path.
        block: String,
        /// Expected block operational state.
        state: BlockStateKind,
    },
    /// Current integer simulation clock tick as a `Duration`.
    Now,
    /// Unary operation over a single operand.
    Unary {
        /// Operator tag.
        unary_op: UnaryOp,
        /// Operand expression.
        expr: Box<Expr>,
    },
    /// Binary operation over two operands.
    Binary {
        /// Operator tag.
        binary_op: BinaryOp,
        /// Left operand expression.
        left: Box<Expr>,
        /// Right operand expression.
        right: Box<Expr>,
    },
    /// Conditional ternary expression.
    If {
        /// Boolean condition expression.
        cond: Box<Expr>,
        /// Evaluated when `cond` is `true`.
        then_expr: Box<Expr>,
        /// Evaluated when `cond` is `false`.
        else_expr: Box<Expr>,
    },
    /// Minimum of two numeric expressions.
    Min {
        /// Left numeric operand.
        left: Box<Expr>,
        /// Right numeric operand.
        right: Box<Expr>,
    },
    /// Maximum of two numeric expressions.
    Max {
        /// Left numeric operand.
        left: Box<Expr>,
        /// Right numeric operand.
        right: Box<Expr>,
    },
    /// Clamps `value` to the inclusive interval `[min, max]`.
    Clamp {
        /// Input expression.
        value: Box<Expr>,
        /// Lower bound expression.
        min: Box<Expr>,
        /// Upper bound expression.
        max: Box<Expr>,
    },
    /// Continuous uniform random sample drawn from `[min, max)`.
    Uniform {
        /// Lower bound.
        min: Box<Expr>,
        /// Upper bound.
        max: Box<Expr>,
    },
    /// Normal (Gaussian) random sample parameterized by `mean` and `std_dev`.
    Normal {
        /// Distribution mean.
        mean: Box<Expr>,
        /// Distribution standard deviation (non-negative).
        std_dev: Box<Expr>,
    },
    /// Exponential random sample parameterized by `mean`.
    Exponential {
        /// Distribution mean (positive).
        mean: Box<Expr>,
    },
    /// Triangular random sample over `[min, mode, max]`.
    Triangular {
        /// Lower bound.
        min: Box<Expr>,
        /// Mode (peak).
        mode: Box<Expr>,
        /// Upper bound.
        max: Box<Expr>,
    },
    /// Bernoulli trial returning `true` with probability `p`.
    Bernoulli {
        /// Success probability in `[0.0, 1.0]`.
        p: Box<Expr>,
    },
}

impl Expr {
    /// Constructs a constant integer literal expression.
    pub fn lit_int(value: i64) -> Self {
        Expr::Lit {
            value: Value::Int(value),
        }
    }

    /// Constructs a constant floating-point literal expression.
    pub fn lit_float(value: f64) -> Self {
        Expr::Lit {
            value: Value::Float(value),
        }
    }

    /// Constructs a constant boolean literal expression.
    pub fn lit_bool(value: bool) -> Self {
        Expr::Lit {
            value: Value::Bool(value),
        }
    }

    /// Constructs a constant string literal expression.
    pub fn lit_str(value: impl Into<String>) -> Self {
        Expr::Lit {
            value: Value::Str(value.into()),
        }
    }

    /// Constructs a constant duration literal in integer simulation ticks.
    pub fn lit_duration(ticks: u64) -> Self {
        Expr::Lit {
            value: Value::Duration(ticks),
        }
    }

    /// Constructs a variable reference expression.
    pub fn var(scope: VarScope, name: impl Into<String>) -> Self {
        Expr::Var {
            scope,
            name: name.into(),
        }
    }

    /// Constructs an entity attribute reference expression.
    pub fn entity_attr(name: impl Into<String>) -> Self {
        Expr::EntityAttr { name: name.into() }
    }

    /// Constructs a unary expression.
    pub fn unary(unary_op: UnaryOp, expr: Expr) -> Self {
        Expr::Unary {
            unary_op,
            expr: Box::new(expr),
        }
    }

    /// Constructs a binary expression.
    pub fn binary(binary_op: BinaryOp, left: Expr, right: Expr) -> Self {
        Expr::Binary {
            binary_op,
            left: Box::new(left),
            right: Box::new(right),
        }
    }
}

/// Deterministic state mutation or runtime command executed on block lifecycle hooks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Effect {
    /// Assigns the evaluated value to a scoped variable.
    SetVar {
        /// Variable scope.
        scope: VarScope,
        /// Target variable name.
        name: String,
        /// Value expression.
        value: Expr,
    },
    /// Adds `delta` to a numeric scoped variable.
    IncVar {
        /// Variable scope.
        scope: VarScope,
        /// Target variable name.
        name: String,
        /// Numeric increment expression.
        delta: Expr,
    },
    /// Assigns an attribute on the current entity.
    SetEntityAttr {
        /// Attribute name.
        name: String,
        /// Value expression.
        value: Expr,
    },
    /// Emits a structured exception signal on the owning block.
    RaiseException {
        /// Stable exception code.
        code: String,
        /// Human-readable diagnostic message.
        message: String,
    },
    /// Enqueues an atomic runtime topology/capacity/policy command between ticks.
    Command {
        /// Command specification to apply atomically.
        command: RuntimeCommandSpec,
    },
    /// Executes nested effects conditionally based on `cond`.
    Conditional {
        /// Predicate expression.
        cond: Expr,
        /// Effects executed when `cond` evaluates to `true`.
        then_effects: Vec<Effect>,
        /// Effects executed when `cond` evaluates to `false`.
        #[serde(default)]
        else_effects: Vec<Effect>,
    },
}

/// Reactive state dependency extracted statically from an [`Expr`].
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "dep", rename_all = "snake_case")]
pub enum Dependency {
    /// Depends on mutations to a scoped variable.
    Var {
        /// Variable scope.
        scope: VarScope,
        /// Variable identifier.
        name: String,
    },
    /// Depends on availability/capacity changes on a resource pool.
    Pool {
        /// Pool identifier.
        name: String,
    },
    /// Depends on readiness changes on a specific block port.
    Port {
        /// Block ID or path.
        block: String,
        /// Port name.
        port: String,
    },
    /// Depends on entity occupancy changes on a block.
    BlockOccupancy {
        /// Block ID or path.
        block: String,
    },
    /// Depends on operational state transitions on a block.
    BlockState {
        /// Block ID or path.
        block: String,
    },
}

/// Deterministic set of static reactive dependencies extracted from an expression.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DependencySet {
    items: BTreeSet<Dependency>,
}

impl DependencySet {
    /// Inserts a dependency into the set.
    pub fn insert(&mut self, dep: Dependency) {
        self.items.insert(dep);
    }

    /// Returns `true` if `dep` is present in the set.
    pub fn contains(&self, dep: &Dependency) -> bool {
        self.items.contains(dep)
    }

    /// Returns the number of unique dependencies.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns `true` if there are no reactive dependencies.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Iterates over all dependencies in deterministic sorted order.
    pub fn iter(&self) -> impl Iterator<Item = &Dependency> {
        self.items.iter()
    }

    /// Merges another dependency set into `self`.
    pub fn extend(&mut self, other: DependencySet) {
        self.items.extend(other.items);
    }
}

/// Statically extracts every variable, pool, port, and block dependency read by `expr`.
///
/// Used by the zero-polling reactive engine to build its exact `SubscriptionTable`.
pub fn extract_dependencies(expr: &Expr) -> DependencySet {
    let mut deps = DependencySet::default();
    collect_deps(expr, &mut deps);
    deps
}

fn collect_deps(expr: &Expr, deps: &mut DependencySet) {
    match expr {
        Expr::Lit { .. } | Expr::EntityAttr { .. } | Expr::Now => {}
        Expr::Var { scope, name } => {
            deps.insert(Dependency::Var {
                scope: *scope,
                name: name.clone(),
            });
        }
        Expr::PoolAvailable { pool } | Expr::PoolInUse { pool } | Expr::PoolCapacity { pool } => {
            deps.insert(Dependency::Pool { name: pool.clone() });
        }
        Expr::PortReady { block, port } => {
            deps.insert(Dependency::Port {
                block: block.clone(),
                port: port.clone(),
            });
        }
        Expr::BlockOccupancy { block } => {
            deps.insert(Dependency::BlockOccupancy {
                block: block.clone(),
            });
        }
        Expr::BlockStateIs { block, .. } => {
            deps.insert(Dependency::BlockState {
                block: block.clone(),
            });
        }
        Expr::Unary { expr, .. } => collect_deps(expr, deps),
        Expr::Binary { left, right, .. }
        | Expr::Min { left, right }
        | Expr::Max { left, right }
        | Expr::Uniform { min: left, max: right }
        | Expr::Normal {
            mean: left,
            std_dev: right,
        } => {
            collect_deps(left, deps);
            collect_deps(right, deps);
        }
        Expr::If {
            cond,
            then_expr,
            else_expr,
        } => {
            collect_deps(cond, deps);
            collect_deps(then_expr, deps);
            collect_deps(else_expr, deps);
        }
        Expr::Clamp { value, min, max } => {
            collect_deps(value, deps);
            collect_deps(min, deps);
            collect_deps(max, deps);
        }
        Expr::Triangular { min, mode, max } => {
            collect_deps(min, deps);
            collect_deps(mode, deps);
            collect_deps(max, deps);
        }
        Expr::Exponential { mean } => collect_deps(mean, deps),
        Expr::Bernoulli { p } => collect_deps(p, deps),
    }
}
