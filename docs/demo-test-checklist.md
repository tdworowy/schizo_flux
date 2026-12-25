# Milestone 0 demo checklist

## Status

The Rust listener and EA source are present. A demo-terminal hello was received successfully. The exchange is diagnostic only and does not establish an accepted session. The specification's session acceptance requirements remain open.

## Observed demo connection

The user reported the following Rust output from the OANDA TMS terminal.

```text
transport connected
hello received: terminal_connected=true, server="OANDATMS-MT5", trade_mode="demo", margin_mode="hedging", currency="PLN"
```

| Property | Observed value |
|---|---|
| Terminal connected | Yes |
| Server | `OANDATMS-MT5` |
| Account trade mode | Demo |
| Account margin mode | Hedging |
| Account currency | PLN |

This confirms receipt of the hello. The EA's acknowledgement display and the full session acceptance criteria still need verification.

## Local checks

- [x] Run Rust formatting, tests and Clippy.
- [x] Compile the EA in MetaEditor. The final build reported 0 errors and 0 warnings.

## Demo-terminal observations

- [ ] Record the MT5 build and OANDA TMS demo server.
- [x] Record the account trade mode and margin mode.
- [ ] Record whether the terminal prerequisites are satisfied.
- [x] Observe transport connection and hello receipt on the Rust side.
- [ ] Confirm acknowledgement display on the EA side.
- [ ] Stop the listener or detach the EA and observe disconnection.
- [ ] Record the initial instrument and whether it is available for EA trading, if observable.
- [ ] Verify the specification's session acceptance criteria before declaring Milestone 0 complete.

Do not record secrets or account login identifiers here. Demo order execution and risk-limit selection are outside this spike.

## Milestone 1 verification

- [x] Run Rust tests, including the fake-EA snapshot exchange.
- [x] Compile the read-only EA in MetaEditor with 0 errors and 0 warnings.
- [ ] Compare account, symbol, quote, position and order data with the demo terminal.
- [ ] Verify the CLI view refreshes after a controlled disconnect and reconnect.
- [ ] Complete the outstanding session acceptance criteria.
