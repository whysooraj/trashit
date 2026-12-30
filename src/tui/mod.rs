pub mod app;
pub mod input;
pub mod theme;
pub mod ui;
pub mod widgets;

use std::io::{self, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::config::Config;
use crate::model::{Package, TrashitError};
use crate::state::State;

pub use crate::tui::app::{App, TuiOutcome};

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen);
    let _ = execute!(io::stdout(), crossterm::cursor::Show);
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

pub fn run_tui(
    packages: Vec<Package>,
    config: Config,
    state: State,
) -> Result<TuiOutcome, TrashitError> {
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        prev_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    if let Err(err) = execute!(stdout, EnterAlternateScreen) {
        let _ = disable_raw_mode();
        return Err(TrashitError::Io(err));
    }
    let _guard = TerminalGuard;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(TrashitError::Io)?;

    let mut app = App::new(packages, config, state);
    let run_result = event_loop(&mut terminal, &mut app);

    drop(terminal);
    drop(_guard);

    run_result?;
    Ok(app.outcome)
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<(), TrashitError> {
    loop {
        app.tick_toast();
        terminal.draw(|frame| ui::render(frame, app))?;

        if app.should_quit {
            return Ok(());
        }

        if event::poll(Duration::from_millis(120))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    input::handle_key(app, key);
                }
            }
        }
    }
}

/// Copy text to the system clipboard using wl-copy (Wayland) or xclip (X11), with a 2s timeout.
pub fn copy_to_clipboard(text: &str) -> Result<(), TrashitError> {
    let candidates: &[(&str, &[&str])] =
        &[("wl-copy", &[]), ("xclip", &["-selection", "clipboard"])];
    let timeout = Duration::from_secs(2);
    let mut last_error: Option<String> = None;
    for (bin, args) in candidates {
        let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };

        let write_res = if let Some(mut stdin) = child.stdin.take() {
            let res = stdin.write_all(text.as_bytes());
            drop(stdin);
            res
        } else {
            Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "stdin unavailable",
            ))
        };

        if let Err(err) = write_res {
            let _ = child.kill();
            let _ = child.wait();
            last_error = Some(format!("{bin} write failed: {err}"));
            continue;
        }

        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        return Ok(());
                    }
                    last_error = Some(format!("{bin} exited with {status}"));
                    break;
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        last_error = Some(format!("{bin} timed out after 2s"));
                        break;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    last_error = Some(format!("{bin} wait failed: {err}"));
                    break;
                }
            }
        }
    }
    Err(TrashitError::CommandFailed {
        command: "wl-copy/xclip".to_string(),
        reason: last_error.unwrap_or_else(|| "no working clipboard tool found".to_string()),
    })
}
