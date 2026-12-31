mod bridge;
mod cli;
mod config;
mod domain;
mod execution;
mod journal;
mod proposal;
mod protocol;
mod risk;
mod runtime;
mod simulation;
mod strategy;

fn main() {
    if let Err(error) = cli::run(std::env::args().skip(1).collect()) {
        eprintln!("trader: {error}");
        std::process::exit(1);
    }
}
