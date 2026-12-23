// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws where data goes: the connected apps, and the network they are on.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Cell, Row};

use super::format::data_rate;
use super::panel::{AMBER, pair, table};
use crate::status::Status;

pub(super) fn network_lines(status: &Status) -> Vec<Line<'_>> {
    let port = status.settings.direct_port;
    let here: Vec<_> = status.addresses.iter().map(|ip| format!("{ip}:{port}")).collect();
    let to: Vec<_> = status.datagrams_to.iter().map(ToString::to_string).collect();
    let direct: f64 = status.apps.iter().map(|transfer| transfer.bytes_per_s).sum();
    let datagrams = if status.datagrams_failing {
        Span::styled("no network", AMBER)
    } else {
        Span::raw(data_rate(status.datagrams_bytes_per_s))
    };
    let mut lines = vec![
        pair("Direct", data_rate(direct)),
        pair("Datagrams", datagrams),
        pair("Sent to", to.join(", ")),
    ];
    // An app is given one of these. Which one depends on the network the phone is on.
    let labels = std::iter::once("Address").chain(std::iter::repeat(""));
    lines.extend(labels.zip(here).map(|(label, address)| pair(label, address)));
    lines
}

pub(super) fn draw_apps(frame: &mut Frame, area: Rect, status: &Status) {
    let rows = status.apps.iter().map(|transfer| {
        let app = &transfer.app;
        let lag = app.round_trip.map_or("-".into(), |time| format!("{} ms", time.as_millis()));
        let seen = app.seen.map_or("-".into(), |seen| {
            format!("{:.1} + {:.1} a second", seen.position_hz, seen.attitude_hz)
        });
        let skipped = Style::new().fg(if app.skipped > 0 { AMBER } else { Color::Reset });
        Row::new(vec![
            Cell::new(app.name.as_deref().unwrap_or("App")),
            Cell::new(app.address.ip().to_string()),
            Cell::new(lag),
            Cell::new(data_rate(transfer.bytes_per_s)),
            Cell::new(seen),
            Cell::new(app.skipped.to_string()).style(skipped),
        ])
    });
    let header = ["App", "Address", "Lag", "Data", "It receives", "Skipped"];
    let title = if status.apps.is_empty() { "Apps: none connected directly" } else { "Apps" };
    frame.render_widget(table(rows.collect(), &header, &[4, 4, 2, 2, 4, 2], title), area);
}
