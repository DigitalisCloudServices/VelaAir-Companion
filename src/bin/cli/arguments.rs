// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What can be typed on the command line.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use vela_air_companion::settings::{Settings, SettingsError};

/// Connects flight simulators to Vela Air and other EFB apps.
#[derive(Debug, Parser)]
#[command(version, about)]
pub(crate) struct Arguments {
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
    #[command(flatten)]
    pub(crate) options: Options,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Send the aircraft from your simulator, and show how it is going. This is the default.
    ///
    /// When a companion is already running in the background, show that one.
    Run,
    /// Fly a made-up aircraft, to check that your EFB app receives data.
    Demo,
    /// Start in the background. Use `run` to look at it and `stop` to end it.
    Start,
    /// Stop the companion that is running.
    Stop,
    /// Run without a screen, until Ctrl+C. For a service manager.
    Daemon,
}

#[derive(Debug, Args)]
pub(crate) struct Options {
    /// Use this settings file instead of the usual one.
    #[arg(long, global = true)]
    pub(crate) settings: Option<PathBuf>,
    /// Send datagrams only to this phone or tablet. Repeat for more than one.
    #[arg(long, value_name = "IP", global = true)]
    send_to: Vec<IpAddr>,
    /// X-Plane's address, when it is on another computer and is not found by itself.
    #[arg(long, value_name = "IP:PORT", global = true)]
    xplane: Option<SocketAddr>,
    /// The address of Microsoft Flight Simulator, when it is on another computer.
    #[arg(long, value_name = "IP:PORT", global = true)]
    msfs: Option<SocketAddr>,
    /// Print a line every few seconds instead of drawing a screen.
    #[arg(long, global = true)]
    pub(crate) plain: bool,
}

impl Options {
    /// The settings file, or none when this user has no place for one.
    pub(crate) fn settings_file(&self) -> Option<PathBuf> {
        self.settings.clone().or_else(Settings::default_path)
    }

    /// The settings from the file, with what was typed on top.
    pub(crate) fn settings(&self) -> Result<Settings, SettingsError> {
        let mut settings =
            self.settings_file().map_or_else(|| Ok(Settings::default()), |p| Settings::load(&p))?;
        if !self.send_to.is_empty() {
            settings.send_to.clone_from(&self.send_to);
        }
        settings.xplane_address = self.xplane.or(settings.xplane_address);
        settings.msfs_address = self.msfs.or(settings.msfs_address);
        Ok(settings)
    }
}
