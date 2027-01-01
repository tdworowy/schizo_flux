# OANDA TMS Rust Trading System — Technical Specification

**Status:** Draft for implementation  
**Version:** 0.1  
**Date:** 13 December 2026  
**Target platform:** Windows 10/11 x64, Rust stable, OANDA TMS MetaTrader 5 desktop  
**Initial trading environment:** OANDA TMS demo account only

---

## 1. Purpose

Build a small, reliable algorithmic-trading system in Rust that communicates with an OANDA TMS account through the MetaTrader 5 (MT5) desktop terminal.

Rust is the primary implementation language. A minimal MQL5 Expert Advisor (EA) runs inside MT5 and acts only as a broker/platform adapter: it reads platform state, forwards market/account events, validates and submits requested trade operations, and reports their outcomes.

The initial proposal workflow establishes the connection, reads market/account state and presents trade proposals for review. Milestones 2–6 generate and evaluate proposals without submitting broker orders. Controlled demo execution begins in Milestone 7. Live-account trading remains outside scope.

## 2. Platform constraints and confirmed assumptions

1. **Do not design around the OANDA REST API.** OANDA's EU/TMS help page currently says API functionality, including API-token requests, is unavailable to OTMS customers. MT5 is therefore the supported integration route for this project. [OANDA API availability](https://help.oanda.com/eu/pl/faqs/oanda-log-in-support-eu.htm).
2. **Use MT5 desktop, not MT5 Web Trader.** OANDA documents Expert Advisors as a desktop MT5 capability. An EA must remain running in a terminal with an internet connection. [OANDA MT5 guide](https://help.oanda.com/eu/en/faqs/mt5-user-guide-eu.htm).
3. **Share CFDs are out of scope.** OANDA states that Expert Advisors cannot trade Share CFDs on MT5 and that such requests are rejected. The initial instrument must be an instrument type supported by EAs, confirmed on the demo account.
4. **Use MQL5 TCP sockets to connect to Rust.** MQL5 provides `SocketCreate`, `SocketConnect`, `SocketIsReadable`, `SocketRead` and `SocketSend`. The MT5 user must add the Rust endpoint to the terminal's allowed-address list under Tools → Options → Expert Advisors. That permission cannot be added programmatically. [MQL5 network functions](https://www.mql5.com/en/docs/network).
5. **Treat MT5 trading results as asynchronous state transitions.** `OrderSend()` returning `true` does not prove that a market order has filled. The EA must inspect `MqlTradeResult.retcode` and report subsequent trade transactions through `OnTradeTransaction`. [OrderSend](https://www.mql5.com/en/docs/trading/ordersend), [OnTradeTransaction](https://www.mql5.com/en/docs/event_handlers/ontradetransaction).
6. **Discover account and instrument properties at runtime.** Do not assume the account's margin mode, symbol spelling, volume constraints, tick size, or stop-distance rules. MT5 exposes account and symbol properties for this purpose. [Account properties](https://www.mql5.com/en/docs/constants/environment_state/accountinformation).

The above are platform facts, not a guarantee of any particular order type, symbol, execution quality, or account configuration. These must be checked against the actual OANDA TMS demo account before coding execution assumptions into the system.

## 3. Goals

- Implement the trading engine, domain model, risk controls, persistence and operational tooling in Rust.
- Keep MQL5 code small, deterministic and limited to MT5 integration.
- Use a local-only communication channel; do not expose an unauthenticated trading port to a network.
- Make account identity and trading mode explicit and verifiable.
- Default to read-only operation. Require deliberate configuration to enable demo orders.
- Present manual, strategy and simulated trade proposals for user review before broker execution is introduced in Milestone 7.
- Make order lifecycle and uncertain outcomes visible; never blindly retry a trade request.
- Test all core logic without an active MT5 terminal, then run a small integration suite against a demo terminal.

## 4. Non-goals for v0.1

- Live-account trading.
- A strategy intended to generate returns.
- Machine learning or reinforcement-learning agents.
- High-frequency, latency-sensitive or tick-scalping execution.
- Multi-account or multi-terminal orchestration.
- Share CFD trading.
- GUI automation (mouse/keyboard control of MT5).
- A web dashboard or remote control API.
- Cloud hosting or unattended VPS deployment.
- Automatic liquidation of all account positions after a fault.
- Full-featured historical backtesting. Design the domain model so a backtester can be added later, but do not make it a v0.1 dependency.

## 5. High-level architecture

```text
┌──────────────────────────────────────────────────────────┐
│ Rust application                                          │
│                                                          │
│  CLI / operator controls                                  │
│       │                                                  │
│  Trading engine ── Risk checks ── Execution service      │
│       │                    │                             │
│  Domain model          Order state machine                │
│       │                    │                             │
│  Persistence / structured logs                            │
│       │                                                  │
│  MT5 TCP client/server endpoint (127.0.0.1:8765)          │
└───────────────────────────┬──────────────────────────────┘
                            │ TCP, newline-delimited JSON
                            │ loopback only + shared-secret handshake
┌───────────────────────────┴──────────────────────────────┐
│ MT5 Expert Advisor (MQL5)                                 │
│                                                          │
│  Socket client ── message parser ── command dispatcher    │
│       │                              │                   │
│  Tick/account snapshots        OrderCheck / OrderSend     │
│       │                              │                   │
│  OnTimer / OnTick              OnTradeTransaction         │
└───────────────────────────┬──────────────────────────────┘
                            │
                     OANDA TMS MT5 server
```

### 5.1 Connection direction

- The Rust application starts a TCP listener bound exclusively to `127.0.0.1`.
- The EA creates an MQL5 socket and connects to `127.0.0.1:8765`.
- The EA sends a versioned `hello` message with a shared secret and account metadata.
- Rust validates the secret, protocol version, configured server and demo-account requirement before enabling any command other than read-only requests.
- The EA must not connect to a public or LAN address in v0.1.

This direction is chosen because MQL5 documents outbound socket connections and an explicit terminal allowlist. It avoids a native DLL dependency. The user must manually allow `127.0.0.1` in MT5's Expert Advisors settings.

### 5.2 Event-loop rules

MQL5 event handlers run sequentially for an EA. `OnTick` events may be coalesced while a previous tick event is being processed, and timer events can likewise be skipped when a previous timer event is still queued or running. The EA must therefore:

- keep `OnTick`, `OnTimer` and `OnTradeTransaction` handlers short;
- use `OnTimer` for bounded socket polling and periodic snapshots;
- use `SocketIsReadable` before reading, so the EA does not wait indefinitely for data;
- avoid infinite loops and long blocking reads;
- treat the quote stream as latest-state telemetry, not a guaranteed record of every market tick;
- use MT5 tick-history functions in a later iteration if a strategy requires gap-free tick history.

See [MQL5 event handling](https://www.mql5.com/en/docs/event_handlers), [OnTick](https://www.mql5.com/en/docs/event_handlers/ontick), [OnTimer](https://www.mql5.com/en/docs/event_handlers/ontimer), and [SocketIsReadable](https://www.mql5.com/en/docs/network/socketisreadable).

## 6. Proposed repository layout

Start with one Rust package and clear module boundaries. Split into workspace crates only when compilation or ownership boundaries justify it.

```text
oanda-rust-trader/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── README.md
├── config/
│   └── example.toml
├── docs/
│   ├── protocol.md
│   └── demo-test-checklist.md
├── src/
│   ├── main.rs                 # service entry point
│   ├── cli.rs                  # operator commands
│   ├── config.rs               # config loading and validation
│   ├── domain/
│   │   ├── account.rs
│   │   ├── market.rs
│   │   ├── order.rs
│   │   └── position.rs
│   ├── protocol/
│   │   ├── message.rs
│   │   ├── codec.rs
│   │   └── version.rs
│   ├── bridge/
│   │   ├── server.rs
│   │   ├── session.rs
│   │   └── client.rs           # optional test/simulator client
│   ├── execution/
│   │   ├── service.rs
│   │   ├── state_machine.rs
│   │   └── reconciliation.rs
│   ├── risk/
│   │   ├── limits.rs
│   │   └── validation.rs
│   ├── persistence/
│   │   ├── repository.rs
│   │   └── sqlite.rs
│   └── telemetry.rs
├── mql5/
│   └── Experts/
│       └── RustTradingBridge.mq5
├── tests/
│   ├── protocol_tests.rs
│   ├── risk_tests.rs
│   └── fake_bridge_tests.rs
└── scripts/
    └── install_ea.ps1           # optional convenience script
```

Suggested Rust building blocks (choose current compatible releases when implementing):

- `tokio`: asynchronous TCP listener and timers.
- `serde` + `serde_json`: protocol serialization.
- `rust_decimal`: decimal representation for prices, volumes and money after parsing.
- `uuid`: command and correlation IDs.
- `thiserror`: typed library errors; `anyhow` at application boundaries if useful.
- `tracing` + `tracing-subscriber`: structured logs.
- `rusqlite` or `sqlx` with SQLite: persistent command and event journal. Prefer the simplest option for the first release.

Do not add a strategy-indicator framework, web framework, message broker or distributed database in v0.1.

## 7. Functional requirements

Milestones 2–6 apply local proposal validation and reporting. Broker submission, modification, preflight and broker-event reconciliation requirements apply from Milestone 7. Proposal and simulation records must remain clearly distinguishable from broker orders.

### FR-01 — Startup configuration

- Load configuration from a TOML file and environment variables.
- Validate all settings before opening the TCP listener.
- Bind the listener to `127.0.0.1` only. Reject any non-loopback bind address in v0.1.
- Require a shared secret from an environment variable; do not store it in the sample config or source control.
- Default `trading_mode` to `read_only` and `allow_orders` to `false`.

### FR-02 — Session handshake and account guard

The EA's initial handshake must report:

- protocol version;
- MT5 terminal connection status;
- broker/server name;
- account trade mode (demo, contest or real);
- account margin mode (netting or hedging);
- account currency;
- account login identifier for comparison, but redact it in normal logs.

Rust must reject the session for trading unless:

- the shared secret is valid;
- the protocol version is supported;
- the server matches the configured expected server;
- the account is confirmed to be a demo account;
- the terminal and EA both report that trading is permitted;
- the user has explicitly enabled demo execution in configuration.

A rejected session may expose a read-only diagnostic state, but it must not accept order commands.

### FR-03 — Connection lifecycle

- Support one active EA connection in v0.1.
- Detect disconnects and stale heartbeats.
- Reconnect from the EA with bounded exponential backoff (suggested sequence: 1, 2, 5, 10, then 30 seconds; cap at 30 seconds).
- Do not queue trade commands while disconnected.
- On reconnect, perform a new handshake and fetch fresh account, symbol, position and order snapshots before allowing new entries.
- Mark commands whose outcome became uncertain during a disconnect as `unknown`; reconcile before proceeding.

### FR-04 — Account snapshot

Publish an account snapshot containing, where available:

- account currency;
- balance, equity, free margin and used margin;
- account trade mode;
- account margin mode (netting or hedging);
- trading permission and EA trading permission;
- broker/server identifier;
- observation timestamp.

Do not expose passwords, API tokens or other login credentials. Redact account login identifiers from routine logs.

### FR-05 — Symbol metadata and market data

For the configured initial instrument, publish:

- exact MT5 symbol name;
- bid and ask;
- quote timestamp in milliseconds;
- digits and point;
- tick size and tick value where available;
- minimum, maximum and step volume;
- symbol trade mode;
- minimum stop distance and freeze level where available.

The instrument name must be taken from the connected MT5 terminal and confirmed on the demo account. Do not assume that a symbol string is identical across broker/platform configurations.

### FR-06 — Position and active-order snapshots

Publish snapshots of:

- open positions (ticket, identifier, symbol, side, volume, open price, stop-loss, take-profit, profit, open time, magic number and comment where available);
- active pending orders (ticket, symbol, order type, volume, price, stop-limit, SL/TP, expiry, magic number and comment where available).

The EA must identify positions by ticket/identifier. Do not close or modify a position by symbol alone, because an account may use hedging mode and hold multiple positions in the same symbol.

### FR-07 — Read-only operator interface

Provide CLI commands at minimum:

```text
trader status
trader account
trader quote <symbol>
trader positions
trader orders
trader logs --follow
```

These commands must not place or modify orders.

### FR-08 — Dry-run order validation

Milestones 2–6 evaluate proposals locally for user review. Broker preflight and execution eligibility are added in Milestone 7.

Provide a dry-run path that accepts a proposed order and returns:

- normalized symbol and side;
- requested volume;
- current quote used for validation;
- stop-loss and take-profit values;
- symbol constraint checks;
- risk-limit checks;
- estimated margin check result when MT5 can provide it;
- a clear `valid_for_review`, `stale` or `rejected` proposal result. Milestone 7 may additionally report `would_submit` after execution checks.

Dry-run must never call `OrderSend`.

### FR-09 — Demo order execution

Applies to Milestone 7.

For v0.1, support only:

1. market buy;
2. market sell;
3. close a position by exact ticket;
4. modify stop-loss and take-profit for an exact position ticket.

Requirements:

- No pending orders, trailing stops, partial closes or bulk close in v0.1.
- An opening order must include a stop-loss unless an explicitly reviewed test-only override is enabled. The default is to require one.
- The EA must build a valid `MqlTradeRequest`, call `OrderCheck`, then submit with `OrderSend` only if all checks pass.
- The EA must report the `OrderSend` boolean, `MqlTradeResult.retcode`, comment, order ticket, deal ticket, confirmed price and confirmed volume where available.
- `OnTradeTransaction` must publish subsequent order/deal/position state changes. A single request can generate multiple transaction events; do not assume one request equals one event.
- Rust must distinguish `accepted`, `placed`, `partially_filled`, `filled`, `rejected`, `cancelled` and `unknown` states as applicable.

References: [OrderCheck](https://www.mql5.com/en/docs/trading/ordercheck), [OrderSend](https://www.mql5.com/en/docs/trading/ordersend), [MqlTradeResult](https://www.mql5.com/en/docs/constants/structures/mqltraderesult), [OnTradeTransaction](https://www.mql5.com/en/docs/event_handlers/ontradetransaction).

### FR-10 — Reconciliation

Broker reconciliation applies to Milestone 7. Earlier milestones retain proposal and simulation history.

- On startup and reconnect, request fresh snapshots of account, positions and active orders.
- Persist all order commands before sending them to the EA.
- Persist every bridge acknowledgement and trade event.
- Compare local order state with MT5 snapshots and history when available.
- If a request may have reached MT5 but its result was lost, set state to `unknown`; do not automatically retry it.
- Require reconciliation or operator intervention before allowing a potentially duplicate opening order.

Exactly-once execution across a TCP connection and broker trade server cannot be assumed. The implementation must favour avoiding duplicate orders over automatically retrying uncertain requests.

### FR-11 — Risk controls

Apply relevant local checks to proposals in Milestones 2–6. Execution-time checks apply in Milestone 7.

Implement hard pre-trade gates in Rust and repeat basic validation in the EA:

- demo-account-only execution;
- explicit allowlist of symbols;
- maximum order volume;
- maximum number of bot-managed open positions;
- maximum total bot-managed volume per symbol;
- mandatory stop-loss for opening orders;
- configured maximum monetary risk per trade or a configured risk-percentage limit before automatic position sizing is enabled;
- stale-quote rejection;
- margin/volume/price/stop-distance validation using current symbol properties;
- no new opening orders while the bridge is disconnected, account identity is unverified, or order state is unresolved;
- manual emergency `HALT` command that disables new opening orders.

`HALT` must not silently close existing positions. Closing positions is a separate, explicit operation. No automatic “close everything” feature is included in v0.1.

All numerical risk limits must be explicit configuration values. Do not invent a default percentage or volume that could be mistaken for a suitable trading recommendation. If a required limit is unset, order execution remains disabled.

### FR-12 — Ownership of positions

Ownership checks for broker-changing operations apply to Milestone 7.

- Assign a stable MT5 magic number to the application.
- Manage only positions explicitly identified as belonging to this application.
- Treat positions from manual trading or other EAs as external. Include their existence in account-level exposure reporting, but do not alter them automatically.
- Determine whether the OANDA TMS account is netting or hedging and test the selected position-management behaviour on demo before enabling order execution.

### FR-13 — Persistence and audit trail

Persist proposal reviews from Milestone 2 and simulated results from Milestone 4. Broker command and event records apply to Milestone 7.

Store at least:

- command ID and correlation ID;
- creation, send and update timestamps;
- command payload (with secrets excluded);
- account/server identity (sensitive fields redacted or protected);
- state transitions;
- MT5 order/deal/position tickets;
- broker retcodes and comments;
- relevant market quote at submission;
- reconciliation outcome.

SQLite is sufficient for the first version. The database must survive process restarts. Store prices, volumes and monetary values as decimal strings or an exact decimal representation; do not use binary floating-point as the authoritative persisted value.

## 8. Bridge protocol v1

### 8.1 Transport

- TCP over IPv4 loopback: `127.0.0.1:8765` by default.
- UTF-8 encoded JSON Lines: one complete JSON object followed by `\n` per message.
- Maximum message size: 64 KiB. Reject oversized messages and close the connection on malformed framing.
- The receiver must support partial TCP reads and multiple messages arriving in one read.
- No TLS is required for loopback in v0.1; the listener must never bind to a non-loopback interface.
- Use a shared secret for the initial handshake. Never log the secret.

### 8.2 Common envelope

```json
{
  "protocol_version": 1,
  "message_id": "550e8400-e29b-41d4-a716-446655440000",
  "correlation_id": null,
  "message_type": "hello",
  "sent_at_unix_ms": 1797181200000,
  "payload": {}
}
```

- `message_id`: unique ID for this message.
- `correlation_id`: request ID for a response/event related to a prior request; otherwise `null`.
- `sent_at_unix_ms`: sender timestamp in Unix milliseconds.
- `payload`: message-specific object.

All price and volume fields crossing the bridge must be decimal strings, e.g. `"1.08452"` and `"0.10"`. Timestamps and integer tickets may be JSON integers. Rust parses decimal strings into `Decimal` types.

### 8.3 Required message types

| Direction | Message type | Purpose |
|---|---|---|
| EA → Rust | `hello` | Protocol, account and terminal identity; includes shared secret |
| Rust → EA | `hello_ack` | Accept/reject session and advertise enabled capabilities |
| EA → Rust | `heartbeat` | Connection health and terminal state |
| EA → Rust | `account_snapshot` | Account state |
| EA → Rust | `symbol_snapshot` | Symbol constraints and metadata |
| EA → Rust | `quote` | Latest bid/ask observation |
| EA → Rust | `positions_snapshot` | Current open positions |
| EA → Rust | `orders_snapshot` | Current active orders |
| Rust → EA | `command` | A supported read or trade operation |
| EA → Rust | `command_ack` | Immediate validation/dispatch result, not necessarily fill confirmation |
| EA → Rust | `trade_event` | Order/deal/position lifecycle event |
| Either | `error` | Protocol or operation error |

### 8.4 Example order command

This command shape is reserved for Milestone 7 broker execution.

```json
{
  "protocol_version": 1,
  "message_id": "b8b68c64-6c2b-447d-9f4e-5c0d5f401a01",
  "correlation_id": null,
  "message_type": "command",
  "sent_at_unix_ms": 1797181201000,
  "payload": {
    "command_id": "order-000042",
    "expires_at_unix_ms": 1797181206000,
    "operation": "market_order",
    "symbol": "EURUSD",
    "side": "buy",
    "volume": "0.01",
    "stop_loss": "1.08000",
    "take_profit": "1.09000",
    "magic": 731042
  }
}
```

This is a protocol example only. The symbol, volume and prices must be taken from the connected demo account's actual instrument metadata and a deliberate test configuration. The EA must reject expired commands and unsupported operations.

### 8.5 Authentication and session rules

- The first `hello` message contains the shared secret. Rust compares it before accepting any command.
- `hello_ack` returns the negotiated protocol version, session ID, server status, trading capability and rejection reason if applicable.
- After a successful handshake, subsequent messages belong to that TCP session.
- A new TCP connection requires a new handshake.
- Reject protocol-version mismatches; do not try to interpret unknown message types as commands.
- Apply payload validation, maximum string lengths and numeric bounds before dispatch.

### 8.6 MQL5 JSON implementation note

MQL5 does not provide a general-purpose JSON API comparable to `serde_json`. Select and license-review a small MQL5 JSON parser/serializer or implement a strict parser for the limited protocol schema. Do not write an ad-hoc parser based on unrestricted string splitting. Add protocol conformance tests using saved message fixtures shared by the Rust and MQL5 implementations.

## 9. Order lifecycle and duplicate prevention

The broker lifecycle and dispatch rules in this section apply to Milestone 7. Earlier milestones track proposal review and simulated outcomes separately.

Use an explicit state machine. Suggested states:

```text
Created
  └─> Validated
       └─> SentToBridge
            ├─> Rejected
            ├─> AcceptedByTerminal
            │    ├─> Placed
            │    ├─> PartiallyFilled
            │    ├─> Filled
            │    └─> Cancelled
            └─> Unknown  (timeout/disconnect after possible submission)
```

Implementation rules:

- Generate and persist `command_id` before sending.
- Set a short command expiry; reject stale commands at both ends.
- Include application magic number and a shortened command identifier in the MT5 order comment where supported, but do not rely on the comment alone for deduplication.
- Once a command has possibly been submitted, a timeout must transition to `Unknown`, not back to `Created`.
- Reconcile using MT5 positions, active orders and order/deal history. Never resend an unknown opening order automatically.
- `command_ack` means the EA has received and processed the command up to the reported stage; it is not proof of fill.
- Final fill state comes from trade transactions and/or a verified account snapshot.

## 10. Configuration

Illustrative `config/example.toml`:

```toml
[bridge]
host = "127.0.0.1"
port = 8765
heartbeat_interval_ms = 2000
heartbeat_timeout_ms = 10000
max_message_bytes = 65536

[account]
# Set this to the server displayed by the actual OANDA TMS demo login.
expected_server = "OANDATMS-MT5"
require_demo_account = true
# Optional guard; set only if you want to bind this installation to one demo login.
# expected_login = "..."

[trading]
mode = "read_only" # read_only | dry_run | demo
allow_orders = false
allowed_symbols = ["EURUSD"] # Confirm exact symbol name in Market Watch.
require_stop_loss = true
max_order_volume = "0.01" # Example placeholder; replace with a verified demo-account limit.
max_bot_positions = 1

[risk]
# All required risk limits must be configured before demo execution is enabled.
# max_risk_per_trade = "..."
# max_total_open_risk = "..."
```

The example values are placeholders, not recommended trading sizes or risk settings. Configuration validation must fail closed if `mode = "demo"` is selected but demo-only, account, symbol or risk constraints are incomplete. A production configuration must never be committed to source control.

Secrets:

```powershell
$env:MT5_BRIDGE_SECRET = "<random-local-secret>"
```

Use a high-entropy secret generated locally. Keep it out of logs, command-line arguments, Git and screenshots. Supply the same value to the EA's input parameter through the MT5 UI.

## 11. CLI behaviour

The commands below describe the eventual interface. Milestones 2–6 provide proposal review, simulation, strategy generation and terminal views. Broker-changing commands are reserved for Milestone 7.

Initial commands:

```text
trader run --config config/demo.toml
trader status
trader account
trader quote EURUSD
trader positions
trader orders
trader dry-run market-order --symbol EURUSD --side buy --volume 0.01 --sl 1.08000
trader proposals
trader proposal <id>
trader halt
trader logs --follow
```

Proposal listing and inspection are planned for Milestone 2. In Milestone 7, a demo order test should require an explicit command such as `trader demo-test-order ...`, a confirmation prompt displaying the exact account server, demo mode, symbol, volume and protective stop, and a second confirmation token. Disable interactive order entry in non-interactive sessions by default. Live-account trading remains outside scope.

## 12. Logging, diagnostics and observability

- Use structured logs with timestamp, severity, component, message ID, correlation ID and operation result.
- Record connection state changes, account identity checks, quote age, order validation, MT5 retcodes, state transitions and reconciliation results.
- Redact shared secrets and account identifiers.
- Expose a local status view showing: bridge connected/disconnected, session age, verified account/server, demo/live status, trading enabled/disabled, last quote timestamp, latest account snapshot, unresolved commands and current risk limits.
- Log all rejects with an actionable reason.
- Never report an order as filled solely because the TCP request was sent or `OrderSend()` returned `true`.

## 13. Testing strategy

### 13.1 Rust unit tests

- protocol serialization/deserialization and version validation;
- partial TCP frame handling, several messages in one read, malformed JSON, oversized frame;
- authentication and account guard;
- decimal parsing and serialization;
- symbol volume-step and tick-size validation;
- order lifecycle state transitions;
- stale command rejection;
- idempotency and unknown-outcome handling;
- risk-limit enforcement;
- reconciliation from synthetic snapshots.

### 13.2 Rust integration tests with a fake EA

Broker lifecycle and dispatch scenarios in this suite apply to Milestone 7.

Create a local fake bridge that implements protocol v1. Test:

- successful and rejected handshakes;
- heartbeat timeout and reconnection;
- delayed, duplicated and out-of-order events;
- disconnect before submission, after submission and before acknowledgement;
- EA restart with changed account identity;
- command expiry and no automatic resend of unknown commands.

### 13.3 MT5 demo integration tests

Run only after the fake-bridge suite passes:

1. Start the OANDA TMS demo MT5 desktop terminal and log in using the assigned demo server.
2. Verify the account trade mode is demo and record whether it is netting or hedging.
3. Add `127.0.0.1` to the MT5 allowed-address list.
4. Attach the EA to a chart for one supported demo instrument and enable Algo Trading.
5. Confirm the Rust service receives the expected server/account status and current quote.
6. Run account, symbol and position snapshots repeatedly; verify data matches MT5.
7. Run a dry-run order; verify no trade appears in MT5.
The remaining steps apply only to Milestone 7.

8. Execute one deliberately configured small demo order with a protective stop-loss; verify `OrderCheck`, server retcode, deal/order ticket and final position state.
9. Close that exact position by ticket and verify the resulting transaction.
10. Disconnect Rust during a later controlled demo test; verify no new order is submitted while disconnected and no uncertain order is automatically retried.
11. Restart both processes and verify reconciliation.

Do not run these tests against a live account. Do not use a fixed lot size copied from this specification: inspect the instrument's actual minimum volume and configure a suitable test size.

## 14. Delivery milestones

### Milestone 0 — Connectivity spike

Deliver:
- empty Rust TCP listener bound to loopback;
- minimal MQL5 EA that connects to `127.0.0.1`;
- terminal allowlist setup documented;
- versioned hello/ack exchange;
- visible connected/disconnected status.

Acceptance: EA connects from the OANDA TMS demo terminal, authenticates successfully, and fails closed for a wrong secret or wrong account mode.

### Milestone 1 — Read-only bridge

Deliver:
- account snapshot;
- one configured symbol's metadata and latest bid/ask;
- open positions and pending-order snapshots;
- CLI status/account/quote/positions/orders commands;
- structured logging and reconnect handling.

Acceptance: displayed values agree with MT5 and continue updating through a controlled disconnect/reconnect.

### Milestone 2 — Manual trade proposals

Deliver:
- manual market-trade proposal types and local validation;
- configured risk checks and clear rejection reasons;
- SQLite proposal and validation history;
- CLI views for reviewing proposed trades.

Acceptance: a user can create and review a proposal with its quote, stop-loss and validation results. No broker orders are submitted.

### Milestone 3 — Strategy proposals

Deliver:
- strategy trait/interface independent of MT5;
- market-event input model;
- deterministic unit-test harness;
- signal-to-proposal pipeline using the same local validation as manual proposals;
- CLI review of strategy proposals and their validation results.

Acceptance: a deterministic event sequence produces repeatable proposals that the user can inspect. No broker execution is enabled.

### Milestone 4 — Backtesting and paper simulation

Deliver a Rust backtesting/simulation engine that consumes historical data, models spread/commission/slippage assumptions explicitly, and reuses the domain and strategy interfaces. Present proposals, simulated outcomes and summary metrics in a CLI report with JSON export. Compare with MT5 Strategy Tester data where appropriate.

Acceptance: the user can review reproducible simulated results and the assumptions used. Simulation never submits broker orders.

### Milestone 5 — Strategy generation

Deliver:

- versioned strategy definitions and deterministic candidate generation from templates and parameter ranges;
- validation, deduplication and storage of candidate definitions and their generation inputs;
- comparison of candidates using Milestone 4 simulation reports;
- explicit selection and export of a candidate for Milestone 3 proposal watching.

Acceptance: identical generation inputs produce repeatable candidates. A user can inspect their parameters and simulation results, then select a configuration. Generation cannot submit broker orders.

### Milestone 6 — Terminal user interface

Deliver:

- terminal views for bridge status, current proposals, generated candidates and simulation reports;
- keyboard navigation, clear freshness and validation states, and a clean exit;
- shared domain and persistence behavior with the existing CLI.

Acceptance: a user can navigate from a candidate to its simulation report and review current proposals. TUI review actions cannot submit, modify or close broker orders.

### Milestone 7 — Controlled broker execution

Deliver:
- explicitly confirmed demo market buy/sell, full close by ticket and SL/TP modification;
- MT5 preflight, execution-time risk checks and demo-only gates;
- broker order lifecycle, SQLite execution journal and reconciliation;
- trade-event handling and recovery of uncertain outcomes.

Acceptance: one controlled demo order can be opened with a stop-loss, observed through final trade events, modified and closed by ticket. Unknown outcomes never cause automatic duplicate orders. Live-account trading remains outside scope.

## 15. Definition of Done

The proposal workflow and its supporting tools are ready when the following are true:

- Rust starts and binds only to `127.0.0.1`.
- The MQL5 EA connects using the documented terminal allowlist.
- The shared-secret handshake and protocol-version negotiation work.
- The application identifies the expected OANDA TMS demo account and rejects live/unknown accounts for trading.
- Account, one-symbol quote/metadata, positions and orders are readable.
- Read-only and dry-run modes cannot call `OrderSend`.
- Manual and strategy proposals show their inputs, validation results and review status.
- Historical simulation produces reproducible reports with explicit cost assumptions and simulated outcomes.
- Strategy generation produces repeatable candidates that can be inspected, simulated and exported.
- The TUI displays current proposals, candidates and simulation reports with clear review states.
- Proposal and simulation history survives restart where applicable.
- Milestones 2–6 cannot submit, modify or close broker orders.
- Rust unit and fake-bridge integration tests pass in CI/local builds.
- A documented read-only MT5 demo test passes.

Milestone 7 additionally requires controlled demo execution, separate representation of submission, acknowledgement and final fill state, a durable broker audit trail, and reconciliation that prevents automatic resubmission of uncertain orders. A documented manual demo execution test must pass.

## 16. Open decisions

1. What exact symbol will be used for the first demo test, and is it enabled for EA trading on the account?
2. What account margin mode does the demo account report: netting or hedging?
3. Does the terminal accept `127.0.0.1` in the allowed-address list and can the EA connect reliably under the OANDA-provided MT5 build?
4. Which small MQL5 JSON parser/serializer will be used, and is its license acceptable?
5. Does OANDA TMS demo execution support the chosen market-order and attached SL/TP request shape for the chosen instrument? Verify in Milestone 7.
6. Which risk limits should be configured before demo order execution is enabled? Resolve before Milestone 7 execution.

Do not resolve these questions by guessing. Record the observed results in `docs/demo-test-checklist.md`.

## 17. Reference documentation

- [OANDA TMS — API availability (Polish help page)](https://help.oanda.com/eu/pl/faqs/oanda-log-in-support-eu.htm) — API functionality is currently unavailable to OTMS clients.
- [OANDA TMS — MT5 user guide](https://help.oanda.com/eu/en/faqs/mt5-user-guide-eu.htm) — desktop MT5, Expert Advisors and Share CFD restriction.
- [MQL5 — Network functions](https://www.mql5.com/en/docs/network) — TCP sockets and terminal allowed-address list.
- [MQL5 — SocketConnect](https://www.mql5.com/en/docs/network/socketconnect) — outbound connection and address allowlist requirement.
- [MQL5 — SocketIsReadable](https://www.mql5.com/en/docs/network/socketisreadable) — non-blocking readiness check before reads.
- [MQL5 — Event handling](https://www.mql5.com/en/docs/event_handlers) — serialized event queue behaviour.
- [MQL5 — OrderCheck](https://www.mql5.com/en/docs/trading/ordercheck) — pre-trade request validation.
- [MQL5 — OrderSend](https://www.mql5.com/en/docs/trading/ordersend) — order submission semantics.
- [MQL5 — OnTradeTransaction](https://www.mql5.com/en/docs/event_handlers/ontradetransaction) — subsequent trade lifecycle notifications.
- [MQL5 — Account properties](https://www.mql5.com/en/docs/constants/environment_state/accountinformation) — account and margin mode discovery.

---

**Implementation principle:** keep the Rust application responsible for decisions and safety policy; keep the MQL5 EA responsible for faithfully translating commands to MT5 operations and reporting what MT5 actually did. When state is uncertain, stop opening new positions and reconcile rather than guessing.
