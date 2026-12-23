// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sends an aircraft to the EFB at the rates the user chose.

use std::io;
use std::time::Duration;

use tokio::time::{Interval, MissedTickBehavior, interval};

use crate::demo;
use crate::efb::{message, sender::Sender};
use crate::settings::Settings;

/// Other aircraft are sent once a second, as the published format asks.
const TRAFFIC_EVERY: Duration = Duration::from_secs(1);

fn ticker(period: Duration) -> Interval {
    let mut ticker = interval(period);
    // After a pause, carry on at the normal rate instead of sending a burst.
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticker
}

/// Fly the demo aircraft until `stop` completes.
///
/// # Errors
/// When the output socket cannot be opened.
pub async fn run_demo(settings: Settings, stop: impl Future<Output = ()>) -> io::Result<()> {
    let settings = settings.normalised();
    let mut sender = Sender::open(settings.send_to, settings.port).await?;
    tracing::info!(destinations = ?sender.destinations(), "sending the demo flight");
    let started = tokio::time::Instant::now();
    let mut position = ticker(Duration::from_secs(1) / u32::from(settings.position_hz));
    let mut attitude = ticker(Duration::from_secs(1) / u32::from(settings.attitude_hz));
    let mut traffic = ticker(TRAFFIC_EVERY);
    tokio::pin!(stop);
    loop {
        let messages: Vec<String> = tokio::select! {
            () = &mut stop => return Ok(()),
            _ = position.tick() => {
                let now = demo::ownship(started.elapsed().as_secs_f64());
                message::gps(&now.position).into_iter().collect()
            }
            _ = attitude.tick() => {
                let now = demo::ownship(started.elapsed().as_secs_f64());
                message::attitude(&now.attitude).into_iter().collect()
            }
            _ = traffic.tick(), if settings.traffic => {
                let now = demo::traffic(started.elapsed().as_secs_f64());
                now.iter().filter_map(message::traffic).collect()
            }
        };
        sender.send_all(&messages).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tokio::net::UdpSocket;
    use tokio::time::sleep;

    /// Every keyword received from a demo flight in a little over one second.
    async fn keywords(traffic: bool) -> Vec<String> {
        let efb = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let settings = Settings {
            send_to: vec![Ipv4Addr::LOCALHOST.into()],
            port: efb.local_addr().unwrap().port(),
            traffic,
            ..Settings::default()
        };
        run_demo(settings, sleep(Duration::from_millis(1_500))).await.unwrap();
        let mut heard = Vec::new();
        let mut buffer = [0; 256];
        while let Ok(count) = efb.try_recv(&mut buffer) {
            let text = std::str::from_utf8(&buffer[..count]).unwrap();
            heard.push(text.split("Vela").next().unwrap().to_owned());
        }
        heard
    }

    fn count(heard: &[String], keyword: &str) -> usize {
        heard.iter().filter(|k| *k == keyword).count()
    }

    #[tokio::test]
    async fn an_efb_hears_all_three_messages_at_their_rates() {
        let heard = keywords(true).await;
        // Loose bounds: a busy build machine may be late, but must not send a burst.
        assert!((1..=2).contains(&count(&heard, "XGPS")), "{heard:?}");
        assert!((5..=16).contains(&count(&heard, "XATT")), "{heard:?}");
        assert!((1..=2).contains(&count(&heard, "XTRAFFIC")), "{heard:?}");
    }

    #[tokio::test]
    async fn traffic_can_be_switched_off() {
        assert_eq!(count(&keywords(false).await, "XTRAFFIC"), 0);
    }
}
