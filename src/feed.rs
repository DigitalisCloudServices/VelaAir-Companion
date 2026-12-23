// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sends a simulator's aircraft to EFB apps at the chosen rates, and publishes the status.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval};

use crate::demo;
use crate::efb::{message, output::Output};
use crate::engine::Sources;
use crate::journal::Journal;
use crate::monitor::Monitor;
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

/// Read `source` and send it on, until `stop` completes. A change of `settings` is followed at once.
///
/// # Errors
/// When the operating system refuses a socket.
pub async fn run(
    source: Source,
    settings: watch::Receiver<Settings>,
    status: watch::Sender<Status>,
    journal: Journal,
    stop: impl Future<Output = ()>,
) -> io::Result<()> {
    let output = Output::open(&settings.borrow().clone().normalised()).await?;
    let (first, first_news) = watch::channel(Snapshot::default());
    let (second, second_news) = watch::channel(Snapshot::default());
    let sources = Sources::new(vec![first_news, second_news]);
    let read = async {
        match source {
            Source::Simulator => {
                let msfs = follow(
                    settings.clone(),
                    |s| s.msfs_address,
                    async |address| {
                        simconnect::link::run(address, &first).await;
                        Ok(())
                    },
                );
                let xplane = follow(
                    settings.clone(),
                    |s| s.xplane_address,
                    |address| xplane::link::run(address, &second),
                );
                tokio::try_join!(msfs, xplane).map(|_| ())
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
        () = send(settings.clone(), output, sources, &status, Monitor::new(journal)) => Ok(()),
    }
}

/// Run `link` with the address that `choose` finds in the settings, and again when it changes.
async fn follow(
    mut settings: watch::Receiver<Settings>,
    choose: impl Fn(&Settings) -> Option<SocketAddr>,
    link: impl AsyncFn(Option<SocketAddr>) -> io::Result<()>,
) -> io::Result<()> {
    loop {
        let address = choose(&settings.borrow());
        tokio::select! {
            result = link(address) => return result,
            changed = settings.wait_for(|s| choose(s) != address) => {
                if changed.is_err() {
                    // Nobody is left to change the settings, so what they are now stays.
                    return link(address).await;
                }
            }
        }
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

/// When each kind of message is due.
struct Schedule {
    position: Interval,
    attitude: Interval,
}

impl Schedule {
    fn new(settings: &Settings) -> Self {
        let every = |hz: u8| ticker(Duration::from_secs(1) / u32::from(hz.max(1)));
        Self { position: every(settings.position_hz), attitude: every(settings.attitude_hz) }
    }
}

async fn send(
    mut changes: watch::Receiver<Settings>,
    mut output: Output,
    mut sources: Sources,
    status: &watch::Sender<Status>,
    mut monitor: Monitor,
) {
    let mut settings = changes.borrow_and_update().clone().normalised();
    let mut due = Schedule::new(&settings);
    let mut traffic = ticker(TRAFFIC_EVERY);
    let mut status_due = ticker(STATUS_EVERY);
    loop {
        let messages: Vec<String> = tokio::select! {
            _ = due.position.tick() => {
                let news = sources.latest();
                let own = news.fresh_ownship();
                own.and_then(|own| message::gps(&own.position)).into_iter().collect()
            }
            _ = due.attitude.tick() => {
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
                status.send_replace(monitor.look(&news, &output, &settings));
                Vec::new()
            }
            Ok(()) = changes.changed() => {
                settings = changes.borrow_and_update().clone().normalised();
                due = Schedule::new(&settings);
                if let Err(error) = output.apply(&settings).await {
                    tracing::warn!(%error, "the new settings could not be used in full");
                }
                Vec::new()
            }
        };
        output.send_all(&messages).await;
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
            // An address that takes no connections, so that a real simulator is not found.
            msfs_address: Some(nobody.local_addr().unwrap()),
            send_to: vec![Ipv4Addr::LOCALHOST.into()],
            port: efb.local_addr().unwrap().port(),
            direct_port: 0,
            announce: false,
            traffic,
            ..Settings::default()
        };
        let (status, seen) = watch::channel(Status::default());
        let (_changes, settings) = watch::channel(settings);
        let stop = sleep(Duration::from_millis(1_500));
        run(source, settings, status, Journal::default(), stop).await.unwrap();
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
    async fn settings_change_while_it_runs() {
        let efb = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let quiet = Settings { port: 9, direct_port: 0, announce: false, ..Settings::default() };
        let (changes, settings) = watch::channel(quiet.clone());
        let (status, mut seen) = watch::channel(Status::default());
        let change = async {
            seen.changed().await.unwrap();
            changes.send_replace(Settings {
                send_to: vec![Ipv4Addr::LOCALHOST.into()],
                port: efb.local_addr().unwrap().port(),
                position_hz: 200,
                ..quiet
            });
            let mut buffer = [0; 256];
            efb.recv(&mut buffer).await.unwrap();
            // The status shows the settings in use, brought into range.
            seen.wait_for(|s| s.settings.position_hz == 10).await.unwrap();
        };
        run(Source::Demo, settings, status, Journal::default(), change).await.unwrap();
    }

    #[tokio::test]
    async fn a_link_starts_again_with_its_new_address_only() {
        let (changes, settings) = watch::channel(Settings::default());
        let started = std::sync::Mutex::new(Vec::new());
        let link = |address: Option<SocketAddr>| {
            started.lock().unwrap().push(address);
            async move { if address.is_some() { Ok(()) } else { std::future::pending().await } }
        };
        let address = "127.0.0.1:500".parse().unwrap();
        let change = async {
            changes.send_modify(|s| s.traffic = false);
            tokio::task::yield_now().await;
            changes.send_modify(|s| s.msfs_address = Some(address));
        };
        let (result, ()) = tokio::join!(follow(settings, |s| s.msfs_address, link), change);
        result.unwrap();
        assert_eq!(*started.lock().unwrap(), vec![None, Some(address)]);
    }

    #[tokio::test]
    async fn a_link_goes_on_when_nobody_can_change_the_settings() {
        let (changes, settings) = watch::channel(Settings::default());
        drop(changes);
        let calls = std::sync::atomic::AtomicU32::new(0);
        let link = |_: Option<SocketAddr>| {
            let first = calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0;
            async move { if first { std::future::pending().await } else { Ok(()) } }
        };
        follow(settings, |s| s.xplane_address, link).await.unwrap();
    }

    #[tokio::test]
    async fn nothing_is_sent_without_a_simulator() {
        let (heard, status) = listen(Source::Simulator, true).await;
        assert_eq!(heard, Vec::<String>::new());
        assert_eq!(status.simulator, None);
    }
}
