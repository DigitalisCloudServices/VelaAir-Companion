// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws the screen.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Cell, Paragraph, Row, Table};

use super::app::{App, FIELDS, Field, addresses};
use super::format::{activity, bearing, data_rate, degrees_minutes};
use crate::model::{Ownship, distance_and_bearing};
use crate::simulator::Activity;
use crate::status::Status;
use crate::units::{M_PER_FT, M_PER_NM, MS_PER_FPM, MS_PER_KT};

// Vela Air's colours for dark surfaces.
const CYAN: Color = Color::Rgb(0x00, 0xcf, 0xff);
const AMBER: Color = Color::Rgb(0xff, 0xb0, 0x20);
const MIST: Color = Color::Rgb(0xa9, 0xb4, 0xc8);

/// Draw everything that fits.
pub fn draw(frame: &mut Frame, app: &App, status: &Status) {
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(8),
        Constraint::Min(4),
        Constraint::Min(4),
        Constraint::Length(7),
        Constraint::Length(1),
    ]);
    let [title, top, apps, traffic, bottom, keys] = rows.areas(frame.area());
    let halves = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]);
    let [simulator, network] = halves.areas(top);
    let [settings, messages] = halves.areas(bottom);

    let name = Span::styled(" Vela Air Companion ", Style::new().bold().fg(CYAN));
    let version = Span::styled(env!("CARGO_PKG_VERSION"), MIST);
    frame.render_widget(Line::from(vec![name, version]), title);
    draw_lines(frame, simulator, "Simulator", simulator_lines(status));
    draw_lines(frame, network, "Network", network_lines(status));
    draw_apps(frame, apps, status);
    draw_traffic(frame, traffic, status);
    draw_lines(frame, settings, "Settings", settings_lines(app));
    draw_messages(frame, messages, status);
    let help = if app.editing().is_some() {
        " Enter keep   Esc cancel   Leave it empty to send to the whole network"
    } else {
        " ↑↓ choose   ←→ change   Enter edit   q close"
    };
    frame.render_widget(Line::styled(help, MIST), keys);
}

fn block(title: &str) -> Block<'_> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(MIST)
        .title(Span::styled(format!(" {title} "), Style::new().bold().fg(CYAN)))
}

fn draw_lines(frame: &mut Frame, area: Rect, title: &str, lines: Vec<Line>) {
    frame.render_widget(Paragraph::new(lines).block(block(title)), area);
}

/// A label and its value.
fn pair<'a>(label: &'static str, value: impl Into<Span<'a>>) -> Line<'a> {
    Line::from(vec![Span::styled(format!("{label:<10}"), MIST), value.into()])
}

fn simulator_lines(status: &Status) -> Vec<Line<'_>> {
    let colour = if status.activity == Activity::Live { CYAN } else { AMBER };
    let mut state = Line::from(Span::styled(activity(status), Style::new().fg(colour)));
    if let Some(name) = &status.simulator {
        state.spans.insert(0, Span::raw(format!("{name}, ")).bold());
    }
    let mut lines = vec![state];
    if let (Some(own), Some(age)) = (&status.ownship, status.age) {
        let received =
            format!("{:.0} a second, last {} ms ago", status.received_hz, age.as_millis());
        lines.push(pair("Received", received));
        lines.extend(ownship_lines(own));
    }
    lines
}

fn ownship_lines(own: &Ownship) -> [Line<'static>; 4] {
    let (position, attitude) = (&own.position, &own.attitude);
    let place = format!(
        "{}  {}",
        degrees_minutes(position.latitude_deg, ['N', 'S']),
        degrees_minutes(position.longitude_deg, ['E', 'W'])
    );
    [
        pair("Position", place),
        pair("Altitude", format!("{:.0} ft", position.altitude_msl_m / M_PER_FT)),
        pair(
            "Track",
            format!(
                "{} at {:.0} kt",
                bearing(position.track_true_deg),
                position.ground_speed_ms / MS_PER_KT
            ),
        ),
        pair(
            "Attitude",
            format!(
                "heading {}  pitch {:+.1}°  roll {:+.1}°",
                bearing(attitude.heading_true_deg),
                attitude.pitch_deg,
                attitude.roll_deg
            ),
        ),
    ]
}

