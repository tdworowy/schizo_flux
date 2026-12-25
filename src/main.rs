mod bridge;
mod protocol;

fn main() -> std::io::Result<()> {
    bridge::run()
}
