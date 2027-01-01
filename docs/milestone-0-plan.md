# Milestone 0 implementation plan

## Objective

Prove the Rust process and a minimal MQL5 Expert Advisor can exchange a versioned hello/ack over the local connection and display their connection state. Use the OANDA TMS demo terminal for final acceptance. The spike contains no order submission or strategy logic.

The source of scope and acceptance criteria is [the technical specification](../../oanda_tms_rust_trading_system_spec.md), especially sections 5, 8, 14 and 16. The existing Rust package is a minimal `src/main.rs` and `Cargo.toml`.

## 1. Establish the Rust entry point

- Keep the existing single Cargo package. Add a small `protocol` module for the version, hello and acknowledgement data types, and a `bridge` module for the listener and session state.
- Use the specified IPv4 loopback endpoint, `127.0.0.1:8765`, for the spike. Report listening, connected and disconnected states to the console.
- Frame UTF-8 JSON messages with a newline. Handle fragmented reads and multiple frames in one read, enforce the specified 64 KiB limit, and terminate the session on malformed framing.
- Define the envelope fields from section 8.2 and support `hello` and `hello_ack` only. Include a session identifier and a clear acceptance or rejection reason in the acknowledgement.
- Keep the spike free of trading commands and persistent storage.

## 2. Add the minimal EA

- Place `RustTradingBridge.mq5` under `mql5/Experts/`.
- Use the MQL5 socket and timer facilities to connect to the specified local endpoint, send the hello and process the acknowledgement. Keep timer callbacks bounded and show the connection result in the terminal log.
- Include the protocol version and the terminal/account metadata required by FR-02. Capture the reported account trade mode and margin mode for the demo observations.
- Handle connection loss and release socket resources on EA shutdown. Keep this EA free of trade submission functions.

## 3. Complete session acceptance and terminal preparation

- Track the session acceptance requirements in FR-01, FR-02 and section 8.5. The specification requires a valid shared secret, a supported version, the expected server and demo account mode.
- Record whether the terminal's required allowed-address setup permits the connection. The specification references the platform documentation for this prerequisite.
- Keep secrets and account identifiers out of routine logs and committed examples.

## 4. Verify locally

- Run `cargo fmt --check`, `cargo test` and `cargo clippy --all-targets` from the package directory.
- Add tests for envelope serialization, version handling, fragmented and combined frames, malformed JSON, oversized frames and disconnect state reporting.
- Use a local test client to check the hello/ack exchange and version handling. Record the session acceptance outcomes required by FR-02 in the completion checklist.
- Compile the EA in MetaEditor and record any compiler diagnostics.

## 5. Verify in the demo terminal

- Start the Rust listener and attach the compiled EA to a chart in the OANDA TMS demo terminal.
- Confirm that both sides report the connection and that the Rust side records the expected server and demo mode. Record the required rejection outcomes separately from the demo-terminal connection observation.
- Detach the EA or stop the listener and confirm the visible disconnected state.
- Record the terminal build, observed margin mode, connection result and any remaining questions in `docs/demo-test-checklist.md`. Record the exact initial instrument and whether it is available for EA trading if observable; defer order-shape verification to the execution milestone.

## Completion criteria

- The Rust listener starts on the specified loopback endpoint and the EA compiles.
- A versioned hello/ack exchange succeeds from the OANDA TMS demo terminal.
- A wrong secret or wrong account mode prevents session acceptance, as required by Milestone 0.
- Connection and disconnection are visible, and the terminal setup and observations are documented.
- No trade operation can be initiated by the spike.

## Deferred work

Read-only snapshots, operator CLI commands and full reconnect handling belong to Milestone 1. Local proposal validation and history belong to Milestone 2. Strategy proposals and simulation belong to Milestones 3 and 4. Strategy generation and the TUI belong to Milestones 5 and 6. Broker execution, demo order testing and reconciliation belong to Milestone 7.
