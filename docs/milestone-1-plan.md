# Milestone 1 implementation plan

## Goal and scope

Deliver the read-only bridge described in [the specification](../oanda_tms_rust_trading_system_spec.md), especially FR-03 through FR-07, sections 8 and 12, and Milestone 1 in section 14. The Rust CLI should show current MT5 account data, one configured symbol and its latest quote, open positions, and active pending orders. The bridge should recover after a disconnect and refresh its data.

Keep trade submission, modification, dry-run validation, execution journals, and strategies outside this milestone.

## Starting point

- `src/bridge.rs` and `src/protocol.rs` implement a diagnostic hello/ack exchange and JSON Lines framing.
- `mql5/Experts/RustTradingBridge.mq5` connects and reports basic account metadata.
- The [demo checklist](demo-test-checklist.md) records a received hello from `OANDATMS-MT5`, with demo mode, hedging, and PLN currency.
- The current acknowledgement reports authorization as pending. Complete the outstanding Milestone 0 session acceptance criteria before declaring Milestone 1 complete.
- The Rust tests already run in [GitHub Actions](../.github/workflows/rust-tests.yml).

## 1. Define the read-only data model and configuration

- Add `config/example.toml` and a Rust configuration module for the expected server, exact initial MT5 symbol, heartbeat timing, and read-only mode. Validate configuration before starting the listener.
- Use the observed server as a documented demo example. Confirm the exact symbol in the terminal before selecting it.
- Add typed account, symbol, quote, position, and active-order models under `src/domain/`.
- Represent prices, volumes, and monetary values as decimal strings on the wire and exact decimals in Rust. Keep timestamps in Unix milliseconds and document their source and units.
- Distinguish an unavailable field from a zero value. Preserve MT5 tickets and position identifiers without converting them through floating point.

## 2. Extend the protocol

- Document v1 payloads and shared JSON fixtures in `docs/protocol.md` and `tests/fixtures/`.
- Add `heartbeat`, `account_snapshot`, `symbol_snapshot`, `quote`, `positions_snapshot`, and `orders_snapshot` message types to the existing envelope.
- Define a read-only snapshot request and response for initial synchronization and reconnect. Include observation timestamps and correlation IDs where applicable.
- Represent empty position and order snapshots as empty lists. Publish complete snapshots so removed entries disappear from Rust state.
- Keep support for fragmented and combined frames. Reject malformed or oversized frames and report unknown message types without dispatching operations.
- Add Rust fixture tests for each payload and use the same examples when checking EA serialization.

## 3. Publish MT5 snapshots

- Read account currency, balance, equity, free and used margin, trade and margin modes, permission flags, and server identifier from MT5.
- Read the configured symbol's exact name, bid, ask, quote time, digits, point, tick size and value, volume bounds and step, trade mode, stop distance and freeze level where available.
- Enumerate open positions by ticket and identifier, including side, volume, open price, SL/TP, profit, open time, magic and comment where available.
- Enumerate active pending orders with ticket, type, symbol, volume, price, stop-limit, SL/TP, expiry, magic and comment where available.
- Send initial snapshots after session acceptance and on every reconnect. Publish periodic account and inventory snapshots and latest quote updates from bounded timer/tick callbacks.
- Handle missing symbol data and failed reads explicitly. Keep the EA free of trade submission and modification functions.

## 4. Maintain Rust's current view

- Introduce a session-state component holding connection state, session age, last heartbeat, latest snapshots and per-snapshot observation times.
- Apply complete position and order snapshots by replacement. Preserve multiple positions for the same symbol in hedging mode.
- Mark cached data stale on disconnect or heartbeat timeout. Clear or invalidate it when account identity changes.
- On reconnect, require a fresh session and fresh account, symbol, position and order snapshots before reporting the view as current.
- Implement bounded EA reconnect backoff using the sequence in FR-03 and reset it after a successful connection.
- Keep the quote stream as latest-state telemetry. Track quote age separately from heartbeat age.

## 5. Add operator commands and structured logs

- Expose a `trader` binary with `run --config`, `status`, `account`, `quote <symbol>`, `positions`, `orders`, and `logs --follow`.
- Use a local JSON status snapshot for separate CLI invocations. Publish updates by atomic file replacement, handle Windows file-sharing races, and report stale or missing data clearly.
- Keep runtime snapshots and log files outside version control. Have `status` show connection state, account mode, snapshot age and latest quote time.
- Write structured logs with timestamp, severity, component, message/correlation IDs when available, and operation result. Omit sensitive account identifiers.
- Make `logs --follow` handle an absent file and log rotation or truncation. All operator commands remain read-only.

## 6. Test without MT5

- Add unit tests for decimal round trips, payload decoding, snapshot replacement, empty lists, quote age and heartbeat expiry.
- Add a fake EA integration test covering initial synchronization, periodic updates, fragmented/combined messages, disconnect and reconnect with fresh snapshots.
- Test multiple positions on one symbol, a removed pending order, unavailable symbol fields and a changed account identity.
- Test CLI output for current, stale and missing snapshots and unknown symbols.
- Run `cargo fmt --check`, `cargo test --locked` and `cargo clippy --all-targets -- -D warnings`. Extend the Windows workflow if additional checks are needed.

## 7. Verify against the demo terminal

- Compile the EA in MetaEditor and record the result in the demo checklist.
- Confirm the account and margin modes, exact configured symbol, and current bid/ask against MT5.
- Compare account balances and margins, positions and pending orders with the CLI. Empty inventories should display clearly.
- Stop and restart the Rust process, or detach and reattach the EA. Confirm the connection recovers and all displayed snapshots refresh.
- Record observed results and unresolved differences in `docs/demo-test-checklist.md`. Keep demo order execution outside this test.

## Acceptance criteria

- The five read-only CLI views display the requested data or a clear unavailable/stale state.
- Account, symbol, quote, position and order values agree with the demo terminal within expected update timing.
- A controlled disconnect/reconnect restores fresh snapshots without retaining data from a previous session.
- Structured logs explain connection transitions and data errors.
- Rust tests and the Windows CI workflow pass, and the EA compiles successfully.
- Milestone 0 session acceptance is complete and no read-only path can place or modify a trade.
