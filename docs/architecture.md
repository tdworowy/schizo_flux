# Architecture

Schizo Flux is a Rust CLI and a read-only MQL5 Expert Advisor (EA) for reviewing trade proposals against MT5 demo-account data. Milestones 2 and 3 generate local proposals. Broker execution is reserved for Milestone 7.

## Components and data flow

```text
MT5 terminal
  └─ RustTradingBridge EA
       └─ JSON Lines telemetry
            └─ Rust bridge
                 └─ runtime view (.runtime/view.json)
                      ├─ read-only CLI views
                      └─ proposal workflows
                           ├─ manual intent
                           └─ strategy event → signal → intent
                                └─ local risk checks
                                     └─ SQLite journal
                                          └─ proposal review CLI
```

The EA reads account, symbol, quote, position and pending-order data. The Rust bridge receives telemetry, builds the current view and publishes it to disk. Separate CLI processes read that view. The proposal and strategy commands write their results to the journal in the selected runtime directory.

The bridge handles one terminal session at a time. The EA publishes the latest quote on its timer and refreshes the other snapshots periodically. The quote stream can omit intervening ticks.

## Rust modules

| Module | Responsibility |
|---|---|
| [main.rs](../src/main.rs) | Declares modules, invokes the CLI and reports command failures. |
| [cli.rs](../src/cli.rs) | Parses commands and options, coordinates workflows and formats JSON output. Runs the strategy watcher. |
| [config.rs](../src/config.rs) | Loads TOML, applies supported environment overrides and validates configuration. |
| [domain.rs](../src/domain.rs) | Defines decimal values and typed account, symbol, quote, position and order snapshots. |
| [protocol.rs](../src/protocol.rs) | Defines the bridge message envelope, payload types for the initial exchange and protocol constants. |
| [bridge.rs](../src/bridge.rs) | Receives and decodes messages, applies telemetry to the view and publishes updates. |
| [runtime.rs](../src/runtime.rs) | Owns the current view, freshness state, runtime files and structured logs. |
| [execution.rs](../src/execution.rs) | Defines market intents, sides, decimal parsing and order-state types used by the journal. |
| [risk.rs](../src/risk.rs) | Evaluates local proposal checks and returns a report with reasons and snapshot context. |
| [strategy.rs](../src/strategy.rs) | Defines market events and the strategy interface, generates threshold-crossing signals and connects them to local validation. |
| [proposal.rs](../src/proposal.rs) | Models saved proposals and derives their current review state from the report and runtime view. |
| [journal.rs](../src/journal.rs) | Persists proposals, events, halt state and strategy cursors in SQLite. |
| [simulation.rs](../src/simulation.rs) | Replays historical quote events, models simulated fills and balances, and produces reports. |

The [MQL5 EA](../mql5/Experts/RustTradingBridge.mq5) owns terminal-specific data collection and timer handling. See the [protocol reference](protocol.md) for message fields and timing.

## Runtime state

The default runtime directory is `.runtime`. Pass `--runtime-dir <path>` before the command to use another directory. Processes that share data must use the same directory.

| File | Purpose |
|---|---|
| `view.json` | Latest published telemetry and local receipt times. The bridge replaces the file when publishing. |
| `trader.jsonl` | Structured bridge log entries, one JSON object per line. |
| `trader.sqlite3` | Proposal records and review events, halt state, live strategy cursors and simulation reports. |

Runtime files can contain account and position data. They are excluded from Git by default. Keep replay data in a separate runtime directory when it should not appear in the live proposal history.

`View::state` reports `disconnected`, `synchronizing`, `stale` or `diagnostic_current`. It considers the connection, heartbeat and receipt times of required snapshots. Proposal validation also checks the estimated tick age. See [protocol.md](protocol.md) for the limits of that estimate.

## Proposal lifecycle

1. A manual dry-run constructs a `MarketIntent`. A strategy constructs one when its event sequence produces a signal.
2. `risk::evaluate` checks the intent against the supplied view, configuration, local halt flag and evaluation time.
3. The journal stores the intent and report. Strategy proposals also include their parameters and input events.
4. `proposals` and `proposal <id>` return the saved report and a current review state. A previously valid review can become stale or be rejected by the halt flag.

`valid_for_review`, `rejected` and `stale` describe local review. Every proposal reports `submitted = false`. There is no broker submission, modification or closing path in the current build.

## Strategy processing

`Strategy::evaluate` consumes a previous event and a new `MarketEvent`. The included threshold strategy returns a signal, no action or a duplicate. It resets the baseline after an excessive event gap. The live polling cursor is scoped to the strategy parameters and symbol and resets when the bridge session changes.

`strategy watch` samples the current view once per second. `strategy replay` consumes a JSON Lines file and leaves the live cursor unchanged. Replay can generate deterministic signal identities, while review results depend on the runtime snapshot and evaluation time. Repeated inputs reuse the stored proposal. Historical ticks that do not match the current runtime quote cannot pass local review.

## Further reading

- [Development conventions](development.md)
- [Milestone 2 status](milestone-2-status.md)
- [Milestone 3 status](milestone-3-status.md)
- [Roadmap and specification](../oanda_tms_rust_trading_system_spec.md)
