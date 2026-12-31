use crate::domain::Decimal;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub bridge: Bridge,
    pub account: Account,
    pub market: Market,
    #[serde(default)]
    pub trading: Trading,
    #[serde(default)]
    pub risk: Risk,
    #[serde(default)]
    pub strategy: Option<crate::strategy::ThresholdConfig>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bridge {
    pub heartbeat_interval_ms: u64,
    pub heartbeat_timeout_ms: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub expected_server: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Market {
    pub symbol: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trading {
    pub mode: TradingMode,
    pub allow_orders: bool,
    pub magic_number: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TradingMode {
    #[default]
    ReadOnly,
    DryRun,
    Demo,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Risk {
    pub allowed_symbols: Vec<String>,
    pub max_order_volume: Option<Decimal>,
    pub max_bot_positions: Option<usize>,
    pub max_total_volume_per_symbol: Option<Decimal>,
    pub max_risk_per_trade: Option<Decimal>,
    pub max_quote_age_ms: Option<u64>,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut config: Self = toml::from_str(&text).map_err(|e| e.to_string())?;
        if let Some(value) = optional_env("TRADER_SYMBOL")? {
            config.market.symbol = value;
        }
        if let Some(value) = optional_env("TRADER_EXPECTED_SERVER")? {
            config.account.expected_server = value;
        }
        if let Some(value) = optional_env("TRADER_HEARTBEAT_TIMEOUT_MS")? {
            config.bridge.heartbeat_timeout_ms = value.parse().map_err(|_| {
                "TRADER_HEARTBEAT_TIMEOUT_MS must be an unsigned integer".to_owned()
            })?;
        }
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), String> {
        if let Some(strategy) = &self.strategy {
            strategy.validate()?;
        }
        if self.account.expected_server.trim().is_empty() || self.market.symbol.trim().is_empty() {
            return Err("expected_server and market.symbol must be set".into());
        }
        // The current EA emits a heartbeat every two seconds.
        if self.bridge.heartbeat_interval_ms != 2000 {
            return Err("heartbeat_interval_ms must match the EA interval of 2000".into());
        }
        if self.bridge.heartbeat_timeout_ms <= self.bridge.heartbeat_interval_ms {
            return Err("heartbeat timeout must exceed the heartbeat interval".into());
        }
        if self.bridge.heartbeat_timeout_ms < 6000 {
            return Err(
                "heartbeat timeout must allow for the five-second snapshot interval".into(),
            );
        }
        if self.trading.allow_orders && self.trading.mode != TradingMode::Demo {
            return Err("allow_orders requires demo mode".into());
        }
        if self.trading.magic_number.is_some_and(|value| value <= 0) {
            return Err("magic_number must be positive when configured".into());
        }
        if self.trading.mode == TradingMode::Demo
            && (!self.trading.allow_orders
                || self.trading.magic_number.is_none()
                || !self.risk.configured())
        {
            return Err(
                "demo mode requires explicit order enablement, magic number and risk limits".into(),
            );
        }
        Ok(())
    }
}

impl Risk {
    pub fn configured(&self) -> bool {
        !self.allowed_symbols.is_empty()
            && self
                .allowed_symbols
                .iter()
                .all(|symbol| !symbol.trim().is_empty())
            && self
                .max_order_volume
                .as_ref()
                .is_some_and(|v| v.0 > rust_decimal::Decimal::ZERO)
            && self.max_bot_positions.is_some_and(|v| v > 0)
            && self
                .max_total_volume_per_symbol
                .as_ref()
                .is_some_and(|v| v.0 > rust_decimal::Decimal::ZERO)
            && self
                .max_risk_per_trade
                .as_ref()
                .is_some_and(|v| v.0 > rust_decimal::Decimal::ZERO)
            && self.max_quote_age_ms.is_some_and(|v| v > 0)
    }
}

fn optional_env(name: &str) -> Result<Option<String>, String> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(format!("{name}: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_is_valid() {
        let config: Config = toml::from_str(include_str!("../config/example.toml")).unwrap();
        assert!(config.validate().is_ok());
    }

    #[test]
    fn rejects_empty_symbol_and_short_timeouts() {
        let mut config: Config = toml::from_str(include_str!("../config/example.toml")).unwrap();
        config.market.symbol.clear();
        assert!(config.validate().is_err());
        config.market.symbol = "test".into();
        config.bridge.heartbeat_timeout_ms = 3000;
        assert!(config.validate().is_err());
    }
}
