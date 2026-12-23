// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Connects desktop flight simulators to Vela Air and other EFB apps on the local network.
//!
//! Each simulator link, [`xplane`] and [`simconnect`], writes what it hears into a [`simulator::Snapshot`], in
//! the SI types of [`model`]. [`engine`] chooses the
//! one to follow, and [`feed`] sends it on through [`efb`], and publishes a [`status`]. [`tui`]
//! shows it, here or from another process through [`control`].
//! See `docs/ARCHITECTURE.md` for the parts still to come.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::float_cmp
    )
)]

pub mod control;
pub mod demo;
pub mod efb;
pub mod engine;
pub mod feed;
pub mod journal;
pub mod model;
mod monitor;
pub mod service;
pub mod settings;
pub mod simconnect;
pub mod simulator;
pub mod status;
pub mod tui;
pub mod units;
mod wire;
pub mod xplane;
