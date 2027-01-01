#![forbid(unsafe_code)]

use std::process::ExitCode;

const HELP: &str = "\
Token Lens shows tokens, costs and limits of AI coding tools.

Usage: tokenlens [--help | --version]

There are no numbers to show yet.";

fn answer(arguments: &[String]) -> Result<String, String> {
    match arguments {
        [] => Ok(HELP.into()),
        [one] if one == "--help" || one == "-h" => Ok(HELP.into()),
        [one] if one == "--version" || one == "-V" => {
            Ok(format!("tokenlens {}", env!("CARGO_PKG_VERSION")))
        }
        _ => Err("Unknown arguments. Try tokenlens --help.".into()),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    match answer(&arguments) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(text) => {
            eprintln!("{text}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_version() {
        let version = answer(&["--version".into()]).unwrap();
        assert!(version.starts_with("tokenlens "));
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        assert!(answer(&["status".into(), "--wrong".into()]).is_err());
    }
}
