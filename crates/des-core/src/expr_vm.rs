//! Native Rust Expression AST evaluator with zero host-language callbacks.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use des_ir::{BinaryOp, BlockStateKind, Expr, ModuleId, Tick, UnaryOp, Value};
use rand::Rng;
use rand_chacha::ChaCha8Rng;
use thiserror::Error;

use crate::variables::VariableStore;

/// Error returned when evaluating a compiled [`Expr`] fails at runtime.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum EvalError {
    /// Referenced variable is not bound in scope.
    #[error("unbound variable '{0}'")]
    UnboundVariable(String),
    /// Referenced entity attribute is missing.
    #[error("missing entity attribute '{0}'")]
    MissingAttribute(String),
    /// Referenced pool is not available in context.
    #[error("unknown resource pool '{0}'")]
    UnknownPool(String),
    /// Type mismatch encountered during evaluation.
    #[error("type error: {0}")]
    TypeError(String),
    /// Division or modulo by zero.
    #[error("division by zero")]
    DivisionByZero,
}

/// Read-only evaluation context passed into [`eval_expr`].
pub struct EvalCtx<'a> {
    /// Current integer simulation clock tick.
    pub now: Tick,
    /// Owning lexical module ID.
    pub module: ModuleId,
    /// Scoped variable store.
    pub vars: &'a VariableStore,
    /// Optional current entity attributes.
    pub entity_attrs: Option<&'a BTreeMap<String, Value>>,
    /// Map of pool name -> `(available, in_use, capacity)`.
    pub pool_stats: &'a BTreeMap<String, (u32, u32, u32)>,
    /// Map of `(block, port)` -> ready boolean.
    pub port_ready: &'a BTreeMap<(String, String), bool>,
    /// Map of block name -> current occupancy.
    pub block_occupancy: &'a BTreeMap<String, u32>,
    /// Map of block name -> current operational state.
    pub block_states: &'a BTreeMap<String, BlockStateKind>,
}

