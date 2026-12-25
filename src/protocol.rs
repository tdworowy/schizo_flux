use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const VERSION: u32 = 1;
pub const MAX_FRAME_BYTES: usize = 65_536;

#[derive(Debug, Deserialize)]
pub struct Incoming {
    pub protocol_version: u32,
    pub message_id: String,
    pub message_type: String,
    pub payload: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Hello {
    pub terminal_connected: bool,
    pub server: String,
    pub trade_mode: String,
    pub margin_mode: String,
    pub currency: String,
}

#[derive(Serialize)]
pub struct Outgoing<'a> {
    pub protocol_version: u32,
    pub message_id: String,
    pub correlation_id: &'a str,
    pub message_type: &'static str,
    pub sent_at_unix_ms: u64,
    pub payload: Ack,
}

#[derive(Serialize)]
pub struct Ack {
    pub accepted: bool,
    pub trading_enabled: bool,
    pub reason: &'static str,
    pub telemetry_requested: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hello_envelope() {
        let message: Incoming = serde_json::from_str(
            r#"{"protocol_version":1,"message_id":"ea-1","message_type":"hello","payload":{"terminal_connected":true,"server":"demo","trade_mode":"demo","margin_mode":"hedging","currency":"USD"}}"#,
        )
        .unwrap();
        let hello: Hello = serde_json::from_value(message.payload).unwrap();
        assert_eq!(message.protocol_version, VERSION);
        assert!(hello.terminal_connected);
        assert_eq!(hello.trade_mode, "demo");
    }
}
