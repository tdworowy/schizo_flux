use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
pub struct Decimal(#[serde(with = "rust_decimal::serde::str")] pub rust_decimal::Decimal);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AccountSnapshot {
    pub observed_at_unix_ms: u64,
    pub server: String,
    pub currency: String,
    pub trade_mode: String,
    pub margin_mode: String,
    pub trade_allowed: bool,
    pub expert_trade_allowed: bool,
    pub balance: Decimal,
    pub equity: Decimal,
    pub free_margin: Decimal,
    pub margin: Decimal,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SymbolSnapshot {
    pub observed_at_unix_ms: u64,
    pub symbol: String,
    pub digits: u32,
    pub point: Decimal,
    pub tick_size: Option<Decimal>,
    pub tick_value: Option<Decimal>,
    pub volume_min: Option<Decimal>,
    pub volume_max: Option<Decimal>,
    pub volume_step: Option<Decimal>,
    pub trade_mode: String,
    pub stops_level_points: Option<u32>,
    pub freeze_level_points: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Quote {
    pub observed_at_unix_ms: u64,
    pub symbol: String,
    pub bid: Decimal,
    pub ask: Decimal,
    /// Timestamp supplied by MT5 for the last tick, in milliseconds.
    pub tick_time_msc: u64,
    /// Estimated tick age in the terminal's server time basis when observed.
    #[serde(default)]
    pub tick_age_ms_at_observation: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Position {
    pub ticket: u64,
    pub identifier: u64,
    pub symbol: String,
    pub side: String,
    pub volume: Decimal,
    pub open_price: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub profit: Decimal,
    pub open_time_msc: u64,
    pub magic: i64,
    pub comment: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ActiveOrder {
    pub ticket: u64,
    pub symbol: String,
    pub order_type: String,
    pub volume: Decimal,
    pub price: Decimal,
    pub stop_limit: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub expiry_msc: Option<u64>,
    pub magic: i64,
    pub comment: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Inventory<T> {
    pub observed_at_unix_ms: u64,
    pub items: Vec<T>,
}

#[derive(Debug, Deserialize)]
pub struct Heartbeat {
    pub observed_at_unix_ms: u64,
}
