# Milestone 4 implementation status

The simulator replays a single-symbol quote sequence through the Milestone 3 strategy and local proposal checks. It maintains simulated positions and balances and saves reproducible reports in SQLite. It has no connection to the MT5 bridge.

## Run the synthetic example

From the package directory, use a separate runtime directory for simulation history.

```powershell
cargo run -- --runtime-dir .runtime/simulation simulate run --config config/simulation-strategy.example.toml --settings config/simulation-settings.example.toml --events examples/simulation-events.jsonl
cargo run -- --runtime-dir .runtime/simulation simulate reports
```

The run prints its report ID, summary, signal decisions and fills. To inspect or export a saved report, replace the ID below.

```powershell
cargo run -- --runtime-dir .runtime/simulation simulate report <id>
cargo run -- --runtime-dir .runtime/simulation simulate report <id> --json report.json
```

The run command also accepts `--json <new-file>`. Export requires a new file to avoid overwriting existing data. The report is saved in the journal before export.

## Inputs and assumptions

- The strategy configuration supplies the symbol, strategy parameters, magic number and local risk limits. The included values are synthetic examples.
- The [event format](milestone-3-status.md#event-format) uses ordered JSON Lines with decimal bid and ask values. Prices must align with the configured tick size. Duplicate ticks, reversed timestamps and mismatched symbols are rejected.
- The settings file supplies starting balance, account currency, instrument constraints, tick value per lot, commission per lot per side and slippage in ticks.
- `spread_mode = "recorded"` uses the event's bid and ask. `spread_mode = "fixed_ticks"` derives ask from bid using the required `spread_ticks` value.
- A signal is reviewed against a synthetic account and the modeled quote. Additional checks include entry and stop slippage, round-trip commission and available equity for the entry commission.
- Entries fill on the signal quote with adverse slippage. Existing stops and targets are checked on later quotes. A triggered exit fills at the available bid or ask with adverse slippage, including gaps.
- Positions still open at the end remain open and are marked at the final bid or ask. Equity includes their unrealized P&L. Entry commission is deducted on opening and exit commission on closing.

The simulator assumes a constant account-currency tick value and hedging-style positions. It does not model margin, financing, currency conversion, liquidity or movement between quotes. Drawdown uses equity sampled after each event. Simulated results depend on these assumptions and the supplied data.

## Reports

Reports contain the input reference, settings, strategy and risk parameters, signal reviews, modeled checks, fills, open positions and summary metrics. The input reference identifies the supplied sequence. Retain the original event file to reproduce the run.

The same inputs and settings produce the same report ID and content. Repeating a run reuses the saved report. The live halt flag and strategy cursor do not affect simulations.

## Verification

- [x] Deterministic replay and report persistence.
- [x] Recorded and fixed spread, slippage, commission and stop-gap tests.
- [x] Buy and sell exits, open-position marking and risk rejection tests.
- [x] CLI report retrieval and JSON export tests.
- [ ] Compare selected results with matching MT5 Strategy Tester data and assumptions.

See the [Milestone 4 plan](milestone-4-plan.md) and [architecture](architecture.md).
