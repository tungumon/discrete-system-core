# ModelIR Reference (`schema_version = "1.0.0"`)

`ModelIR` is the single language-agnostic contract shared by `des-ir`, `des-validator`, `des-core`, `des-py`, `des-mcp`, and `python/des_framework`.

Machine-readable schema: [`docs/schema/model-ir.schema.json`](../schema/model-ir.schema.json).

## Top-Level Fields

| Field | Type | Required | Purpose |
| :--- | :--- | :---: | :--- |
| `schema_version` | `string` | No (default `"1.0.0"`) | Interchange schema version |
| `name` | `string` | Yes | Model identifier |
| `calendar_anchor` | `{ start_utc, tick_unit } \| null` | No | Maps integer ticks to UTC wall-clock dates |
| `entity_schemas` | `map<string, EntitySchema>` | No | Declared attribute types per entity type |
| `variables` | `VariableSpec[]` | No | Root (global) variables; composites must import explicitly |
| `pools` | `ResourcePoolSpec[]` | No | Root (global) resource pools |
| `schedules` | `ScheduleSpec[]` | No | Root availability schedules (shifts, breaks, vacations) |
| `blueprints` | `map<string, CompositeBlueprint>` | No | Reusable composition-only module templates |
| `blocks` | `BlockSpec[]` | Yes | Top-level block instances |
| `edges` | `EdgeSpec[]` | Yes | Directed `output -> input` connections |
| `scheduled_commands` | `ScheduledCommandSpec[]` | No | Pre-scheduled atomic runtime mutations |

## The 8 Flow Primitives (+ `composite`)

| `kind` | Ports | Purpose |
| :--- | :--- | :--- |
| `source` | `out` | Generates entities using `interarrival` duration expression |
| `queue` | `in`, `out` | Holds `0..capacity` entities (`null` = unbounded) with `discipline` |
| `processor` | `in`, `out`, optional `exception` | Holds up to `capacity` entities for dynamic `duration` ticks |
| `sink` | `in` | Terminal block recording lead-time breakdown & exits |
| `combiner` | N inputs matching `recipe`, `out` | Zero-time kitting (`container`) or assembly (`transform`) |
| `splitter` | `in`, 1+ outputs | Zero-time lossless `unpack` or `disassemble` |
| `seize` | `in`, `out` | Zero-time acquisition of `units` from `pool` by `priority` |
| `release` | `in`, `out` | Zero-time release of `units` back to `pool` |
| `composite` | Blueprint `external_ports` | Flattened instance of a named `CompositeBlueprint` |

## Expression AST (`Expr`)

Tagged by `"op"`:
- Literals & refs: `lit`, `var` (`scope: "local" | "global"`), `entity_attr`, `pool_available`, `pool_in_use`, `pool_capacity`, `port_ready`, `block_occupancy`, `block_state_is`, `now`
- Operators & control: `unary` (`neg`, `not`, `abs`, `floor`, `ceil`, `round`), `binary` (`add`, `sub`, `mul`, `div`, `mod`, `eq`, `ne`, `lt`, `le`, `gt`, `ge`, `and`, `or`), `if`, `min`, `max`, `clamp`
- Stochastic (seeded per block): `uniform`, `normal`, `exponential`, `triangular`, `bernoulli`

## Effects (`Effect`)

Tagged by `"action"`: `set_var`, `inc_var`, `set_entity_attr`, `raise_exception`, `command`, `conditional`.

## Runtime Commands (`RuntimeCommandSpec`)

Tagged by `"cmd"`: `connect`, `disconnect`, `set_enabled`, `set_capacity`, `swap_schedule`, `swap_routing`, `swap_discipline`.

All mutations execute atomically between event ticks and respect `transition_policy` (`"drain"` or `"preempt"`).
