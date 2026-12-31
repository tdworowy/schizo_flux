use crate::execution::{MarketIntent, OrderState};
use crate::proposal::Proposal;
use crate::risk::{Report, ReviewState};
use crate::runtime::now_ms;
use crate::simulation::SimulationReport;
use crate::strategy::{self, MarketEvent, Step};
use crate::{config::Config, runtime::View};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::error::Error;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub struct Journal {
    connection: Connection,
}

#[derive(Serialize, Deserialize)]
struct StrategyCursor {
    connected_at_ms: u64,
    event: MarketEvent,
}

impl Journal {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let connection = Connection::open(dir.join("trader.sqlite3"))?;
        connection.busy_timeout(Duration::from_secs(2))?;
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        match version {
            0 => {
                connection.execute_batch(
                    "BEGIN IMMEDIATE;
                     CREATE TABLE IF NOT EXISTS commands (
                         id TEXT PRIMARY KEY, correlation_id TEXT NOT NULL,
                         kind TEXT NOT NULL, payload TEXT NOT NULL, state TEXT NOT NULL,
                         created_ms INTEGER NOT NULL, updated_ms INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS events (
                         id TEXT PRIMARY KEY, command_id TEXT NOT NULL,
                         state TEXT NOT NULL, at_ms INTEGER NOT NULL, details TEXT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS events_command ON events(command_id, at_ms);
                     CREATE TABLE IF NOT EXISTS control (
                         id INTEGER PRIMARY KEY CHECK(id = 1), halted INTEGER NOT NULL,
                         updated_ms INTEGER NOT NULL
                     );
                     INSERT OR IGNORE INTO control VALUES (1, 0, 0);
                     PRAGMA user_version = 1;
                     COMMIT;",
                )?;
            }
            1..=3 => {}
            _ => return Err(format!("unsupported journal schema version {version}").into()),
        }
        if version < 2 {
            connection.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS strategy_cursors (
                     strategy_key TEXT PRIMARY KEY, event TEXT NOT NULL
                 );
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        if version < 3 {
            connection.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS simulation_runs (
                     id TEXT PRIMARY KEY, input_reference TEXT NOT NULL,
                     symbol TEXT NOT NULL, summary TEXT NOT NULL, report TEXT NOT NULL
                 );
                 PRAGMA user_version = 3;
                 COMMIT;",
            )?;
        }
        Ok(Self { connection })
    }

    pub fn transition(
        &mut self,
        id: &str,
        next: OrderState,
        event_id: &str,
        details: &Value,
    ) -> Result<bool> {
        let tx = self.connection.transaction()?;
        let previous_event: Option<String> = tx
            .query_row(
                "SELECT command_id FROM events WHERE id = ?1",
                [event_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(command_id) = previous_event {
            if command_id != id {
                return Err("event ID already belongs to another command".into());
            }
            return Ok(false);
        }
        let (state, kind): (String, String) = tx.query_row(
            "SELECT state, kind FROM commands WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if kind == "proposal" || kind == "dry_run" {
            return Err("proposal and dry-run records cannot enter the broker lifecycle".into());
        }
        let current = OrderState::from_str(&state)?;
        if !current.can_transition(next) {
            return Err(format!("invalid transition {current} -> {next}").into());
        }
        let now = now_ms();
        tx.execute(
            "UPDATE commands SET state = ?1, updated_ms = ?2 WHERE id = ?3",
            params![next.as_str(), now, id],
        )?;
        tx.execute(
            "INSERT INTO events VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                event_id,
                id,
                next.as_str(),
                now,
                serde_json::to_string(details)?
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn record_proposal(&mut self, intent: MarketIntent, report: Report) -> Result<Proposal> {
        let proposal = Proposal {
            id: Uuid::new_v4().to_string(),
            source: "manual".into(),
            created_at_ms: report.evaluated_at_ms,
            intent,
            report,
            origin: None,
        };
        let tx = self.connection.transaction()?;
        insert_proposal(&tx, &proposal)?;
        tx.commit()?;
        Ok(proposal)
    }

    pub fn record_strategy(&mut self, proposal: &Proposal) -> Result<(Proposal, bool)> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = insert_or_get_strategy(&tx, proposal)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn save_simulation(&mut self, report: &SimulationReport) -> Result<bool> {
        let encoded = serde_json::to_string(report)?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT report FROM simulation_runs WHERE id = ?1",
                [&report.id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing != encoded {
                return Err("simulation identifier collision".into());
            }
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO simulation_runs VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                report.id,
                report.input_reference,
                report.symbol,
                serde_json::to_string(&report.summary)?,
                encoded
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn simulation(&self, id: &str) -> Result<Option<SimulationReport>> {
        let encoded: Option<String> = self
            .connection
            .query_row(
                "SELECT report FROM simulation_runs WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        encoded
            .map(|value| Ok(serde_json::from_str(&value)?))
            .transpose()
    }

    pub fn simulations(&self) -> Result<Vec<Value>> {
        let mut statement = self.connection.prepare(
            "SELECT id, input_reference, symbol, summary FROM simulation_runs ORDER BY rowid DESC LIMIT 50",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        rows.map(|row| {
            let (id, input_reference, symbol, summary) = row?;
            Ok(
                json!({"id": id, "input_reference": input_reference, "symbol": symbol,
                "summary": serde_json::from_str::<Value>(&summary)?}),
            )
        })
        .collect()
    }

    pub fn poll_strategy(
        &mut self,
        config: &Config,
        event: &MarketEvent,
        live: &View,
        now: u64,
    ) -> Result<(Step, bool)> {
        if live.state(now) != "diagnostic_current" {
            return Err("strategy poll requires a current runtime view".into());
        }
        let session = live
            .connected_at_ms
            .ok_or("missing runtime session timestamp")?;
        let strategy = config
            .strategy
            .as_ref()
            .ok_or("missing [strategy] configuration")?;
        let key = strategy.cursor_key(&event.symbol);
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT event FROM strategy_cursors WHERE strategy_key = ?1",
                [&key],
                |row| row.get(0),
            )
            .optional()?;
        let previous: Option<StrategyCursor> = previous
            .map(|value| serde_json::from_str(&value))
            .transpose()?;
        let halted: bool = tx.query_row("SELECT halted FROM control WHERE id = 1", [], |row| {
            row.get(0)
        })?;
        let same_session = previous
            .as_ref()
            .is_some_and(|p| p.connected_at_ms == session);
        let prior_event = previous.as_ref().filter(|_| same_session).map(|p| &p.event);
        let mut step = strategy::step(config, prior_event, event, Some(live), now, halted)?;
        if previous.is_some() && !same_session {
            step.reason = Some("session_reset");
        }
        if let Some(proposal) = step.proposal.as_ref() {
            let (stored, already_recorded) = insert_or_get_strategy(&tx, proposal)?;
            step.proposal = Some(stored);
            step.already_recorded = already_recorded;
        }
        if step.decision != "duplicate" {
            tx.execute(
                "INSERT INTO strategy_cursors VALUES (?1, ?2)
                 ON CONFLICT(strategy_key) DO UPDATE SET event = excluded.event",
                params![
                    key,
                    serde_json::to_string(&StrategyCursor {
                        connected_at_ms: session,
                        event: event.clone(),
                    })?
                ],
            )?;
        }
        tx.commit()?;
        Ok((step, halted))
    }

    pub fn reset_strategy(&mut self, config: &Config) -> Result<bool> {
        let strategy = config
            .strategy
            .as_ref()
            .ok_or("missing [strategy] configuration")?;
        let key = strategy.cursor_key(&config.market.symbol);
        Ok(self.connection.execute(
            "DELETE FROM strategy_cursors WHERE strategy_key = ?1",
            [key],
        )? > 0)
    }

    pub fn proposals(&self) -> Result<Vec<Proposal>> {
        let mut statement = self.connection.prepare(
            "SELECT e.details FROM commands c JOIN events e ON e.command_id = c.id
             WHERE c.kind = 'proposal' AND e.state IN ('validated', 'rejected')
             ORDER BY c.created_ms DESC, c.rowid DESC LIMIT 50",
        )?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }

    pub fn proposal(&self, id: &str) -> Result<Option<Proposal>> {
        let details: Option<String> = self
            .connection
            .query_row(
                "SELECT e.details FROM commands c JOIN events e ON e.command_id = c.id
             WHERE c.id = ?1 AND c.kind = 'proposal' AND e.state IN ('validated', 'rejected')",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        details
            .map(|value| Ok(serde_json::from_str(&value)?))
            .transpose()
    }

    pub fn halted(&self) -> Result<bool> {
        Ok(self
            .connection
            .query_row("SELECT halted FROM control WHERE id = 1", [], |r| r.get(0))?)
    }

    pub fn halt(&mut self) -> Result<()> {
        self.connection.execute(
            "UPDATE control SET halted = 1, updated_ms = ?1 WHERE id = 1",
            [now_ms()],
        )?;
        Ok(())
    }

    pub fn resume(&mut self) -> Result<()> {
        self.connection.execute(
            "UPDATE control SET halted = 0, updated_ms = ?1 WHERE id = 1",
            [now_ms()],
        )?;
        Ok(())
    }

    pub fn unresolved_count(&self) -> Result<usize> {
        let mut statement = self
            .connection
            .prepare("SELECT state FROM commands WHERE kind NOT IN ('dry_run', 'proposal')")?;
        let states = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut count = 0;
        for state in states {
            if state?.parse::<OrderState>()?.unresolved() {
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn recover_uncertain(&mut self) -> Result<usize> {
        let ids = {
            let mut statement = self.connection.prepare(
                "SELECT id FROM commands WHERE kind NOT IN ('dry_run', 'proposal') AND state IN ('dispatching', 'sent')"
            )?;
            statement
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in &ids {
            self.transition(
                id,
                OrderState::Unknown,
                &Uuid::new_v4().to_string(),
                &json!({"reason": "process restarted after possible dispatch"}),
            )?;
        }
        Ok(ids.len())
    }

    pub fn recent(&self) -> Result<Vec<Value>> {
        let mut statement = self.connection.prepare(
            "SELECT id, correlation_id, kind, payload, state, created_ms, updated_ms
             FROM commands ORDER BY created_ms DESC, rowid DESC LIMIT 50",
        )?;
        let rows = statement.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, u64>(5)?,
                r.get::<_, u64>(6)?,
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (id, correlation, kind, payload, state, created, updated) = row?;
            let mut events_statement = self.connection.prepare(
                "SELECT id, state, at_ms, details FROM events WHERE command_id = ?1 ORDER BY at_ms, rowid"
            )?;
            let events = events_statement.query_map([&id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, u64>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            let mut history = Vec::new();
            for event in events {
                let (event_id, state, at, details) = event?;
                history.push(json!({"id": event_id, "state": state, "at_ms": at, "details": serde_json::from_str::<Value>(&details)?}));
            }
            result.push(json!({
                "id": id, "correlation_id": correlation, "kind": kind,
                "payload": serde_json::from_str::<Value>(&payload)?, "state": state,
                "created_ms": created, "updated_ms": updated, "events": history
            }));
        }
        Ok(result)
    }
}

fn insert_or_get_strategy(
    connection: &Connection,
    proposal: &Proposal,
) -> Result<(Proposal, bool)> {
    if proposal.origin.is_none() {
        return Err("strategy proposal requires an origin".into());
    }
    let existing: Option<String> = connection
        .query_row(
            "SELECT e.details FROM commands c JOIN events e ON e.command_id = c.id
         WHERE c.id = ?1 AND c.kind = 'proposal' AND e.state IN ('validated', 'rejected')",
            [&proposal.id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(details) = existing {
        let stored: Proposal = serde_json::from_str(&details)?;
        if !stored
            .origin
            .as_ref()
            .zip(proposal.origin.as_ref())
            .is_some_and(|(stored, incoming)| stored.same_input(incoming))
        {
            return Err("proposal identifier collision".into());
        }
        return Ok((stored, true));
    }
    insert_proposal(connection, proposal)?;
    Ok((proposal.clone(), false))
}

fn insert_proposal(connection: &Connection, proposal: &Proposal) -> Result<()> {
    let state = if proposal.report.result == ReviewState::ValidForReview {
        OrderState::Validated
    } else {
        OrderState::Rejected
    };
    insert_command(
        connection,
        &proposal.id,
        "proposal",
        &proposal.intent,
        proposal.created_at_ms,
    )?;
    connection.execute(
        "UPDATE commands SET state = ?1 WHERE id = ?2",
        params![state.as_str(), proposal.id],
    )?;
    connection.execute(
        "INSERT INTO events VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            Uuid::new_v4().to_string(),
            proposal.id,
            state.as_str(),
            proposal.created_at_ms,
            serde_json::to_string(proposal)?
        ],
    )?;
    Ok(())
}

fn insert_command(
    connection: &Connection,
    id: &str,
    kind: &str,
    intent: &MarketIntent,
    now: u64,
) -> Result<()> {
    connection.execute(
        "INSERT INTO commands VALUES (?1, ?2, ?3, ?4, 'created', ?5, ?5)",
        params![
            id,
            Uuid::new_v4().to_string(),
            kind,
            serde_json::to_string(intent)?,
            now
        ],
    )?;
    connection.execute(
        "INSERT INTO events VALUES (?1, ?2, 'created', ?3, '{}')",
        params![Uuid::new_v4().to_string(), id, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::{Side, parse_decimal};

    #[test]
    fn upgrades_version_two_without_losing_state() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("journal-migration-{}", Uuid::new_v4()));
        {
            let mut journal = Journal::open(&dir).unwrap();
            journal.halt().unwrap();
            journal
                .connection
                .execute(
                    "INSERT INTO strategy_cursors VALUES ('test-key', 'test-event')",
                    [],
                )
                .unwrap();
            journal
                .connection
                .execute_batch("DROP TABLE simulation_runs; PRAGMA user_version = 2;")
                .unwrap();
        }
        {
            let journal = Journal::open(&dir).unwrap();
            assert!(journal.halted().unwrap());
            assert!(journal.simulations().unwrap().is_empty());
            let version: u32 = journal
                .connection
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap();
            assert_eq!(version, 3);
            let cursor: String = journal
                .connection
                .query_row(
                    "SELECT event FROM strategy_cursors WHERE strategy_key = 'test-key'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(cursor, "test-event");
        }
        std::fs::remove_file(dir.join("trader.sqlite3")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn persists_halt_and_uncertain_commands() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("journal-test-{}", Uuid::new_v4()));
        let intent = MarketIntent {
            symbol: "X".into(),
            side: Side::Buy,
            volume: parse_decimal("1").unwrap(),
            stop_loss: parse_decimal("1").unwrap(),
            take_profit: None,
        };
        {
            let mut journal = Journal::open(&dir).unwrap();
            let id = Uuid::new_v4().to_string();
            let tx = journal.connection.transaction().unwrap();
            insert_command(&tx, &id, "market_order", &intent, now_ms()).unwrap();
            tx.commit().unwrap();
            for state in [OrderState::Validated, OrderState::Dispatching] {
                journal
                    .transition(&id, state, &Uuid::new_v4().to_string(), &Value::Null)
                    .unwrap();
            }
            assert_eq!(journal.recover_uncertain().unwrap(), 1);
            assert_eq!(journal.recover_uncertain().unwrap(), 0);
            assert!(
                journal
                    .transition(
                        &id,
                        OrderState::Dispatching,
                        &Uuid::new_v4().to_string(),
                        &Value::Null
                    )
                    .is_err()
            );
            journal.halt().unwrap();
        }
        {
            let journal = Journal::open(&dir).unwrap();
            assert!(journal.halted().unwrap());
            assert_eq!(journal.unresolved_count().unwrap(), 1);
            assert_eq!(journal.recent().unwrap()[0]["state"], "unknown");
        }
        std::fs::remove_file(dir.join("trader.sqlite3")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
