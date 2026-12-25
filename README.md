# Schizo Flux

Rust and MQL5 connectivity spike for Milestone 0 of the [technical specification](../oanda_tms_rust_trading_system_spec.md).

## Current scope

The Rust process listens on the local endpoint and exchanges a versioned JSON Lines hello and acknowledgement with the EA. The EA displays transport status on the chart and in the terminal log. No trade operations are implemented.

The acknowledgement is currently diagnostic and always reports session authorization as pending. The connection is never marked accepted or trading enabled. Milestone 0 acceptance remains incomplete.

## Rust checks

Run these commands from this package directory.

```powershell
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
cargo run
```

The listener prints its endpoint and transport transitions. Stop it with Ctrl+C.

## EA source

The EA source is in `mql5/Experts/RustTradingBridge.mq5`. Open it in MetaEditor and compile it for the target MT5 terminal. Terminal preparation and session acceptance are subject to the prerequisites in the technical specification.

Record demo-terminal observations in [the checklist](docs/demo-test-checklist.md). The source has been compiled with the installed OANDA MetaEditor. A hello from the OANDA TMS demo terminal has been observed.
