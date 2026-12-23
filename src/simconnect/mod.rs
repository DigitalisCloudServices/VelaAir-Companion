// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads Microsoft Flight Simulator 2020 and 2024 by speaking the `SimConnect` protocol directly.
//!
//! Microsoft does not document the packets. The layout follows the LGPL library
//! [node-simconnect](https://github.com/EvenAR/node-simconnect), and the tests compare our packets
//! with ones captured from it.

mod aircraft;
mod frames;
pub mod link;
mod requests;
mod session;
