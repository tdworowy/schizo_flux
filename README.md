# Schizo Flux

Read-only Rust and MQL5 bridge for the [OANDA TMS trading system specification](oanda_tms_rust_trading_system_spec.md).

## Run the bridge

From the package directory, review `config/example.toml` and set `market.symbol` to the exact symbol in your demo terminal. The example symbol is a placeholder.

Optional environment overrides are `TRADER_SYMBOL`, `TRADER_EXPECTED_SERVER` and `TRADER_HEARTBEAT_TIMEOUT_MS`.

```powershell
cargo run -- run --config config/example.toml
```

Compile [the EA](mql5/Experts/RustTradingBridge.mq5) in MetaEditor and attach it to a demo chart. Set its `InpSymbol` input to the configured symbol, or leave it empty when the chart uses that symbol. Use the latest compiled EA after each source change.

The bridge publishes its current view and JSON Lines logs under `.runtime`. These files contain local account and position data and are excluded from Git.

## Read-only commands

Run these in a second terminal from the same package directory.

```powershell
cargo run -- status
cargo run -- account
cargo run -- quote EURUSD.pro
cargo run -- positions
cargo run -- orders
cargo run -- logs --follow
```

For a different runtime directory, pass `--runtime-dir <path>` before the command in both terminals. Views report `synchronizing`, `stale`, `disconnected` or `diagnostic_current` as appropriate. A quote's MT5 tick timestamp can remain old when the market is closed.

## Milestone 2 commands

Set `$symbol`, `$side` (`buy` or `sell`), `$volume` and `$stopLoss` to your intended demo values before running the dry-run template. Optionally add `--tp $takeProfit`.

For a proposal to pass local review, copy `config/example.toml` to a local config file. Set `trading.magic_number`, `risk.allowed_symbols`, `risk.max_order_volume`, `risk.max_bot_positions`, `risk.max_total_volume_per_symbol`, `risk.max_risk_per_trade` and `risk.max_quote_age_ms` explicitly. Keep `allow_orders = false`. Choose limits appropriate to your own demo account. The example deliberately leaves these limits unset. Use your local config path in the command below.

```powershell
cargo run -- dry-run market-order --config $configPath --symbol $symbol --side $side --volume $volume --sl $stopLoss
cargo run -- proposals
cargo run -- proposal $proposalId
cargo run -- journal
cargo run -- status
cargo run -- halt
cargo run -- resume
```

Set `$configPath` to your local config file and `$proposalId` to the `id` returned by the dry-run. Run the bridge with the same config and matching EA symbol. Recompile the EA after source updates so it reports tick age. The dry-run saves its checks in `.runtime/trader.sqlite3`. `valid_for_review` means the local checks passed, `rejected` identifies failed checks, and `stale` indicates expired or unavailable market data. Saved output preserves the original report and shows the current review state separately.

`halt` persists the local halt flag across restarts. `resume` clears it. Neither command enables trading. No current command submits trades. MT5 trade preflight remains in Milestone 7.

## Milestone 3 strategy proposals

The included `threshold_cross_v1` strategy is a deterministic example. It proposes a buy when the bid crosses upward through the configured threshold, or a sell when the bid crosses downward. Volume and protective stops come from the configuration. The example parameters are synthetic and are not trading recommendations.

Try a fixed sequence without an MT5 terminal using a separate runtime directory.

```powershell
cargo run -- --runtime-dir .runtime/replay-demo strategy replay --config config/strategy-example.toml --events examples/threshold-events.jsonl
cargo run -- --runtime-dir .runtime/replay-demo proposals
```

Replay records proposals in that directory. Historical events without a matching current runtime quote cannot pass local review. Repeating the same inputs returns the stored proposal with `already_recorded = true`. Replay does not change the live polling cursor.

For current quotes, copy `config/strategy-example.toml` to a local file such as `config/strategy-local.toml`. Set the symbol, strategy parameters and explicit risk limits as described in Milestone 2. Keep `allow_orders = false`. Run the bridge with the same config and matching EA symbol.

```powershell
cargo run -- run --config config/strategy-local.toml
```

In another terminal, watch for proposals and review them.

```powershell
cargo run -- strategy watch --config config/strategy-local.toml
```

In a third terminal, use the returned proposal ID for inspection.

```powershell
cargo run -- proposals
cargo run -- proposal $proposalId
```

`watch` prints new proposals and waits while the runtime view is unavailable. Stop it with Ctrl+C. `strategy poll --config <file>` processes one current quote. `strategy reset --config <file>` clears that strategy's polling cursor while preserving proposal history.

The watcher samples the latest quote once per second. It can miss crossings between samples. A session change or a gap longer than `max_event_gap_ms` resets the crossing baseline. Repeated ticks produce no new proposal. All signals use the same local checks as manual proposals, and every proposal remains unsubmitted.

See the [Milestone 3 status](docs/milestone-3-status.md) for verification details and the [event format](docs/milestone-3-status.md#event-format).

For an example ending in manual demo entry, see the [manual trade-entry workflow](docs/manual-entry-workflow.md).

## Milestone 4 simulation

Run the synthetic historical example without MT5.

```powershell
cargo run -- --runtime-dir .runtime/simulation simulate run --config config/simulation-strategy.example.toml --settings config/simulation-settings.example.toml --events examples/simulation-events.jsonl
cargo run -- --runtime-dir .runtime/simulation simulate reports
```

Use `simulate report <id> --json <new-file>` to export a saved report. See the [simulation guide](docs/milestone-4-status.md) for assumptions, limitations and commands.

## Roadmap

| Milestone | Outcome |
|---|---|
| [2 — Manual proposals](docs/milestone-2-plan.md) | Review locally validated trade proposals in the CLI |
| [3 — Strategy proposals](docs/milestone-3-plan.md) | Review deterministic strategy-generated proposals |
| [4 — Backtesting and paper simulation](docs/milestone-4-plan.md) | Review simulated trades, assumptions and results |
| [5 — Strategy generation](docs/milestone-5-plan.md) | Generate, simulate and select candidate strategy configurations |
| [6 — Terminal user interface](docs/milestone-6-plan.md) | Browse proposals, candidates and simulation reports in the terminal |
| [7 — Controlled broker execution](docs/milestone-7-plan.md) | Introduce explicitly confirmed demo orders and reconciliation |

Milestones 2–6 never submit, modify or close broker orders. Live-account trading remains outside scope.

## Current limitations

The hello acknowledgement requests diagnostic telemetry and reports session authorization as pending. The full Milestone 0 session acceptance criteria remain open. No trade submission or modification is implemented. The EA has been compiled, and the updated quote-age reporting still needs verification in the demo terminal.

See the [architecture](docs/architecture.md), [development conventions](docs/development.md), [protocol](docs/protocol.md), [Milestone 1 plan](docs/milestone-1-plan.md), [Milestone 2 status](docs/milestone-2-status.md) and [demo checklist](docs/demo-test-checklist.md).

## Checks

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