/// Evaluates `expr` deterministically using `ctx` and the owning block's isolated RNG stream.
pub fn eval_expr(
    expr: &Expr,
    ctx: &EvalCtx<'_>,
    rng: &mut ChaCha8Rng,
) -> Result<Value, EvalError> {
    match expr {
        Expr::Lit { value } => Ok(value.clone()),
        Expr::Var { scope, name } => {
            let id = ctx
                .vars
                .resolve(ctx.module, *scope, name)
                .ok_or_else(|| EvalError::UnboundVariable(name.clone()))?;
            ctx.vars
                .get(id)
                .cloned()
                .ok_or_else(|| EvalError::UnboundVariable(name.clone()))
        }
        Expr::EntityAttr { name } => ctx
            .entity_attrs
            .and_then(|m| m.get(name))
            .cloned()
            .ok_or_else(|| EvalError::MissingAttribute(name.clone())),
        Expr::PoolAvailable { pool } => {
            let (avail, _, _) = ctx
                .pool_stats
                .get(pool)
                .ok_or_else(|| EvalError::UnknownPool(pool.clone()))?;
            Ok(Value::Int(*avail as i64))
        }
        Expr::PoolInUse { pool } => {
            let (_, in_use, _) = ctx
                .pool_stats
                .get(pool)
                .ok_or_else(|| EvalError::UnknownPool(pool.clone()))?;
            Ok(Value::Int(*in_use as i64))
        }
        Expr::PoolCapacity { pool } => {
            let (_, _, cap) = ctx
                .pool_stats
                .get(pool)
                .ok_or_else(|| EvalError::UnknownPool(pool.clone()))?;
            Ok(Value::Int(*cap as i64))
        }
        Expr::PortReady { block, port } => Ok(Value::Bool(
            ctx.port_ready
                .get(&(block.clone(), port.clone()))
                .copied()
                .unwrap_or(false),
        )),
        Expr::BlockOccupancy { block } => Ok(Value::Int(
            ctx.block_occupancy.get(block).copied().unwrap_or(0) as i64,
        )),
        Expr::BlockStateIs { block, state } => Ok(Value::Bool(
            ctx.block_states.get(block).copied() == Some(*state),
        )),
        Expr::Now => Ok(Value::Duration(ctx.now.0)),
        Expr::Unary { unary_op, expr } => {
            let v = eval_expr(expr, ctx, rng)?;
            match unary_op {
                UnaryOp::Not => Ok(Value::Bool(!as_bool(&v)?)),
                UnaryOp::Neg => match v {
                    Value::Int(x) => Ok(Value::Int(-x)),
                    Value::Float(x) => Ok(Value::Float(-x)),
                    Value::Duration(x) => Ok(Value::Int(-(x as i64))),
                    other => Err(EvalError::TypeError(format!("cannot negate {other:?}"))),
                },
                UnaryOp::Abs => match v {
                    Value::Int(x) => Ok(Value::Int(x.abs())),
                    Value::Float(x) => Ok(Value::Float(x.abs())),
                    Value::Duration(x) => Ok(Value::Duration(x)),
                    other => Err(EvalError::TypeError(format!("cannot abs {other:?}"))),
                },
                UnaryOp::Floor => Ok(Value::Int(as_f64(&v)?.floor() as i64)),
                UnaryOp::Ceil => Ok(Value::Int(as_f64(&v)?.ceil() as i64)),
                UnaryOp::Round => Ok(Value::Int(as_f64(&v)?.round() as i64)),
            }
        }
        Expr::Binary {
            binary_op,
            left,
            right,
        } => eval_binary(*binary_op, left, right, ctx, rng),
        Expr::If {
            cond,
            then_expr,
            else_expr,
        } => {
            if as_bool(&eval_expr(cond, ctx, rng)?)? {
                eval_expr(then_expr, ctx, rng)
            } else {
                eval_expr(else_expr, ctx, rng)
            }
        }
        Expr::Min { left, right } => {
            let a = as_f64(&eval_expr(left, ctx, rng)?)?;
            let b = as_f64(&eval_expr(right, ctx, rng)?)?;
            Ok(Value::Float(a.min(b)))
        }
        Expr::Max { left, right } => {
            let a = as_f64(&eval_expr(left, ctx, rng)?)?;
            let b = as_f64(&eval_expr(right, ctx, rng)?)?;
            Ok(Value::Float(a.max(b)))
        }
        Expr::Clamp { value, min, max } => {
            let v = as_f64(&eval_expr(value, ctx, rng)?)?;
            let lo = as_f64(&eval_expr(min, ctx, rng)?)?;
            let hi = as_f64(&eval_expr(max, ctx, rng)?)?;
            Ok(Value::Float(v.clamp(lo, hi)))
        }
        Expr::Uniform { min, max } => {
            let lo = as_f64(&eval_expr(min, ctx, rng)?)?;
            let hi = as_f64(&eval_expr(max, ctx, rng)?)?;
            let u: f64 = rng.gen();
            Ok(Value::Float(lo + (hi - lo) * u))
        }
        Expr::Normal { mean, std_dev } => {
            let m = as_f64(&eval_expr(mean, ctx, rng)?)?;
            let s = as_f64(&eval_expr(std_dev, ctx, rng)?)?.max(0.0);
            let u1 = rng.gen::<f64>().max(f64::MIN_POSITIVE);
            let u2 = rng.gen::<f64>();
            let z = (-2.0 * u1.ln()).sqrt() * (TAU * u2).cos();
            Ok(Value::Float(m + s * z))
        }
        Expr::Exponential { mean } => {
            let m = as_f64(&eval_expr(mean, ctx, rng)?)?.max(0.0);
            let u = rng.gen::<f64>().max(f64::MIN_POSITIVE);
            Ok(Value::Float(-m * u.ln()))
        }
        Expr::Triangular { min, mode, max } => {
            let a = as_f64(&eval_expr(min, ctx, rng)?)?;
            let c = as_f64(&eval_expr(mode, ctx, rng)?)?;
            let b = as_f64(&eval_expr(max, ctx, rng)?)?;
            if (b - a).abs() < f64::EPSILON {
                return Ok(Value::Float(a));
            }
            let fc = (c - a) / (b - a);
            let u = rng.gen::<f64>();
            let sample = if u < fc {
                a + (u * (b - a) * (c - a)).max(0.0).sqrt()
            } else {
                b - ((1.0 - u) * (b - a) * (b - c)).max(0.0).sqrt()
            };
            Ok(Value::Float(sample))
        }
        Expr::Bernoulli { p } => {
            let prob = as_f64(&eval_expr(p, ctx, rng)?)?.clamp(0.0, 1.0);
            Ok(Value::Bool(rng.gen::<f64>() < prob))
        }
    }
}

