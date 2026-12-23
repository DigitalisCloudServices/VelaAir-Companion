// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Shows the status until the person closes it: on a full screen, or as lines of text.

use std::io;
use std::time::Duration;

use ratatui::crossterm::event::{self, Event};
use tokio::sync::{mpsc, watch};
use vela_air_companion::control::Request;
use vela_air_companion::status::Status;
use vela_air_companion::tui::app::{Action, App};
use vela_air_companion::tui::view;

const PRINT_EVERY: Duration = Duration::from_secs(5);
/// How long a key may wait while nothing else happens.
const LOOK_FOR_KEYS_EVERY: Duration = Duration::from_millis(50);

/// Draw the screen until a key closes it, or the companion stops.
pub(crate) async fn full(
    mut status: watch::Receiver<Status>,
    requests: mpsc::Sender<Request>,
) -> io::Result<()> {
    let (sender, mut events) = mpsc::channel(16);
    std::thread::spawn(move || read_keys(&sender));
    let mut terminal = ratatui::try_init()?;
    let mut app = App::default();
    let result = loop {
        let shown = status.borrow_and_update().clone();
        app.see(&shown);
        if let Err(error) = terminal.draw(|frame| view::draw(frame, &app, &shown)) {
            break Err(error);
        }
        tokio::select! {
            changed = status.changed() => if changed.is_err() { break Ok(()) },
            event = events.recv() => match event {
                Some(Event::Key(key)) => match app.key(key) {
                    Some(Action::Quit) => break Ok(()),
                    Some(Action::Change(settings)) => {
                        let _ = requests.send(Request::Change(settings)).await;
                    }
                    None => {}
                },
                // A new size, for one, needs only the drawing that comes next.
                Some(_) => {}
                None => break Ok(()),
            },
        }
    };
    ratatui::restore();
    result
}

/// Pass on keys until nobody wants them. Reading them blocks, so this has its own thread.
fn read_keys(sender: &mpsc::Sender<Event>) {
    while !sender.is_closed() {
        match event::poll(LOOK_FOR_KEYS_EVERY) {
            Ok(false) => {}
            Ok(true) => {
                let Ok(event) = event::read() else { return };
                if sender.blocking_send(event).is_err() {
                    return;
                }
            }
            Err(_) => return,
        }
    }
}

/// Print the status every few seconds until the companion stops.
pub(crate) async fn plain(mut status: watch::Receiver<Status>) {
    loop {
        println!("{}", *status.borrow_and_update());
        tokio::time::sleep(PRINT_EVERY).await;
        if status.has_changed().is_err() {
            return;
        }
    }
}
