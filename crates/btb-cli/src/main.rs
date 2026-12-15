//! `btb` command-line entry (port target: `main.py`, `app_cmd/*`).
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("errcode") => {
            for a in &args[1..] {
                let c: i64 = a.parse().unwrap_or(-1);
                println!("[{c}] {}", bili_core::ErrorCodes::get_message_or_unknown(c));
            }
        }
        Some("--version") => println!("btb {}", env!("CARGO_PKG_VERSION")),
        _ => eprintln!(
            "biliTickerBuy {}\nusage: btb errcode <code>... | --version\nStart the Web UI with `btb-server` (default http://127.0.0.1:7860).",
            env!("CARGO_PKG_VERSION")
        ),
    }
}
