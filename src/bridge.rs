use crate::protocol::{Ack, Hello, Incoming, MAX_FRAME_BYTES, Outgoing, VERSION};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ENDPOINT: &str = "127.0.0.1:8765";
static NEXT_MESSAGE_ID: AtomicU64 = AtomicU64::new(1);

pub fn run() -> io::Result<()> {
    let listener = TcpListener::bind(ENDPOINT)?;
    println!("listening on {ENDPOINT}");
    for connection in listener.incoming() {
        match connection {
            Ok(stream) => {
                println!("transport connected");
                if let Err(error) = handle_session(stream) {
                    eprintln!("session ended: {error}");
                }
                println!("transport disconnected");
            }
            Err(error) => eprintln!("accept failed: {error}"),
        }
    }
    Ok(())
}

fn handle_session(mut stream: TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut frames = FrameBuffer::default();
    let mut chunk = [0_u8; 4096];
    loop {
        let count = stream.read(&mut chunk)?;
        if count == 0 {
            if !frames.0.is_empty() {
                return Err(invalid_data("connection ended inside a frame"));
            }
            return Ok(());
        }
        let completed = frames.push(&chunk[..count])?;
        if completed.len() > 1 || (!completed.is_empty() && !frames.0.is_empty()) {
            return Err(invalid_data("unexpected data after hello"));
        }
        if let Some(frame) = completed.into_iter().next() {
            let incoming: Incoming = serde_json::from_slice(&frame).map_err(invalid_data)?;
            if incoming.message_type != "hello" {
                return Err(invalid_data("expected hello"));
            }
            let reason = if incoming.protocol_version != VERSION {
                "unsupported_version"
            } else {
                let hello: Hello =
                    serde_json::from_value(incoming.payload).map_err(invalid_data)?;
                println!(
                    "hello received: terminal_connected={}, server={:?}, trade_mode={:?}, margin_mode={:?}, currency={:?}",
                    hello.terminal_connected,
                    hello.server,
                    hello.trade_mode,
                    hello.margin_mode,
                    hello.currency
                );
                // This spike only observes transport. Session authorization is not implemented.
                "authorization_pending"
            };
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let ack = Outgoing {
                protocol_version: VERSION,
                message_id: format!(
                    "rust-{}-{}",
                    std::process::id(),
                    NEXT_MESSAGE_ID.fetch_add(1, Ordering::Relaxed)
                ),
                correlation_id: &incoming.message_id,
                message_type: "hello_ack",
                sent_at_unix_ms: now,
                payload: Ack {
                    accepted: false,
                    trading_enabled: false,
                    reason,
                },
            };
            let mut bytes = serde_json::to_vec(&ack).map_err(invalid_data)?;
            bytes.push(b'\n');
            stream.write_all(&bytes)?;
            // Keep the diagnostic transport visible until the peer disconnects.
            // No further messages are dispatched in this spike.
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => return Ok(()),
                    Ok(_) => return Err(invalid_data("unexpected data after hello")),
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                        ) => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }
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

    fn exchange(version: u32) -> serde_json::Value {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_session(stream).unwrap();
        });
        let mut client = TcpStream::connect(address).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let hello = serde_json::json!({
            "protocol_version": version,
            "message_id": "test-hello",
            "message_type": "hello",
            "payload": {
                "terminal_connected": true,
                "server": "test",
                "trade_mode": "demo",
                "margin_mode": "hedging",
                "currency": "USD"
            }
        });
        let frame = format!("{hello}\n");
        for part in frame.as_bytes().chunks(7) {
            client.write_all(part).unwrap();
        }
        let mut line = String::new();
        BufReader::new(&client).read_line(&mut line).unwrap();
        drop(client);
        server.join().unwrap();
        serde_json::from_str(&line).unwrap()
    }

    #[test]
    fn exchanges_diagnostic_hello() {
        let ack = exchange(VERSION);
        assert_eq!(ack["message_type"], "hello_ack");
        assert_eq!(ack["correlation_id"], "test-hello");
        assert_eq!(ack["payload"]["reason"], "authorization_pending");
        assert_eq!(ack["payload"]["trading_enabled"], false);
    }

    #[test]
    fn reports_unsupported_version() {
        let ack = exchange(VERSION + 1);
        assert_eq!(ack["payload"]["reason"], "unsupported_version");
        assert_eq!(ack["payload"]["accepted"], false);
    }
}
