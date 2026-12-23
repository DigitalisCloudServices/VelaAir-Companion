// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws the whole screen: where each panel goes, the settings and the messages.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::aircraft::{draw_traffic, simulator_lines};
use super::app::{App, FIELDS, Field, addresses};
use super::network::{draw_apps, network_lines};
use super::panel::{AMBER, CYAN, MIST, draw_lines, pair};
use crate::status::Status;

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
    use crate::simulator::Activity;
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
