//! Expression VM, scoped VariableStore, SubscriptionTable, and zero-polling signal tests (TDD RED step for task 4.2).

use std::collections::BTreeMap;

use des_core::expr_vm::{eval_expr, EvalCtx};
use des_core::reactive::{Signal, SubscriptionTable};
use des_core::variables::VariableStore;
use des_ir::{
    BinaryOp, BlockId, BlockStateKind, Expr, ModuleId, PoolId, PortId, Tick, UnaryOp, Value,
    VarScope,
};
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;

#[test]
fn variable_store_isolates_sibling_module_locals_and_shares_explicit_globals() {
    let mut store = VariableStore::new();
    let g_stop = store.define_global("emergency_stop", Value::Bool(false));
    let cell_a = ModuleId(1);
    let cell_b = ModuleId(2);
    let a_wip = store.define_local(cell_a, "wip", Value::Int(0));
    let b_wip = store.define_local(cell_b, "wip", Value::Int(0));
    store.bind_global_import(cell_a, "emergency_stop", g_stop);

    assert_ne!(a_wip, b_wip);
    store.set(a_wip, Value::Int(7));
    assert_eq!(store.get(a_wip), Some(&Value::Int(7)));
    assert_eq!(store.get(b_wip), Some(&Value::Int(0)));

    assert_eq!(store.resolve(cell_a, VarScope::Global, "emergency_stop"), Some(g_stop));
    assert_eq!(store.resolve(cell_b, VarScope::Global, "emergency_stop"), None);
    store.set(g_stop, Value::Bool(true));
    assert_eq!(store.get(g_stop), Some(&Value::Bool(true)));
}

#[test]
fn expr_vm_evaluates_arithmetic_boolean_entity_and_distributions() {
    let mut store = VariableStore::new();
    let m = ModuleId(0);
    let wip = store.define_local(m, "wip", Value::Int(6));
    let mut entity_attrs = BTreeMap::new();
    entity_attrs.insert("complexity".to_string(), Value::Int(3));

    let mut pools = BTreeMap::new();
    pools.insert("ops".to_string(), (2_u32, 1_u32, 3_u32)); // avail=2, in_use=1, cap=3
    let ctx = EvalCtx {
        now: Tick(500),
        module: m,
        vars: &store,
        entity_attrs: Some(&entity_attrs),
        pool_stats: &pools,
        port_ready: &BTreeMap::new(),
        block_occupancy: &BTreeMap::new(),
        block_states: &BTreeMap::new(),
    };
    let mut rng = ChaCha8Rng::seed_from_u64(42);

    let dur = Expr::binary(BinaryOp::Mul, Expr::lit_int(10), Expr::entity_attr("complexity"));
    assert_eq!(eval_expr(&dur, &ctx, &mut rng).unwrap(), Value::Int(30));

    let guard = Expr::binary(
        BinaryOp::And,
        Expr::binary(BinaryOp::Lt, Expr::var(VarScope::Local, "wip"), Expr::lit_int(10)),
        Expr::binary(
            BinaryOp::Ge,
            Expr::PoolAvailable {
                pool: "ops".to_string(),
            },
            Expr::lit_int(1),
        ),
    );
    assert_eq!(eval_expr(&guard, &ctx, &mut rng).unwrap(), Value::Bool(true));
    assert_eq!(
        eval_expr(&Expr::unary(UnaryOp::Not, guard), &ctx, &mut rng).unwrap(),
        Value::Bool(false)
    );
    assert_eq!(eval_expr(&Expr::Now, &ctx, &mut rng).unwrap(), Value::Duration(500));

    let sample = eval_expr(
        &Expr::Uniform {
            min: Box::new(Expr::lit_float(2.0)),
            max: Box::new(Expr::lit_float(4.0)),
        },
        &ctx,
        &mut rng,
    )
    .unwrap();
    match sample {
        Value::Float(x) => assert!((2.0..4.0).contains(&x)),
        other => panic!("expected Float, got {other:?}"),
    }

    let _ = (wip, BlockStateKind::Idle);
}

#[test]
fn subscription_table_wakes_only_subscribed_ports_on_signal() {
    let mut subs = SubscriptionTable::new();
    let v_wip = des_ir::VarId(1);
    let v_other = des_ir::VarId(2);
    let p_target = PortId(10);
    let p_unrelated = PortId(20);
    let pool_op = PoolId(3);
    let b_down = BlockId(4);

    subs.subscribe_var(v_wip, p_target);
    subs.subscribe_var(v_other, p_unrelated);
    subs.subscribe_pool(pool_op, p_target);
    subs.subscribe_block_state(b_down, p_unrelated);

    assert_eq!(subs.subscribers_for(&Signal::VarChanged(v_wip)), vec![p_target]);
    assert_eq!(subs.subscribers_for(&Signal::PoolChanged(pool_op)), vec![p_target]);
    assert_eq!(
        subs.subscribers_for(&Signal::BlockStateChanged(b_down)),
        vec![p_unrelated]
    );
    assert_eq!(subs.polling_events_count(), 0);
}
