use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_trader"))
        .arg("--runtime-dir")
        .arg(dir)
        .args(args)
        .output()
        .unwrap()
}

fn output_json(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn fixture_view(now: u64) -> Value {
    let mut view = json!({
        "connected": true, "connected_at_ms": now - 10,
        "last_heartbeat_ms": now, "heartbeat_timeout_ms": 60000,
        "updated_at_ms": now, "received_at_ms": {}, "hello": null,
        "account": null, "symbol": null, "quote": null, "positions": null, "orders": null
    });
    for line in include_str!("fixtures/telemetry.jsonl").lines() {
        let event: Value = serde_json::from_str(line).unwrap();
        let kind = event["message_type"].as_str().unwrap();
        let key = match kind {
            "account_snapshot" => "account",
            "symbol_snapshot" => "symbol",
            "quote" => "quote",
            "positions_snapshot" => "positions",
            "orders_snapshot" => "orders",
            _ => continue,
        };
        view[key] = event["payload"].clone();
        view["received_at_ms"][kind] = json!(now);
    }
    view["symbol"]["tick_value"] = json!("1");
    view["quote"]["tick_time_msc"] = json!(now);
    view["quote"]["tick_age_ms_at_observation"] = json!(10);
    view
}

#[test]
fn proposal_review_survives_restart_and_tracks_staleness_and_halt() {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("proposal-cli-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.toml");
    std::fs::write(
        &config,
        r#"
[bridge]
heartbeat_interval_ms = 2000
heartbeat_timeout_ms = 60000
[account]
expected_server = "OANDATMS-MT5"
[market]
symbol = "EURUSD.pro"
[trading]
mode = "read_only"
allow_orders = false
magic_number = 42
[risk]
allowed_symbols = ["EURUSD.pro"]
max_order_volume = "1"
max_bot_positions = 2
max_total_volume_per_symbol = "2"
max_risk_per_trade = "100"
max_quote_age_ms = 60000
"#,
    )
    .unwrap();
    let mut view = fixture_view(now_ms());
    std::fs::write(dir.join("view.json"), serde_json::to_vec(&view).unwrap()).unwrap();
    let config_path = config.to_str().unwrap();
    let proposal = |volume: &str| {
        output_json(run(
            &dir,
            &[
                "dry-run",
                "market-order",
                "--config",
                config_path,
                "--symbol",
                "EURUSD.pro",
                "--side",
                "buy",
                "--volume",
                volume,
                "--sl",
                "1.08000",
            ],
        ))
    };

    let valid = proposal("0.10");
    assert_eq!(valid["current_state"], "valid_for_review");
    assert_eq!(valid["submitted"], false);
    let id = valid["id"].as_str().unwrap().to_owned();
    let rejected = proposal("0.015");
    assert_eq!(rejected["current_state"], "rejected");
    assert!(
        rejected["report"]["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "volume_constraints" && c["passed"] == false)
    );

    view["connected"] = json!(false);
    std::fs::write(dir.join("view.json"), serde_json::to_vec(&view).unwrap()).unwrap();
    let saved = output_json(run(&dir, &["proposal", &id]));
    assert_eq!(saved["report"]["result"], "valid_for_review");
    assert_eq!(saved["current_state"], "stale");
    assert_eq!(proposal("0.10")["current_state"], "stale");

    assert_eq!(output_json(run(&dir, &["halt"]))["halted"], true);
    assert_eq!(proposal("0.10")["current_state"], "rejected");
    assert_eq!(
        output_json(run(&dir, &["proposals"]))
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(output_json(run(&dir, &["resume"]))["halted"], false);
    view["connected"] = json!(true);
    std::fs::write(dir.join("view.json"), serde_json::to_vec(&view).unwrap()).unwrap();
    assert_eq!(proposal("0.10")["current_state"], "valid_for_review");
    assert!(!run(&dir, &["proposal", "missing"]).status.success());
    assert!(!run(&dir, &["demo-test-order"]).status.success());

    for name in ["view.json", "config.toml", "trader.sqlite3"] {
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}
