use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use owly_airdrop::driver::tls::Identity;
use paperdrop::config::Config;
use paperdrop::{radio, receiver};
use serde_json::{Value, json};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const USAGE: &str = "Usage: paperdrop [--config FILE] [--version|capabilities|doctor|receive|app]\n       paperdrop preview [DIRECTORY]";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(target_os = "linux")]
    if let [command, state] = args.as_slice()
        && command == "__paperdrop-radio-watch"
    {
        return match paperdrop_radio::session::watch(Path::new(state)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("paperdrop radio recovery: {error}");
                ExitCode::FAILURE
            }
        };
    }
    #[cfg(target_os = "linux")]
    if let [command] = args.as_slice()
        && command == "__paperdrop-radio-recover"
    {
        return match paperdrop_radio::session::recover_leftover() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("paperdrop radio recovery: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if args.first().is_some_and(|argument| argument == "preview") {
        let directory = match args.as_slice() {
            [_] => Path::new("artifacts/ui-preview"),
            [_, directory] => Path::new(directory),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        };
        return match paperdrop::ui::write_previews(directory) {
            Ok(()) => {
                println!("{}", directory.display());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("paperdrop preview: {error}");
                ExitCode::FAILURE
            }
        };
    }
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
        Some("capabilities" | "doctor" | "receive" | "app") => {
            let result = match Config::load(path) {
                Ok(config) => run(command.to_str().unwrap(), &config).await,
                Err(error) => Err(error),
            };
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

async fn run(command: &str, config: &Config) -> io::Result<ExitCode> {
    match command {
        "capabilities" => event(json!({
            "event": "capabilities",
            "version": VERSION,
            "architecture": std::env::consts::ARCH,
            "os": std::env::consts::OS,
            "integration": "owly",
            "owly_revision": radio::OWLY_REVISION,
            "native_airdrop": if config.native_radio_enabled { "unverified" } else { "disabled" },
            "available_radio_operations": if config.native_radio_enabled {
                vec!["native_receive"]
            } else {
                Vec::new()
            },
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
        "app" => {
            paperdrop::native::run(config.clone())?;
            return Ok(ExitCode::SUCCESS);
        }
        "receive" => {
            event(json!({"event": "checking_capabilities"}))?;
            let native = radio::prepare_native(config)?;
            let mut transport = match radio::start_pw6(config, native.as_ref()).await {
                Err(blocked) => {
                    event(json!({"event": "blocked", "radio": blocked}))?;
                    return Ok(ExitCode::FAILURE);
                }
                Ok(transport) => transport,
            };
            event(json!({"event": "receiving", "seconds": config.receive_seconds}))?;
            let result = tokio::select! {
                result = receiver::serve(config, "paperdrop0", config.receive_seconds) => result,
                result = transport.wait() => result,
                result = async {
                    loop {
                        if let Some(native) = &native {
                            native.check()?;
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    }
                    #[allow(unreachable_code)]
                    { Ok::<(), io::Error>(()) }
                } => result,
            };
            let stopped = transport.stop().await;
            let restored = match native {
                Some(native) => native.cleanup(),
                None => Ok(()),
            };
            result.and(stopped).and(restored)?;
            return Ok(ExitCode::SUCCESS);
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
