# Milestone 5 implementation plan

## Goal

Generate candidate strategy definitions from explicit templates and parameter ranges. Users can inspect candidates, run them through Milestone 4 simulation and select a configuration for Milestone 3 proposal watching.

## 1. Define strategy specifications

- Introduce a versioned, serializable strategy specification with a template name, parameters and a stable identifier.
- Support the existing threshold-crossing strategy as the first template. Add a second template only after its event history requirements are defined.
- Extend the strategy interface and simulation inputs as needed for templates that require a window of events.
- Keep account risk limits and instrument settings explicit and separate from generated strategy parameters.

## 2. Generate candidates

- Accept a template and user-provided parameter values or ranges.
- Enumerate candidates in a deterministic order, validate parameter combinations and deduplicate equivalent definitions.
- Bound the number of candidates and report skipped combinations with reasons.
- Save candidate definitions and their generation inputs for later inspection. Preserve existing files when exporting.

## 3. Evaluate and review

- Reuse Milestone 4 to evaluate candidates against the same historical data and cost assumptions.
- Present candidate parameters, simulation report IDs and comparable metrics in the CLI.
- Let the user select and export a candidate configuration for the existing watcher.
- Keep selection explicit. Generation and simulation produce no broker orders.

## 4. Verify

- Test repeatability, invalid ranges, candidate limits, deduplication and configuration round trips.
- Verify that generated candidates use the same local checks and simulation assumptions as manually written strategies.
- Test that a selected candidate can be loaded by the proposal watcher.

## Acceptance criteria

- The same generation inputs produce the same candidate definitions and identifiers.
- A user can inspect candidates, compare their simulation reports and export a selected configuration.
- Generated strategies remain limited to proposal review and simulation through Milestone 6.
