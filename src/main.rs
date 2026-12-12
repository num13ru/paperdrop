use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use owly_airdrop::driver::tls::Identity;
use paperdrop::config::Config;
use paperdrop::{radio, receiver};
use serde_json::{Value, json};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const USAGE: &str = "Usage: paperdrop [--config FILE] [--version|capabilities|doctor|receive]";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (path, command) = match args.as_slice() {
        [command] => (None, command),
        [flag, path, command] if flag == "--config" => (Some(Path::new(path)), command),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    match command.to_str() {
        Some("--version") => {
            println!("paperdrop {VERSION}");
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("capabilities" | "doctor" | "receive") => {
            let result =
                Config::load(path).and_then(|config| run(command.to_str().unwrap(), &config));
            match result {
                Ok(code) => code,
                Err(error) => {
                    eprintln!("paperdrop: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn run(command: &str, config: &Config) -> io::Result<ExitCode> {
    match command {
        "capabilities" => event(json!({
            "event": "capabilities",
            "version": VERSION,
            "architecture": std::env::consts::ARCH,
            "os": std::env::consts::OS,
            "integration": "owly",
            "owly_revision": radio::OWLY_REVISION,
            "native_airdrop": "radio_blocked",
            "available_radio_operations": [],
            "operations": radio::CAPABILITIES,
        }))?,
        "doctor" => {
            let tls = Identity::generate().and_then(|identity| receiver::tls_config(&identity));
            event(json!({
                "event": "doctor",
                "version": VERSION,
                "checks": radio::doctor(&config.destination),
                "tls_configuration": tls.is_ok(),
                "tls_error": tls.err().map(|error| error.to_string()),
            }))?;
        }
        "receive" => {
            event(json!({"event": "checking_capabilities"}))?;
            let blocked = match radio::start_pw6() {
                Err(blocked) => blocked,
                Ok(transport) => {
                    transport.stop();
                    return Err(io::Error::other(
                        "the production receiver has no stream integration",
                    ));
                }
            };
            event(json!({"event": "blocked", "radio": blocked}))?;
            return Ok(ExitCode::FAILURE);
        }
        _ => unreachable!("command was validated"),
    }
    Ok(ExitCode::SUCCESS)
}

fn event(value: Value) -> io::Result<()> {
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, &value)?;
    writeln!(output)
}
