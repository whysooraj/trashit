mod cli;
mod config;
mod model;
mod scanners;
mod state;
mod tui;
mod usage;

use std::io::{self, BufRead, Write};
use std::process::{Command as ProcessCommand, ExitCode};

use clap::Parser;

use crate::cli::{Cli, Command};
use crate::model::{has_control_chars, sanitize_terminal, shell_escape_arg, TrashitError};
use crate::state::State;
use crate::tui::TuiOutcome;

fn run() -> Result<u8, TrashitError> {
    let cli = Cli::parse();

    if let Some(Command::Config { action }) = &cli.command {
        cli::handle_config(action, &cli)?;
        return Ok(0);
    }

    if let Some(Command::Doctor) = &cli.command {
        match cli::load_effective_config(&cli) {
            Ok(cfg) => cli::handle_doctor(Ok(&cfg))?,
            Err(err) => cli::handle_doctor(Err(&err.to_string()))?,
        }
        return Ok(0);
    }

    let cfg = cli::load_effective_config(&cli)?;
    let app_state = State::load()?;

    match &cli.command {
        None => {
            let report = cli::run_scan(&cfg, &app_state);
            match tui::run_tui(report.packages, cfg, app_state)? {
                TuiOutcome::Quit => Ok(0),
                TuiOutcome::EmitCommand(cmd) => {
                    println!("{}", sanitize_terminal(&cmd));
                    if let Err(err) = tui::copy_to_clipboard(&cmd) {
                        eprintln!("note: clipboard copy unavailable ({err})");
                    } else {
                        eprintln!("copied command to clipboard.");
                    }
                    Ok(0)
                }
                TuiOutcome::ExecuteCommand(argvs) => execute_argvs(&argvs),
            }
        }
        Some(Command::Scan(args)) => {
            cli::handle_scan(args, &cfg, &app_state)?;
            Ok(0)
        }
        Some(Command::Export(args)) => {
            cli::handle_export(args, &cfg, &app_state)?;
            Ok(0)
        }
        Some(Command::Sources) => {
            cli::handle_sources(&cfg, &app_state)?;
            Ok(0)
        }
        Some(Command::RemoveCmd { pkgs }) => {
            cli::handle_remove_cmd(pkgs, &cfg, &app_state)?;
            Ok(0)
        }
        Some(Command::Config { .. }) | Some(Command::Doctor) => unreachable!(),
    }
}

fn execute_argvs(argvs: &[Vec<String>]) -> Result<u8, TrashitError> {
    if argvs.is_empty() {
        return Ok(0);
    }

    let mut preview_lines = Vec::with_capacity(argvs.len());
    for argv in argvs {
        if argv.is_empty() {
            return Err(TrashitError::CommandFailed {
                command: String::new(),
                reason: "refusing to execute empty command argv".to_string(),
            });
        }
        if argv.iter().any(|a| has_control_chars(a)) {
            return Err(TrashitError::CommandFailed {
                command: sanitize_terminal(&argv.join(" ")),
                reason: "refusing to execute command containing control characters".to_string(),
            });
        }
        let escaped = argv
            .iter()
            .map(|a| sanitize_terminal(&shell_escape_arg(a)))
            .collect::<Vec<_>>()
            .join(" ");
        preview_lines.push(escaped);
    }

    eprintln!("about to execute:");
    for line in &preview_lines {
        eprintln!("  {line}");
    }
    eprint!("Proceed? [y/N]: ");
    let _ = io::stderr().flush();

    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    let trimmed = answer.trim().to_ascii_lowercase();
    if trimmed != "y" && trimmed != "yes" {
        eprintln!("cancelled.");
        return Ok(0);
    }

    for argv in argvs {
        let status = ProcessCommand::new(&argv[0]).args(&argv[1..]).status()?;
        if !status.success() {
            return Ok(exit_code_from_status(status));
        }
    }
    Ok(0)
}

fn exit_code_from_status(status: std::process::ExitStatus) -> u8 {
    if let Some(code) = status.code() {
        return u8::try_from(code).unwrap_or(1);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return 128u8.saturating_add(u8::try_from(sig).unwrap_or(1));
        }
    }
    1
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
