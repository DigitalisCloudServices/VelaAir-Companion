// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Lets a screen in another process on this computer show and change a running companion.
//!
//! The terminal screen uses it to join a companion that runs in the background, and a desktop
//! window can use it in the same way.

pub mod client;
mod lines;
pub mod server;

use serde::{Deserialize, Serialize};

use crate::settings::Settings;

/// The port, on this computer only.
pub const CONTROL_PORT: u16 = 49_003;

/// What a screen may ask for, as one line of JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// Use these settings from now on, and keep them.
    Change(Settings),
    /// Stop the companion.
    Stop,
}
