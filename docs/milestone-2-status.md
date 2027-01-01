# Milestone 2 implementation status

Milestone 2 implements the local manual-proposal workflow. Broker execution, including demo orders, remains assigned to [Milestone 7](milestone-7-plan.md).

## Implemented

- `dry-run market-order` creates a manual proposal with exact decimal values and records its checks and snapshot context in SQLite.
- Local checks cover demo account metadata, symbol and quote data, quote age, volume and price constraints, stops, ownership and explicitly configured risk limits.
- `proposals` lists the 50 most recent proposals. `proposal <id>` shows a saved proposal and its current review state.
- `halt` and `resume` persist the local review halt flag. All proposal output marks `submitted` as false.
- The EA reports an estimated tick age in server time. Rust adds elapsed time since receipt when evaluating freshness. See the [protocol](protocol.md) for limitations.

## Use

Follow the [README](../README.md#milestone-2-commands) to configure local limits and run the commands. The example config intentionally leaves limits unset. Missing limits prevent a proposal from passing review.

`valid_for_review` indicates the local checks passed at evaluation time. `rejected` indicates failed checks or a local halt. `stale` indicates that the available market data or saved review has expired or become unavailable. Saved reports preserve the original result. The current state is recalculated when a proposal is displayed.

## Verification

- [x] Rust formatting, tests and Clippy.
- [x] Synthetic CLI tests for persistence, valid and rejected proposals, disconnection, halt and resume.
- [x] Updated EA compiled in MetaEditor with zero errors and warnings.
- [ ] Verify tick-age estimates and the complete proposal flow against the OANDA demo terminal using the updated EA.

The risk estimate uses the reported tick size and value. It is an estimate in the reported account currency and needs demo-terminal verification. Broker preflight, margin checks, order submission, closing, modification and broker reconciliation remain in Milestone 7. No current command submits trades.
