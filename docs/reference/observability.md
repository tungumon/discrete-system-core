# Observability, KPIs & Trace Reference

Every block and `ResourcePool` owns encapsulated statistics updated **strictly on state transitions** (zero polling). Calling any inspection method at tick `t` performs a **virtual flush on read**, adding `t - last_transition_tick` to the active state bucket without mutating simulation state.

Warm-up reset (`reset_stats(at_tick)`) clears accumulated counters and resets the measurement window to `at_tick` without disturbing in-flight entities, schedules, or failure timers.

## Per-Block KPIs (`BlockKpiSnapshot`)

Let:
- `scheduled_ticks = elapsed_ticks - off_shift_ticks - disabled_ticks`
- `quality_total = exits + exceptions`

| Field | Formula / Meaning |
| :--- | :--- |
| `block_path` | Hierarchical block path (e.g., `"line_a/ws_1/p"`) |
| `at_tick` | Query integer simulation tick |
| `elapsed_ticks` | `at_tick - stats_start` |
| `current_state` | `idle`, `busy`, `blocked`, `starved`, `down`, `off_shift`, or `disabled` |
| `utilization` | `busy_ticks / elapsed_ticks` (`0.0` if `elapsed_ticks == 0`) |
| `effective_efficiency` | `busy_ticks / scheduled_ticks` (excludes off-shift/breaks/vacations/disabled) |
| `availability` | `(scheduled_ticks - down_ticks) / scheduled_ticks` (`1.0` if `scheduled_ticks == 0`) |
| `blocked_ratio` | `blocked_ticks / elapsed_ticks` |
| `starved_ratio` | `starved_ticks / elapsed_ticks` |
| `down_ratio` | `down_ticks / elapsed_ticks` |
| `throughput` | `exits / elapsed_ticks` (entities per tick) |
| `yield_rate` | `exits / quality_total` (`1.0` if `quality_total == 0`) |
| `oee` | `clamp(availability * effective_efficiency * yield_rate, 0.0, 1.0)` |
| `current_wip` | Current entity occupancy at `at_tick` |
| `max_wip` | Peak occupancy since start or last warm-up reset |
| `avg_wip` | `occupancy_time_sum / elapsed_ticks` |
| `entries` | Total entity entries |
| `exits` | Total normal entity exits |
| `aborted` | Total aborted job attempts |
| `exceptions` | Total exceptions raised/routed |
| `latency_min` | Minimum block sojourn time in ticks (`null` if no exits) |
| `latency_max` | Maximum block sojourn time in ticks (`null` if no exits) |
| `latency_avg` | Mean block sojourn time in ticks (`null` if no exits) |
| `latency_p50` | 50th percentile (median) sojourn time in ticks |
| `latency_p95` | 95th percentile sojourn time in ticks |

## Composite Module Rollups (`ModuleKpiSnapshot`)

Aggregated across all descendant primitive blocks under a `CompositeBlock` path in `ModuleTree`:

| Field | Meaning |
| :--- | :--- |
| `module_path` | Hierarchical module path (or `"root"`) |
| `at_tick` | Query integer simulation tick |
| `block_count` | Number of descendant primitive blocks |
| `total_exits` | Exits from the module's terminal descendant block |
| `total_exceptions` | Sum of `exceptions` across all descendant blocks |
| `avg_utilization` | Mean `utilization` across descendant blocks |
| `avg_effective_efficiency` | Mean `effective_efficiency` across descendant blocks |
| `avg_availability` | Mean `availability` across descendant blocks |
| `max_blocked_ratio` | Peak `blocked_ratio` across descendant blocks (bottleneck indicator) |
| `max_starved_ratio` | Peak `starved_ratio` across descendant blocks |
| `total_wip` | Sum of `current_wip` across descendant blocks |

## Resource Pool KPIs (`PoolKpiSnapshot`)

| Field | Formula / Meaning |
| :--- | :--- |
| `pool_key` | Resolved key (`global::<name>` or `local::<module>::<name>`) |
| `at_tick` | Query integer simulation tick |
| `capacity` | Configured unit capacity at `at_tick` |
| `in_use` | Currently seized units |
| `available` | `saturating_sub(capacity, in_use)` |
| `utilization` | `busy_unit_ticks / capacity_unit_ticks` (`0.0` if `capacity_unit_ticks == 0`) |
| `total_seizes` | Total successful seize grants |
| `contention_count` | Total acquire attempts blocked by insufficient capacity |
| `avg_wait_ticks` | Average waitlist delay across queued grants in ticks |

## Structured Event Trace (`TraceEvent`)

When tracing is enabled (`enable_tracing(true)`), every recorded entry contains:

```json
{
  "tick": 120,
  "kind": "state_change",
  "block": "line_a/ws_1/p",
  "details": "Idle -> Busy"
}
```

Supported `kind` values: `state_change`, `transfer`, `breakdown`, `repair`, `exception`, `dynamic_mutation`.
