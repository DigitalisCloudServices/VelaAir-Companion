// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sends a simulator's aircraft to EFB apps at the chosen rates, and publishes the status.

use std::io;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval};

use crate::demo;
use crate::efb::{message, output::Output};
use crate::engine::Sources;
use crate::settings::Settings;
use crate::simulator::{Heard, Snapshot};
use crate::status::{Status, simulator_line};
use crate::{simconnect, xplane};

/// Other aircraft are sent once a second, as the published format asks.
const TRAFFIC_EVERY: Duration = Duration::from_secs(1);
const STATUS_EVERY: Duration = Duration::from_secs(1);
const DEMO_EVERY: Duration = Duration::from_millis(33);

/// Where the aircraft comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A running simulator.
    Simulator,
    /// A made-up flight.
    Demo,
}

/// Read `source` and send it on, until `stop` completes.
///
/// # Errors
/// When the operating system refuses a socket.
pub async fn run(
    settings: Settings,
    source: Source,
    status: watch::Sender<Status>,
    stop: impl Future<Output = ()>,
) -> io::Result<()> {
    let settings = settings.normalised();
    let output = Output::open(&settings).await?;
    let (first, first_news) = watch::channel(Snapshot::default());
    let (second, second_news) = watch::channel(Snapshot::default());
    let sources = Sources::new(vec![first_news, second_news]);
    let read = async {
        match source {
            Source::Simulator => {
                let msfs = simconnect::link::run(settings.msfs_address, &first);
                let xplane = xplane::link::run(settings.xplane_address, &second);
                tokio::join!(msfs, xplane).1
            }
            Source::Demo => {
                fly_demo(&first).await;
                Ok(())
            }
        }
    };
    tokio::select! {
        () = stop => Ok(()),
        result = read => result,
        () = send(&settings, output, sources, &status) => Ok(()),
    }
}

async fn fly_demo(news: &watch::Sender<Snapshot>) {
    let started = Instant::now();
    let mut due = ticker(DEMO_EVERY);
    loop {
        due.tick().await;
        let seconds = started.elapsed().as_secs_f64();
        news.send_modify(|n| {
            n.simulator = Some("Demo flight".into());
            n.hear_ownship(demo::ownship(seconds));
            n.traffic = Some(Heard::now(demo::traffic(seconds)));
        });
    }
}

fn ticker(period: Duration) -> Interval {
    let mut ticker = interval(period);
    // After a pause, carry on at the normal rate instead of sending a burst.
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticker
}

async fn send(
    settings: &Settings,
    mut output: Output,
    mut sources: Sources,
    status: &watch::Sender<Status>,
) {
    let mut position = ticker(Duration::from_secs(1) / u32::from(settings.position_hz));
    let mut attitude = ticker(Duration::from_secs(1) / u32::from(settings.attitude_hz));
    let mut traffic = ticker(TRAFFIC_EVERY);
    let mut status_due = ticker(STATUS_EVERY);
    let mut counted = (0, Instant::now());
    loop {
        let messages: Vec<String> = tokio::select! {
            _ = position.tick() => {
                let news = sources.latest();
                news.fresh_ownship().and_then(|own| message::gps(&own.position)).into_iter().collect()
            }
            _ = attitude.tick() => {
                let news = sources.latest();
                let own = news.fresh_ownship();
                own.and_then(|own| message::attitude(&own.attitude)).into_iter().collect()
            }
            _ = traffic.tick(), if settings.traffic => {
                sources.latest().fresh_traffic().iter().filter_map(message::traffic).collect()
            }
            _ = status_due.tick() => {
                let news = sources.latest();
                output.tell(&simulator_line(&news));
                status.send_replace(describe(&news, &output, &mut counted));
                Vec::new()
            }
        };
        output.send_all(&messages).await;
    }
}

/// The status now. `counted` is the updates and the time at the last call.
fn describe(news: &Snapshot, output: &Output, counted: &mut (u64, Instant)) -> Status {
    let elapsed = counted.1.elapsed().as_secs_f64().max(f64::EPSILON);
    let new = u32::try_from(news.updates.saturating_sub(counted.0)).unwrap_or(u32::MAX);
    *counted = (news.updates, Instant::now());
    Status {
        simulator: news.simulator.clone(),
        received_hz: f64::from(new) / elapsed,
        age: news.ownship.as_ref().map(|own| own.at.elapsed()),
        traffic: news.fresh_traffic().len(),
        apps: output.apps(),
        datagrams_failing: output.datagrams_failing(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tokio::net::UdpSocket;
    use tokio::time::sleep;

    /// Every keyword received in a little over one second, and the last status.
    async fn listen(source: Source, traffic: bool) -> (Vec<String>, Status) {
        let efb = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let nobody = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let settings = Settings {
            xplane_address: Some(nobody.local_addr().unwrap()),
            send_to: vec![Ipv4Addr::LOCALHOST.into()],
            port: efb.local_addr().unwrap().port(),
            direct_port: 0,
            announce: false,
            traffic,
            ..Settings::default()
        };
        let (status, seen) = watch::channel(Status::default());
        run(settings, source, status, sleep(Duration::from_millis(1_500))).await.unwrap();
        let mut heard = Vec::new();
        let mut buffer = [0; 256];
        while let Ok(count) = efb.try_recv(&mut buffer) {
            let text = std::str::from_utf8(&buffer[..count]).unwrap();
            heard.push(text.split("Vela").next().unwrap().to_owned());
        }
        let status = seen.borrow().clone();
        (heard, status)
    }

    fn count(heard: &[String], keyword: &str) -> usize {
        heard.iter().filter(|k| *k == keyword).count()
    }

    #[tokio::test]
    async fn an_efb_hears_all_three_messages_at_their_rates() {
        let (heard, status) = listen(Source::Demo, true).await;
        // Loose bounds: a busy build machine may be late, but must not send a burst.
        assert!((1..=2).contains(&count(&heard, "XGPS")), "{heard:?}");
        assert!((5..=16).contains(&count(&heard, "XATT")), "{heard:?}");
        assert!((1..=2).contains(&count(&heard, "XTRAFFIC")), "{heard:?}");
        assert_eq!(status.simulator.as_deref(), Some("Demo flight"));
        assert!(status.received_hz > 1.0, "{status:?}");
    }

    #[tokio::test]
    async fn traffic_can_be_switched_off() {
        assert_eq!(count(&listen(Source::Demo, false).await.0, "XTRAFFIC"), 0);
    }

    #[tokio::test]
    async fn nothing_is_sent_without_a_simulator() {
        let (heard, status) = listen(Source::Simulator, true).await;
        assert_eq!(heard, Vec::<String>::new());
        assert_eq!(status.simulator, None);
    }
}
