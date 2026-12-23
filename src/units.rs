// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The units people and EFB apps use, for the two places that leave SI: `efb::message` and the
//! screen.

/// Metres in a foot.
pub const M_PER_FT: f64 = 0.3048;
/// Metres in a nautical mile.
pub const M_PER_NM: f64 = 1_852.0;
/// Metres per second in a knot.
pub const MS_PER_KT: f64 = M_PER_NM / 3_600.0;
/// Metres per second in a foot per minute.
pub const MS_PER_FPM: f64 = M_PER_FT / 60.0;
