# Architecture

Vela Air Companion is a small desktop program. It reads the aircraft from a flight simulator and
sends it over the local network to Vela Air, and to any other EFB app that reads the same format.

Each part below is marked **Built** or **Planned**. Change the mark in the same commit as the code.

## What it must do

| Requirement | Decision |
|---|---|
| X-Plane 11 and 12, MSFS 2020 and 2024 | One link per simulator family. The app finds the running one by itself. |
| Windows, Linux and macOS | One Rust code base. Each system gets a stand-alone program with nothing else to install. |
| Vela Air needs no change | Send the `XGPS`, `XATT` and `XTRAFFIC` text messages Vela Air already reads on UDP port 49002. |
| Free and open source | GPL-3.0-or-later, with no closed files in the program. The Vela Air name and logo are not licensed. |

MSFS runs on Windows. The Linux and macOS programs can read it from a Windows PC over the network.

## How data flows

```text
 X-Plane 11/12 ──UDP──► xplane link ─────┐
                                         ├─► engine ─► efb output ──UDP 49002──► Vela Air
 MSFS 2020/2024 ─pipe─► simconnect link ─┘     │
                 or TCP                        └─► status ─► window or command line
```

Data flows one way. The app never controls the simulator.

1. A **link** talks to one simulator and turns what it says into the types in `model`.
2. The **engine** picks the simulator that is sending, and decides when each message goes out.
3. The **efb** output writes the messages and sends them.
4. The **status** goes to the window or the command line. They show it and hold no logic.

## Modules

| Module | One job | State |
|---|---|---|
| `model` | The aircraft data types, in SI units and degrees | Built |
| `settings` | The user's choices, in a TOML file | Built |
| `efb::message` | Write the three text messages; the only place that uses feet and knots | Built |
| `efb::destination` | Work out which addresses to send to | Built |
| `efb::sender` | Send a message to every address | Built |
| `demo` | A made-up aircraft, to test a phone without a simulator | Built |
| `feed` | Send at the chosen rates (the demo now, the engine later) | Built |
| `bin/cli` | The command line program | Built |
| `wire` | Read simulator packets without ever going past the end | Planned |
| `xplane` | Find X-Plane, ask for the aircraft and the traffic, read the replies | Planned |
| `simconnect` | Speak the SimConnect protocol over a named pipe or TCP | Planned |
| `engine` | Choose the live simulator, drop old data, publish the status | Planned |
| `ui`, `bin/window` | The Vela Air branded window | Planned |

## Decisions

### X-Plane: use its own network interface, not a plugin

X-Plane answers requests on UDP port 49000. `RPOS` gives our own aircraft, with latitude and
longitude in double precision. `RREF` gives any dataref, which we use for the traffic slots under
`sim/cockpit2/tcas/targets/`. X-Plane also announces itself by multicast, so the app can find it on
another computer. There is nothing to install in X-Plane, and nothing to rebuild for a new version.

X-Plane can already send to an EFB by itself. Reading it here gives one place to set up every
simulator, and a screen that shows what is being sent.

### MSFS: speak the SimConnect protocol directly

The usual way is to ship Microsoft's `SimConnect.dll`. We do not, for three reasons:

- It is closed source, which does not sit well in a GPL program.
- It is Windows only.
- Programs that ship it have broken when MSFS was updated.

