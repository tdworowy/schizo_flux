use crate::{
    bridge,
    config::Config,
    execution::{MarketIntent, parse_decimal},
    journal::Journal,
    risk,
    runtime::{self, Runtime, now_ms},
    strategy::{self, MarketEvent},
};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const USAGE: &str = "usage: trader [--runtime-dir <path>] run --config <file> | status | account | quote <symbol> | positions | orders | logs [--follow] | halt | resume | journal | proposals | proposal <id> | dry-run market-order --symbol <symbol> --side <buy|sell> --volume <decimal> --sl <decimal> [--tp <decimal>] [--config <file>] | strategy poll|watch|reset --config <file> | strategy replay --config <file> --events <jsonl>";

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
        [command] if command == "halt" => {
            let mut journal = Journal::open(&dir).map_err(|e| e.to_string())?;
            journal.halt().map_err(|e| e.to_string())?;
            println!("{}", json!({"halted": true}));
            Ok(())
        }
        [command] if command == "resume" => {
            let mut journal = Journal::open(&dir).map_err(|e| e.to_string())?;
            journal.resume().map_err(|e| e.to_string())?;
            print_json(&json!({"halted": false, "trading_enabled": false}))
        }
        [command] if command == "journal" => {
            if !dir.join("trader.sqlite3").exists() {
                println!(
                    "{}",
                    json!({"state": "unavailable", "reason": "no journal"})
                );
                return Ok(());
            }
            let journal = Journal::open(&dir).map_err(|e| e.to_string())?;
            let entries = journal.recent().map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::to_string_pretty(&entries).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        [command] if command == "proposals" => {
            if !dir.join("trader.sqlite3").exists() {
                return print_json(&json!([]));
            }
            let journal = Journal::open(&dir).map_err(|e| e.to_string())?;
            let proposals = journal.proposals().map_err(|e| e.to_string())?;
            let halted = journal.halted().map_err(|e| e.to_string())?;
            let now = now_ms();
            let live = read_optional_view(&dir)?;
            print_json(
                &proposals
                    .iter()
                    .map(|p| p.view(now, live.as_ref(), halted))
                    .collect::<Vec<_>>(),
            )
        }
        [command, id] if command == "proposal" => {
            if !dir.join("trader.sqlite3").exists() {
                return Err("no proposal journal".into());
            }
            let journal = Journal::open(&dir).map_err(|e| e.to_string())?;
            let proposal = journal
                .proposal(id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("proposal not found: {id}"))?;
            let halted = journal.halted().map_err(|e| e.to_string())?;
            let live = read_optional_view(&dir)?;
            print_json(&proposal.view(now_ms(), live.as_ref(), halted))
        }
        [command, operation, rest @ ..] if command == "dry-run" && operation == "market-order" => {
            dry_run(&dir, rest)
        }
        [command, operation, flag, path]
            if command == "strategy"
                && flag == "--config"
                && (operation == "poll" || operation == "watch" || operation == "reset") =>
        {
            strategy_command(&dir, operation, Path::new(path), None)
        }
        [command, operation, flag, path, events_flag, events]
            if command == "strategy"
                && operation == "replay"
                && flag == "--config"
                && events_flag == "--events" =>
        {
            strategy_command(&dir, operation, Path::new(path), Some(Path::new(events)))
        }
        [command] if command == "--help" || command == "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn strategy_command(
    dir: &Path,
    operation: &str,
    path: &Path,
    events: Option<&Path>,
) -> Result<(), String> {
    let config = Config::load(path)?;
    if config.strategy.is_none() {
        return Err("missing [strategy] configuration".into());
    }
    if operation == "reset" {
        let mut journal = Journal::open(dir).map_err(|e| e.to_string())?;
        let reset = journal.reset_strategy(&config).map_err(|e| e.to_string())?;
        return print_json(&json!({"cursor_reset": reset, "proposals_removed": false}));
    }
    if operation == "watch" {
        return watch_strategy(dir, &config);
    }
    let live = read_optional_view(dir)?;
    let now = now_ms();
    if operation == "poll" {
        let view = live.as_ref().ok_or("no runtime view available")?;
        if view.state(now) != "diagnostic_current" {
            return Err("strategy poll requires a current runtime view".into());
        }
        let quote = view.quote.as_ref().ok_or("no runtime quote available")?;
        let event = MarketEvent::from(quote);
        let mut journal = Journal::open(dir).map_err(|e| e.to_string())?;
        let (step, halted) = journal
            .poll_strategy(&config, &event, view, now)
            .map_err(|e| e.to_string())?;
        return print_json(&step.output(now, live.as_ref(), halted));
    }

    let path = events.ok_or("missing events file")?;
    let contents = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut input = Vec::new();
    for (line, text) in contents.lines().enumerate() {
        if text.trim().is_empty() {
            continue;
        }
        let event: MarketEvent = serde_json::from_str(text)
            .map_err(|e| format!("{} line {}: {e}", path.display(), line + 1))?;
        input.push(event);
    }
    if input.is_empty() {
        return Err("events file is empty".into());
    }
    // Validate the entire sequence before writing any proposals.
    let mut previous: Option<&MarketEvent> = None;
    let mut last_observed = 0;
    for event in &input {
        if event.observed_at_ms < last_observed {
            return Err("strategy events must be in timestamp order".into());
        }
        last_observed = event.observed_at_ms;
        let step = strategy::step(&config, previous, event, None, now, false)?;
        if step.decision != "duplicate" {
            previous = Some(event);
        }
    }
    let mut journal = Journal::open(dir).map_err(|e| e.to_string())?;
    let halted = journal.halted().map_err(|e| e.to_string())?;
    let mut previous: Option<&MarketEvent> = None;
    let mut output = Vec::new();
    for event in &input {
        let mut step = strategy::step(&config, previous, event, live.as_ref(), now, halted)?;
        if let Some(proposal) = step.proposal.as_ref() {
            let (stored, duplicate) = journal
                .record_strategy(proposal)
                .map_err(|e| e.to_string())?;
            step.proposal = Some(stored);
            step.already_recorded = duplicate;
        }
        if step.decision != "duplicate" {
            previous = Some(event);
        }
        output.push(step.output(now, live.as_ref(), halted));
    }
    print_json(&output)
}

