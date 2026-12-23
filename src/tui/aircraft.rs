// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws the simulator, our own aircraft and the ones around it.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Row;

use super::format::{activity, bearing, degrees_minutes};
use super::panel::{AMBER, CYAN, block, pair, table};
use crate::model::{Ownship, distance_and_bearing};
use crate::simulator::Activity;
use crate::status::Status;
use crate::units::{M_PER_FT, M_PER_NM, MS_PER_FPM, MS_PER_KT};

pub(super) fn simulator_lines(status: &Status) -> Vec<Line<'_>> {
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

pub(super) fn draw_traffic(frame: &mut Frame, area: Rect, status: &Status) {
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
