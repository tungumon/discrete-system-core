//! Unit tests covering `des-ir` types, TickUnit conversions, and full Expr dependency extraction.

use des_ir::{
    extract_dependencies, BlockStateKind, Dependency, DependencySet, Expr, TickUnit, UnaryOp,
    Value, ValueType, VarScope,
};

#[test]
fn tick_unit_and_value_type_conversions() {
    assert_eq!(TickUnit::Microsecond.millis_per_tick(), None);
    assert_eq!(TickUnit::Millisecond.millis_per_tick(), Some(1));
    assert_eq!(TickUnit::Second.millis_per_tick(), Some(1_000));
    assert_eq!(TickUnit::Minute.millis_per_tick(), Some(60_000));
    assert_eq!(TickUnit::Hour.millis_per_tick(), Some(3_600_000));

    assert_eq!(TickUnit::Microsecond.micros_per_tick(), 1);
    assert_eq!(TickUnit::Millisecond.micros_per_tick(), 1_000);
    assert_eq!(TickUnit::Second.micros_per_tick(), 1_000_000);
    assert_eq!(TickUnit::Minute.micros_per_tick(), 60_000_000);
    assert_eq!(TickUnit::Hour.micros_per_tick(), 3_600_000_000);

    assert_eq!(Value::Int(1).value_type(), ValueType::Int);
    assert_eq!(Value::Float(1.0).value_type(), ValueType::Float);
    assert_eq!(Value::Bool(true).value_type(), ValueType::Bool);
    assert_eq!(Value::Str("a".into()).value_type(), ValueType::Str);
    assert_eq!(Value::Duration(5).value_type(), ValueType::Duration);
}

#[test]
fn dependency_set_and_all_expr_variants() {
    let mut ds = DependencySet::default();
    assert!(ds.is_empty());
    assert_eq!(ds.len(), 0);

    let exprs = vec![
        Expr::PoolInUse { pool: "p1".into() },
        Expr::PoolCapacity { pool: "p2".into() },
        Expr::PortReady { block: "b1".into(), port: "in".into() },
        Expr::BlockOccupancy { block: "b2".into() },
        Expr::BlockStateIs { block: "b3".into(), state: BlockStateKind::Busy },
        Expr::unary(UnaryOp::Abs, Expr::var(VarScope::Local, "v1")),
        Expr::Min { left: Box::new(Expr::var(VarScope::Global, "v2")), right: Box::new(Expr::lit_int(1)) },
        Expr::Max { left: Box::new(Expr::lit_int(1)), right: Box::new(Expr::var(VarScope::Local, "v3")) },
        Expr::Clamp {
            value: Box::new(Expr::var(VarScope::Local, "v4")),
            min: Box::new(Expr::lit_int(0)),
            max: Box::new(Expr::lit_int(10)),
        },
        Expr::If {
            cond: Box::new(Expr::Bernoulli { p: Box::new(Expr::var(VarScope::Local, "p_var")) }),
            then_expr: Box::new(Expr::Exponential { mean: Box::new(Expr::var(VarScope::Local, "m_var")) }),
            else_expr: Box::new(Expr::Triangular {
                min: Box::new(Expr::lit_float(1.0)),
                mode: Box::new(Expr::var(VarScope::Local, "mode_var")),
                max: Box::new(Expr::lit_float(5.0)),
            }),
        },
        Expr::Uniform {
            min: Box::new(Expr::lit_float(0.0)),
            max: Box::new(Expr::var(VarScope::Local, "u_var")),
        },
        Expr::Normal {
            mean: Box::new(Expr::var(VarScope::Local, "n_var")),
            std_dev: Box::new(Expr::lit_float(1.0)),
        },
    ];

    for e in &exprs {
        ds.extend(extract_dependencies(e));
    }
    assert!(!ds.is_empty());
    assert!(ds.contains(&Dependency::Pool { name: "p1".into() }));
    assert!(ds.contains(&Dependency::Pool { name: "p2".into() }));
    assert!(ds.contains(&Dependency::Port { block: "b1".into(), port: "in".into() }));
    assert!(ds.contains(&Dependency::BlockOccupancy { block: "b2".into() }));
    assert!(ds.contains(&Dependency::BlockState { block: "b3".into() }));
    assert_eq!(ds.iter().count(), ds.len());
}
