// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The user's choices, kept in a TOML file.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The port EFB apps listen on for simulator data.
pub const EFB_PORT: u16 = 49_002;

/// The port on this computer that apps connect to directly.
pub const DIRECT_PORT: u16 = 49_002;

/// Everything the user can change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// X-Plane on another computer; none means find it.
    pub xplane_address: Option<SocketAddr>,
    /// MSFS on another computer; none means this one. MSFS must be told to accept it.
    pub msfs_address: Option<SocketAddr>,
    /// Phones and tablets to send to; empty means everyone on the local network.
    pub send_to: Vec<IpAddr>,
    /// The UDP port to send to.
    pub port: u16,
    /// The TCP port on this computer that apps connect to directly.
    pub direct_port: u16,
    /// Let apps on the local network find this computer by themselves.
    pub announce: bool,
    /// Positions a second, 1 to 10.
    pub position_hz: u8,
    /// Attitudes a second, 1 to 20.
    pub attitude_hz: u8,
    /// Send the simulator's other aircraft.
    pub traffic: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            xplane_address: None,
            msfs_address: None,
            send_to: Vec::new(),
            port: EFB_PORT,
            direct_port: DIRECT_PORT,
            announce: true,
            position_hz: 1,
            attitude_hz: 10,
            traffic: true,
        }
    }
}

/// Why the settings file could not be used.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// The file could not be read or written.
    #[error("cannot use the settings file {path}: {source}")]
    Io {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        source: io::Error,
    },
    /// The file is not valid.
    #[error("the settings file {path} is not valid: {source}")]
    Invalid {
        /// The file.
        path: PathBuf,
        /// What is wrong in it.
        source: Box<toml::de::Error>,
    },
}

impl Settings {
    /// The settings file of this user, or none when the system has no home folder.
    #[must_use]
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("io", "Vela Air", "Vela Air Companion")
            .map(|dirs| dirs.config_dir().join("settings.toml"))
    }

    /// Rates brought into the range the app sends at.
    #[must_use]
    pub fn normalised(mut self) -> Self {
        self.position_hz = self.position_hz.clamp(1, 10);
        self.attitude_hz = self.attitude_hz.clamp(1, 20);
        self
    }

    /// Read `path`. A missing file gives the defaults.
    ///
    /// # Errors
    /// When the file exists but cannot be read, or is not valid.
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str::<Self>(&text).map(Self::normalised).map_err(|source| {
                SettingsError::Invalid { path: path.into(), source: Box::new(source) }
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(SettingsError::Io { path: path.into(), source }),
        }
    }

    /// Write to `path`, creating its folder.
    ///
    /// # Errors
    /// When the file cannot be written.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let fail = |source| SettingsError::Io { path: path.into(), source };
        let text = toml::to_string_pretty(self).map_err(|e| fail(io::Error::other(e)))?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(fail)?;
        }
        std::fs::write(path, text).map_err(fail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("vela-air-companion-{}-{name}", std::process::id()))
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        assert_eq!(Settings::load(&scratch("missing")).unwrap(), Settings::default());
    }

    #[test]
    fn a_file_changes_only_what_it_names() {
        let path = scratch("partial");
        std::fs::write(&path, "send_to = ['192.168.1.7']\nposition_hz = 5").unwrap();
        let expected = Settings {
            send_to: vec!["192.168.1.7".parse().unwrap()],
            position_hz: 5,
            ..Settings::default()
        };
        assert_eq!(Settings::load(&path).unwrap(), expected);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn settings_survive_a_save_and_load() {
        let folder = scratch("roundtrip");
        let path = folder.join("settings.toml");
        let settings = Settings {
            msfs_address: Some("192.168.1.6:500".parse().unwrap()),
            send_to: vec!["192.168.1.7".parse().unwrap()],
            traffic: false,
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        assert!(settings.save(&folder).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_broken_file_is_an_error_not_a_reset() {
        let path = scratch("broken");
        std::fs::write(&path, "port = 'soon'").unwrap();
        let error = Settings::load(&path).unwrap_err().to_string();
        assert!(error.contains("is not valid"), "{error}");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_folder_in_place_of_the_file_is_an_error() {
        let folder = scratch("folder");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(matches!(Settings::load(&folder), Err(SettingsError::Io { .. })));
        std::fs::remove_dir(folder).unwrap();
    }

    #[test]
    fn rates_are_held_to_their_range() {
        let fast = Settings { position_hz: 0, attitude_hz: 99, ..Settings::default() }.normalised();
        assert_eq!((fast.position_hz, fast.attitude_hz), (1, 20));
    }

    #[test]
    fn the_settings_file_has_a_home() {
        assert!(Settings::default_path().is_some_and(|p| p.ends_with("settings.toml")));
    }
}
