use crate::config::Config;
use crate::domain::{
    AccountSnapshot, ActiveOrder, Heartbeat, Inventory, Position, Quote, SymbolSnapshot,
};
use crate::journal::Journal;
use crate::protocol::{Ack, Hello, Incoming, MAX_FRAME_BYTES, Outgoing, VERSION};
use crate::runtime::{Runtime, View, now_ms};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const ENDPOINT: &str = "127.0.0.1:8765";
static NEXT_MESSAGE_ID: AtomicU64 = AtomicU64::new(1);

pub fn run(config: &Config, runtime: &Runtime) -> io::Result<()> {
    let listener = TcpListener::bind(ENDPOINT)?;
    if runtime.dir.join("trader.sqlite3").exists() {
        let mut journal =
            Journal::open(&runtime.dir).map_err(|e| io::Error::other(e.to_string()))?;
        let recovered = journal
            .recover_uncertain()
            .map_err(|e| io::Error::other(e.to_string()))?;
        if recovered > 0 {
            runtime.log(
                "warn",
                "journal",
                "commands_marked_unknown",
                json!({"count": recovered}),
            );
        }
    }
    let mut view = View::new(config.bridge.heartbeat_timeout_ms);
    runtime.publish(&view)?;
    runtime.log("info", "bridge", "listening", json!({"endpoint": ENDPOINT}));
    for connection in listener.incoming() {
        match connection {
            Ok(stream) => {
                runtime.log("info", "bridge", "transport_connected", Value::Null);
                let result = handle_session(stream, config, runtime, &mut view);
                view.disconnect();
                runtime.publish(&view)?;
                match result {
                    Ok(()) => runtime.log("info", "bridge", "transport_disconnected", Value::Null),
                    Err(error) => runtime.log(
                        "warn",
                        "bridge",
                        "session_ended",
                        json!({"reason": error.to_string()}),
                    ),
                }
            }
            Err(error) => runtime.log(
                "warn",
                "bridge",
                "accept_failed",
                json!({"reason": error.to_string()}),
            ),
        }
    }
    Ok(())
}

fn handle_session(
    mut stream: TcpStream,
    config: &Config,
    runtime: &Runtime,
    view: &mut View,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let started = now_ms();
    let mut frames = FrameBuffer::default();
    let mut chunk = [0_u8; 4096];
    loop {
        let last = view
            .last_heartbeat_ms
            .filter(|_| view.connected)
            .unwrap_or(started);
        if now_ms().saturating_sub(last) > config.bridge.heartbeat_timeout_ms {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "heartbeat or hello timed out",
            ));
        }
        let count = match stream.read(&mut chunk) {
            Ok(0) if !frames.0.is_empty() => {
                return Err(invalid_data("connection ended inside a frame"));
            }
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        for frame in frames.push(&chunk[..count])? {
            let incoming: Incoming = decode_slice(&frame)?;
            if incoming.protocol_version != VERSION {
                if !view.connected {
                    send_ack(
                        &mut stream,
                        &incoming.message_id,
                        "unsupported_version",
                        false,
                    )?;
                }
                return Err(invalid_data("unsupported protocol version"));
            }
            if !view.connected {
                if incoming.message_type != "hello" {
                    return Err(invalid_data("expected hello"));
                }
                let hello: Hello = decode(incoming.payload)?;
                if !hello.terminal_connected
                    || hello.server != config.account.expected_server
                    || hello.trade_mode != "demo"
                {
                    send_ack(
                        &mut stream,
                        &incoming.message_id,
                        "account_unavailable_or_mismatch",
                        false,
                    )?;
                    return Err(invalid_data(
                        "demo account metadata does not match configuration",
                    ));
                }
                runtime.log(
                    "info",
                    "bridge",
                    "diagnostic_hello",
                    json!({
                        "message_id": incoming.message_id,
                        "server": hello.server,
                        "trade_mode": hello.trade_mode,
                        "margin_mode": hello.margin_mode,
                        "currency": hello.currency
                    }),
                );
                view.start(hello);
                send_ack(
                    &mut stream,
                    &incoming.message_id,
                    "authorization_pending",
                    true,
                )?;
            } else {
                apply_event(view, config, &incoming.message_type, incoming.payload)?;
            }
            view.updated_at_ms = now_ms();
            runtime.publish(view)?;
        }
    }
}

