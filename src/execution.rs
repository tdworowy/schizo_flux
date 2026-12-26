use crate::domain::Decimal;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Buy,
    Sell,
}

impl FromStr for Side {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "buy" => Ok(Self::Buy),
            "sell" => Ok(Self::Sell),
            _ => Err("side must be buy or sell".into()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MarketIntent {
    pub symbol: String,
    pub side: Side,
    pub volume: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Option<Decimal>,
}

pub fn parse_decimal(value: &str) -> Result<Decimal, String> {
    rust_decimal::Decimal::from_str_exact(value)
        .map(Decimal)
        .map_err(|error| format!("invalid decimal {value:?}: {error}"))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    Created,
    Validated,
    Dispatching,
    Sent,
    Accepted,
    Placed,
    PartiallyFilled,
    Filled,
    Rejected,
    Cancelled,
    Unknown,
}

impl OrderState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Validated => "validated",
            Self::Dispatching => "dispatching",
            Self::Sent => "sent",
            Self::Accepted => "accepted",
            Self::Placed => "placed",
            Self::PartiallyFilled => "partially_filled",
            Self::Filled => "filled",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
            Self::Unknown => "unknown",
        }
    }

    pub fn can_transition(self, next: Self) -> bool {
        use OrderState::*;
        matches!(
            (self, next),
            (Created, Validated | Rejected)
                | (Validated, Dispatching | Rejected)
                | (Dispatching, Sent | Unknown | Rejected)
                | (
                    Sent,
                    Accepted | Placed | PartiallyFilled | Filled | Rejected | Cancelled | Unknown
                )
                | (
                    Accepted,
                    Placed | PartiallyFilled | Filled | Rejected | Cancelled | Unknown
                )
                | (
                    Placed,
                    PartiallyFilled | Filled | Rejected | Cancelled | Unknown
                )
                | (PartiallyFilled, Filled | Cancelled | Unknown)
                | (
                    Unknown,
                    Accepted | Placed | PartiallyFilled | Filled | Rejected | Cancelled
                )
        )
    }

    pub fn unresolved(self) -> bool {
        matches!(
            self,
            Self::Dispatching
                | Self::Sent
                | Self::Accepted
                | Self::Placed
                | Self::PartiallyFilled
                | Self::Unknown
        )
    }
}

impl fmt::Display for OrderState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for OrderState {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        [
            Self::Created,
            Self::Validated,
            Self::Dispatching,
            Self::Sent,
            Self::Accepted,
            Self::Placed,
            Self::PartiallyFilled,
            Self::Filled,
            Self::Rejected,
            Self::Cancelled,
            Self::Unknown,
        ]
        .into_iter()
        .find(|state| state.as_str() == value)
        .ok_or_else(|| format!("unknown order state {value:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncertain_outcomes_cannot_be_resent() {
        assert!(OrderState::Dispatching.can_transition(OrderState::Unknown));
        assert!(OrderState::Unknown.unresolved());
        assert!(!OrderState::Unknown.can_transition(OrderState::Validated));
        assert!(!OrderState::Unknown.can_transition(OrderState::Dispatching));
        assert!(OrderState::Sent.can_transition(OrderState::Filled));
    }

    #[test]
    fn states_round_trip() {
        let state = OrderState::PartiallyFilled;
        assert_eq!(state.as_str().parse::<OrderState>().unwrap(), state);
        assert!("bogus".parse::<OrderState>().is_err());
    }
}