fn network_lines(status: &Status) -> Vec<Line<'_>> {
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

fn table<'a>(rows: Vec<Row<'a>>, header: &[&'a str], widths: &[u16], title: &'a str) -> Table<'a> {
    Table::new(rows, widths.iter().map(|w| Constraint::Fill(*w)))
        .header(Row::new(header.to_vec()).style(MIST))
        .block(block(title))
}

fn draw_apps(frame: &mut Frame, area: Rect, status: &Status) {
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

fn draw_traffic(frame: &mut Frame, area: Rect, status: &Status) {
    let title = format!("Traffic: {}", status.traffic.len());
    let Some(own) = &status.ownship else {
        frame.render_widget(block(&title), area);
        return;
    };
    let mut near: Vec<_> = status
        .traffic
        .iter()
        .map(|t| (distance_and_bearing(&own.position, t.latitude_deg, t.longitude_deg), t))
        .collect();
    near.sort_by(|((a, _), _), ((b, _), _)| a.total_cmp(b));
    let rows = near.into_iter().map(|((distance_m, direction), traffic)| {
        let above_ft = (traffic.altitude_msl_m - own.position.altitude_msl_m) / M_PER_FT;
        let climb = if traffic.airborne {
            format!("{:+.0} ft/min", traffic.vertical_speed_ms / MS_PER_FPM)
        } else {
            "on ground".into()
        };
        Row::new(vec![
            if traffic.callsign.is_empty() { "-".into() } else { traffic.callsign.clone() },
            format!("{:.1} NM", distance_m / M_PER_NM),
            bearing(direction),
            format!("{:.0} ft ({above_ft:+.0})", traffic.altitude_msl_m / M_PER_FT),
            climb,
            format!(
                "{} {:.0} kt",
                bearing(traffic.track_true_deg),
                traffic.ground_speed_ms / MS_PER_KT
            ),
        ])
    });
    let header = ["Callsign", "Distance", "Bearing", "Altitude", "Climb", "Track"];
    frame.render_widget(table(rows.collect(), &header, &[3, 3, 2, 4, 3, 3], &title), area);
}

fn settings_lines(app: &App) -> Vec<Line<'_>> {
    let settings = app.settings();
    let on_off = |on: bool| if on { "on" } else { "off" };
    let line = |field: Field| {
        let (label, value) = match field {
            Field::SendTo => ("Send to", send_to_text(app)),
            Field::Position => ("Position", format!("{} a second", settings.position_hz)),
            Field::Attitude => ("Attitude", format!("{} a second", settings.attitude_hz)),
            Field::Traffic => ("Traffic", on_off(settings.traffic).into()),
            Field::Announce => ("Findable", on_off(settings.announce).into()),
        };
        let chosen = app.selected() == Some(field);
        let style = if chosen { Modifier::REVERSED } else { Modifier::empty() };
        pair(label, Span::styled(value, style))
    };
    let problem = app.problem().map(|problem| Line::styled(problem, AMBER));
    // A problem takes the last line, as it is about the first.
    let shown = FIELDS.len() - usize::from(problem.is_some());
    FIELDS.into_iter().take(shown).map(line).chain(problem).collect()
}

fn send_to_text(app: &App) -> String {
    match app.editing() {
        Some(text) => format!("{text}_"),
        None if app.settings().send_to.is_empty() => "the whole network".into(),
        None => addresses(&app.settings().send_to),
    }
}

