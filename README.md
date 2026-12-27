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

`halt` persists the local halt flag across restarts. `resume` clears it. Neither command enables trading. No current command submits trades. MT5 trade preflight remains in Milestone 5.

## Roadmap

| Milestone | Outcome |
|---|---|
| [2 — Manual proposals](docs/milestone-2-plan.md) | Review locally validated trade proposals in the CLI |
| [3 — Strategy proposals](docs/milestone-3-plan.md) | Review deterministic strategy-generated proposals |
| [4 — Backtesting and paper simulation](docs/milestone-4-plan.md) | Review simulated trades, assumptions and results |
| [5 — Controlled broker execution](docs/milestone-5-plan.md) | Introduce explicitly confirmed demo orders and reconciliation |

Milestones 2–4 never submit, modify or close broker orders. Live-account trading remains outside scope.

## Current limitations

The hello acknowledgement requests diagnostic telemetry and reports session authorization as pending. The full Milestone 0 session acceptance criteria remain open. No trade submission or modification is implemented. The EA has been compiled, and the updated quote-age reporting still needs verification in the demo terminal.

See the [protocol](docs/protocol.md), [Milestone 1 plan](docs/milestone-1-plan.md), [Milestone 2 status](docs/milestone-2-status.md) and [demo checklist](docs/demo-test-checklist.md).

## Checks

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
