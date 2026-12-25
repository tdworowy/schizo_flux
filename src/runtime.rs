use crate::domain::{AccountSnapshot, ActiveOrder, Inventory, Position, Quote, SymbolSnapshot};
use crate::protocol::Hello;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct View {
    pub connected: bool,
    pub connected_at_ms: Option<u64>,
    pub last_heartbeat_ms: Option<u64>,
    pub heartbeat_timeout_ms: u64,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub received_at_ms: BTreeMap<String, u64>,
    pub hello: Option<Hello>,
    pub account: Option<AccountSnapshot>,
    pub symbol: Option<SymbolSnapshot>,
    pub quote: Option<Quote>,
    pub positions: Option<Inventory<Position>>,
    pub orders: Option<Inventory<ActiveOrder>>,
}

impl View {
    pub fn new(heartbeat_timeout_ms: u64) -> Self {
        Self {
            connected: false,
            connected_at_ms: None,
            last_heartbeat_ms: None,
            heartbeat_timeout_ms,
            updated_at_ms: now_ms(),
            received_at_ms: BTreeMap::new(),
            hello: None,
            account: None,
            symbol: None,
            quote: None,
            positions: None,
            orders: None,
        }
    }

    pub fn start(&mut self, hello: Hello) {
        *self = Self::new(self.heartbeat_timeout_ms);
        self.connected = true;
        self.connected_at_ms = Some(now_ms());
        self.hello = Some(hello);
        self.updated_at_ms = now_ms();
    }

    pub fn disconnect(&mut self) {
        self.connected = false;
        self.updated_at_ms = now_ms();
    }

    pub fn state(&self, now: u64) -> &'static str {
        if !self.connected {
            return "disconnected";
        }
        let last = self.last_heartbeat_ms.or(self.connected_at_ms).unwrap_or(0);
        if now.saturating_sub(last) > self.heartbeat_timeout_ms {
            return "stale";
        }
        if self.last_heartbeat_ms.is_none()
            || self.account.is_none()
            || self.symbol.is_none()
            || self.quote.is_none()
            || self.positions.is_none()
            || self.orders.is_none()
        {
            return "synchronizing";
        }
        for kind in [
            "account_snapshot",
            "symbol_snapshot",
            "quote",
            "positions_snapshot",
            "orders_snapshot",
        ] {
            if self
                .received_at_ms
                .get(kind)
                .is_none_or(|time| now.saturating_sub(*time) > self.heartbeat_timeout_ms)
            {
                return "stale";
            }
        }
        "diagnostic_current"
    }
}

pub struct Runtime {
    pub dir: PathBuf,
}

impl Runtime {
    pub fn new(dir: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn publish(&self, view: &View) -> io::Result<()> {
        let temp = self.dir.join("view.json.tmp");
        let target = self.dir.join("view.json");
        let bytes = serde_json::to_vec(view).map_err(io::Error::other)?;
        fs::write(&temp, bytes)?;
        // A CLI reader may briefly hold the destination open on Windows.
        for attempt in 0..8 {
            match fs::rename(&temp, &target) {
                Ok(()) => return Ok(()),
                Err(error)
                    if attempt < 7
                        && (error.kind() == io::ErrorKind::PermissionDenied
                            || matches!(error.raw_os_error(), Some(32 | 33))) =>
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!()
    }

    pub fn log(&self, level: &str, component: &str, event: &str, details: Value) {
        let entry = json!({
            "timestamp_unix_ms": now_ms(),
            "level": level,
            "component": component,
            "event": event,
            "details": details
        });
        let result = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("trader.jsonl"))
            .and_then(|mut file| writeln!(file, "{entry}"));
        if let Err(error) = result {
            eprintln!("could not write log: {error}");
        }
        eprintln!("{entry}");
    }
}

pub fn read_view(dir: &Path) -> io::Result<View> {
    let bytes = fs::read(dir.join("view.json"))?;
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_and_disconnected_views_are_never_current() {
        let mut view = View::new(10_000);
        assert_eq!(view.state(1), "disconnected");
        view.connected = true;
        view.connected_at_ms = Some(100);
        assert_eq!(view.state(101), "synchronizing");
        assert_eq!(view.state(10_101), "stale");
        view.disconnect();
        assert_eq!(view.state(101), "disconnected");
    }

    #[test]
    fn reconnect_discards_old_snapshots() {
        let mut view = View::new(10_000);
        view.last_heartbeat_ms = Some(1);
        view.positions = Some(Inventory {
            observed_at_unix_ms: 1,
            items: vec![],
        });
        view.start(Hello {
            terminal_connected: true,
            server: "demo".into(),
            trade_mode: "demo".into(),
            margin_mode: "hedging".into(),
            currency: "PLN".into(),
        });
        assert!(view.positions.is_none());
        assert!(view.last_heartbeat_ms.is_none());
        assert_eq!(view.state(now_ms()), "synchronizing");
    }

    #[test]
    fn old_snapshot_makes_view_stale_even_with_heartbeats() {
        let mut view = View::new(10_000);
        view.connected = true;
        view.last_heartbeat_ms = Some(20_000);
        view.account = Some(
            serde_json::from_value(serde_json::json!({
                "observed_at_unix_ms": 1, "server": "demo", "currency": "PLN",
                "trade_mode": "demo", "margin_mode": "hedging",
                "trade_allowed": true, "expert_trade_allowed": true,
                "balance": "1", "equity": "1", "free_margin": "1", "margin": "0"
            }))
            .unwrap(),
        );
        view.symbol = Some(
            serde_json::from_value(serde_json::json!({
                "observed_at_unix_ms": 1, "symbol": "X", "digits": 2, "point": "0.01",
                "tick_size": null, "tick_value": null, "volume_min": null,
                "volume_max": null, "volume_step": null, "trade_mode": "full",
                "stops_level_points": null, "freeze_level_points": null
            }))
            .unwrap(),
        );
        view.quote = Some(
            serde_json::from_value(serde_json::json!({
                "observed_at_unix_ms": 1, "symbol": "X", "bid": "1", "ask": "2", "tick_time_msc": 1
            }))
            .unwrap(),
        );
        view.positions = Some(Inventory {
            observed_at_unix_ms: 1,
            items: vec![],
        });
        view.orders = Some(Inventory {
            observed_at_unix_ms: 1,
            items: vec![],
        });
        for kind in [
            "account_snapshot",
            "symbol_snapshot",
            "quote",
            "positions_snapshot",
            "orders_snapshot",
        ] {
            view.received_at_ms.insert(kind.into(), 20_000);
        }
        assert_eq!(view.state(20_001), "diagnostic_current");
        view.received_at_ms.insert("orders_snapshot".into(), 1);
        assert_eq!(view.state(20_001), "stale");
    }
}
