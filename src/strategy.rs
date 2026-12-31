use crate::config::Config;
use crate::domain::{Decimal, Quote};
use crate::execution::{MarketIntent, Side};
use crate::proposal::Proposal;
use crate::risk::{self, Context};
use crate::runtime::View;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

pub const NAME: &str = "threshold_cross_v1";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MarketEvent {
    pub observed_at_ms: u64,
    pub symbol: String,
    pub tick_time_msc: u64,
    pub bid: Decimal,
    pub ask: Decimal,
}

pub fn load_events(path: &std::path::Path) -> Result<Vec<MarketEvent>, String> {
    let contents = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut events = Vec::new();
    for (line, text) in contents.lines().enumerate() {
        if text.trim().is_empty() {
            continue;
        }
        let event = serde_json::from_str(text)
            .map_err(|e| format!("{} line {}: {e}", path.display(), line + 1))?;
        events.push(event);
    }
    if events.is_empty() {
        return Err("events file is empty".into());
    }
    Ok(events)
}

impl From<&Quote> for MarketEvent {
    fn from(quote: &Quote) -> Self {
        Self {
            observed_at_ms: quote.observed_at_unix_ms,
            symbol: quote.symbol.clone(),
            tick_time_msc: quote.tick_time_msc,
            bid: quote.bid.clone(),
            ask: quote.ask.clone(),
        }
    }
}

