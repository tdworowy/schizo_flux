# Milestone 2 implementation plan

## Goal and scope

Build a local trade-proposal workflow on top of the read-only bridge. A user can enter a proposed market trade, see the validation results and review it in the CLI. All proposals remain informational through Milestone 4.

Broker order submission, closing and modification, including on demo accounts, belong to [Milestone 5](milestone-5-plan.md). MT5 trade preflight and broker lifecycle reconciliation also move to that milestone.

## Starting point

- The read-only bridge and CLI provide account, symbol, quote, position and order snapshots.
- The current implementation includes local risk checks, a SQLite command journal, `dry-run`, `journal` and `halt`. See [implementation status](milestone-2-status.md).
- The current dry-run requires session acceptance and reports rejection while acceptance is pending. Separate proposal review status from future execution eligibility.

## 1. Define trade proposals

- Model symbol, side, volume, stop-loss, optional take-profit, creation time, proposal ID and source using exact decimals.
- Use local review states such as `valid_for_review`, `rejected` and `stale`. Include the quote and snapshot timestamps used for evaluation.
- Keep execution eligibility separate from local validation. A valid proposal does not place an order.
- Record manual proposals and their validation results in SQLite. Retain the existing journal data and distinguish proposal records from future execution records.

## 2. Refine local validation

- Check current demo-account metadata, exact symbol, quote age, volume bounds and step, price tick alignment, stop direction and distance, and explicitly configured risk limits.
- Show missing data and limits as reasons for rejection. Treat estimated risk as an estimate and identify its account currency.
- Keep `halt` persistent and show its effect on proposal eligibility. Leave broker preflight and trade submission unavailable.
- Verify the MT5 tick timestamp's time basis before relying on it for quote-age checks.

## 3. Present proposals to the user

- Extend the existing `trader dry-run market-order` output with a clear local review result, requested values, quote, checks and reasons.
- Add `trader proposals` and `trader proposal <id>` to list and inspect saved proposals. Provide JSON output for later tooling.
- Keep the existing journal and status views available. Clearly label every proposal as unsubmitted.

## 4. Test

- Cover decimal handling, buy/sell stop checks, volume steps, missing limits, stale quotes, halt behavior and account mismatches.
- Test proposal persistence and retrieval after restart, including rejected proposals.
- Test CLI output for valid, rejected and stale proposals with synthetic snapshots.
- Run formatting, Rust tests and Clippy in the Windows workflow.

## Acceptance criteria

- A user can create a manual proposal and inspect its validation results in the CLI.
- Saved proposals and their evaluation context survive restart.
- Missing or stale inputs produce clear reasons.
- No command sends, modifies or closes a broker order, including on demo accounts.
