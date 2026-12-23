// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Connects desktop flight simulators to Vela Air and other EFB apps on the local network.
//!
//! Everything a simulator says becomes the SI types in [`model`]; [`efb`] writes the text
//! datagrams that EFB apps read. See `docs/ARCHITECTURE.md` for the parts still to come.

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

pub mod demo;
pub mod efb;
pub mod feed;
pub mod model;
pub mod settings;