fn draw_messages(frame: &mut Frame, area: Rect, status: &Status) {
    let room = usize::from(area.height.saturating_sub(2));
    let first = status.messages.len().saturating_sub(room);
    let last = status.messages.iter().skip(first).map(|line| Line::styled(line.as_str(), MIST));
    draw_lines(frame, area, "Messages", last.collect());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use crate::efb::apps::AppStatus;
    use crate::efb::report::Seen;
    use crate::model::Traffic;
    use crate::status::Transfer;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::time::Duration;

    fn screen(app: &App, status: &Status, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app, status)).unwrap();
        terminal.backend().to_string()
    }

    fn flying() -> Status {
        let near = demo::traffic(0.0).remove(0);
        let far = Traffic {
            latitude_deg: 53.0,
            callsign: String::new(),
            airborne: false,
            ..near.clone()
        };
        let app = AppStatus {
            name: Some("Vela Air 1.0".into()),
            round_trip: Some(Duration::from_millis(8)),
            skipped: 2,
            seen: Some(Seen { position_hz: 1.0, attitude_hz: 9.9, rejected: 0 }),
            ..AppStatus::new("192.168.1.20:5000".parse().unwrap())
        };
        let silent = AppStatus::new("192.168.1.21:5000".parse().unwrap());
        Status {
            simulator: Some("MSFS 2020".into()),
            activity: Activity::Live,
            received_hz: 60.0,
            age: Some(Duration::from_millis(12)),
            ownship: Some(demo::ownship(0.0)),
            traffic: vec![far, near],
            apps: vec![
                Transfer { app, bytes_per_s: 700.0 },
                Transfer { app: silent, bytes_per_s: 700.0 },
            ],
            datagrams_to: vec!["192.168.1.255:49002".parse().unwrap()],
            datagrams_bytes_per_s: 512.0,
            addresses: vec!["192.168.1.5".parse().unwrap(), "10.0.0.5".parse().unwrap()],
            messages: (0..9).map(|n| format!("message {n}")).collect(),
            ..Status::default()
        }
    }

    #[test]
    fn a_flight_shows_everything_that_matters() {
        let shown = screen(&App::default(), &flying(), 110, 34);
        for expected in [
            "MSFS 2020, sending",
            "60 a second, last 12 ms ago",
            "51°46.08'N  1°30.00'W",
            "1969 ft",
            "090° at 97 kt",
            "pitch +2.0°",
            "Vela Air 1.0",
            "8 ms",
            "1.0 + 9.9 a second",
            "1.4 kB/s",
            "512 B/s",
            "192.168.1.5:49002",
            "10.0.0.5:49002",
            "Traffic: 2",
            "DEMO",
            "2461 ft (+492)",
            "on ground",
            "the whole network",
            "message 8",
        ] {
            assert!(shown.contains(expected), "{expected} is missing from\n{shown}");
        }
        assert!(!shown.contains("message 3"), "old messages make room for new ones\n{shown}");
        let place = |text| shown.find(text).unwrap();
        assert!(place("DEMO") < place("on ground"), "the nearest comes first\n{shown}");
    }

    #[test]
    fn nothing_running_says_so() {
        let status = Status { datagrams_failing: true, ..Status::default() };
        let shown = screen(&App::default(), &status, 100, 30);
        for expected in ["looking for a simulator", "none connected directly", "no network"] {
            assert!(shown.contains(expected), "{expected} is missing from\n{shown}");
        }
    }

    #[test]
    fn typing_an_address_shows_the_text_and_what_is_wrong() {
        let mut app = App::default();
        let mut press = |code| app.key(KeyEvent::new(code, KeyModifiers::NONE));
        for code in [KeyCode::Enter, KeyCode::Char('x'), KeyCode::Enter] {
            assert_eq!(press(code), None);
        }
        let shown = screen(&app, &Status::default(), 100, 30);
        assert!(shown.contains("x_") && shown.contains("x is not an address"), "{shown}");
        assert!(shown.contains("Esc cancel"), "{shown}");
    }

    #[test]
    fn a_chosen_address_is_shown() {
        let mut status = Status::default();
        status.settings.send_to = vec!["192.168.1.20".parse().unwrap()];
        let mut app = App::default();
        app.see(&status);
        assert!(screen(&app, &status, 100, 30).contains("192.168.1.20"));
    }

    #[test]
    fn a_tiny_window_does_not_break_it() {
        for (width, height) in [(1, 1), (20, 5), (80, 24)] {
            screen(&App::default(), &flying(), width, height);
        }
    }
}
