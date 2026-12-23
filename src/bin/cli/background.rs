// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Starts the companion again as a process of its own, which outlives this terminal.

use std::io;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use tokio::time::sleep;
use vela_air_companion::control::{CONTROL_PORT, client};

const LOOK_EVERY: Duration = Duration::from_millis(100);
const LOOKS: u32 = 50;

/// Start `daemon` with the options this process was given, and wait until it answers.
pub(crate) async fn start() -> io::Result<()> {
    let mut child = spawn()?;
    for _ in 0..LOOKS {
        sleep(LOOK_EVERY).await;
        if let Some(status) = child.try_wait()? {
            let problem = "it stopped at once; run `daemon` to see why";
            return Err(io::Error::other(format!("{problem} ({status})")));
        }
        if client::connect(CONTROL_PORT).await.is_ok() {
            return Ok(());
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "it has not answered"))
}

fn spawn() -> io::Result<Child> {
    let mut command = Command::new(std::env::current_exe()?);
    // The same words, with `daemon` in place of `start`.
    let options = std::env::args_os().skip(1).filter(|word| word != "start");
    command.arg("daemon").args(options);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut command);
    command.spawn()
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // Its own group, so that Ctrl+C in this terminal does not reach it.
    command.process_group(0);
}
