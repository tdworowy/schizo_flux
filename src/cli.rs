use crate::{
    bridge,
    config::Config,
    runtime::{self, Runtime, now_ms},
};
use serde_json::json;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const USAGE: &str = "usage: trader [--runtime-dir <path>] run --config <file> | status | account | quote <symbol> | positions | orders | logs [--follow]";

pub fn run(mut args: Vec<String>) -> Result<(), String> {
    let dir = if args.first().is_some_and(|arg| arg == "--runtime-dir") {
        if args.len() < 3 {
            return Err(USAGE.into());
        }
        let dir = PathBuf::from(args.remove(1));
        args.remove(0);
        dir
    } else {
        PathBuf::from(".runtime")
    };
    match args.as_slice() {
        [command, flag, path] if command == "run" && flag == "--config" => {
            let config = Config::load(Path::new(path))?;
            let runtime = Runtime::new(dir).map_err(|e| e.to_string())?;
            bridge::run(&config, &runtime).map_err(|e| e.to_string())
        }
        [command]
            if command == "status"
                || command == "account"
                || command == "positions"
                || command == "orders" =>
        {
            show(&dir, command, None)
        }
        [command, symbol] if command == "quote" => show(&dir, command, Some(symbol)),
        [command] if command == "logs" => logs(&dir, false),
        [command, flag] if command == "logs" && flag == "--follow" => logs(&dir, true),
        [command] if command == "--help" || command == "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn show(dir: &Path, command: &str, symbol: Option<&str>) -> Result<(), String> {
    let view = match runtime::read_view(dir) {
        Ok(view) => view,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            println!(
                "{}",
                json!({"state": "unavailable", "reason": "no runtime view"})
            );
            return Ok(());
        }
        Err(error) => return Err(format!("cannot read runtime view: {error}")),
    };
    let state = view.state(now_ms());
    let output = match command {
        "status" => json!({
            "state": state,
            "transport_connected": view.connected && state != "stale",
            "connected_at_ms": view.connected_at_ms,
            "last_heartbeat_ms": view.last_heartbeat_ms,
            "updated_at_ms": view.updated_at_ms,
            "hello": view.hello,
            "last_quote_time_msc": view.quote.as_ref().map(|q| q.tick_time_msc),
            "trading_enabled": false
        }),
        "account" => json!({"state": state, "data": view.account}),
        "positions" => json!({"state": state, "data": view.positions}),
        "orders" => json!({"state": state, "data": view.orders}),
        "quote" => {
            if let Some(quote) = &view.quote
                && Some(quote.symbol.as_str()) != symbol
            {
                return Err(format!(
                    "no quote for requested symbol; available symbol is {}",
                    quote.symbol
                ));
            }
            json!({"state": state, "symbol": view.symbol, "data": view.quote})
        }
        _ => unreachable!(),
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn logs(dir: &Path, follow: bool) -> Result<(), String> {
    let path = dir.join("trader.jsonl");
    let mut reader: Option<BufReader<File>> = None;
    loop {
        if reader.is_none() {
            match File::open(&path) {
                Ok(file) => reader = Some(BufReader::new(file)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && follow => {
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
                Err(error) => return Err(format!("{}: {error}", path.display())),
            }
        }
        let current = reader.as_mut().unwrap();
        let mut line = String::new();
        let count = current.read_line(&mut line).map_err(|e| e.to_string())?;
        if count > 0 {
            print!("{line}");
            std::io::stdout().flush().map_err(|e| e.to_string())?;
        } else if !follow {
            return Ok(());
        } else {
            let position = current.stream_position().map_err(|e| e.to_string())?;
            let length = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if length < position {
                current
                    .seek(SeekFrom::Start(0))
                    .map_err(|e| e.to_string())?;
                if length == 0 {
                    reader = None;
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}