The protocol is small: a 16-byte header and fixed-size fields, over a named pipe on the same PC or
TCP from another one. The LGPL library
[node-simconnect](https://github.com/EvenAR/node-simconnect) shows that this works, and is our
reference for the packet layout.

The cost is that Microsoft does not document the packet layout. Tests use a fake server, and each
release is checked against the real MSFS 2020 and 2024.

### One process, async input and output

[Tokio](https://tokio.rs) runs every link and the output on a few threads. The window runs on the main thread and only reads
the status. A slow window can never delay the data.

### The window: egui

[egui](https://github.com/emilk/egui) gives one program per system with no web view to ship. The
command line program is built from the same library, for a PC without a screen and for tests.

## Rules for the data

- **Wrong is worse than missing.** A value no aircraft can have is not sent. The app on the phone
  then says that the data stopped.
- **Old data is not sent.** When a simulator goes quiet for 2 seconds, sending stops. Vela Air
  removes the aircraft after 3 seconds without data.
- **Nothing latches.** Every failure is retried, and each retry path has a test.
- **Nothing from the network can crash the app.** Reads are bounds-checked, and the lints forbid
  `unwrap`, `panic` and `unsafe`.

## What we learned from fs2ff

[fs2ff](https://github.com/astenlund/fs2ff) (public domain, 2020 to 2024) is a Windows program for
MSFS. We reviewed its code and its reported issues. No code was copied.

| What fs2ff does | What we do |
|---|---|
| Ships Microsoft's DLLs. MSFS 2024 updates stopped it connecting ([#101](https://github.com/astenlund/fs2ff/issues/101)) | Speak the protocol directly |
| Reads `GPS GROUND SPEED`, which some aircraft report in the wrong unit ([#53](https://github.com/astenlund/fs2ff/issues/53)) | Read `GROUND VELOCITY` |
| Assumes our own aircraft is always object 1 | Ask the simulator with `IS USER SIM` |
| Any SimConnect error closes the connection | Log it, and stay connected |
| Filters only the exact position 0, 0, which MSFS reports in its menus ([#23](https://github.com/astenlund/fs2ff/issues/23)) | Ignore a small area around it |
| Broadcasts from one network adapter | Broadcast on every network this computer is on |
| Passes callsigns on as they are, so faulty ones reach the EFB ([#45](https://github.com/astenlund/fs2ff/issues/45)) | Send only the letters, digits and hyphens an EFB accepts |
| Shows only "connected", so a fault is hard to place ([#88](https://github.com/astenlund/fs2ff/issues/88)) | Show message rates in and out |
| Pads `XATT` to 13 fields for Garmin Pilot | Do the same |
| Finds a ForeFlight device by its own announcement | Planned, after the first release |
| No tests and no CI | Tests, coverage and CI from the first commit |

## Repository

```text
src/            the library, with one job per file (300 lines at most)
src/bin/        the programs
assets/brand/   the Vela Air logo (not GPL; see TRADEMARKS.md)
docs/           this file
tools/          checks used by pre-commit and CI
.github/        CI, security scans and the release workflow
```

### Branches and releases

- Work lands on `dev`. CI runs on every push and pull request.
- A release is a pull request from `dev` to `main`. CI refuses any other source branch, and refuses
  a version that is already released.
- Merging it builds the Windows, Linux and macOS programs, adds checksums and signed build
  provenance, creates the `v` tag, and publishes the GitHub release.

### Quality gates

These follow Vela Air and the Pyronix integration, using the Rust equivalents.

| Gate | Tool |
|---|---|
| Format and lint | `rustfmt`; `clippy` pedantic with warnings as errors |
| Tests | `cargo test` on Windows, Linux and macOS; property tests with `proptest` |
| Coverage | `cargo llvm-cov`, 100 % of library lines |
| Dependencies | `cargo-deny`: known faults, licences the GPL accepts, trusted sources; daily |
| Secrets | `gitleaks` |
| Code scanning | CodeQL |
| Licences | `reuse lint` |
| Workflows | `actionlint` and `zizmor`; actions pinned by commit |
| File size | `tools/check_module_size.py` |

## Build order

1. **Foundation** (built): output, settings, demo flight, CI and the release workflow.
2. **X-Plane link**: tested against a fake X-Plane, then the real one.
3. **MSFS link**: tested against a fake server, then MSFS 2020 and 2024.
4. **Engine**: automatic choice of simulator, and status.
5. **Window**: the branded app, with settings.
6. **Version 0.1.0**: the first release.

Later: finding phones automatically, GDL90 output for other EFB apps, a tray icon, an update check,
and code signing for Windows and macOS.
