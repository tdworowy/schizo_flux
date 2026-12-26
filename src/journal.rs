use crate::execution::{MarketIntent, OrderState};
use crate::runtime::now_ms;
use rusqlite::{Connection, OptionalExtension, params};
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
            1 => {}
            _ => return Err(format!("unsupported journal schema version {version}").into()),
        }
        Ok(Self { connection })
    }

    pub fn create_command(&mut self, kind: &str, intent: &MarketIntent) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let correlation = Uuid::new_v4().to_string();
        let event = Uuid::new_v4().to_string();
        let now = now_ms();
        let payload = serde_json::to_string(intent)?;
        let tx = self.connection.transaction()?;
        tx.execute(
            "INSERT INTO commands VALUES (?1, ?2, ?3, ?4, 'created', ?5, ?5)",
            params![id, correlation, kind, payload, now],
        )?;
        tx.execute(
            "INSERT INTO events VALUES (?1, ?2, 'created', ?3, '{}')",
            params![event, id, now],
        )?;
        tx.commit()?;
        Ok(id)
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
        let state: String =
            tx.query_row("SELECT state FROM commands WHERE id = ?1", [id], |row| {
                row.get(0)
            })?;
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

    pub fn record_dry_run(
        &mut self,
        intent: &MarketIntent,
        report: &Value,
        passed: bool,
    ) -> Result<String> {
        let id = self.create_command("dry_run", intent)?;
        let state = if passed {
            OrderState::Validated
        } else {
            OrderState::Rejected
        };
        self.transition(&id, state, &Uuid::new_v4().to_string(), report)?;
        Ok(id)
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

    pub fn unresolved_count(&self) -> Result<usize> {
        let mut statement = self
            .connection
            .prepare("SELECT state FROM commands WHERE kind != 'dry_run'")?;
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
                "SELECT id FROM commands WHERE kind != 'dry_run' AND state IN ('dispatching', 'sent')"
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::{Side, parse_decimal};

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
            let id = journal.create_command("market_order", &intent).unwrap();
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
