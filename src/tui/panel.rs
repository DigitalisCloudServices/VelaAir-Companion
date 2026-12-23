// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What every panel on the screen is made of: colours, a border, lines and tables.

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph, Row, Table};

// Vela Air's colours for dark surfaces.
pub(super) const CYAN: Color = Color::Rgb(0x00, 0xcf, 0xff);
pub(super) const AMBER: Color = Color::Rgb(0xff, 0xb0, 0x20);
pub(super) const MIST: Color = Color::Rgb(0xa9, 0xb4, 0xc8);

pub(super) fn block(title: &str) -> Block<'_> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(MIST)
        .title(Span::styled(format!(" {title} "), Style::new().bold().fg(CYAN)))
}

pub(super) fn draw_lines(frame: &mut Frame, area: Rect, title: &str, lines: Vec<Line>) {
    frame.render_widget(Paragraph::new(lines).block(block(title)), area);
}

/// A label and its value.
pub(super) fn pair<'a>(label: &'static str, value: impl Into<Span<'a>>) -> Line<'a> {
    Line::from(vec![Span::styled(format!("{label:<10}"), MIST), value.into()])
}

pub(super) fn table<'a>(
    rows: Vec<Row<'a>>,
    header: &[&'a str],
    widths: &[u16],
    title: &'a str,
) -> Table<'a> {
    Table::new(rows, widths.iter().map(|w| Constraint::Fill(*w)))
        .header(Row::new(header.to_vec()).style(MIST))
        .block(block(title))
}
