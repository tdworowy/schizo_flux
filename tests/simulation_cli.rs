use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

fn run(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_trader"))
        .arg("--runtime-dir")
        .arg(dir)
        .args(args)
        .output()
        .unwrap()
}

fn json_output(dir: &Path, args: &[&str]) -> Value {
    let output = run(dir, args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn simulation_exports_and_persists_reproducible_reports() {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("simulation-cli-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let config = "config/simulation-strategy.example.toml";
    let settings = "config/simulation-settings.example.toml";
    let events = "examples/simulation-events.jsonl";
    let export = dir.join("report.json");
    let export_path = export.to_str().unwrap();
    let args = [
        "simulate",
        "run",
        "--config",
        config,
        "--settings",
        settings,
        "--events",
        events,
    ];
    let output = run(&dir, &[&args[..], &["--json", export_path]].concat());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Signals 2"));
    let report: Value = serde_json::from_slice(&std::fs::read(&export).unwrap()).unwrap();
    assert_eq!(report["kind"], "simulation");
    assert_eq!(report["summary"]["closed_positions"], 2);
    assert_eq!(report["decisions"][0]["outcome"], "opened");
    let id = report["id"].as_str().unwrap();
    let reports = json_output(&dir, &["simulate", "reports"]);
    assert_eq!(reports.as_array().unwrap().len(), 1);
    assert_eq!(reports[0]["id"], id);
    assert!(run(&dir, &args).status.success());
    assert_eq!(
        json_output(&dir, &["simulate", "reports"])
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let second = dir.join("second.json");
    assert!(
        run(
            &dir,
            &["simulate", "report", id, "--json", second.to_str().unwrap()]
        )
        .status
        .success()
    );
    let reloaded: Value = serde_json::from_slice(&std::fs::read(&second).unwrap()).unwrap();
    assert_eq!(report, reloaded);
    assert!(
        !run(&dir, &["simulate", "report", id, "--json", export_path])
            .status
            .success()
    );
    assert!(
        !run(&dir, &["simulate", "report", "missing"])
            .status
            .success()
    );
    assert!(!dir.join("view.json").exists());
    for name in ["report.json", "second.json", "trader.sqlite3"] {
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}
