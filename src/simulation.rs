use crate::config::{Config, Risk, TradingMode};
use crate::domain::{AccountSnapshot, Decimal, Inventory, Position, Quote, SymbolSnapshot};
use crate::execution::{MarketIntent, Side};
use crate::risk::{self, Check, Context, Report, ReviewState};
use crate::runtime::View;
use crate::strategy::{self, Decision, MarketEvent, Strategy, ThresholdConfig};
use rust_decimal::Decimal as Number;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpreadMode {
    Recorded,
    FixedTicks,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instrument {
    pub tick_size: Decimal,
    pub tick_value_per_lot: Decimal,
    pub point: Decimal,
    pub stops_level_points: u32,
    pub volume_min: Decimal,
    pub volume_max: Decimal,
    pub volume_step: Decimal,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub currency: String,
    pub initial_balance: Decimal,
    pub spread_mode: SpreadMode,
    pub spread_ticks: Option<u32>,
    pub slippage_ticks: u32,
    pub commission_per_lot_per_side: Decimal,
    pub instrument: Instrument,
}

impl Settings {
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let settings: Self = toml::from_str(&text).map_err(|e| e.to_string())?;
        settings.validate()?;
        Ok(settings)
    }

    fn validate(&self) -> Result<(), String> {
        let i = &self.instrument;
        if self.currency.trim().is_empty()
            || self.initial_balance.0 <= Number::ZERO
            || self.commission_per_lot_per_side.0 < Number::ZERO
            || [
                i.tick_size.0,
                i.tick_value_per_lot.0,
                i.point.0,
                i.volume_min.0,
                i.volume_step.0,
            ]
            .iter()
            .any(|v| *v <= Number::ZERO)
            || i.volume_max.0 < i.volume_min.0
        {
            return Err("simulation requires positive instrument values and balance, a currency, and nonnegative commission".into());
        }
        match (&self.spread_mode, self.spread_ticks) {
            (SpreadMode::Recorded, None) | (SpreadMode::FixedTicks, Some(_)) => Ok(()),
            _ => Err("spread_ticks is required only for fixed_ticks spread mode".into()),
        }
    }

    fn modeled_event(&self, event: &MarketEvent) -> Result<MarketEvent, String> {
        event.validate()?;
        let tick = self.instrument.tick_size.0;
        if event.bid.0.checked_rem(tick) != Some(Number::ZERO)
            || event.ask.0.checked_rem(tick) != Some(Number::ZERO)
        {
            return Err("event prices must align to the simulation tick size".into());
        }
        let mut modeled = event.clone();
        if let SpreadMode::FixedTicks = self.spread_mode {
            let spread = mul(tick, Number::from(self.spread_ticks.unwrap_or(0)))?;
            modeled.ask = Decimal(add(modeled.bid.0, spread)?);
        }
        Ok(modeled)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimPosition {
    pub id: u64,
    pub side: Side,
    pub volume: Decimal,
    pub entry_price: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Option<Decimal>,
    pub opened_at_ms: u64,
    pub entry_commission: Decimal,
    pub unrealized_pnl: Decimal,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillKind {
    Entry,
    StopLoss,
    TakeProfit,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimFill {
    pub position_id: u64,
    pub event_index: usize,
    pub observed_at_ms: u64,
    pub side: Side,
    pub kind: FillKind,
    pub price: Decimal,
    pub volume: Decimal,
    pub commission: Decimal,
    /// Net of both commissions for a closed position.
    pub closed_net_pnl: Option<Decimal>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimDecision {
    pub event_index: usize,
    pub observed_at_ms: u64,
    pub intent: MarketIntent,
    pub review: Report,
    pub modeled_checks: Vec<Check>,
    pub outcome: SimOutcome,
    pub position_id: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimOutcome {
    Opened,
    Rejected,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Summary {
    pub starting_balance: Decimal,
    pub ending_balance: Decimal,
    pub ending_equity: Decimal,
    pub net_pnl: Decimal,
    pub max_drawdown: Decimal,
    pub signals: usize,
    pub rejected: usize,
    pub closed_positions: usize,
    pub open_positions: usize,
    pub winning_positions: usize,
    pub losing_positions: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SimulationReport {
    pub id: String,
    pub kind: String,
    pub input_reference: String,
    pub symbol: String,
    pub strategy_name: String,
    pub strategy_parameters: ThresholdConfig,
    pub risk_limits: Risk,
    pub magic_number: i64,
    pub settings: Settings,
    pub event_count: usize,
    pub first_observed_at_ms: u64,
    pub last_observed_at_ms: u64,
    pub decisions: Vec<SimDecision>,
    pub fills: Vec<SimFill>,
    pub open_positions: Vec<SimPosition>,
    pub summary: Summary,
}

fn add(a: Number, b: Number) -> Result<Number, String> {
    a.checked_add(b)
        .ok_or_else(|| "simulation decimal overflow".into())
}

fn sub(a: Number, b: Number) -> Result<Number, String> {
    a.checked_sub(b)
        .ok_or_else(|| "simulation decimal overflow".into())
}

fn mul(a: Number, b: Number) -> Result<Number, String> {
    a.checked_mul(b)
        .ok_or_else(|| "simulation decimal overflow".into())
}

fn div(a: Number, b: Number) -> Result<Number, String> {
    a.checked_div(b)
        .ok_or_else(|| "invalid simulation decimal division".into())
}

fn pnl(settings: &Settings, position: &SimPosition, exit: Number) -> Result<Number, String> {
    let change = match position.side {
        Side::Buy => sub(exit, position.entry_price.0)?,
        Side::Sell => sub(position.entry_price.0, exit)?,
    };
    mul(
        mul(
            div(change, settings.instrument.tick_size.0)?,
            settings.instrument.tick_value_per_lot.0,
        )?,
        position.volume.0,
    )
}

fn mark(
    settings: &Settings,
    position: &SimPosition,
    event: &MarketEvent,
) -> Result<Number, String> {
    let price = match position.side {
        Side::Buy => event.bid.0,
        Side::Sell => event.ask.0,
    };
    pnl(settings, position, price)
}

fn fill_price(
    settings: &Settings,
    side: Side,
    event: &MarketEvent,
    opening: bool,
) -> Result<Number, String> {
    let slip = mul(
        settings.instrument.tick_size.0,
        Number::from(settings.slippage_ticks),
    )?;
    let price = match (side, opening) {
        (Side::Buy, true) => add(event.ask.0, slip)?,
        (Side::Sell, true) => sub(event.bid.0, slip)?,
        (Side::Buy, false) => sub(event.bid.0, slip)?,
        (Side::Sell, false) => add(event.ask.0, slip)?,
    };
    if price <= Number::ZERO {
        return Err("modeled fill price must be positive".into());
    }
    Ok(price)
}

fn exit_reason(position: &SimPosition, event: &MarketEvent) -> Option<FillKind> {
    let (stop, target) = match position.side {
        Side::Buy => (
            event.bid.0 <= position.stop_loss.0,
            position
                .take_profit
                .as_ref()
                .is_some_and(|tp| event.bid.0 >= tp.0),
        ),
        Side::Sell => (
            event.ask.0 >= position.stop_loss.0,
            position
                .take_profit
                .as_ref()
                .is_some_and(|tp| event.ask.0 <= tp.0),
        ),
    };
    if stop {
        Some(FillKind::StopLoss)
    } else if target {
        Some(FillKind::TakeProfit)
    } else {
        None
    }
}

fn equity(
    settings: &Settings,
    balance: Number,
    positions: &[SimPosition],
    event: &MarketEvent,
) -> Result<Number, String> {
    positions
        .iter()
        .try_fold(balance, |sum, p| add(sum, mark(settings, p, event)?))
}

fn simulated_view(
    config: &Config,
    settings: &Settings,
    event: &MarketEvent,
    session: u64,
    balance: Number,
    positions: &[SimPosition],
) -> Result<View, String> {
    let now = event.observed_at_ms;
    let equity = equity(settings, balance, positions, event)?;
    let magic = config
        .trading
        .magic_number
        .ok_or("simulation requires trading.magic_number")?;
    let i = &settings.instrument;
    let mut view = View::new(config.bridge.heartbeat_timeout_ms);
    view.connected = true;
    view.connected_at_ms = Some(session);
    view.last_heartbeat_ms = Some(now);
    view.updated_at_ms = now;
    for kind in [
        "account_snapshot",
        "symbol_snapshot",
        "quote",
        "positions_snapshot",
        "orders_snapshot",
    ] {
        view.received_at_ms.insert(kind.into(), now);
    }
    view.account = Some(AccountSnapshot {
        observed_at_unix_ms: now,
        server: config.account.expected_server.clone(),
        currency: settings.currency.clone(),
        trade_mode: "demo".into(),
        margin_mode: "hedging".into(),
        trade_allowed: true,
        expert_trade_allowed: true,
        balance: Decimal(balance),
        equity: Decimal(equity),
        free_margin: Decimal(equity),
        margin: Decimal(Number::ZERO),
    });
    view.symbol = Some(SymbolSnapshot {
        observed_at_unix_ms: now,
        symbol: event.symbol.clone(),
        digits: i.tick_size.0.scale(),
        point: i.point.clone(),
        tick_size: Some(i.tick_size.clone()),
        tick_value: Some(i.tick_value_per_lot.clone()),
        volume_min: Some(i.volume_min.clone()),
        volume_max: Some(i.volume_max.clone()),
        volume_step: Some(i.volume_step.clone()),
        trade_mode: "full".into(),
        stops_level_points: Some(i.stops_level_points),
        freeze_level_points: Some(0),
    });
    view.quote = Some(Quote {
        observed_at_unix_ms: now,
        symbol: event.symbol.clone(),
        bid: event.bid.clone(),
        ask: event.ask.clone(),
        tick_time_msc: event.tick_time_msc,
        tick_age_ms_at_observation: Some(0),
    });
    let items = positions
        .iter()
        .map(|p| {
            Ok(Position {
                ticket: p.id,
                identifier: p.id,
                symbol: event.symbol.clone(),
                side: match p.side {
                    Side::Buy => "buy",
                    Side::Sell => "sell",
                }
                .into(),
                volume: p.volume.clone(),
                open_price: p.entry_price.clone(),
                stop_loss: p.stop_loss.clone(),
                take_profit: p.take_profit.clone().unwrap_or(Decimal(Number::ZERO)),
                profit: Decimal(mark(settings, p, event)?),
                open_time_msc: p.opened_at_ms,
                magic,
                comment: "simulation".into(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    view.positions = Some(Inventory {
        observed_at_unix_ms: now,
        items,
    });
    view.orders = Some(Inventory {
        observed_at_unix_ms: now,
        items: Vec::new(),
    });
    Ok(view)
}

pub fn run(
    config: &Config,
    settings: &Settings,
    input: &[MarketEvent],
) -> Result<SimulationReport, String> {
    settings.validate()?;
    let strategy = config
        .strategy
        .as_ref()
        .ok_or("simulation requires [strategy]")?;
    strategy.validate()?;
    let magic = config
        .trading
        .magic_number
        .filter(|m| *m > 0)
        .ok_or("simulation requires a positive trading.magic_number")?;
    if !config.risk.configured() {
        return Err("simulation requires explicit risk limits and allowed symbols".into());
    }
    if input.is_empty() {
        return Err("simulation events are empty".into());
    }
    let mut events = Vec::with_capacity(input.len());
    let mut seen = HashSet::new();
    for (index, event) in input.iter().enumerate() {
        if event.symbol != config.market.symbol {
            return Err(format!(
                "event {}: symbol must match market.symbol",
                index + 1
            ));
        }
        if let Some(previous) = index.checked_sub(1).map(|i| &input[i])
            && (event.observed_at_ms < previous.observed_at_ms
                || event.tick_time_msc < previous.tick_time_msc)
        {
            return Err(format!("event {}: timestamps must be ordered", index + 1));
        }
        if !seen.insert((event.tick_time_msc, event.bid.0, event.ask.0)) {
            return Err(format!("event {}: duplicate tick", index + 1));
        }
        events.push(
            settings
                .modeled_event(event)
                .map_err(|e| format!("event {}: {e}", index + 1))?,
        );
    }

    // The local review receives a synthetic account and market view.
    let mut simulated_config = config.clone();
    simulated_config.account.expected_server = "simulation".into();
    simulated_config.trading.mode = TradingMode::ReadOnly;
    simulated_config.trading.allow_orders = false;
    let session = events[0].observed_at_ms;
    let starting_balance = settings.initial_balance.0;
    let mut balance = starting_balance;
    let mut peak_equity = starting_balance;
    let mut max_drawdown = Number::ZERO;
    let mut positions: Vec<SimPosition> = Vec::new();
    let mut decisions = Vec::new();
    let mut fills = Vec::new();
    let mut next_position_id = 1_u64;
    let mut previous: Option<&MarketEvent> = None;

    for (index, event) in events.iter().enumerate() {
        // Existing positions can exit on this quote before a new signal is reviewed.
        let mut remaining = Vec::new();
        for position in std::mem::take(&mut positions) {
            if let Some(kind) = exit_reason(&position, event) {
                let price = fill_price(settings, position.side, event, false)?;
                let gross = pnl(settings, &position, price)?;
                let commission = mul(settings.commission_per_lot_per_side.0, position.volume.0)?;
                let net = sub(sub(gross, position.entry_commission.0)?, commission)?;
                balance = add(balance, sub(gross, commission)?)?;
                fills.push(SimFill {
                    position_id: position.id,
                    event_index: index,
                    observed_at_ms: event.observed_at_ms,
                    side: position.side,
                    kind,
                    price: Decimal(price),
                    volume: position.volume,
                    commission: Decimal(commission),
                    closed_net_pnl: Some(Decimal(net)),
                });
            } else {
                remaining.push(position);
            }
        }
        positions = remaining;

        let decision = strategy.evaluate(previous, event)?;
        let duplicate = matches!(&decision, Decision::Duplicate);
        if let Decision::Signal(intent) = decision {
            let view = simulated_view(
                &simulated_config,
                settings,
                event,
                session,
                balance,
                &positions,
            )?;
            let mut review = risk::evaluate(
                &simulated_config,
                &intent,
                Context {
                    view: Some(&view),
                    now_ms: event.observed_at_ms,
                    halted: false,
                },
            );
            review.margin_check = "not_modeled_in_simulation".into();
            let price = fill_price(settings, intent.side, event, true)?;
            let entry_commission = mul(settings.commission_per_lot_per_side.0, intent.volume.0)?;
            let slip = mul(
                settings.instrument.tick_size.0,
                Number::from(settings.slippage_ticks),
            )?;
            let stop_fill = match intent.side {
                Side::Buy => sub(intent.stop_loss.0, slip)?,
                Side::Sell => add(intent.stop_loss.0, slip)?,
            };
            let risk_distance = sub(price, stop_fill)?.abs();
            let modeled_risk = add(
                mul(
                    mul(
                        div(risk_distance, settings.instrument.tick_size.0)?,
                        settings.instrument.tick_value_per_lot.0,
                    )?,
                    intent.volume.0,
                )?,
                mul(entry_commission, Number::from(2))?,
            )?;
            let geometry = stop_fill > Number::ZERO
                && match intent.side {
                    Side::Buy => {
                        intent.stop_loss.0 < price
                            && intent.take_profit.as_ref().is_none_or(|tp| tp.0 > price)
                    }
                    Side::Sell => {
                        intent.stop_loss.0 > price
                            && intent.take_profit.as_ref().is_none_or(|tp| tp.0 < price)
                    }
                };
            let modeled_checks = vec![
                Check {
                    name: "modeled_stop_geometry".into(),
                    passed: geometry,
                    detail: "Stops must remain on the correct side of the slipped entry price."
                        .into(),
                },
                Check {
                    name: "modeled_risk_limit".into(),
                    passed: config
                        .risk
                        .max_risk_per_trade
                        .as_ref()
                        .is_some_and(|limit| modeled_risk <= limit.0),
                    detail: format!(
                        "Estimated stop loss including slippage and round-trip commission is {modeled_risk} {}.",
                        settings.currency
                    ),
                },
                Check {
                    name: "entry_commission_balance".into(),
                    passed: equity(settings, balance, &positions, event)? >= entry_commission,
                    detail: "Equity must cover the entry commission. Margin is unmodeled.".into(),
                },
            ];
            let mut position_id = None;
            if review.result == ReviewState::ValidForReview
                && modeled_checks.iter().all(|c| c.passed)
            {
                let id = next_position_id;
                next_position_id = next_position_id
                    .checked_add(1)
                    .ok_or("too many simulated positions")?;
                balance = sub(balance, entry_commission)?;
                positions.push(SimPosition {
                    id,
                    side: intent.side,
                    volume: intent.volume.clone(),
                    entry_price: Decimal(price),
                    stop_loss: intent.stop_loss.clone(),
                    take_profit: intent.take_profit.clone(),
                    opened_at_ms: event.observed_at_ms,
                    entry_commission: Decimal(entry_commission),
                    unrealized_pnl: Decimal(Number::ZERO),
                });
                fills.push(SimFill {
                    position_id: id,
                    event_index: index,
                    observed_at_ms: event.observed_at_ms,
                    side: intent.side,
                    kind: FillKind::Entry,
                    price: Decimal(price),
                    volume: intent.volume.clone(),
                    commission: Decimal(entry_commission),
                    closed_net_pnl: None,
                });
                position_id = Some(id);
            }
            decisions.push(SimDecision {
                event_index: index,
                observed_at_ms: event.observed_at_ms,
                intent,
                review,
                modeled_checks,
                outcome: if position_id.is_some() {
                    SimOutcome::Opened
                } else {
                    SimOutcome::Rejected
                },
                position_id,
            });
        }
        if !duplicate {
            previous = Some(event);
        }
        let current_equity = equity(settings, balance, &positions, event)?;
        peak_equity = peak_equity.max(current_equity);
        max_drawdown = max_drawdown.max(sub(peak_equity, current_equity)?);
    }
    let last = events.last().ok_or("simulation events are empty")?;
    for position in &mut positions {
        position.unrealized_pnl = Decimal(mark(settings, position, last)?);
    }
    let ending_equity = equity(settings, balance, &positions, last)?;
    let closed = fills
        .iter()
        .filter_map(|fill| fill.closed_net_pnl.as_ref())
        .collect::<Vec<_>>();
    let input_bytes = serde_json::to_vec(input).map_err(|e| e.to_string())?;
    let input_reference = Uuid::new_v5(&Uuid::NAMESPACE_OID, &input_bytes).to_string();
    let summary = Summary {
        starting_balance: Decimal(starting_balance),
        ending_balance: Decimal(balance),
        ending_equity: Decimal(ending_equity),
        net_pnl: Decimal(sub(ending_equity, starting_balance)?),
        max_drawdown: Decimal(max_drawdown),
        signals: decisions.len(),
        rejected: decisions.iter().filter(|d| d.position_id.is_none()).count(),
        closed_positions: closed.len(),
        open_positions: positions.len(),
        winning_positions: closed.iter().filter(|p| p.0 > Number::ZERO).count(),
        losing_positions: closed.iter().filter(|p| p.0 < Number::ZERO).count(),
    };
    let mut report = SimulationReport {
        id: String::new(),
        kind: "simulation".into(),
        input_reference,
        symbol: config.market.symbol.clone(),
        strategy_name: strategy::NAME.into(),
        strategy_parameters: strategy.clone(),
        risk_limits: config.risk.clone(),
        magic_number: magic,
        settings: settings.clone(),
        event_count: events.len(),
        first_observed_at_ms: session,
        last_observed_at_ms: last.observed_at_ms,
        decisions,
        fills,
        open_positions: positions,
        summary,
    };
    let bytes = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    report.id = Uuid::new_v5(&Uuid::NAMESPACE_URL, &bytes).to_string();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::parse_decimal;

    fn setup() -> (Config, Settings, Vec<MarketEvent>) {
        let config =
            toml::from_str(include_str!("../config/simulation-strategy.example.toml")).unwrap();
        let settings =
            toml::from_str(include_str!("../config/simulation-settings.example.toml")).unwrap();
        let events = include_str!("../examples/simulation-events.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (config, settings, events)
    }

    fn number(value: &str) -> Number {
        parse_decimal(value).unwrap().0
    }

    #[test]
    fn replay_is_deterministic_and_accounts_for_costs_and_gaps() {
        let (config, settings, events) = setup();
        let a = run(&config, &settings, &events).unwrap();
        let b = run(&config, &settings, &events).unwrap();
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
        assert_eq!(a.summary.signals, 2);
        assert_eq!(a.summary.closed_positions, 2);
        assert_eq!(a.summary.winning_positions, 1);
        assert_eq!(a.summary.losing_positions, 1);
        assert_eq!(a.summary.net_pnl.0, number("-2.60"));
        assert_eq!(a.summary.max_drawdown.0, number("5.90"));
        assert_eq!(a.fills[1].price.0, number("1.08501"));
        assert_eq!(a.fills[3].price.0, number("1.08409"));
    }

    #[test]
    fn open_positions_are_marked_without_forced_close() {
        let (config, settings, events) = setup();
        let report = run(&config, &settings, &events[..2]).unwrap();
        assert_eq!(report.summary.open_positions, 1);
        assert_eq!(report.summary.closed_positions, 0);
        assert_eq!(report.summary.ending_balance.0, number("9999.90"));
        assert_eq!(report.summary.ending_equity.0, number("9998.80"));
        assert_eq!(report.open_positions[0].unrealized_pnl.0, number("-1.10"));
    }

    #[test]
    fn fixed_spread_and_risk_limits_change_results() {
        let (mut config, mut settings, events) = setup();
        settings.spread_mode = SpreadMode::FixedTicks;
        settings.spread_ticks = Some(2);
        settings.slippage_ticks = 0;
        settings.commission_per_lot_per_side = Decimal(number("0"));
        let report = run(&config, &settings, &events).unwrap();
        assert_eq!(report.fills[0].price.0, number("1.08457"));
        config.risk.max_risk_per_trade = Some(Decimal(number("0.01")));
        let rejected = run(&config, &settings, &events).unwrap();
        assert_eq!(rejected.summary.rejected, 2);
        assert!(rejected.fills.is_empty());
        assert!(rejected.decisions.iter().all(|d| {
            d.modeled_checks
                .iter()
                .any(|c| c.name == "modeled_risk_limit" && !c.passed)
        }));
    }

    #[test]
    fn sell_uses_ask_for_exit_and_adverse_slippage() {
        let (mut config, settings, mut events) = setup();
        let strategy = config.strategy.as_mut().unwrap();
        strategy.side = Side::Sell;
        strategy.stop_loss = Decimal(number("1.08500"));
        strategy.take_profit = Some(Decimal(number("1.08420")));
        events.truncate(3);
        events[0].bid = Decimal(number("1.08460"));
        events[0].ask = Decimal(number("1.08470"));
        events[1].bid = Decimal(number("1.08455"));
        events[1].ask = Decimal(number("1.08465"));
        events[2].bid = Decimal(number("1.08410"));
        events[2].ask = Decimal(number("1.08420"));
        let report = run(&config, &settings, &events).unwrap();
        assert_eq!(report.summary.closed_positions, 1);
        assert_eq!(report.fills[0].price.0, number("1.08454"));
        assert_eq!(report.fills[1].price.0, number("1.08421"));
        assert_eq!(report.summary.net_pnl.0, number("3.10"));
    }

    #[test]
    fn rejects_invalid_data_and_assumptions() {
        let (config, mut settings, events) = setup();
        let mut duplicate = events.clone();
        duplicate.insert(1, events[0].clone());
        assert!(
            run(&config, &settings, &duplicate)
                .unwrap_err()
                .contains("duplicate")
        );
        let mut reversed = events.clone();
        reversed.swap(0, 1);
        assert!(
            run(&config, &settings, &reversed)
                .unwrap_err()
                .contains("ordered")
        );
        let mut off_grid = events.clone();
        off_grid[0].bid = Decimal(number("1.084501"));
        assert!(
            run(&config, &settings, &off_grid)
                .unwrap_err()
                .contains("align")
        );
        settings.spread_mode = SpreadMode::FixedTicks;
        assert!(
            run(&config, &settings, &events)
                .unwrap_err()
                .contains("spread_ticks")
        );
    }
}
