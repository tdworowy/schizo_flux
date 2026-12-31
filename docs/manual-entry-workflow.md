# Example manual trade-entry workflow

This workflow uses Milestone 4 to review historical simulations, Milestone 3 to watch for current signals and Milestone 2 to review local validation. The user decides whether to enter a proposal manually in the MT5 demo terminal. All example prices and quantities are synthetic.

## 1. Prepare matching inputs

Copy `config/strategy-example.toml` to a new local file such as `config/strategy-local.toml`. Set the exact demo symbol, strategy parameters, a positive `trading.magic_number` and your chosen local risk limits. Keep `allow_orders = false` and set `account.expected_server` to the demo server.

The EA reports an estimated tick age with second-resolution clock uncertainty. Set `risk.max_quote_age_ms` to a value that accommodates the estimate and your freshness requirements. A value of 20 ms is too short for the current estimate.

Copy `config/simulation-settings.example.toml` to `config/simulation-local.toml`. Set the instrument constraints, account currency, tick value, starting balance, spread model, slippage and commission for the scenario you want to test.

Choose a historical JSON Lines file for the same symbol. The [synthetic example](../examples/simulation-events.jsonl) uses `EURUSD.pro`. For another symbol, use data for that symbol. See the [event format](milestone-3-status.md#event-format).

## 2. Simulate and review the strategy

Run the simulation from the package directory using the same strategy configuration you will use for watching.

```powershell
cargo run -- --runtime-dir .runtime/simulation simulate run --config config/strategy-local.toml --settings config/simulation-local.toml --events examples/simulation-events.jsonl
cargo run -- --runtime-dir .runtime/simulation simulate reports
```

Replace the event path with your chosen file when appropriate. The synthetic sequence provides a small walkthrough. Its signals depend on the configured threshold and stops.

Review the report's signal decisions, rejected checks, fills, costs, equity and drawdown. Inspect or export a saved report using its ID.

```powershell
cargo run -- --runtime-dir .runtime/simulation simulate report $reportId
cargo run -- --runtime-dir .runtime/simulation simulate report $reportId --json report.json
```

Set `$reportId` to the printed ID. The JSON export requires a new file. The [simulation guide](milestone-4-status.md) describes the assumptions and limitations. Historical results inform your decision about whether to continue. The simulator does not activate the watcher.

## 3. Watch current quotes

If you decide to continue, start the bridge with the matching EA attached to the demo chart.

```powershell
cargo run -- run --config config/strategy-local.toml
```

In another terminal, start the watcher with the same strategy configuration.

```powershell
cargo run -- strategy watch --config config/strategy-local.toml
```

The watcher waits for a threshold crossing and prints a locally reviewed proposal when one occurs. It samples the latest quote once per second and can miss crossings between samples.

## 4. Review the current proposal

In a third terminal, list proposals and inspect the ID printed by the watcher.

```powershell
cargo run -- proposals
cargo run -- proposal $proposalId
```

Set `$proposalId` to the actual proposal ID. Inspect `intent`, `report.quote`, `report.checks`, `report.estimated_risk` and `report.risk_currency`. Confirm that `current_state` is still `valid_for_review` and that all checks passed. Review any stale or rejected result before considering a trade.

The local result does not guarantee broker acceptance. Prices may have moved. If needed, use the manual dry-run command in the [README](../README.md#milestone-2-commands) to check the intended values against the latest view.

An illustrative proposal could contain these synthetic values.

| Field | Example |
|---|---|
| Symbol | `EURUSD.pro` |
| Side | `buy` |
| Volume | `0.10` lots |
| Stop-loss price | `1.08000` |
| Take-profit price | `1.09000` |
| Submitted | `false` |

Use the values in your actual reviewed proposal.

## 5. Enter the trade manually in MT5

If you independently decide to proceed on the demo account, open **New Order** in MT5 using F9. Select the exact symbol and the market order type offered by the terminal. Enter the reviewed volume and stop-loss and take-profit prices, where supported.

Confirm the demo account, current bid and ask, side, volume and stop levels before choosing **Buy** or **Sell**. The user makes the final decision and clicks the order button in MT5. Schizo Flux does not submit the order.

Check the MT5 Trade tab for the actual position and its protective levels after entry. See the [MetaTrader 5 order-entry guide](https://www.metatrader5.com/en/terminal/help/trading/performing_deals).
