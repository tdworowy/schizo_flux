# Development conventions

This guide describes the patterns used in the current Rust and MQL5 code. Read the [architecture](architecture.md) for component boundaries and the [protocol reference](protocol.md) for telemetry fields.

## Rust organization

- Keep `main.rs` small. Command parsing and output belong in `cli.rs`.
- Put domain types in `domain.rs` or the module that owns the concept. Keep terminal-specific collection in the EA.
- Pass configuration, runtime views, timestamps and halt state into evaluation functions. This keeps local checks and strategy decisions testable with fixed inputs.
- Keep strategy decisions separate from persistence. `Strategy::evaluate` returns a signal, no action or a duplicate. The workflow adds validation and the journal stores the result.
- Use `MarketIntent` for proposed market trades and `Report` for validation results. Route new proposal sources through `risk::evaluate`.
- Keep broker-changing operations outside the current proposal workflow. Milestone 5 owns execution work.

## Types and serialization

- Use the project's decimal wrapper for prices, volumes and monetary amounts. JSON and TOML decimal values use strings.
- Use enums for a fixed set of states and sides. Serde uses `snake_case` for serialized enum variants.
- Represent missing data with `Option` when it is genuinely optional. Local validation should explain missing inputs.
- Use `#[serde(default)]` when older stored records or messages need a compatible default. Configuration structs generally use `deny_unknown_fields` to catch misspelled settings.
- Keep persisted and emitted field names stable. Update fixtures and documentation when a format changes.

## Errors and output

CLI-facing functions commonly return `Result<T, String>` with context about the failed command or file. Bridge I/O uses `std::io::Result`. Journal operations propagate errors through a boxed error type.

Use `?` to propagate failures and include useful context at boundaries. Invalid user input should return an error. A proposal that fails local checks should be saved with its report so the user can inspect the reasons.

Data commands emit JSON. Help prints usage text. The watcher emits one JSON object per line. Bridge logs use JSON Lines and include the timestamp, level, component, event and details.

## Time and freshness

- Pass `now_ms` explicitly to evaluation code and use fixed times in tests.
- Keep source tick timestamps separate from local receipt times. MT5 tick timestamps are not assumed to be UTC.
- Use `View::state` to assess the current view. Proposal validation also considers the reported tick age and configured age limit.
- Preserve the original report when reading a proposal. `Proposal::view` computes the current review state.

## Persistence

Use `Journal` for SQLite access. Proposal records and their review events are written in one transaction. Live strategy polling stores the cursor and any proposal in the same transaction. Repeated strategy inputs reuse the original proposal.

Schema changes should check `PRAGMA user_version` and migrate existing databases without discarding history. The current schema version is 3. Add tests for upgrades and existing records when changing the schema.

## MQL5 conventions

- Keep the EA focused on terminal data collection and telemetry. Use the timer to publish snapshots and quotes.
- Use the existing JSON formatting helpers and decimal formatting functions for consistent messages.
- Release timer and connection resources in `OnDeinit`. Report failures through the existing status and log functions.
- When changing telemetry fields, update the Rust types, protocol documentation and fixtures together. Compile the EA in MetaEditor and verify the resulting build in the demo terminal when available.

## Testing

Unit tests live beside their modules in `#[cfg(test)]` blocks. CLI integration tests live in `tests/` and invoke the compiled `trader` binary with isolated runtime directories under `target/`.

Use synthetic snapshots and fixed event sequences for repeatable tests. Cover successful results, missing inputs, stale data and duplicate handling where relevant. The bridge tests include a fake EA exchange. The CLI tests check persistence across separate process invocations.

Run the local checks from the package directory.

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

The [GitHub Actions workflow](../.github/workflows/rust-tests.yml) currently runs `cargo +stable test --locked` on Windows for pushes and pull requests.

## Adding a strategy

1. Implement `Strategy` with deterministic decisions for ordered `MarketEvent` inputs.
2. Add and validate its configuration in `config.rs`. Update the workflow in `strategy.rs` to create the intent and record its input provenance.
3. Give the strategy a stable identity that includes its relevant parameters and inputs. Preserve duplicate detection and cursor behavior.
4. Route signals through the shared local checks and journal. Expose results through the existing proposal views.
5. Add fixed-sequence tests for signals, no action, invalid ordering, stale data and repeated inputs. Update the example configuration and usage documentation.

For existing commands and examples, see the [README](../README.md).
