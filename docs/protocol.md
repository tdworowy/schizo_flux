# Read-only bridge protocol

The bridge uses UTF-8 JSON Lines with a maximum of 65,536 bytes per message, excluding the newline. Each envelope contains `protocol_version`, `message_id`, `correlation_id`, `message_type`, `sent_at_unix_ms`, and `payload`.

The EA sends `hello` first. The current Rust response keeps `accepted` and `trading_enabled` false and can request diagnostic telemetry with `telemetry_requested`. This exchange does not satisfy the specification's full session acceptance criteria. No trade commands are supported.

After the acknowledgement, the EA sends the following payloads.

| Message | Payload |
|---|---|
| `heartbeat` | `observed_at_unix_ms` |
| `account_snapshot` | Observation time, server, currency, trade and margin modes, permission flags, balance, equity, free margin and margin |
| `symbol_snapshot` | Observation time, symbol, digits, point, tick size/value, volume limits and step, trade mode, stop and freeze levels |
| `quote` | Observation time, symbol, bid, ask, MT5 `tick_time_msc` and optional `tick_age_ms_at_observation` |
| `positions_snapshot` | Observation time and a complete `items` array of positions |
| `orders_snapshot` | Observation time and a complete `items` array of active pending orders |

Prices, volumes and monetary values are decimal strings. Optional symbol fields and an absent order expiry use JSON null. Inventory messages replace the previous inventory, including when `items` is empty. The EA sends heartbeats every two seconds, full snapshots every five seconds and the latest quote once per timer cycle when available.

The observation timestamp uses the terminal's UTC clock at second resolution. The tick timestamp is supplied by MT5 in milliseconds and is not assumed to be UTC. The EA estimates tick age using the calculated trade-server time and adds 999 ms to account for its second resolution. The estimate depends on the terminal's clock settings and excludes transport delay. Rust adds elapsed local time since receipt when evaluating freshness. A missing or invalid age prevents a proposal from passing the quote-age check. Older EA builds can still send telemetry, but need recompilation for proposal review.

See the MQL5 references for [TimeTradeServer](https://www.mql5.com/en/docs/dateandtime/timetradeserver) and [MqlTick](https://www.mql5.com/en/docs/constants/structures/mqltick).

See [the test fixture](../tests/fixtures/telemetry.jsonl) for example payloads.
