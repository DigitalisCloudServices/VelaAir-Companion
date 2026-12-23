// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screen remembers, and what each key does. It draws nothing.

use std::net::IpAddr;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::settings::Settings;
use crate::status::Status;

/// A setting that can be changed on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Who datagrams go to.
    SendTo,
    /// Positions a second.
    Position,
    /// Attitudes a second.
    Attitude,
    /// Whether other aircraft are sent.
    Traffic,
    /// Whether apps can find this computer.
    Announce,
}

/// Every field, from top to bottom.
pub const FIELDS: [Field; 5] =
    [Field::SendTo, Field::Position, Field::Attitude, Field::Traffic, Field::Announce];

/// Something for the program around the screen to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Use and keep these settings.
    Change(Settings),
    /// Close the screen.
    Quit,
}

/// The state of the screen.
#[derive(Debug, Default)]
pub struct App {
    selected: usize,
    editing: Option<String>,
    problem: Option<String>,
    settings: Settings,
    /// The settings in the last status, to notice when they change.
    reported: Settings,
}

impl App {
    /// The field the cursor is on.
    #[must_use]
    pub fn selected(&self) -> Option<Field> {
        FIELDS.get(self.selected).copied()
    }

    /// The text being typed, while there is any.
    #[must_use]
    pub fn editing(&self) -> Option<&str> {
        self.editing.as_deref()
    }

    /// Why the last text was refused.
    #[must_use]
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The settings as the person has left them.
    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Take in a new status. Settings changed elsewhere are followed. A status that is only older
    /// than the last key is not.
    pub fn see(&mut self, status: &Status) {
        if status.settings != self.reported {
            self.reported = status.settings.clone();
            self.settings = status.settings.clone();
        }
    }

    /// What `key` means now.
    pub fn key(&mut self, key: KeyEvent) -> Option<Action> {
        // Windows also reports the key being let go.
        if key.kind == KeyEventKind::Release {
            return None;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Some(Action::Quit);
        }
        if self.editing.is_some() { self.type_key(key.code) } else { self.move_key(key.code) }
    }

    fn move_key(&mut self, code: KeyCode) -> Option<Action> {
        match code {
            KeyCode::Char('q') | KeyCode::Esc => return Some(Action::Quit),
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(FIELDS.len() - 1),
            KeyCode::Left => return self.step(false),
            KeyCode::Right => return self.step(true),
            KeyCode::Enter | KeyCode::Char(' ') => {
                if self.selected() == Some(Field::SendTo) {
                    self.problem = None;
                    self.editing = Some(addresses(&self.settings.send_to));
                } else {
                    return self.step(true);
                }
            }
            _ => {}
        }
        None
    }

    /// Change the selected setting by one step.
    fn step(&mut self, up: bool) -> Option<Action> {
        let step = |value: u8| if up { value.saturating_add(1) } else { value.saturating_sub(1) };
        let mut new = self.settings.clone();
        match self.selected()? {
            Field::SendTo => return None,
            Field::Position => new.position_hz = step(new.position_hz),
            Field::Attitude => new.attitude_hz = step(new.attitude_hz),
            Field::Traffic => new.traffic = !new.traffic,
            Field::Announce => new.announce = !new.announce,
        }
        self.change(new.normalised())
    }

    fn change(&mut self, new: Settings) -> Option<Action> {
        if new == self.settings {
            return None;
        }
        self.settings = new.clone();
        Some(Action::Change(new))
    }

    fn type_key(&mut self, code: KeyCode) -> Option<Action> {
        let text = self.editing.as_mut()?;
        match code {
            KeyCode::Esc => self.editing = None,
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(letter) if letter.is_ascii_graphic() || letter == ' ' => {
                text.push(letter);
            }
            KeyCode::Enter => match parse_addresses(text) {
                Ok(send_to) => {
                    self.editing = None;
                    self.problem = None;
                    return self.change(Settings { send_to, ..self.settings.clone() });
                }
                Err(word) => self.problem = Some(format!("{word} is not an address")),
            },
            _ => {}
        }
        None
    }
}

