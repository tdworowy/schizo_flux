use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub bridge: Bridge,
    pub account: Account,
    pub market: Market,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bridge {
    pub heartbeat_interval_ms: u64,
    pub heartbeat_timeout_ms: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub expected_server: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Market {
    pub symbol: String,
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
        Ok(())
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