fn watch_strategy(dir: &Path, config: &Config) -> Result<(), String> {
    let mut journal = Journal::open(dir).map_err(|e| e.to_string())?;
    let mut was_current = None;
    loop {
        let live = read_optional_view(dir)?;
        let now = now_ms();
        let current = live
            .as_ref()
            .is_some_and(|view| view.state(now) == "diagnostic_current");
        if was_current != Some(current) {
            println!(
                "{}",
                json!({"state": if current { "watching" } else { "waiting_for_current_view" }})
            );
            std::io::stdout().flush().map_err(|e| e.to_string())?;
            was_current = Some(current);
        }
        if current {
            let view = live.as_ref().unwrap();
            let event = MarketEvent::from(view.quote.as_ref().ok_or("no runtime quote available")?);
            let (step, halted) = journal
                .poll_strategy(config, &event, view, now)
                .map_err(|e| e.to_string())?;
            if step.proposal.is_some() {
                println!("{}", step.output(now, live.as_ref(), halted));
                std::io::stdout().flush().map_err(|e| e.to_string())?;
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn dry_run(dir: &Path, args: &[String]) -> Result<(), String> {
    let mut options = BTreeMap::new();
    let (pairs, remainder) = args.as_chunks::<2>();
    for pair in pairs {
        let key = pair[0].as_str();
        if !["--symbol", "--side", "--volume", "--sl", "--tp", "--config"].contains(&key)
            || options.insert(key, pair[1].as_str()).is_some()
        {
            return Err(format!("unknown or repeated option {key}"));
        }
    }
    if !remainder.is_empty() {
        return Err("each option requires a value".into());
    }
    let required = |key| {
        options
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing {key}"))
    };
    let config = Config::load(Path::new(
        options
            .get("--config")
            .copied()
            .unwrap_or("config/example.toml"),
    ))?;
    let intent = MarketIntent {
        symbol: required("--symbol")?.to_owned(),
        side: required("--side")?.parse()?,
        volume: parse_decimal(required("--volume")?)?,
        stop_loss: parse_decimal(required("--sl")?)?,
        take_profit: options.get("--tp").map(|v| parse_decimal(v)).transpose()?,
    };
    let view = read_optional_view(dir)?;
    let mut journal = Journal::open(dir).map_err(|e| e.to_string())?;
    let halted = journal.halted().map_err(|e| e.to_string())?;
    let report = risk::evaluate(
        &config,
        &intent,
        risk::Context {
            view: view.as_ref(),
            now_ms: now_ms(),
            halted,
        },
    );
    let proposal = journal
        .record_proposal(intent, report)
        .map_err(|e| e.to_string())?;
    print_json(&proposal.view(now_ms(), view.as_ref(), halted))
}

fn read_optional_view(dir: &Path) -> Result<Option<runtime::View>, String> {
    match runtime::read_view(dir) {
        Ok(view) => Ok(Some(view)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read runtime view: {error}")),
    }
}

fn print_json(value: &impl serde::Serialize) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn show(dir: &Path, command: &str, symbol: Option<&str>) -> Result<(), String> {
    let view = match runtime::read_view(dir) {
        Ok(view) => view,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if command == "status" {
                let (halted, unresolved) = journal_status(dir)?;
                println!(
                    "{}",
                    json!({
                        "state": "unavailable", "reason": "no runtime view",
                        "halted": halted, "unresolved_commands": unresolved, "trading_enabled": false
                    })
                );
                return Ok(());
            }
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
        "status" => {
            let (halted, unresolved) = journal_status(dir)?;
            json!({
                "state": state,
                "transport_connected": view.connected && state != "stale",
                "connected_at_ms": view.connected_at_ms,
                "last_heartbeat_ms": view.last_heartbeat_ms,
                "updated_at_ms": view.updated_at_ms,
                "hello": view.hello,
                "last_quote_time_msc": view.quote.as_ref().map(|q| q.tick_time_msc),
                "trading_enabled": false,
                "halted": halted,
                "unresolved_commands": unresolved
            })
        }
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

fn journal_status(dir: &Path) -> Result<(bool, usize), String> {
    if !dir.join("trader.sqlite3").exists() {
        return Ok((false, 0));
    }
    let journal = Journal::open(dir).map_err(|e| e.to_string())?;
    Ok((
        journal.halted().map_err(|e| e.to_string())?,
        journal.unresolved_count().map_err(|e| e.to_string())?,
    ))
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