fn eval_binary(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    ctx: &EvalCtx<'_>,
    rng: &mut ChaCha8Rng,
) -> Result<Value, EvalError> {
    // Short-circuit boolean operators.
    if op == BinaryOp::And {
        let l = as_bool(&eval_expr(left, ctx, rng)?)?;
        if !l {
            return Ok(Value::Bool(false));
        }
        return Ok(Value::Bool(as_bool(&eval_expr(right, ctx, rng)?)?));
    }
    if op == BinaryOp::Or {
        let l = as_bool(&eval_expr(left, ctx, rng)?)?;
        if l {
            return Ok(Value::Bool(true));
        }
        return Ok(Value::Bool(as_bool(&eval_expr(right, ctx, rng)?)?));
    }

    let lv = eval_expr(left, ctx, rng)?;
    let rv = eval_expr(right, ctx, rng)?;
    match op {
        BinaryOp::Eq => Ok(Value::Bool(values_eq(&lv, &rv))),
        BinaryOp::Ne => Ok(Value::Bool(!values_eq(&lv, &rv))),
        BinaryOp::Lt => Ok(Value::Bool(as_f64(&lv)? < as_f64(&rv)?)),
        BinaryOp::Le => Ok(Value::Bool(as_f64(&lv)? <= as_f64(&rv)?)),
        BinaryOp::Gt => Ok(Value::Bool(as_f64(&lv)? > as_f64(&rv)?)),
        BinaryOp::Ge => Ok(Value::Bool(as_f64(&lv)? >= as_f64(&rv)?)),
        BinaryOp::Add => eval_num_pair(&lv, &rv, |a, b| a + b, |a, b| a + b),
        BinaryOp::Sub => eval_num_pair(&lv, &rv, |a, b| a - b, |a, b| a - b),
        BinaryOp::Mul => eval_num_pair(&lv, &rv, |a, b| a * b, |a, b| a * b),
        BinaryOp::Div => {
            let b = as_f64(&rv)?;
            if b == 0.0 {
                return Err(EvalError::DivisionByZero);
            }
            Ok(Value::Float(as_f64(&lv)? / b))
        }
        BinaryOp::Mod => match (&lv, &rv) {
            (Value::Int(a), Value::Int(b)) => {
                if *b == 0 {
                    return Err(EvalError::DivisionByZero);
                }
                Ok(Value::Int(a % b))
            }
            _ => {
                let b = as_f64(&rv)?;
                if b == 0.0 {
                    return Err(EvalError::DivisionByZero);
                }
                Ok(Value::Float(as_f64(&lv)? % b))
            }
        },
        BinaryOp::And | BinaryOp::Or => unreachable!(),
    }
}

fn eval_num_pair(
    lv: &Value,
    rv: &Value,
    int_op: fn(i64, i64) -> i64,
    float_op: fn(f64, f64) -> f64,
) -> Result<Value, EvalError> {
    match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(int_op(*a, *b))),
        (Value::Duration(a), Value::Duration(b)) => {
            let res = int_op(*a as i64, *b as i64).max(0) as u64;
            Ok(Value::Duration(res))
        }
        (Value::Duration(a), Value::Int(b)) => Ok(Value::Int(int_op(*a as i64, *b))),
        (Value::Int(a), Value::Duration(b)) => Ok(Value::Int(int_op(*a, *b as i64))),
        _ => Ok(Value::Float(float_op(as_f64(lv)?, as_f64(rv)?))),
    }
}

fn values_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Duration(x), Value::Duration(y)) => x == y,
        _ => match (as_f64(a), as_f64(b)) {
            (Ok(x), Ok(y)) => (x - y).abs() < 1e-12,
            _ => false,
        },
    }
}

/// Coerces a scalar value into a boolean strictly.
pub fn as_bool(v: &Value) -> Result<bool, EvalError> {
    match v {
        Value::Bool(b) => Ok(*b),
        other => Err(EvalError::TypeError(format!("expected Bool, got {other:?}"))),
    }
}

/// Coerces a numeric or duration value into `f64`.
pub fn as_f64(v: &Value) -> Result<f64, EvalError> {
    match v {
        Value::Int(x) => Ok(*x as f64),
        Value::Float(x) => Ok(*x),
        Value::Duration(x) => Ok(*x as f64),
        other => Err(EvalError::TypeError(format!("expected numeric value, got {other:?}"))),
    }
}

/// Coerces a numeric or duration expression result into non-negative integer ticks.
pub fn as_duration_ticks(v: &Value) -> Result<u64, EvalError> {
    match v {
        Value::Duration(x) => Ok(*x),
        Value::Int(x) if *x >= 0 => Ok(*x as u64),
        Value::Float(x) if *x >= 0.0 => Ok(x.round() as u64),
        other => Err(EvalError::TypeError(format!(
            "expected non-negative duration, got {other:?}"
        ))),
    }
}
