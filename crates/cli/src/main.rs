#![forbid(unsafe_code)]

mod status;

use std::process::ExitCode;

const HELP: &str = "\
Token Lens shows tokens and costs of AI coding tools.

Usage:
  tokenlens status          Today, the last 30 days and all time
  tokenlens status --json   The same for scripts
  tokenlens --version
  tokenlens --help";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();

    let result = match arguments[..] {
        [] | ["--help" | "-h"] => Ok(HELP.into()),
        ["--version" | "-V"] => Ok(format!("tokenlens {}", env!("CARGO_PKG_VERSION"))),
        ["status"] => status::read().map(|status| status.text()),
        ["status", "--json"] => status::read().map(|status| status.json()),
        _ => {
            eprintln!("Unknown arguments. Try tokenlens --help.");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(text) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}
