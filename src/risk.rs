use crate::config::Config;
use crate::domain::Quote;
use crate::execution::{MarketIntent, Side};
use crate::runtime::View;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    ValidForReview,
    Rejected,
    Stale,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SnapshotContext {
    pub state: String,
    pub server: Option<String>,
    pub connected_at_ms: Option<u64>,
    pub received_at_ms: BTreeMap<String, u64>,
    pub last_heartbeat_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub result: ReviewState,
    pub checks: Vec<Check>,
    pub margin_check: String,
    pub estimated_risk: Option<String>,
    pub risk_currency: Option<String>,
    pub quote: Option<Quote>,
    pub evaluated_at_ms: u64,
    pub valid_until_ms: Option<u64>,
    pub snapshot: Option<SnapshotContext>,
}

pub struct Context<'a> {
    pub view: Option<&'a View>,
    pub now_ms: u64,
    pub halted: bool,
}

pub fn evaluate(config: &Config, intent: &MarketIntent, context: Context<'_>) -> Report {
    let mut checks = Vec::new();
    let mut check = |name: &str, passed, detail: &str| {
        checks.push(Check {
            name: name.to_owned(),
            passed,
            detail: detail.to_owned(),
        });
    };
    check(
        "halt",
        !context.halted,
        "New openings require the halt flag to be clear.",
    );
    check(
        "limits",
        config.risk.configured() && config.trading.magic_number.is_some_and(|m| m > 0),
        "Explicit risk limits, allowed symbols and a magic number are required.",
    );
    check(
        "symbol_allowlist",
        config
            .risk
            .allowed_symbols
            .iter()
            .any(|s| s == &intent.symbol),
        "The requested symbol must be in the configured allowlist.",
    );
    check(
        "positive_volume",
        intent.volume.0 > Decimal::ZERO,
        "Volume must be positive.",
    );
    check(
        "protective_stop",
        intent.stop_loss.0 > Decimal::ZERO,
        "Opening orders require a positive stop-loss.",
    );

    let current = context
        .view
        .is_some_and(|v| v.state(context.now_ms) == "diagnostic_current");
    check(
        "snapshot_current",
        current,
        "All required snapshots must be current.",
    );
    let account = context.view.and_then(|v| v.account.as_ref());
    check(
        "demo_account",
        account.is_some_and(|a| {
            a.trade_mode == "demo"
                && a.server == config.account.expected_server
                && a.trade_allowed
                && a.expert_trade_allowed
        }),
        "The expected demo account and trading permissions are required.",
    );
    let symbol = context
        .view
        .and_then(|v| v.symbol.as_ref())
        .filter(|s| s.symbol == intent.symbol);
    let quote = context
        .view
        .and_then(|v| v.quote.as_ref())
        .filter(|q| q.symbol == intent.symbol);
    check(
        "symbol_data",
        symbol.is_some(),
        "Metadata must match the requested symbol.",
    );
    check(
        "quote_data",
        quote.is_some_and(|q| q.bid.0 > Decimal::ZERO && q.ask.0 >= q.bid.0),
        "A valid bid and ask are required.",
    );
    let quote_age = context.view.and_then(|view| {
        let received = *view.received_at_ms.get("quote")?;
        quote?
            .tick_age_ms_at_observation?
            .checked_add(context.now_ms.checked_sub(received)?)
    });
    let quote_fresh = quote_age
        .zip(config.risk.max_quote_age_ms)
        .is_some_and(|(age, max_age)| age <= max_age);
    check(
        "quote_age",
        quote_fresh,
        "The terminal must report a tick age within the configured limit.",
    );

    let volume_valid =
        symbol.is_some_and(|s| match (&s.volume_min, &s.volume_max, &s.volume_step) {
            (Some(min), Some(max), Some(step)) if step.0 > Decimal::ZERO => {
                intent.volume.0 >= min.0
                    && intent.volume.0 <= max.0
                    && intent
                        .volume
                        .0
                        .checked_sub(min.0)
                        .is_some_and(|delta| delta.checked_rem(step.0) == Some(Decimal::ZERO))
            }
            _ => false,
        });
    check(
        "volume_constraints",
        volume_valid,
        "Volume must fit the symbol bounds and step.",
    );
    check(
        "max_order_volume",
        config
            .risk
            .max_order_volume
            .as_ref()
            .is_some_and(|v| intent.volume.0 <= v.0),
        "Volume must not exceed the configured per-order limit.",
    );
    let trade_mode = symbol.is_some_and(|s| {
        s.trade_mode == "full"
            || (s.trade_mode == "long_only" && intent.side == Side::Buy)
            || (s.trade_mode == "short_only" && intent.side == Side::Sell)
    });
    check(
        "symbol_trade_mode",
        trade_mode,
        "The symbol must permit the requested side.",
    );

    let aligned = symbol
        .and_then(|s| s.tick_size.as_ref())
        .is_some_and(|tick| {
            tick.0 > Decimal::ZERO
                && intent.stop_loss.0 % tick.0 == Decimal::ZERO
                && intent
                    .take_profit
                    .as_ref()
                    .is_none_or(|tp| tp.0 > Decimal::ZERO && tp.0 % tick.0 == Decimal::ZERO)
        });
    check(
        "tick_alignment",
        aligned,
        "Stops must align to the reported price tick size.",
    );
    let stops_valid = symbol.zip(quote).is_some_and(|(s, q)| {
        let Some(level) = s.stops_level_points else {
            return false;
        };
        let Some(distance) = s.point.0.checked_mul(Decimal::from(level)) else {
            return false;
        };
        if s.point.0 <= Decimal::ZERO {
            return false;
        }
        match intent.side {
            Side::Buy => {
                intent.stop_loss.0 < q.bid.0
                    && q.bid
                        .0
                        .checked_sub(intent.stop_loss.0)
                        .is_some_and(|d| d >= distance)
                    && intent.take_profit.as_ref().is_none_or(|tp| {
                        tp.0 > q.ask.0 && tp.0.checked_sub(q.bid.0).is_some_and(|d| d >= distance)
                    })
            }
            Side::Sell => {
                intent.stop_loss.0 > q.ask.0
                    && intent
                        .stop_loss
                        .0
                        .checked_sub(q.ask.0)
                        .is_some_and(|d| d >= distance)
                    && intent.take_profit.as_ref().is_none_or(|tp| {
                        tp.0 < q.bid.0 && q.ask.0.checked_sub(tp.0).is_some_and(|d| d >= distance)
                    })
            }
        }
    });
    check(
        "stop_distance",
        stops_valid,
        "Stops must be on the correct side and meet the reported minimum distance.",
    );

    let positions = context.view.and_then(|v| v.positions.as_ref());
    let magic = config.trading.magic_number;
    let ownership_known =
        account
            .zip(positions)
            .is_some_and(|(a, p)| match a.margin_mode.as_str() {
                "hedging" => true,
                // Existing netting positions can combine activity from multiple sources.
                "netting" | "exchange" => !p
                    .items
                    .iter()
                    .any(|position| position.symbol == intent.symbol),
                _ => false,
            });
    check(
        "ownership",
        ownership_known,
        "Existing netting positions require ownership review before a new opening.",
    );
    let owned_count = positions
        .zip(magic)
        .map(|(p, m)| p.items.iter().filter(|p| p.magic == m).count());
    check(
        "position_limit",
        owned_count
            .zip(config.risk.max_bot_positions)
            .is_some_and(|(n, max)| n < max),
        "Opening a position must remain within the managed position limit.",
    );
    let total_volume = positions.zip(magic).and_then(|(p, m)| {
        p.items
            .iter()
            .filter(|p| p.magic == m && p.symbol == intent.symbol)
            .try_fold(Decimal::ZERO, |sum, p| sum.checked_add(p.volume.0))
            .and_then(|sum| sum.checked_add(intent.volume.0))
    });
    check(
        "symbol_volume_limit",
        total_volume
            .zip(config.risk.max_total_volume_per_symbol.as_ref())
            .is_some_and(|(total, max)| total <= max.0),
        "Managed volume including the proposed order must fit the symbol limit.",
    );

    let estimate = symbol.zip(quote).and_then(|(s, q)| {
        let tick_size = s.tick_size.as_ref()?.0;
        let tick_value = s.tick_value.as_ref()?.0;
        if tick_size <= Decimal::ZERO
            || tick_value <= Decimal::ZERO
            || intent.volume.0 <= Decimal::ZERO
        {
            return None;
        }
        let entry = if intent.side == Side::Buy {
            q.ask.0
        } else {
            q.bid.0
        };
        entry
            .checked_sub(intent.stop_loss.0)?
            .abs()
            .checked_div(tick_size)?
            .checked_mul(tick_value)?
            .checked_mul(intent.volume.0)
    });
    check(
        "risk_limit",
        estimate
            .zip(config.risk.max_risk_per_trade.as_ref())
            .is_some_and(|(risk, limit)| risk <= limit.0),
        "Estimated stop-loss risk must fit the configured account-currency limit.",
    );

    let result = if checks.iter().all(|c| c.passed) {
        ReviewState::ValidForReview
    } else if context.view.is_some()
        && quote.is_some()
        && checks
            .iter()
            .all(|c| c.passed || c.name == "snapshot_current" || c.name == "quote_age")
    {
        ReviewState::Stale
    } else {
        ReviewState::Rejected
    };
    let valid_until_ms = if result == ReviewState::ValidForReview {
        context.view.and_then(|view| {
            let heartbeat = view
                .last_heartbeat_ms?
                .saturating_add(view.heartbeat_timeout_ms);
            let quote_received = *view.received_at_ms.get("quote")?;
            let remaining = config
                .risk
                .max_quote_age_ms?
                .checked_sub(quote?.tick_age_ms_at_observation?)?;
            let quote_expiry = quote_received.saturating_add(remaining);
            view.received_at_ms
                .values()
                .map(|time| time.saturating_add(view.heartbeat_timeout_ms))
                .chain([heartbeat, quote_expiry])
                .min()
        })
    } else {
        None
    };
    Report {
        result,
        checks,
        margin_check: "not_requested_until_milestone_7".into(),
        estimated_risk: estimate.map(|v| v.to_string()),
        risk_currency: account.map(|a| a.currency.clone()),
        quote: quote.cloned(),
        evaluated_at_ms: context.now_ms,
        valid_until_ms,
        snapshot: context.view.map(|view| SnapshotContext {
            state: view.state(context.now_ms).into(),
            server: view.account.as_ref().map(|account| account.server.clone()),
            connected_at_ms: view.connected_at_ms,
            received_at_ms: view.received_at_ms.clone(),
            last_heartbeat_ms: view.last_heartbeat_ms,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Risk, TradingMode};
    use crate::execution::parse_decimal;
    use serde_json::Value;

    fn setup() -> (Config, View, MarketIntent) {
        let mut config: Config = toml::from_str(include_str!("../config/example.toml")).unwrap();
        config.trading.mode = TradingMode::DryRun;
        config.trading.magic_number = Some(42);
        config.risk = Risk {
            allowed_symbols: vec!["EURUSD.pro".into()],
            max_order_volume: Some(parse_decimal("1").unwrap()),
            max_bot_positions: Some(2),
            max_total_volume_per_symbol: Some(parse_decimal("2").unwrap()),
            max_risk_per_trade: Some(parse_decimal("100").unwrap()),
            max_quote_age_ms: Some(1000),
        };
        let mut view = View::new(10_000);
        view.connected = true;
        view.last_heartbeat_ms = Some(100_000);
        for line in include_str!("../tests/fixtures/telemetry.jsonl").lines() {
            let message: Value = serde_json::from_str(line).unwrap();
            let payload = message["payload"].clone();
            match message["message_type"].as_str().unwrap() {
                "account_snapshot" => view.account = Some(serde_json::from_value(payload).unwrap()),
                "symbol_snapshot" => {
                    view.symbol = Some(serde_json::from_value(payload).unwrap());
                }
                "quote" => view.quote = Some(serde_json::from_value(payload).unwrap()),
                "positions_snapshot" => {
                    view.positions = Some(serde_json::from_value(payload).unwrap())
                }
                "orders_snapshot" => view.orders = Some(serde_json::from_value(payload).unwrap()),
                _ => {}
            }
        }
        view.symbol.as_mut().unwrap().tick_value = Some(parse_decimal("1").unwrap());
        view.quote.as_mut().unwrap().tick_time_msc = 100_000;
        view.quote.as_mut().unwrap().tick_age_ms_at_observation = Some(10);
        for kind in [
            "account_snapshot",
            "symbol_snapshot",
            "quote",
            "positions_snapshot",
            "orders_snapshot",
        ] {
            view.received_at_ms.insert(kind.into(), 100_000);
        }
        let intent = MarketIntent {
            symbol: "EURUSD.pro".into(),
            side: Side::Buy,
            volume: parse_decimal("0.10").unwrap(),
            stop_loss: parse_decimal("1.08000").unwrap(),
            take_profit: None,
        };
        (config, view, intent)
    }

    fn context(view: &View) -> Context<'_> {
        Context {
            view: Some(view),
            now_ms: 100_001,
            halted: false,
        }
    }

    #[test]
    fn evaluates_synthetic_proposal_without_execution() {
        let (config, view, intent) = setup();
        let report = evaluate(&config, &intent, context(&view));
        assert_eq!(
            report.result,
            ReviewState::ValidForReview,
            "{:?}",
            report.checks
        );
        assert_eq!(report.valid_until_ms, Some(100_990));
        assert_eq!(report.margin_check, "not_requested_until_milestone_7");
    }

    #[test]
    fn rejects_halt_stale_quote_and_invalid_volume() {
        let (config, view, mut intent) = setup();
        intent.volume = parse_decimal("0.015").unwrap();
        let mut ctx = context(&view);
        ctx.halted = true;
        ctx.now_ms = 102_000;
        let report = evaluate(&config, &intent, ctx);
        for name in ["halt", "quote_age", "volume_constraints"] {
            assert!(
                report
                    .checks
                    .iter()
                    .any(|check| check.name == name && !check.passed)
            );
        }
        assert_eq!(report.result, ReviewState::Rejected);
    }

    #[test]
    fn rejects_netting_with_existing_position() {
        let (config, mut view, intent) = setup();
        view.account.as_mut().unwrap().margin_mode = "netting".into();
        let report = evaluate(&config, &intent, context(&view));
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.name == "ownership" && !c.passed)
        );
        assert_eq!(report.result, ReviewState::Rejected);
    }

    #[test]
    fn validates_sell_stops_and_rejects_wrong_side() {
        let (config, view, mut intent) = setup();
        intent.side = Side::Sell;
        intent.stop_loss = parse_decimal("1.09000").unwrap();
        intent.take_profit = Some(parse_decimal("1.08000").unwrap());
        assert_eq!(
            evaluate(&config, &intent, context(&view)).result,
            ReviewState::ValidForReview
        );
        intent.stop_loss = parse_decimal("1.08000").unwrap();
        let report = evaluate(&config, &intent, context(&view));
        assert_eq!(report.result, ReviewState::Rejected);
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.name == "stop_distance" && !c.passed)
        );
    }

    #[test]
    fn rejects_missing_limits_and_unexpected_account() {
        let (mut config, mut view, intent) = setup();
        config.risk.max_risk_per_trade = None;
        view.account.as_mut().unwrap().server = "other".into();
        let report = evaluate(&config, &intent, context(&view));
        assert_eq!(report.result, ReviewState::Rejected);
        for name in ["limits", "demo_account", "risk_limit"] {
            assert!(report.checks.iter().any(|c| c.name == name && !c.passed));
        }
    }

    #[test]
    fn expires_quotes_and_requires_reported_age() {
        let (config, mut view, intent) = setup();
        let report = evaluate(
            &config,
            &intent,
            Context {
                now_ms: 100_991,
                ..context(&view)
            },
        );
        assert_eq!(report.result, ReviewState::Stale);
        view.quote.as_mut().unwrap().tick_age_ms_at_observation = None;
        let report = evaluate(&config, &intent, context(&view));
        assert_ne!(report.result, ReviewState::ValidForReview);
        assert!(
            report
                .checks
                .iter()
                .any(|c| c.name == "quote_age" && !c.passed)
        );
    }
}
