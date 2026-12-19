# Spec Delta: Takt Line Execution

## Purpose

Defines zero-polling event-driven pulsed (takt) assembly line execution in `des-ir`, `des-validator`, and `des-core`, covering Stop-and-Fix and Push-Through (`EndOfLineOnly` and `DownstreamIfEligible` carryover) modes, developer-defined `TaskGraph` (PERT precedence and geometric/process lock constraints), static validation, and Takt KPIs.

## ADDED Requirements

### Requirement: Event-Driven Zero-Polling Takt Coordination
The simulation engine SHALL coordinate synchronous multi-station takt pulses using FEL events only (`polling_events_count() == 0`), advancing entities from the last station to the first atomically on each pulse.

#### Scenario: Synchronized pulse advances all stations on exact takt interval
- **WHEN** a 3-station `TaktLine` with `takt_time = 60` ticks runs with every station completing work in `<= 60` ticks
- **THEN** stations shift synchronously at ticks `60, 120, 180, ...`, no entity leaves a station before its takt pulse, and `polling_events_count()` remains `0`.

### Requirement: Stop-and-Fix (Andon) Mode
When a `TaktLine` is configured with `TaktMode::StopAndFix`, the takt pulse SHALL hold reactively whenever one or more stations still have unfinished work at the scheduled takt tick, and SHALL fire immediately when the last unfinished station completes.

#### Scenario: Overrun station holds entire line and records Andon stop time
- **WHEN** Station 2 requires `75` ticks during a `60`-tick takt cycle under `StopAndFix`
- **THEN** all stations hold until tick `75`, shift synchronously at tick `75`, zero unfinished work escapes downstream, `andon_stop_count` increments by `1`, and `andon_stop_ticks` increases by `15`.

### Requirement: Push-Through Mode with Configurable Carryover
When a `TaktLine` is configured with `TaktMode::PushThrough`, the takt pulse SHALL fire at the exact scheduled takt tick, preempt any still-busy stations, record remaining work and open tasks on the advancing entity, and apply the configured `CarryoverPolicy` (`EndOfLineOnly` or `DownstreamIfEligible`).

#### Scenario: Push-Through with EndOfLineOnly accumulates traveled work for End-of-Line bay
- **WHEN** Station 1 requires `80` ticks in a `60`-tick takt cycle under `PushThrough { carryover: EndOfLineOnly }`
- **THEN** the entity advances to Station 2 at tick `60` carrying `20` ticks of remaining work for Station 1's task, downstream takt stations do not execute that carried-over task, and the `EndOfLineReworkBay` completes the `20` ticks of outstanding work at the end of the line.

#### Scenario: Push-Through with DownstreamIfEligible absorbs work in spare takt slack
- **WHEN** Station 1 pushes `15` ticks of unfinished task `T1` into Station 2 under `PushThrough { carryover: DownstreamIfEligible }`, Station 2 is listed as eligible for `T1`, and Station 2's own work takes `35` ticks of a `60`-tick takt
- **THEN** Station 2 executes `T1`'s remaining `15` ticks within its `25` ticks of spare takt slack (`35 + 15 = 50 <= 60`), clearing `T1` before the next pulse so zero outstanding work reaches the End-of-Line bay.

### Requirement: Developer-Defined TaskGraph (PERT Precedence and Geometric Constraints)
`ModelIR` SHALL support a declarative `TaskGraphSpec` on a `TaktLine` where developers specify tasks (`id`, `assigned_station`, `duration: Expr`, `eligible_stations`, `can_do_at_eol`), `HardPrecedence` edges (`prerequisite -> dependent`), and `BlocksAccess` geometric/process lock constraints (`closing_task` locks `target_task`) with a per-constraint `ViolationPolicy` (`ForceStopAndFix`, `TeardownPenalty(Expr)`, or `RouteToException`).

#### Scenario: HardPrecedence prevents dependent task from starting while prerequisite is open
- **WHEN** `T1 -> T2` is declared as `HardPrecedence` and `T1` is pushed unfinished into Station 2
- **THEN** Station 2 SHALL NOT execute `T2` while `T1` remains open; under `DownstreamIfEligible` (if eligible) it executes `T1` first, otherwise `T2` is deferred as outstanding work (or triggers `ForceStopAndFix` if configured).

#### Scenario: Geometric lock triggers TeardownPenalty at End-of-Line
- **WHEN** `T2` has a `BlocksAccess` constraint locking `T1` with `ViolationPolicy::TeardownPenalty(Duration(40))`, and `T2` completes while `T1` is still open
- **THEN** `constraint_violations` increments by `1`, and when the entity reaches `EndOfLineReworkBay`, executing `T1` adds the `40`-tick teardown/redo penalty on top of `T1`'s remaining work.

#### Scenario: Geometric lock with RouteToException diverts impossible unit
- **WHEN** `T2` has a `BlocksAccess` constraint locking `T1` with `ViolationPolicy::RouteToException`, and `T2` completes while `T1` is still open (or `T1` has `can_do_at_eol = false` upon reaching End-of-Line)
- **THEN** `constraint_violations` increments by `1` and the entity is routed out of the `exception` port instead of normal completion.

#### Scenario: Geometric lock with ForceStopAndFix overrides Push-Through
- **WHEN** a `PushThrough` line has a constraint with `ViolationPolicy::ForceStopAndFix` that would be violated by pushing an entity out of its station
- **THEN** the Takt coordinator holds the line reactively (as in `StopAndFix`) until the constrained task finishes, then resumes normal `PushThrough` on subsequent pulses.

### Requirement: Static Validation of Takt Lines and PERT Task Graphs
`des-validator` SHALL statically validate every `TaktLine` and `TaskGraphSpec` before simulation build, emitting structured `Diagnostic` errors for invalid configurations.

#### Scenario: Cycle in PERT TaskGraph rejected at build time
- **WHEN** a developer submits a `TaskGraphSpec` containing a precedence cycle (`T1 -> T2 -> T1`)
- **THEN** `des-validator` rejects the model with a structured diagnostic identifying the cycle path before any simulation is created.

#### Scenario: Unknown station or task reference rejected at build time
- **WHEN** a task or constraint references a non-existent station ID or task ID, or `takt_time == 0`
- **THEN** `des-validator` rejects the model with a clear diagnostic pointing to the offending field.

### Requirement: Takt Line Observability and KPIs
The observability module SHALL expose per-line Takt KPIs (`takt_cycles`, `andon_stop_ticks`, `andon_stop_count`, `traveled_work_ticks`, `traveled_work_entities`, `constraint_violations`, `eol_rework_ticks`) inspectable at any simulation tick and included in KPI snapshots.

#### Scenario: Inspecting Takt KPIs after a deterministic run
- **WHEN** a simulation containing a `TaktLine` finishes running with a fixed seed
- **THEN** querying the observability report returns exact, reproducible values for all Takt KPIs matching the simulated stops, carried-over ticks, constraint violations, and End-of-Line rework time.
