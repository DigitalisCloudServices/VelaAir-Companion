// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Chooses which simulator to follow when more than one could be running.

use tokio::sync::watch;

use crate::simulator::{Activity, Snapshot};

/// The news from every simulator, and the one being followed.
#[derive(Debug)]
pub struct Sources {
    news: Vec<watch::Receiver<Snapshot>>,
    current: usize,
}

impl Sources {
    /// Follow these. The first is preferred while none is running.
    #[must_use]
    pub fn new(news: Vec<watch::Receiver<Snapshot>>) -> Self {
        Self { news, current: 0 }
    }

    /// The news from the simulator being followed.
    ///
    /// It changes only to one that is sending while the present one is not, or to one that is
    /// there when the present one has gone. A pause alone never changes it.
    pub fn latest(&mut self) -> Snapshot {
        let activity = |news: &watch::Receiver<Snapshot>| news.borrow().activity();
        let present = self.news.get(self.current).map_or(Activity::None, activity);
        let better = |found: Activity| match present {
            Activity::Live => false,
            Activity::Quiet => found == Activity::Live,
            Activity::None => found != Activity::None,
        };
        if let Some(index) = self.news.iter().position(|news| better(activity(news))) {
            self.current = index;
        }
        self.news.get(self.current).map_or_default(|news| news.borrow().clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    fn say(source: &watch::Sender<Snapshot>, activity: Activity) {
        source.send_modify(|n| {
            *n = Snapshot::default();
            if activity != Activity::None {
                n.simulator = Some("sim".into());
            }
            if activity == Activity::Live {
                n.hear_ownship(demo::ownship(0.0));
            }
        });
    }

    #[test]
    fn the_running_simulator_is_followed_and_a_pause_does_not_lose_it() {
        let (a, news_a) = watch::channel(Snapshot::default());
        let (b, news_b) = watch::channel(Snapshot::default());
        let mut sources = Sources::new(vec![news_a, news_b]);
        // What each simulator does, and which should be followed then.
        for (first, second, expected) in [
            (Activity::None, Activity::None, 0),
            (Activity::None, Activity::Quiet, 1),
            (Activity::Quiet, Activity::Quiet, 1),
            (Activity::Live, Activity::Quiet, 0),
            (Activity::Live, Activity::Live, 0),
            (Activity::Quiet, Activity::None, 0),
            (Activity::None, Activity::Live, 1),
            (Activity::Live, Activity::Live, 1),
        ] {
            say(&a, first);
            say(&b, second);
            let news = sources.latest();
            assert_eq!(sources.current, expected, "{first:?} {second:?}");
            assert_eq!(news.activity(), [first, second][expected]);
        }
    }

    #[test]
    fn no_sources_is_no_simulator() {
        assert_eq!(Sources::new(Vec::new()).latest().activity(), Activity::None);
    }
}
