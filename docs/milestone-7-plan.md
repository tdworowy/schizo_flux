# Milestone 7 implementation plan

## Goal

Introduce controlled broker execution after the proposal, strategy generation, simulation and TUI milestones. This includes any order sent to an MT5 demo account. Live-account trading remains outside the current project scope.

## Prerequisites

- Complete the outstanding session acceptance and demo-terminal verification requirements.
- Confirm account mode, instrument constraints, position ownership and explicit risk limits.
- Review the proposal, generated strategy and simulation outputs from Milestones 2–5.

## 1. Prepare execution

- Require explicit demo configuration, current account and symbol data, configured risk limits and a clear halt state. Verify ownership before closing or modifying a position.
- Recheck the proposal against current market conditions. Add MT5 preflight and report its result.
- Keep proposal review and simulation independent of the execution service.

## 2. Add broker operations

- Support market buy/sell, full close by exact ticket and SL/TP modification by exact ticket. Pending-order creation, partial closes and bulk closes remain out of scope.
- Add an interactive `demo-test-order` flow that displays the server, demo mode, symbol, side, volume and protective stop before confirmation. Disable interactive execution in non-interactive sessions.
- Return the platform result and subsequent trade events. A submission acknowledgement alone does not establish a fill.

## 3. Extend the journal and lifecycle

- Store the command before dispatch, including correlation ID, expiry, account context, quote and validation result. Record the dispatch boundary and broker results.
- Track accepted, placed, partially filled, filled, rejected, cancelled and unknown outcomes as applicable. Preserve order, deal and position tickets.
- Reconcile against fresh snapshots and history after a disconnect or restart. Block potentially duplicate openings while an outcome remains uncertain.
- Apply repeated and out-of-order events without duplicating fills. Require operator review when evidence is inconclusive.

## 4. Verify

- Test risk checks, ticket ownership, lifecycle transitions, expiry, disconnects and restart recovery with a fake EA.
- Compile the EA and complete the read-only and simulation checks first.
- Run one deliberately confirmed demo order with a protective stop. Verify its final state, modify SL/TP and close the exact owned ticket.
- Record the results and any unresolved differences in the demo checklist.

## Acceptance criteria

- A deliberately confirmed demo order can be observed through its final state, modified and closed by exact ticket.
- Commands and broker events survive restart in the journal.
- Unknown outcomes never trigger automatic resubmission.
- Read-only, proposal, strategy-generation, TUI review and simulation workflows cannot submit orders.
