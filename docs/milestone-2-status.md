# Milestone 2 implementation status

The roadmap now assigns Milestones 2–4 to proposal review and simulation. Broker execution, including demo orders, is deferred to [Milestone 5](milestone-5-plan.md). The changes below describe the current implementation.

## Implemented

- Typed market-order intents and lifecycle transitions.
- SQLite command and event journal, including persistent halt state.
- Startup recovery marks possibly dispatched commands as unknown.
- Local dry-run checks for demo account metadata, quote freshness, symbol constraints, stop distance, ownership and configured risk limits.
- CLI commands for dry-run, halt and recent journal entries.

## Try the local dry-run

Use your own demo values for the placeholders below.

```text
trader dry-run market-order --config config/example.toml --symbol <symbol> --side <buy|sell> --volume <decimal> --sl <decimal> [--tp <decimal>]
trader journal
trader halt
trader status
```

From the package directory, use `cargo run --` before each command if the binary is not installed. The default example config leaves risk limits unset and orders disabled. Dry-run results are journaled under the selected runtime directory.

`halt` persists the flag across restarts. A reset command has not been implemented.

## Still pending

- Full session acceptance remains open from Milestone 0. The CLI currently rejects every dry-run at the session check.
- MT5 preflight and margin results are unavailable. The risk estimate uses the reported tick size and value and needs demo-terminal verification.
- Verify the MT5 tick timestamp's time basis before using it for quote-age checks in execution.
- Proposal listing and inspection commands remain to be added. Proposal review status will be separated from future execution eligibility.
- Demo order dispatch, ticket-based close and SL/TP modification, trade-event processing and broker-history reconciliation are deferred to Milestone 5.
- No command can submit a trade in the current build.
