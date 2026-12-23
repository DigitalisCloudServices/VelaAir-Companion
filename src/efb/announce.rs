// SPDX-FileCopyrightText: 2026 Vela Air Companion contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Announces the direct connection on the local network, so an app can find this computer.
//!
//! This is standard service discovery (mDNS and DNS-SD, also called Bonjour), which iOS and
//! Android can search without extra software.

use mdns_sd::{ServiceDaemon, ServiceInfo};

use super::session::FORMAT_VERSION;

/// The service type an app searches for.
pub const SERVICE_TYPE: &str = "_vela-air-sim._tcp.local.";

/// The announcement. It is withdrawn when this is dropped.
pub struct Announcement {
    daemon: ServiceDaemon,
}

impl Announcement {
    /// Announce the direct connection on `port`, under this computer's name.
    ///
    /// None when the system refuses. Everything else still works; the user has to type the address.
    #[must_use]
    pub fn start(port: u16) -> Option<Self> {
        or_warn(Self::register(port))
    }

    fn register(port: u16) -> Result<Self, mdns_sd::Error> {
        let service = service(&gethostname::gethostname().to_string_lossy(), port)?;
        let daemon = ServiceDaemon::new()?;
        daemon.register(service)?;
        Ok(Self { daemon })
    }
}

fn or_warn(result: Result<Announcement, mdns_sd::Error>) -> Option<Announcement> {
    result.inspect_err(|error| tracing::warn!(%error, "apps cannot find this computer")).ok()
}

impl std::fmt::Debug for Announcement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Announcement")
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        // The daemon says goodbye on the network, then its thread ends.
        let _ = self.daemon.shutdown();
    }
}

fn service(computer: &str, port: u16) -> Result<ServiceInfo, mdns_sd::Error> {
    // macOS already gives its name as `name.local`.
    let computer = computer.split('.').next().unwrap_or_default();
    let host = format!("{computer}.local.");
    // The host and port again, for an app whose search shows it these details and nothing else.
    let details = [
        ("format", FORMAT_VERSION.to_string()),
        ("host", format!("{computer}.local")),
        ("port", port.to_string()),
    ];
    // No address here: the daemon fills in every address the computer has, and follows changes.
    let service = ServiceInfo::new(SERVICE_TYPE, computer, &host, "", port, &details[..])?;
    Ok(service.enable_addr_auto())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_names_the_computer_port_and_format() {
        let service = service("Sim-PC.local", 49_002).unwrap();
        assert_eq!(service.get_fullname(), "Sim-PC._vela-air-sim._tcp.local.");
        assert_eq!(service.get_hostname(), "Sim-PC.local.");
        assert_eq!(service.get_port(), 49_002);
        assert_eq!(service.get_property_val_str("format"), Some("1"));
        assert_eq!(service.get_property_val_str("host"), Some("Sim-PC.local"));
        assert_eq!(service.get_property_val_str("port"), Some("49002"));
    }

    #[test]
    fn a_refused_announcement_is_not_fatal() {
        assert!(or_warn(Err(mdns_sd::Error::Again)).is_none());
    }

    #[test]
    fn announcing_starts_and_stops() {
        let announcement = Announcement::start(49_002).unwrap();
        assert_eq!(format!("{announcement:?}"), "Announcement");
    }
}
