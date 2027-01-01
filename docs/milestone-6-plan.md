# Milestone 6 implementation plan

## Goal

Add a terminal user interface for reviewing strategy candidates, simulations and current trade proposals. Reuse the Rust services and SQLite history already used by the CLI.

## 1. Design the screens

- Show bridge state, current symbol and quote freshness in a status view.
- Provide a proposal list and detail view with the source, intent, quote, failed checks and current review state.
- Provide a simulation list and report view with assumptions, signals, fills and summary metrics.
- Show generated candidates and their associated simulation reports.

## 2. Implement interaction

- Add a TUI entry point with keyboard navigation, visible shortcuts and a clear exit action.
- Refresh live views without blocking navigation. Show disconnected and stale states explicitly.
- Allow users to select a candidate for inspection or export through the existing configuration workflow.
- Keep broker-changing actions outside the TUI in this milestone. Any local halt or resume action must clearly show its effect.

## 3. Reuse existing behavior

- Share proposal validation, strategy generation and simulation logic with the CLI.
- Keep terminal rendering separate from domain logic and persistence.
- Preserve the existing CLI commands for scripts and non-interactive use.
- Restore the terminal on exit and on handled errors.

## 4. Verify

- Test navigation, state updates, empty histories and error displays using deterministic data.
- Verify keyboard operation and terminal restoration on Windows.
- Check that viewing proposals and reports cannot submit, modify or close broker orders.

## Acceptance criteria

- A user can navigate from a generated candidate to its simulation report and a current proposal.
- Proposal details show validation reasons and freshness clearly.
- The TUI and CLI display consistent stored results.
- Broker execution remains assigned to [Milestone 7](milestone-7-plan.md).
