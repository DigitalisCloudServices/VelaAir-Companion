// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command line program.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use tokio::sync::watch;
use vela_air_companion::feed::{self, Source};
use vela_air_companion::settings::Settings;
use vela_air_companion::status::Status;

const SHOW_STATUS_EVERY: Duration = Duration::from_secs(5);

/// Connects flight simulators to Vela Air and other EFB apps.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Arguments {
    /// Use this settings file instead of the usual one.
    #[arg(long, global = true)]
    settings: Option<PathBuf>,
    /// Send only to this phone or tablet. Repeat for more than one.
    #[arg(long, value_name = "IP", global = true)]
    send_to: Vec<IpAddr>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Send the aircraft from X-Plane or Microsoft Flight Simulator.
    Run {
        /// X-Plane's address, when it is on another computer and is not found by itself.
        #[arg(long, value_name = "IP:PORT")]
        xplane: Option<SocketAddr>,
        /// The address of Microsoft Flight Simulator, when it is on another computer.
        #[arg(long, value_name = "IP:PORT")]
        msfs: Option<SocketAddr>,
    },
    /// Fly a made-up aircraft, to check that your EFB app receives data.
    Demo,
}

fn settings(arguments: &Arguments) -> Result<Settings, Box<dyn std::error::Error>> {
    let path = arguments.settings.clone().or_else(Settings::default_path);
    let mut settings = path.map_or_else(|| Ok(Settings::default()), |p| Settings::load(&p))?;
    if !arguments.send_to.is_empty() {
        settings.send_to.clone_from(&arguments.send_to);
    }
    Ok(settings)
}

/// Completes on Ctrl+C. Without a way to hear it, the system's own handling still stops us.
async fn stop_requested() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::warn!(%error, "cannot listen for Ctrl+C");
        std::future::pending::<()>().await;
    }
}

/// Print the status every few seconds.
async fn show(status: watch::Receiver<Status>) {
    loop {
        tokio::time::sleep(SHOW_STATUS_EVERY).await;
        println!("{}", *status.borrow());
    }
}

async fn run(arguments: Arguments) -> Result<(), Box<dyn std::error::Error>> {
    let mut settings = settings(&arguments)?;
    let source = match arguments.command {
        Command::Demo => Source::Demo,
        Command::Run { xplane, msfs } => {
            settings.msfs_address = msfs.or(settings.msfs_address);
            settings.xplane_address = xplane.or(settings.xplane_address);
            Source::Simulator
        }
    };
    let (sender, status) = watch::channel(Status::default());
    tokio::spawn(show(status));
    feed::run(settings, source, sender, stop_requested()).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt().with_writer(std::io::stderr).init();
    match run(Arguments::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error}");
            ExitCode::FAILURE
        }
    }
}
