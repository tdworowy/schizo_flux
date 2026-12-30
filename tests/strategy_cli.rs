use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn run(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_trader"))
        .arg("--runtime-dir")
        .arg(dir)
        .args(args)
        .output()
        .unwrap()
}

fn result(dir: &Path, args: &[&str]) -> Value {
    let output = run(dir, args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn event(time: u64, bid: &str, ask: &str) -> Value {
    json!({
        "observed_at_ms": time, "tick_time_msc": time, "symbol": "EURUSD.pro",
        "bid": bid, "ask": ask
    })
}

fn view(now: u64, event: &Value) -> Value {
    let mut view = json!({
        "connected": true, "connected_at_ms": now - 10000,
        "last_heartbeat_ms": now, "heartbeat_timeout_ms": 60000,
        "updated_at_ms": now, "received_at_ms": {}, "hello": null,
        "account": null, "symbol": null, "quote": null, "positions": null, "orders": null
    });
    for line in include_str!("fixtures/telemetry.jsonl").lines() {
        let message: Value = serde_json::from_str(line).unwrap();
        let kind = message["message_type"].as_str().unwrap();
        let key = match kind {
            "account_snapshot" => "account",
            "symbol_snapshot" => "symbol",
            "quote" => "quote",
            "positions_snapshot" => "positions",
            "orders_snapshot" => "orders",
            _ => continue,
        };
        view[key] = message["payload"].clone();
        view["received_at_ms"][kind] = json!(now);
    }
    view["symbol"]["tick_value"] = json!("1");
    view["quote"] = json!({
        "observed_at_unix_ms": event["observed_at_ms"],
        "tick_time_msc": event["tick_time_msc"], "symbol": event["symbol"],
        "bid": event["bid"], "ask": event["ask"], "tick_age_ms_at_observation": 10
    });
    view
}

#[test]
fn strategy_poll_replay_and_review_are_durable_and_deduplicated() {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("strategy-cli-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.toml");
    let text = include_str!("../config/strategy-example.toml")
        .replace("threshold = \"1.08455\"", "threshold = \"1.08450\"")
        .replace("# magic_number = <positive integer>", "magic_number = 42")
        .replace("allowed_symbols = []", "allowed_symbols = [\"EURUSD.pro\"]")
        .replace(
            "# max_order_volume = \"<decimal>\"",
            "max_order_volume = \"1\"",
        )
        .replace("# max_bot_positions = <integer>", "max_bot_positions = 2")
        .replace(
            "# max_total_volume_per_symbol = \"<decimal>\"",
            "max_total_volume_per_symbol = \"2\"",
        )
        .replace(
            "# max_risk_per_trade = \"<account currency amount>\"",
            "max_risk_per_trade = \"100\"",
        )
        .replace("# max_quote_age_ms = <integer>", "max_quote_age_ms = 60000");
    std::fs::write(&config, text).unwrap();
    let config = config.to_str().unwrap();
    let now = now_ms();
    let before = event(now - 1000, "1.08440", "1.08450");
    let after = event(now, "1.08452", "1.08462");
    let write_view = |event: &Value| {
        std::fs::write(
            dir.join("view.json"),
            serde_json::to_vec(&view(now, event)).unwrap(),
        )
        .unwrap();
    };
    let poll = || result(&dir, &["strategy", "poll", "--config", config]);
    write_view(&before);
    assert_eq!(poll()["reason"], "initial_event");
    write_view(&after);
    let signal = poll();
    assert_eq!(signal["decision"], "proposal");
    assert_eq!(
        signal["proposal"]["current_state"], "valid_for_review",
        "{signal}"
    );
    assert_eq!(signal["proposal"]["submitted"], false);
    assert_eq!(signal["proposal"]["source"], "strategy:threshold_cross_v1");
    let id = signal["proposal"]["id"].as_str().unwrap();
    assert_eq!(poll()["decision"], "duplicate");
    assert_eq!(
        result(&dir, &["proposal", id])["origin"]["input_reference"],
        id
    );

    let events_path = dir.join("events.jsonl");
    std::fs::write(&events_path, format!("{before}\n{after}\n")).unwrap();
    let replay = || {
        result(
            &dir,
            &[
                "strategy",
                "replay",
                "--config",
                config,
                "--events",
                events_path.to_str().unwrap(),
            ],
        )
    };
    let repeated = replay();
    assert_eq!(repeated[1]["already_recorded"], true);
    assert_eq!(repeated[1]["proposal"]["id"], id);

    let old_before = event(now - 3000, "1.08440", "1.08450");
    let old_after = event(now - 2000, "1.08452", "1.08462");
    std::fs::write(&events_path, format!("{old_before}\n{old_after}\n")).unwrap();
    let historical = replay();
    assert_ne!(
        historical[1]["proposal"]["current_state"],
        "valid_for_review"
    );
    assert!(
        historical[1]["proposal"]["report"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "event_matches_snapshot" && c["passed"] == false)
    );

    std::fs::write(&events_path, format!("{after}\n{before}\n")).unwrap();
    assert!(
        !run(
            &dir,
            &[
                "strategy",
                "replay",
                "--config",
                config,
                "--events",
                events_path.to_str().unwrap()
            ]
        )
        .status
        .success()
    );
    assert_eq!(result(&dir, &["proposals"]).as_array().unwrap().len(), 2);
    assert_eq!(
        result(&dir, &["strategy", "reset", "--config", config])["cursor_reset"],
        true
    );
    assert_eq!(poll()["reason"], "initial_event");
    assert_eq!(result(&dir, &["halt"])["halted"], true);
    assert_eq!(result(&dir, &["proposal", id])["current_state"], "rejected");
    assert_eq!(result(&dir, &["resume"])["halted"], false);
    let mut reconnected = view(now, &after);
    reconnected["connected_at_ms"] = json!(now - 100);
    std::fs::write(
        dir.join("view.json"),
        serde_json::to_vec(&reconnected).unwrap(),
    )
    .unwrap();
    assert_eq!(poll()["reason"], "session_reset");
    reconnected["connected"] = json!(false);
    std::fs::write(
        dir.join("view.json"),
        serde_json::to_vec(&reconnected).unwrap(),
    )
    .unwrap();
    assert!(
        !run(&dir, &["strategy", "poll", "--config", config])
            .status
            .success()
    );

    for name in ["view.json", "config.toml", "events.jsonl", "trader.sqlite3"] {
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}