impl MarketEvent {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.symbol.trim().is_empty()
            || self.observed_at_ms == 0
            || self.tick_time_msc == 0
            || self.bid.0 <= rust_decimal::Decimal::ZERO
            || self.ask.0 < self.bid.0
        {
            return Err("market events require a symbol, timestamps and a valid bid/ask".into());
        }
        Ok(())
    }

    pub(crate) fn same_tick(&self, other: &Self) -> bool {
        self.symbol == other.symbol
            && self.tick_time_msc == other.tick_time_msc
            && self.bid == other.bid
            && self.ask == other.ask
    }

    fn identity(&self) -> Value {
        json!([
            self.symbol,
            self.tick_time_msc,
            self.bid.0.normalize().to_string(),
            self.ask.0.normalize().to_string()
        ])
    }

    fn quote(&self) -> Quote {
        Quote {
            observed_at_unix_ms: self.observed_at_ms,
            symbol: self.symbol.clone(),
            bid: self.bid.clone(),
            ask: self.ask.clone(),
            tick_time_msc: self.tick_time_msc,
            tick_age_ms_at_observation: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ThresholdConfig {
    pub threshold: Decimal,
    pub max_event_gap_ms: u64,
    pub side: Side,
    pub volume: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Option<Decimal>,
}

impl ThresholdConfig {
    pub fn validate(&self) -> Result<(), String> {
        let zero = rust_decimal::Decimal::ZERO;
        if self.threshold.0 <= zero
            || self.volume.0 <= zero
            || self.stop_loss.0 <= zero
            || self.take_profit.as_ref().is_some_and(|v| v.0 <= zero)
            || self.max_event_gap_ms == 0
        {
            return Err(
                "strategy threshold, volume, stops and max_event_gap_ms must be positive".into(),
            );
        }
        Ok(())
    }

    fn identity(&self) -> Value {
        let normalized = |v: &Decimal| v.0.normalize().to_string();
        json!([
            self.side,
            self.max_event_gap_ms,
            normalized(&self.threshold),
            normalized(&self.volume),
            normalized(&self.stop_loss),
            self.take_profit.as_ref().map(normalized)
        ])
    }

    pub fn cursor_key(&self, symbol: &str) -> String {
        json!([NAME, symbol, self.identity()]).to_string()
    }
}

pub enum Decision {
    NoAction(&'static str),
    Duplicate,
    Signal(MarketIntent),
}

/// A strategy consumes ordered market events and has no access to the broker.
pub trait Strategy {
    fn evaluate(
        &self,
        previous: Option<&MarketEvent>,
        event: &MarketEvent,
    ) -> Result<Decision, String>;
}

impl Strategy for ThresholdConfig {
    fn evaluate(
        &self,
        previous: Option<&MarketEvent>,
        event: &MarketEvent,
    ) -> Result<Decision, String> {
        self.validate()?;
        event.validate()?;
        let Some(previous) = previous else {
            return Ok(Decision::NoAction("initial_event"));
        };
        previous.validate()?;
        if previous.symbol != event.symbol {
            return Err("strategy events must use the same symbol".into());
        }
        if event.observed_at_ms < previous.observed_at_ms
            || event.tick_time_msc < previous.tick_time_msc
        {
            return Err("strategy events must be in timestamp order".into());
        }
        if previous.same_tick(event) {
            return Ok(Decision::Duplicate);
        }
        if event.observed_at_ms - previous.observed_at_ms > self.max_event_gap_ms {
            return Ok(Decision::NoAction("event_gap_reset"));
        }
        let crossed = match self.side {
            Side::Buy => previous.bid.0 < self.threshold.0 && event.bid.0 >= self.threshold.0,
            Side::Sell => previous.bid.0 > self.threshold.0 && event.bid.0 <= self.threshold.0,
        };
        if !crossed {
            return Ok(Decision::NoAction("no_crossing"));
        }
        Ok(Decision::Signal(MarketIntent {
            symbol: event.symbol.clone(),
            side: self.side,
            volume: self.volume.clone(),
            stop_loss: self.stop_loss.clone(),
            take_profit: self.take_profit.clone(),
        }))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Origin {
    pub strategy_name: String,
    pub input_reference: String,
    pub parameters: ThresholdConfig,
    pub previous_event: MarketEvent,
    pub event: MarketEvent,
}

impl Origin {
    pub fn same_input(&self, other: &Self) -> bool {
        self.strategy_name == other.strategy_name
            && self.parameters.identity() == other.parameters.identity()
            && self.previous_event.same_tick(&other.previous_event)
            && self.event.same_tick(&other.event)
    }
}

pub struct Step {
    pub decision: &'static str,
    pub reason: Option<&'static str>,
    pub proposal: Option<Proposal>,
    pub already_recorded: bool,
}

impl Step {
    pub fn output(&self, now: u64, view: Option<&View>, halted: bool) -> Value {
        json!({
            "decision": self.decision,
            "reason": self.reason,
            "already_recorded": self.already_recorded,
            "proposal": self.proposal.as_ref().map(|p| p.view(now, view, halted))
        })
    }
}

pub fn step(
    config: &Config,
    previous: Option<&MarketEvent>,
    event: &MarketEvent,
    live: Option<&View>,
    now: u64,
    halted: bool,
) -> Result<Step, String> {
    let strategy = config
        .strategy
        .as_ref()
        .ok_or("missing [strategy] configuration")?;
    if event.symbol != config.market.symbol {
        return Err("event symbol must match market.symbol".into());
    }
    let (decision, reason, intent) = match strategy.evaluate(previous, event)? {
        Decision::NoAction(reason) => ("no_action", Some(reason), None),
        Decision::Duplicate => ("duplicate", Some("same_tick"), None),
        Decision::Signal(intent) => ("proposal", None, Some(intent)),
    };
    let proposal = if let Some(intent) = intent {
        let previous = previous.ok_or("signal requires a previous event")?;
        let key = json!([
            NAME,
            strategy.identity(),
            previous.identity(),
            event.identity()
        ]);
        let id = Uuid::new_v5(&Uuid::NAMESPACE_OID, key.to_string().as_bytes()).to_string();
        let origin = Origin {
            strategy_name: NAME.into(),
            input_reference: id.clone(),
            parameters: strategy.clone(),
            previous_event: previous.clone(),
            event: event.clone(),
        };
        // Historical events cannot borrow the current quote's freshness.
        let mut matched_view = live.cloned();
        let matches_live = live
            .and_then(|view| view.quote.as_ref())
            .is_some_and(|quote| event.same_tick(&MarketEvent::from(quote)));
        if !matches_live && let Some(view) = matched_view.as_mut() {
            view.connected = false;
            view.quote = Some(event.quote());
        }
        let mut report = risk::evaluate(
            config,
            &intent,
            Context {
                view: matched_view.as_ref(),
                now_ms: now,
                halted,
            },
        );
        if report.quote.is_none() {
            report.quote = Some(event.quote());
        }
        report.checks.push(risk::Check {
            name: "event_matches_snapshot".into(),
            passed: matches_live,
            detail: "The signal tick must match the current runtime quote.".into(),
        });
        Some(Proposal {
            id,
            source: format!("strategy:{NAME}"),
            created_at_ms: now,
            intent,
            report,
            origin: Some(origin),
        })
    } else {
        None
    };
    Ok(Step {
        decision,
        reason,
        proposal,
        already_recorded: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::parse_decimal;

    fn config() -> Config {
        let text = format!(
            "{}\n[strategy]\nthreshold = \"1.08455\"\nside = \"buy\"\nvolume = \"0.10\"\nstop_loss = \"1.08000\"\nmax_event_gap_ms = 30000\n",
            include_str!("../config/example.toml")
        );
        toml::from_str(&text).unwrap()
    }

    fn event(time: u64, bid: &str) -> MarketEvent {
        let bid = parse_decimal(bid).unwrap();
        MarketEvent {
            observed_at_ms: time,
            symbol: "EURUSD.pro".into(),
            tick_time_msc: time,
            ask: bid.clone(),
            bid,
        }
    }

    #[test]
    fn crossing_is_repeatable_and_identifies_inputs() {
        let config = config();
        let before = event(1000, "1.08450");
        let after = event(2000, "1.08455");
        let first = step(&config, Some(&before), &after, None, 3000, false).unwrap();
        let second = step(&config, Some(&before), &after, None, 4000, false).unwrap();
        let a = first.proposal.unwrap();
        let b = second.proposal.unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(a.intent, b.intent);
        assert_eq!(a.origin.as_ref().unwrap().input_reference, a.id);
        assert_eq!(a.source, format!("strategy:{NAME}"));
        assert_ne!(a.report.result, risk::ReviewState::ValidForReview);
        assert!(
            a.report
                .checks
                .iter()
                .any(|c| c.name == "event_matches_snapshot" && !c.passed)
        );
    }

    #[test]
    fn handles_boundaries_duplicates_gaps_and_ordering() {
        let config = config();
        let strategy = config.strategy.as_ref().unwrap();
        let first = event(1000, "1.08450");
        let mut repeated = first.clone();
        repeated.observed_at_ms = 1500;
        assert!(matches!(
            strategy.evaluate(None, &first),
            Ok(Decision::NoAction("initial_event"))
        ));
        assert!(matches!(
            strategy.evaluate(Some(&first), &repeated),
            Ok(Decision::Duplicate)
        ));
        assert!(matches!(
            strategy.evaluate(Some(&first), &event(2000, "1.08451")),
            Ok(Decision::NoAction("no_crossing"))
        ));
        assert!(matches!(
            strategy.evaluate(Some(&first), &event(2000, "1.08455")),
            Ok(Decision::Signal(_))
        ));
        assert!(matches!(
            strategy.evaluate(Some(&first), &event(32001, "1.08460")),
            Ok(Decision::NoAction("event_gap_reset"))
        ));
        assert!(
            strategy
                .evaluate(Some(&first), &event(999, "1.08460"))
                .is_err()
        );
        let mut wrong_symbol = event(2000, "1.08460");
        wrong_symbol.symbol = "OTHER".into();
        assert!(strategy.evaluate(Some(&first), &wrong_symbol).is_err());
        wrong_symbol.symbol = first.symbol.clone();
        wrong_symbol.ask = parse_decimal("0.1").unwrap();
        assert!(strategy.evaluate(Some(&first), &wrong_symbol).is_err());
    }

    #[test]
    fn sell_crosses_downward() {
        let mut config = config();
        config.strategy.as_mut().unwrap().side = Side::Sell;
        let strategy = config.strategy.as_ref().unwrap();
        let before = event(1000, "1.08460");
        let after = event(2000, "1.08455");
        let Decision::Signal(intent) = strategy.evaluate(Some(&before), &after).unwrap() else {
            panic!("expected sell signal");
        };
        assert_eq!(intent.side, Side::Sell);
        assert!(matches!(
            strategy.evaluate(Some(&after), &event(3000, "1.08450")),
            Ok(Decision::NoAction(_))
        ));
    }
}
