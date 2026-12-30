# Milestone 3 implementation plan

## Goal

Add a deterministic strategy interface that produces reviewable trade proposals. The user sees the proposals in the CLI and can inspect the reasons for acceptance or rejection. No broker orders are submitted.

See the [implementation status](milestone-3-status.md) for the available commands and verification results.

## Steps

1. Define a Rust market-event model and strategy interface independent of MT5. Include the event timestamp, symbol and relevant quote data.
2. Define a strategy output containing a proposal or no action. Reuse the Milestone 2 proposal and local validation types.
3. Pass each proposal through the same local checks used for manual proposals. Record the strategy name, input reference, validation result and creation time.
4. Present strategy proposals through `trader proposals` and `trader proposal <id>`. Include the source and reasons, including when a proposal was rejected.
5. Add a deterministic test harness with fixed event sequences. Test repeatable output, no-action results, stale inputs and duplicate proposal handling.

## Acceptance criteria

- The same strategy and input sequence produce the same proposals.
- The user can inspect proposal details and validation results in the CLI.
- Strategy output cannot submit, modify or close broker orders.