fn send_ack(
    stream: &mut TcpStream,
    correlation_id: &str,
    reason: &'static str,
    telemetry_requested: bool,
) -> io::Result<()> {
    let now = now_ms();
    let ack = Outgoing {
        protocol_version: VERSION,
        message_id: format!(
            "rust-{}-{}",
            std::process::id(),
            NEXT_MESSAGE_ID.fetch_add(1, Ordering::Relaxed)
        ),
        correlation_id,
        message_type: "hello_ack",
        sent_at_unix_ms: now,
        payload: Ack {
            accepted: false,
            trading_enabled: false,
            reason,
            telemetry_requested,
        },
    };
    let mut bytes = serde_json::to_vec(&ack).map_err(invalid_data)?;
    bytes.push(b'\n');
    stream.write_all(&bytes)
}

fn apply_event(view: &mut View, config: &Config, kind: &str, payload: Value) -> io::Result<()> {
    match kind {
        "heartbeat" => {
            let heartbeat: Heartbeat = decode(payload)?;
            if heartbeat.observed_at_unix_ms == 0 {
                return Err(invalid_data("heartbeat timestamp missing"));
            }
            view.last_heartbeat_ms = Some(now_ms());
        }
        "account_snapshot" => {
            let account: AccountSnapshot = decode(payload)?;
            let hello = view
                .hello
                .as_ref()
                .ok_or_else(|| invalid_data("missing hello"))?;
            if account.server != hello.server
                || account.trade_mode != hello.trade_mode
                || account.margin_mode != hello.margin_mode
                || account.currency != hello.currency
            {
                return Err(invalid_data("account metadata changed during session"));
            }
            view.account = Some(account);
        }
        "symbol_snapshot" => {
            let symbol: SymbolSnapshot = decode(payload)?;
            if symbol.symbol != config.market.symbol {
                return Err(invalid_data("symbol does not match configured symbol"));
            }
            view.symbol = Some(symbol);
        }
        "quote" => {
            let quote: Quote = decode(payload)?;
            if quote.symbol != config.market.symbol {
                return Err(invalid_data("quote does not match configured symbol"));
            }
            view.quote = Some(quote);
        }
        "positions_snapshot" => view.positions = Some(decode::<Inventory<Position>>(payload)?),
        "orders_snapshot" => view.orders = Some(decode::<Inventory<ActiveOrder>>(payload)?),
        _ => return Err(invalid_data("unexpected message type")),
    }
    if kind != "heartbeat" {
        view.received_at_ms.insert(kind.to_owned(), now_ms());
    }
    Ok(())
}

fn decode<T: DeserializeOwned>(value: Value) -> io::Result<T> {
    serde_json::from_value(value).map_err(invalid_data)
}

fn decode_slice<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    serde_json::from_slice(bytes).map_err(invalid_data)
}

