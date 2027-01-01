# Milestone 3 implementation status

The strategy-proposal workflow is implemented. Strategy output is limited to local proposals and no-action decisions. Broker execution remains assigned to [Milestone 7](milestone-7-plan.md).

## Implemented

- An MT5-independent `MarketEvent` and `Strategy` interface.
- A deterministic `threshold_cross_v1` example with explicit parameters.
- Shared local validation and SQLite history for manual and strategy proposals.
- Strategy provenance containing the parameters, previous and current events, and a stable input reference.
- CLI polling, continuous watching, fixed-sequence replay and cursor reset.
- Duplicate suppression using a stable proposal identifier. Repeated inputs return the original saved review.
- Session changes and excessive event gaps reset the live crossing baseline.

The strategy produces a signal only when the bid crosses the configured threshold. A buy crosses from below to at or above the threshold. A sell crosses from above to at or below it. The configured volume and stops are copied into the proposal. This example has no return objective.

## Event format

Replay accepts UTF-8 JSON Lines. Each line contains one event with decimal prices as strings.

```json
{"observed_at_ms":1700000000000,"symbol":"EURUSD.pro","tick_time_msc":1700000000000,"bid":"1.08450","ask":"1.08460"}
```

`observed_at_ms` is the observation timestamp in Unix milliseconds. `tick_time_msc` is the source tick timestamp in milliseconds in the source's time basis. Events must use the configured symbol and arrive in timestamp order. Identical ticks are ignored. The [example sequence](../examples/threshold-events.jsonl) is synthetic.

Replay uses the supplied sequence for signal generation and the current runtime view for local validation. A historical tick that does not match the current runtime quote cannot pass review. Replay can write proposals to the selected journal, so the README uses a separate runtime directory for the example.

Signal intent and input identifiers are deterministic. Review timestamps and validation results depend on the runtime snapshot and evaluation time. A repeated input retains its original stored review.

## Verification

- [x] Unit tests for repeatability, crossings, no action, duplicates, gaps and invalid ordering.
- [x] CLI integration tests for polling, persistence, replay deduplication, historical input, session reset and halt behavior.
- [x] Rust formatting, tests and Clippy.
- [ ] Observe a live watcher against the OANDA demo terminal with locally chosen parameters.

The watcher samples the latest available quote once per second. It can miss crossings between samples. Full historical replay, simulated fills and performance metrics belong to [Milestone 4](milestone-4-plan.md).
