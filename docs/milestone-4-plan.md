# Milestone 4 implementation plan

## Goal

Run strategies against historical data in a Rust simulator and present the resulting trade proposals and simulated outcomes to the user. Simulation stays independent of broker execution.

## Steps

1. Define a historical-data input format with timestamps, symbol and prices. Validate ordering, missing fields and duplicate records.
2. Reuse the Milestone 3 strategy interface and Milestone 2 proposal checks where applicable. Supply simulated time and market state explicitly.
3. Model spread, commission and slippage with explicit simulation settings. Record assumptions with each run.
4. Maintain simulated positions and balances in the simulator. Label simulated fills and results clearly.
5. Add a CLI simulation command and a report containing proposals, validation reasons, simulated outcomes and summary metrics. Support a readable view and JSON export.
6. Test deterministic replay, costs, edge cases and repeatable reports. Compare selected results with MT5 Strategy Tester data where appropriate.

## Acceptance criteria

- A historical run produces a reproducible report with assumptions and simulated results.
- The user can review each proposed trade and its simulated outcome.
- Simulation never sends broker orders or changes MT5 positions.
