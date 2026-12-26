# Milestone 2 implementation plan

## Goal and scope

Implement controlled OANDA TMS demo execution described in [the specification](../oanda_tms_rust_trading_system_spec.md), especially FR-08 through FR-13 and sections 9, 11, 12, 13 and 14.

Support dry-run validation, market buy/sell, closing a full position by ticket, and modifying SL/TP by ticket. Journal commands and events in SQLite, track their outcomes, and reconcile uncertain results.

Live trading, pending-order creation, partial closes, bulk closes, trailing stops, strategies and automatic position sizing remain outside this milestone.

## Starting point and prerequisites

- The Rust bridge, read-only CLI, MT5 snapshots and EA are in place. See the [Milestone 1 plan](milestone-1-plan.md) and [demo checklist](demo-test-checklist.md) for verification status.
- The observed demo account reports `OANDATMS-MT5`, hedging and PLN. Confirm the current account and exact instrument again during demo verification.
- The current hello acknowledgement reports session authorization as pending. Complete the outstanding Milestone 0 acceptance criteria and verify the Milestone 1 demo flow before enabling execution.
- Choose explicit demo risk limits and confirm the instrument's actual constraints. Leave execution disabled while required values are missing.

## 1. Extend configuration and domain types

- Extend `src/config.rs` and `config/example.toml` with read-only, dry-run and demo modes, explicit order enablement, allowed symbols, stable magic number, maximum order volume, maximum managed positions, per-symbol managed volume and the required risk limits.
- Default to read-only with orders disabled. Reject incomplete or contradictory demo configurations before execution is available. Do not supply suggested trading sizes or risk percentages.
- Add typed order intents, operations, command IDs, expiry times, validation results and lifecycle states under `src/domain/` or an expanded domain module.
- Use exact decimals for prices, volumes and monetary values. Preserve ticket and identifier precision.
- Define ownership rules for positions. In hedging mode use the exact ticket. For netting accounts, refuse an operation when ownership of the combined position cannot be established.

## 2. Add the SQLite journal

- Add a small persistence module, such as `src/persistence/`, using SQLite with versioned migrations.
- Store command and correlation IDs, creation/send/update times, operation payload, account context, quote at validation/submission, state transitions, broker results, order/deal/position tickets and reconciliation outcomes.
- Store decimal values as strings or exact scaled integers. Exclude secrets and redact account identifiers in routine output.
- Commit the command before dispatch. Record the dispatch boundary before writing to the bridge so a crash around the send can be treated conservatively as uncertain.
- Test migration, restart recovery, transaction rollback and repeated event insertion with a temporary database.

## 3. Implement risk checks and dry-run

- Add `src/risk/` for deterministic checks against the latest account, symbol, quote, position and order snapshots.
- Require the expected demo account, current snapshots, an allowed symbol, valid volume bounds/step and price tick alignment, a protective stop for opens, valid stop distances, explicit limits and no unresolved opening command.
- Count only application-owned positions for bot limits while retaining external exposure in account views. Check ownership for close and SL/TP changes.
- Add manual `halt` behavior that disables new openings and survives a restart. Closing an owned position remains a separate explicit action.
- Add a dry-run result with normalized inputs, quote, symbol and risk checks, available margin-check result, and `would_submit` or `rejected` with reasons.
- Use MT5 `OrderCheck` for the platform preflight where available. Keep the dry-run path structurally separate from `OrderSend`.

## 4. Extend the bridge and EA for demo operations

- Document command, acknowledgement and trade-event payloads in `docs/protocol.md` and add shared fixtures. Include command ID, correlation ID and expiry.
- Add typed operations for market open, full close by ticket and SL/TP modification by ticket. Reject unsupported and expired operations.
- In the EA, check the current demo account, requested symbol, ticket ownership where applicable, volume, prices and stops. Build the appropriate `MqlTradeRequest`, run `OrderCheck`, then submit only an explicitly enabled demo operation.
- Report the `OrderSend` boolean, return code, comment, tickets and confirmed price/volume when available. Publish subsequent `OnTradeTransaction` events.
- Preserve request and ticket correlations across events. Treat order comments as supporting evidence only.
- Keep snapshot and heartbeat handling responsive while processing results.

## 5. Implement lifecycle and reconciliation

- Add `src/execution/` for dispatch, state transitions and reconciliation.
- Model created, validated, sent, accepted, placed, partially filled, filled, rejected, cancelled and unknown outcomes as applicable. A send or acknowledgement alone never proves a fill.
- Apply duplicate or out-of-order events idempotently. Derive fills from confirmed deals and reconcile with position/order snapshots.
- On timeout, disconnect or restart after possible dispatch, mark the command unknown. Do not automatically resend it.
- On startup and reconnect, compare unresolved commands with fresh MT5 snapshots and order/deal history when available. Require operator review when the evidence is inconclusive.
- Block potentially duplicate openings until reconciliation resolves the uncertainty.

## 6. Add operator commands

- Extend the existing `trader` CLI with `dry-run market-order`, `halt` and an explicitly interactive `demo-test-order` flow. Provide explicit ticket-based commands for closing and changing SL/TP.
- Route requests from the CLI to the running Rust service through a local application interface. Return structured validation and lifecycle results to the caller.
- The demo confirmation should display the server, demo mode, symbol, side, volume and protective stop, followed by a second confirmation token.
- Refuse interactive execution in non-interactive sessions by default. Keep ordinary status and log commands available.
- Display unresolved commands, halt state, current limits and the latest quote in status output.

## 7. Test with a fake EA

- Cover decimal round trips, volume and tick alignment, stop distances, stale quotes, missing limits, account mode, ownership and halt behavior.
- Test that dry-run cannot submit an order and that unsupported operations are rejected.
- Test accepted, placed, partial fill, full fill, rejection, cancellation and repeated or out-of-order events.
- Simulate disconnects before dispatch, after possible dispatch and before acknowledgement. Verify restart recovery never automatically resends unknown commands.
- Test reconciliation with synthetic snapshots and history, including multiple positions on one symbol and ambiguous outcomes.
- Run `cargo fmt --check`, `cargo test --locked` and `cargo clippy --locked --all-targets -- -D warnings`. Extend the Windows CI workflow as needed.

## 8. Verify on the OANDA TMS demo terminal

- Complete the fake-EA tests first and compile the EA in MetaEditor.
- Confirm demo mode, server, margin mode, exact symbol and instrument constraints. Select explicit test limits from the actual demo-account properties.
- Run a dry-run and confirm no position or order appears in MT5.
- With deliberate operator confirmation, open one demo market position with a protective stop. Compare the journal, broker result, trade events and final MT5 position.
- Modify SL/TP and close that exact owned ticket. Verify each result against MT5 and the journal.
- Exercise a controlled disconnect and restart. Confirm unknown outcomes do not trigger automatic resubmission.
- Record results and outstanding issues in [the demo checklist](demo-test-checklist.md).

## Acceptance criteria

- Execution is disabled by default and unavailable without the required demo-account and risk conditions.
- Dry-run returns actionable checks and never submits a trade.
- A confirmed demo market order with a protective stop can be observed through its final state, modified and closed by exact ticket.
- Commands and events survive restart in the SQLite journal.
- Unknown outcomes block potentially duplicate openings until reconciled or reviewed.
- Unit tests, fake-EA tests, Windows CI and EA compilation pass, and the controlled demo test is documented.