/// The addresses as a person types them.
#[must_use]
pub fn addresses(list: &[IpAddr]) -> String {
    list.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// Addresses with commas or spaces between them, or the first word that is not one.
fn parse_addresses(text: &str) -> Result<Vec<IpAddr>, String> {
    let words = text.split([',', ' ']).filter(|word| !word.is_empty());
    words.map(|word| word.parse().map_err(|_| word.to_owned())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(app: &mut App, code: KeyCode) -> Option<Action> {
        app.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn type_text(app: &mut App, text: &str) {
        for letter in text.chars() {
            assert_eq!(press(app, KeyCode::Char(letter)), None);
        }
    }

    #[test]
    fn the_cursor_stays_on_the_list() {
        let mut app = App::default();
        press(&mut app, KeyCode::Up);
        assert_eq!(app.selected(), Some(Field::SendTo));
        for _ in 0..9 {
            press(&mut app, KeyCode::Down);
        }
        assert_eq!(app.selected(), Some(Field::Announce));
        press(&mut app, KeyCode::Up);
        assert_eq!(app.selected(), Some(Field::Traffic));
    }

    #[test]
    fn arrows_change_a_rate_within_its_range() {
        let mut app = App::default();
        press(&mut app, KeyCode::Down);
        let faster = Settings { position_hz: 2, ..Settings::default() };
        assert_eq!(press(&mut app, KeyCode::Right), Some(Action::Change(faster)));
        assert!(press(&mut app, KeyCode::Left).is_some());
        // One a second is the least, so nothing changes.
        assert_eq!(press(&mut app, KeyCode::Left), None);
        press(&mut app, KeyCode::Down);
        assert!(press(&mut app, KeyCode::Left).is_some());
        assert_eq!(app.settings().attitude_hz, 9);
    }

    #[test]
    fn switches_flip_with_space() {
        let mut app = App::default();
        for _ in 0..3 {
            press(&mut app, KeyCode::Down);
        }
        press(&mut app, KeyCode::Char(' '));
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        assert!(!app.settings().traffic && !app.settings().announce);
    }

    #[test]
    fn addresses_are_typed_and_checked() {
        let mut app = App::default();
        assert_eq!(press(&mut app, KeyCode::Right), None);
        press(&mut app, KeyCode::Enter);
        type_text(&mut app, "192.168.1.20, q");
        // While typing, q is a letter.
        assert_eq!(press(&mut app, KeyCode::Enter), None);
        assert_eq!(app.problem(), Some("q is not an address"));
        press(&mut app, KeyCode::Backspace);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.editing(), Some("192.168.1.20, "));
        let send_to = vec!["192.168.1.20".parse().unwrap()];
        let expected = Settings { send_to, ..Settings::default() };
        assert_eq!(press(&mut app, KeyCode::Enter), Some(Action::Change(expected)));
        assert_eq!((app.editing(), app.problem()), (None, None));
        // Escape leaves the text, not the screen.
        press(&mut app, KeyCode::Enter);
        assert_eq!(press(&mut app, KeyCode::Esc), None);
        assert_eq!(app.settings().send_to.len(), 1);
    }

    #[test]
    fn keys_that_close_the_screen() {
        let mut app = App::default();
        assert_eq!(press(&mut app, KeyCode::Char('q')), Some(Action::Quit));
        assert_eq!(press(&mut app, KeyCode::Esc), Some(Action::Quit));
        assert_eq!(press(&mut app, KeyCode::Tab), None);
        press(&mut app, KeyCode::Enter);
        let stop = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(app.key(stop), Some(Action::Quit));
        let release =
            KeyEvent::new_with_kind(KeyCode::Char('q'), KeyModifiers::NONE, KeyEventKind::Release);
        assert_eq!(App::default().key(release), None);
    }

    #[test]
    fn an_older_status_does_not_undo_a_key_and_a_new_one_is_followed() {
        let mut app = App::default();
        let mut status = Status::default();
        app.see(&status);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Right);
        app.see(&status);
        assert_eq!(app.settings().position_hz, 2);
        status.settings.position_hz = 7;
        app.see(&status);
        assert_eq!(app.settings().position_hz, 7);
    }
}
