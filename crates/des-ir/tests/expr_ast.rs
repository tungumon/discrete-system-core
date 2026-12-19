//! Expression AST, Effect, and static dependency extraction tests (TDD RED step for task 2.2).

use des_ir::{
    extract_dependencies, BinaryOp, BlockStateKind, Dependency, Effect, Expr, RuntimeCommandSpec,
    TransitionPolicy, UnaryOp, Value, VarScope,
};

#[test]
fn expr_variants_round_trip_json() {
    let exprs = vec![
        Expr::lit_int(7),
        Expr::lit_float(2.5),
        Expr::lit_bool(true),
        Expr::lit_str("rush"),
        Expr::lit_duration(120),
        Expr::var(VarScope::Local, "wip"),
        Expr::var(VarScope::Global, "emergency_stop"),
        Expr::entity_attr("priority"),
        Expr::PoolAvailable {
            pool: "ops".to_string(),
        },
        Expr::PoolInUse {
            pool: "ops".to_string(),
        },
        Expr::PoolCapacity {
            pool: "ops".to_string(),
        },
        Expr::PortReady {
            block: "q1".to_string(),
            port: "in".to_string(),
        },
        Expr::BlockOccupancy {
            block: "q1".to_string(),
        },
        Expr::BlockStateIs {
            block: "p1".to_string(),
            state: BlockStateKind::Down,
        },
        Expr::Now,
        Expr::unary(UnaryOp::Not, Expr::var(VarScope::Global, "emergency_stop")),
        Expr::binary(
            BinaryOp::And,
            Expr::binary(BinaryOp::Lt, Expr::var(VarScope::Local, "wip"), Expr::lit_int(10)),
            Expr::binary(BinaryOp::Eq, Expr::entity_attr("priority"), Expr::lit_int(1)),
        ),
        Expr::If {
            cond: Box::new(Expr::lit_bool(true)),
            then_expr: Box::new(Expr::lit_duration(10)),
            else_expr: Box::new(Expr::lit_duration(20)),
        },
        Expr::Min {
            left: Box::new(Expr::lit_int(3)),
            right: Box::new(Expr::lit_int(5)),
        },
        Expr::Max {
            left: Box::new(Expr::lit_int(3)),
            right: Box::new(Expr::lit_int(5)),
        },
        Expr::Clamp {
            value: Box::new(Expr::lit_int(15)),
            min: Box::new(Expr::lit_int(0)),
            max: Box::new(Expr::lit_int(10)),
        },
        Expr::Uniform {
            min: Box::new(Expr::lit_float(1.0)),
            max: Box::new(Expr::lit_float(5.0)),
        },
        Expr::Normal {
            mean: Box::new(Expr::lit_float(10.0)),
            std_dev: Box::new(Expr::lit_float(2.0)),
        },
        Expr::Exponential {
            mean: Box::new(Expr::lit_float(100.0)),
        },
        Expr::Triangular {
            min: Box::new(Expr::lit_float(5.0)),
            mode: Box::new(Expr::lit_float(10.0)),
            max: Box::new(Expr::lit_float(20.0)),
        },
        Expr::Bernoulli {
            p: Box::new(Expr::lit_float(0.1)),
        },
    ];

    for expr in exprs {
        let json = serde_json::to_string(&expr).expect("serialize expr");
        let parsed: Expr = serde_json::from_str(&json).expect("deserialize expr");
        assert_eq!(parsed, expr);
    }
}

#[test]
fn effects_round_trip_json() {
    let effects = vec![
        Effect::SetVar {
            scope: VarScope::Local,
            name: "wip".to_string(),
            value: Expr::lit_int(0),
        },
        Effect::IncVar {
            scope: VarScope::Global,
            name: "total_done".to_string(),
            delta: Expr::lit_int(1),
        },
        Effect::SetEntityAttr {
            name: "reworked".to_string(),
            value: Expr::Lit {
                value: Value::Bool(true),
            },
        },
        Effect::RaiseException {
            code: "QUALITY_FAIL".to_string(),
            message: "Tolerance exceeded".to_string(),
        },
        Effect::Command {
            command: RuntimeCommandSpec::SetEnabled {
                block: "p2".to_string(),
                enabled: false,
                transition_policy: TransitionPolicy::Drain,
            },
        },
        Effect::Conditional {
            cond: Expr::binary(BinaryOp::Gt, Expr::var(VarScope::Local, "wip"), Expr::lit_int(5)),
            then_effects: vec![Effect::IncVar {
                scope: VarScope::Local,
                name: "alarms".to_string(),
                delta: Expr::lit_int(1),
            }],
            else_effects: vec![],
        },
    ];

    for eff in effects {
        let json = serde_json::to_string(&eff).expect("serialize effect");
        let parsed: Effect = serde_json::from_str(&json).expect("deserialize effect");
        assert_eq!(parsed, eff);
    }
}

#[test]
fn extract_dependencies_collects_exact_static_read_set() {
    let guard = Expr::binary(
        BinaryOp::And,
        Expr::binary(
            BinaryOp::And,
            Expr::binary(BinaryOp::Lt, Expr::var(VarScope::Local, "wip"), Expr::lit_int(10)),
            Expr::unary(UnaryOp::Not, Expr::var(VarScope::Global, "emergency_stop")),
        ),
        Expr::If {
            cond: Box::new(Expr::binary(
                BinaryOp::Ge,
                Expr::PoolAvailable {
                    pool: "forklift".to_string(),
                },
                Expr::lit_int(1),
            )),
            then_expr: Box::new(Expr::PortReady {
                block: "buf_out".to_string(),
                port: "in".to_string(),
            }),
            else_expr: Box::new(Expr::binary(
                BinaryOp::And,
                Expr::binary(
                    BinaryOp::Lt,
                    Expr::BlockOccupancy {
                        block: "q_alt".to_string(),
                    },
                    Expr::lit_int(3),
                ),
                Expr::unary(
                    UnaryOp::Not,
                    Expr::BlockStateIs {
                        block: "p_main".to_string(),
                        state: BlockStateKind::Down,
                    },
                ),
            )),
        },
    );

    let deps = extract_dependencies(&guard);
    assert!(deps.contains(&Dependency::Var {
        scope: VarScope::Local,
        name: "wip".to_string(),
    }));
    assert!(deps.contains(&Dependency::Var {
        scope: VarScope::Global,
        name: "emergency_stop".to_string(),
    }));
    assert!(deps.contains(&Dependency::Pool {
        name: "forklift".to_string(),
    }));
    assert!(deps.contains(&Dependency::Port {
        block: "buf_out".to_string(),
        port: "in".to_string(),
    }));
    assert!(deps.contains(&Dependency::BlockOccupancy {
        block: "q_alt".to_string(),
    }));
    assert!(deps.contains(&Dependency::BlockState {
        block: "p_main".to_string(),
    }));
    assert_eq!(deps.len(), 6);
}
