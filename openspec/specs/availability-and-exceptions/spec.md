# availability-and-exceptions Specification

## Purpose

Defines the unified event-driven availability and interrupt system for work schedules (shifts, breaks, vacations), machine breakdowns (MTBF/MTTR), interruption policies, and structured exception routing and signaling.

## Requirements

### Requirement: Event-driven Schedule for shifts, breaks, and vacations
The framework SHALL provide a composable `Schedule` primitive that models recurring shifts (e.g., 09:00–17:00), intra-shift breaks, holiday/vacation blackouts, and time-varying capacity profiles by scheduling only exact transition events on the Future Event List.

#### Scenario: Shift break and vacation blackout transitions
- **WHEN** a `Processor` is bound to a Mon–Fri 09:00–17:00 schedule with a 12:00–12:30 lunch break and a vacation blackout on `2026-01-09`
- **THEN** the block transitions to `off_shift` at 12:00, resumes at 12:30, transitions to `off_shift` at 17:00, and remains `off_shift` throughout `2026-01-09` without polling

### Requirement: Composable FailureModel for breakdowns and repairs
The framework SHALL allow attaching one or more `FailureModel` components to any `Processor` or `ResourcePool` supporting calendar-time, busy-time, or cycle-count MTBF triggers, dynamic MTTR durations, and optional maintenance `ResourcePool` seizure before repair begins.

#### Scenario: Busy-time breakdown requiring maintenance technician
- **WHEN** a `Processor` with a busy-time MTBF failure model accumulates its sampled busy ticks and requires 1 unit from `maintenance_crew`
- **THEN** the `Processor` transitions to `down`, requests 1 `maintenance_crew` unit, starts the MTTR repair timer once acquired, and releases the technician upon recovery

### Requirement: Deterministic InterruptPolicy on availability loss
Every interruptible block SHALL apply an explicit `InterruptPolicy` (`FinishCurrent`, `PauseAndResume`, `AbortAndRequeue`, or `AbortToException`) whenever a breakdown, scheduled break, or capacity preemption occurs mid-processing.

#### Scenario: PauseAndResume preserves remaining processing time
- **WHEN** a `Processor` running a 100-tick job experiences a 30-tick breakdown at 60 ticks elapsed under `PauseAndResume`
- **THEN** the job freezes with 40 ticks remaining and completes exactly 40 ticks after the breakdown ends

#### Scenario: FinishCurrent defers off-shift transition until job completes
- **WHEN** a scheduled break begins while a `Processor` is mid-job under `FinishCurrent`
- **THEN** the current job finishes normally before the `Processor` enters `off_shift`

### Requirement: Exception routing and reactive signaling
Blocks SHALL support an optional `exception` output port and reactive exception signals so aborted entities or explicit exception effects can be deterministically routed to scrap/rework paths and trigger downstream control reactions.

#### Scenario: Breakdown aborts entity to exception port
- **WHEN** a `Processor` configured with `AbortToException` experiences a breakdown while holding an entity
- **THEN** the entity is routed out through the block's `exception` output port and an `ExceptionRaised` signal is emitted to subscribed guards
