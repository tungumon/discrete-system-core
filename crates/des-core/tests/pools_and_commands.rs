//! ResourcePool priority waitlist and atomic SimCommand queue tests (TDD RED step for task 4.3).

use des_core::command::{CommandQueue, RuntimeCommand};
use des_core::pool::ResourcePoolRuntime;
use des_ir::{BlockId, EdgeSpec, PoolId, PortDirection, Tick, TransitionPolicy};
use des_validator::{DiagnosticCode, TopologyView};

#[test]
fn resource_pool_allocates_waiters_by_priority_then_fifo() {
    let mut pool = ResourcePoolRuntime::new(PoolId(0), "operator", 2, TransitionPolicy::Drain);
    assert!(pool.try_acquire(1, Tick(0)));
    assert!(pool.try_acquire(1, Tick(0)));
    assert_eq!(pool.available(), 0);
    assert!(!pool.try_acquire(1, Tick(10)));

    pool.enqueue_waiter(BlockId(10), 1, 5, Tick(10)); // low priority
    pool.enqueue_waiter(BlockId(11), 1, 1, Tick(12)); // high priority, earlier
    pool.enqueue_waiter(BlockId(12), 1, 1, Tick(15)); // high priority, later

    let woken = pool.release(1, Tick(20));
    assert_eq!(woken, vec![BlockId(11)]);
    assert_eq!(pool.in_use(), 2);

    let woken2 = pool.release(1, Tick(30));
    assert_eq!(woken2, vec![BlockId(12)]);

    let woken3 = pool.release(1, Tick(40));
    assert_eq!(woken3, vec![BlockId(10)]);
}

#[test]
fn resource_pool_capacity_shrink_honors_drain_and_preempt() {
    let mut pool = ResourcePoolRuntime::new(PoolId(1), "crew", 5, TransitionPolicy::Drain);
    assert!(pool.try_acquire(4, Tick(0)));
    assert_eq!(pool.in_use(), 4);

    // Shrink to 2 under Drain: active holders finish, no new grants until in_use < 2.
    let preempted = pool.set_capacity(2, TransitionPolicy::Drain, Tick(10));
    assert_eq!(preempted, 0);
    assert_eq!(pool.capacity(), 2);
    assert_eq!(pool.in_use(), 4);
    assert_eq!(pool.available(), 0);
    assert!(!pool.try_acquire(1, Tick(11)));

    // Release 2 -> in_use = 2 (still full).
    assert!(pool.release(2, Tick(20)).is_empty());
    assert!(!pool.try_acquire(1, Tick(21)));

    // Release 1 -> in_use = 1 (now 1 unit available).
    assert!(pool.release(1, Tick(30)).is_empty());
    assert_eq!(pool.available(), 1);
    assert!(pool.try_acquire(1, Tick(31)));

    // Shrink to 1 under Preempt: reports 1 preempted unit excess.
    let preempted_excess = pool.set_capacity(1, TransitionPolicy::Preempt, Tick(40));
    assert_eq!(preempted_excess, 1);
}

#[test]
fn command_queue_validates_connect_atomically_and_rejects_cycles() {
    let mut topo = TopologyView::new();
    topo.add_block("a", true);
    topo.add_port("a", "in", PortDirection::Input, Some("Part".into()));
    topo.add_port("a", "out", PortDirection::Output, Some("Part".into()));
    topo.add_block("b", true);
    topo.add_port("b", "in", PortDirection::Input, Some("Part".into()));
    topo.add_port("b", "out", PortDirection::Output, Some("Part".into()));
    topo.add_edge("a", "out", "b", "in");

    let mut q = CommandQueue::new();
    q.push(RuntimeCommand::Connect(EdgeSpec {
        boundary_contract: None,
        from_block: "b".into(),
        from_port: "out".into(),
        to_block: "a".into(),
        to_port: "in".into(),
        active: true,
    }));

    let cmds = q.drain();
    assert_eq!(cmds.len(), 1);
    match &cmds[0] {
        RuntimeCommand::Connect(edge) => {
            let err = des_validator::validate_dynamic_connect(
                &topo,
                &edge.from_block,
                &edge.from_port,
                &edge.to_block,
                &edge.to_port,
            )
            .expect_err("must reject cycle");
            assert_eq!(err.code, DiagnosticCode::ZeroTimeCycle);
        }
        other => panic!("unexpected cmd: {other:?}"),
    }
}
