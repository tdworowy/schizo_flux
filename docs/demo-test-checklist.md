# Milestone 0 demo checklist

## Status

The Rust listener and EA source are present. The exchange is diagnostic only and does not establish an accepted session. The specification's session acceptance requirements remain open.

## Local checks

- [x] Run Rust formatting, tests and Clippy.
- [x] Compile the EA in MetaEditor. The final build reported 0 errors and 0 warnings.

## Demo-terminal observations

- [ ] Record the MT5 build and OANDA TMS demo server.
- [ ] Record the account trade mode and margin mode.
- [ ] Record whether the terminal prerequisites are satisfied.
- [ ] Observe the hello/ack exchange and connection status on both sides.
- [ ] Stop the listener or detach the EA and observe disconnection.
- [ ] Record the initial instrument and whether it is available for EA trading, if observable.
- [ ] Verify the specification's session acceptance criteria before declaring Milestone 0 complete.

Do not record secrets or account login identifiers here. Demo order execution and risk-limit selection are outside this spike.
