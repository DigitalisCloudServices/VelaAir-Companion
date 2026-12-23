// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command line program.

mod arguments;
mod background;
mod screen;

use std::error::Error;
use std::io::IsTerminal;
use std::process::ExitCode;

use clap::Parser;
use tokio::sync::{mpsc, watch};
use tracing_subscriber::fmt::writer::MakeWriterExt;
use vela_air_companion::control::{CONTROL_PORT, Request, client, server};
use vela_air_companion::feed::Source;
use vela_air_companion::journal::Journal;
use vela_air_companion::service::Service;
use vela_air_companion::status::Status;

use arguments::{Arguments, Command, Options};

/// How a companion in this process is watched.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Full,
    Plain,
    None,
}

impl Screen {
    fn of(options: &Options) -> Self {
        if options.plain || !std::io::stdout().is_terminal() { Self::Plain } else { Self::Full }
    }
}

/// Completes on Ctrl+C. Without a way to hear it, the system's own handling still stops us.
async fn stop_requested() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::warn!(%error, "cannot listen for Ctrl+C");
        std::future::pending::<()>().await;
    }
}

async fn watch_status(
    screen: Screen,
    status: watch::Receiver<Status>,
    requests: mpsc::Sender<Request>,
) -> std::io::Result<()> {
    match screen {
        Screen::Full => screen::full(status, requests).await,
        Screen::Plain => {
            tokio::select! {
                () = screen::plain(status) => {}
                () = stop_requested() => {}
            }
            Ok(())
        }
        Screen::None => {
            stop_requested().await;
            Ok(())
        }
    }
}

/// Run a companion in this process.
async fn serve(options: &Options, source: Source, screen: Screen) -> Result<(), Box<dyn Error>> {
    let journal = start_log(screen);
    let control = server::listen(CONTROL_PORT)
        .await
        .map_err(|error| format!("a companion is already running; stop it first ({error})"))?;
    let service = Service {
        source,
        settings: options.settings()?,
        settings_file: options.settings_file(),
        journal,
        control,
    };
    let (status, shown) = watch::channel(Status::default());
    let (sender, requests) = mpsc::channel(8);
    let mut closed = Ok(());
    let watching = async { closed = watch_status(screen, shown, sender.clone()).await };
    Box::pin(service.run(status, sender.clone(), requests, watching)).await?;
    // The service can end first, on a request to stop. The terminal is then still drawn on.
    if screen == Screen::Full {
        ratatui::restore();
    }
    Ok(closed?)
}

/// Send log messages to the screen when there is one, and to the error output when not.
fn start_log(screen: Screen) -> Journal {
    let journal = Journal::default();
    if screen == Screen::Full {
        let log = tracing_subscriber::fmt().with_ansi(false).without_time().with_target(false);
        log.with_writer(journal.clone()).init();
    } else {
        let both = std::io::stderr.and(journal.clone());
        tracing_subscriber::fmt().with_ansi(false).with_writer(both).init();
    }
    journal
}

async fn run(arguments: Arguments) -> Result<(), Box<dyn Error>> {
    let options = &arguments.options;
    let screen = Screen::of(options);
    match arguments.command.unwrap_or(Command::Run) {
        Command::Run => match client::connect(CONTROL_PORT).await {
            Ok(running) => {
                watch_status(screen, running.status, running.requests).await?;
                println!("The companion is still running in the background. `stop` ends it.");
                Ok(())
            }
            Err(_) => serve(options, Source::Simulator, screen).await,
        },
        Command::Demo => serve(options, Source::Demo, screen).await,
        Command::Daemon => serve(options, Source::Simulator, Screen::None).await,
        Command::Start => {
            if client::connect(CONTROL_PORT).await.is_ok() {
                println!("The companion is already running. `run` shows it.");
                return Ok(());
            }
            // Say what is wrong with the settings here, where it can be read.
            options.settings()?;
            background::start().await?;
            println!("The companion is running in the background. `run` shows it, `stop` ends it.");
            Ok(())
        }
        Command::Stop => {
            let Ok(mut running) = client::connect(CONTROL_PORT).await else {
                println!("No companion is running.");
                return Ok(());
            };
            running.requests.send(Request::Stop).await?;
            while running.status.changed().await.is_ok() {}
            println!("The companion has stopped.");
            Ok(())
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Arguments::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