fn invalid_data(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

#[derive(Default)]
struct FrameBuffer(Vec<u8>);

impl FrameBuffer {
    fn push(&mut self, bytes: &[u8]) -> io::Result<Vec<Vec<u8>>> {
        let mut frames = Vec::new();
        for &byte in bytes {
            if byte == b'\n' {
                frames.push(std::mem::take(&mut self.0));
            } else {
                if self.0.len() >= MAX_FRAME_BYTES {
                    return Err(invalid_data("frame exceeds 64 KiB"));
                }
                self.0.push(byte);
            }
        }
        Ok(frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::thread;

    fn config() -> Config {
        toml::from_str(include_str!("../config/example.toml")).unwrap()
    }

    #[test]
    fn assembles_fragmented_and_combined_frames() {
        let mut buffer = FrameBuffer::default();
        assert!(buffer.push(b"he").unwrap().is_empty());
        assert_eq!(
            buffer.push(b"llo\nnext\npar").unwrap(),
            vec![b"hello".to_vec(), b"next".to_vec()]
        );
        assert_eq!(buffer.push(b"t\n").unwrap(), vec![b"part".to_vec()]);
    }

    #[test]
    fn limits_frame_size() {
        let mut buffer = FrameBuffer::default();
        assert!(buffer.push(&vec![b'x'; MAX_FRAME_BYTES]).is_ok());
        assert!(buffer.push(b"x").is_err());
    }

    #[test]
    fn replaces_inventory_including_empty_snapshot() {
        let mut view = View::new(10_000);
        let config = config();
        apply_event(
            &mut view,
            &config,
            "positions_snapshot",
            json!({
                "observed_at_unix_ms": 1,
                "items": [{
                    "ticket": 1, "identifier": 2, "symbol": "EURUSD.pro", "side": "buy",
                    "volume": "0.10", "open_price": "1.08452", "stop_loss": "0",
                    "take_profit": "0", "profit": "-1.23", "open_time_msc": 1,
                    "magic": 0, "comment": ""
                }]
            }),
        )
        .unwrap();
        assert_eq!(view.positions.as_ref().unwrap().items.len(), 1);
        apply_event(
            &mut view,
            &config,
            "positions_snapshot",
            json!({"observed_at_unix_ms": 2, "items": []}),
        )
        .unwrap();
        assert!(view.positions.as_ref().unwrap().items.is_empty());
    }

    #[test]
    fn rejects_other_symbol_and_invalid_decimal() {
        let mut view = View::new(10_000);
        let config = config();
        let quote = json!({"observed_at_unix_ms": 1, "symbol": "OTHER", "bid": "1.1", "ask": "1.2", "tick_time_msc": 1});
        assert!(apply_event(&mut view, &config, "quote", quote).is_err());
        let quote = json!({"observed_at_unix_ms": 1, "symbol": "EURUSD.pro", "bid": "NaN", "ask": "1.2", "tick_time_msc": 1});
        assert!(apply_event(&mut view, &config, "quote", quote).is_err());
    }

    #[test]
    fn receives_full_diagnostic_view_from_fake_ea() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "schizo-flux-fixture-{}-{}",
                std::process::id(),
                NEXT_MESSAGE_ID.fetch_add(1, Ordering::Relaxed)
            ));
        let runtime = Runtime::new(dir.clone()).unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut view = View::new(10_000);
            handle_session(stream, &config(), &runtime, &mut view).unwrap();
            view
        });
        let mut client = TcpStream::connect(address).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let hello = json!({
            "protocol_version": 1,
            "message_id": "test-hello",
            "message_type": "hello",
            "payload": {
                "terminal_connected": true, "server": "OANDATMS-MT5",
                "trade_mode": "demo", "margin_mode": "hedging", "currency": "PLN"
            }
        });
        writeln!(client, "{hello}").unwrap();
        let mut line = String::new();
        BufReader::new(&client).read_line(&mut line).unwrap();
        let ack: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(ack["payload"]["telemetry_requested"], true);
        assert_eq!(ack["payload"]["trading_enabled"], false);
        client
            .write_all(include_str!("../tests/fixtures/telemetry.jsonl").as_bytes())
            .unwrap();
        // Wait for the complete view before closing the test client.
        let mut complete = false;
        for _ in 0..100 {
            if let Ok(view) = crate::runtime::read_view(&dir)
                && view.state(now_ms()) == "diagnostic_current"
            {
                complete = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(complete, "fake EA snapshots did not become current");
        drop(client);
        let view = server.join().unwrap();
        assert_eq!(view.positions.unwrap().items[0].identifier, 102);
        assert!(view.orders.unwrap().items.is_empty());
        assert_eq!(view.quote.unwrap().symbol, "EURUSD.pro");
        for name in ["view.json", "view.json.tmp", "trader.jsonl"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
