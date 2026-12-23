# Architecture

Vela Air Companion is a small desktop program. It reads the aircraft from a flight simulator and
sends it over the local network to Vela Air, and to any other EFB app that reads the same format.

Each part below is marked **Built** or **Planned**. Change the mark in the same commit as the code.

## What it must do

| Requirement | Decision |
|---|---|
| X-Plane 11 and 12, MSFS 2020 and 2024 | One link per simulator family. The app finds the running one by itself. |
| Windows first, then Linux and macOS | One Rust code base. Each system gets a stand-alone program with nothing else to install. |
| No network setup | The phone finds the computer and connects to it. See [Connecting](#connecting). |
| Works with today's Vela Air and other EFB apps | Also send the `XGPS`, `XATT` and `XTRAFFIC` text messages those apps already read on UDP port 49002. |
| Free and open source | GPL-3.0-or-later, with no closed files in the program. The Vela Air name and logo are not licensed. |

The first release is tested on Windows. Linux is built and its automatic tests run, and it may be
tried with X-Plane 11. macOS is left out of CI and releases for now. The code keeps to what all
three support, so macOS can be built from source and added back later.

| Simulator | Checked with the real one |
|---|---|
| X-Plane 11 | Not yet. This is the version we have. |
| X-Plane 12 | Not yet. We have no licence, so support rests on the published interface. |
| MSFS 2020 | In flight on 23 December 2026 (1.40.4): position, speed, track and climb agree with the distance flown each second, and 41 other aircraft were read. A pause is not checked yet. |
| MSFS 2024 | Not yet. |

MSFS runs on Windows. The Linux and macOS programs can read it from a Windows PC over the network.

## How data flows

```text
 X-Plane 11/12 ──UDP──► xplane link ─────┐
                                         ├─► engine ─► efb output ◄─TCP 49002── Vela Air
 MSFS 2020/2024 ─pipe─► simconnect link ─┘     │                └──UDP 49002──► other apps
                 or TCP                        └─► status ─► window or command line
```

Aircraft data flows one way, and the app never controls the simulator. Apps only send back what
helps the pilot see how the connection is doing.

1. A **link** talks to one simulator and writes what it hears into a `Snapshot`, in the types in
   `model`.
2. The **engine** picks the simulator that is sending, and decides when each message goes out.
3. The **efb** output writes the messages and sends them.
4. The **status** goes to the window or the command line. They show it and hold no logic.

## Connecting

fs2ff sends datagrams at the network and hopes they arrive. It cannot tell whether anyone hears
them. Many routers slow down or drop Wi-Fi broadcasts, and a computer with a VPN or a virtual
machine can send them the wrong way.

So the phone connects to the computer, not the other way round:

1. **Find.** The companion announces itself with standard service discovery (mDNS, also called
   Bonjour) as `_vela-air-sim._tcp`. The phone lists the computers it finds by name.
2. **Connect.** The pilot taps one. The phone opens a TCP connection to port 49002 on it.
3. **Stay connected.** Both ends know when the connection drops, and the phone connects again.

Vela Air never switches to a simulator by itself, so step 2 is always the pilot's choice.

The connection carries one message a line, in the same text format as the datagrams. The first
line is `VELASIM,1,Vela Air Companion,<version>`. The number is the version of the format. A slow
phone skips to newer data and never gets a queue of old positions.

### A proxy that shows what is happening

X-Plane cannot say whether an EFB hears it. The companion sits between them, so it can. An app on
the direct connection may send these lines. All are optional, and none can control anything:

| Line | Meaning |
|---|---|
| `APP,<name>,<version>` | Which app this is |
| `PONG,<number>` | The answer to the `PING,<number>` the companion sends every second. It gives the lag. |
| `SEEN,<positions a second>,<attitudes a second>,<messages not understood>` | What has arrived |

The companion also sends `SIM,<state>,<simulator>` every second, where the state is `LIVE`, `QUIET`
or `NONE`. With the ping, it is the heartbeat: it goes on while the simulator is paused. So a pause
never looks like a lost connection, and nobody has to reconnect. It never stands in for a position,
which is only as fresh as its own last message.

The status then covers the whole path: the simulator and its version, how often it sends, how old
the last position is, and for each app its name, address, lag, skipped messages and what it says
it received. An app that sends nothing still works, with less to show.

When the easy way does not work, there is always another one:

| Problem | Way round it | State |
|---|---|---|
| Nothing: the network allows discovery | Find and connect, as above | Companion built; Vela Air built, not yet released |
| The network blocks discovery, as guest Wi-Fi often does | Scan a QR code in the companion's window, or type the address it shows, with the fixed port | Planned |
| The EFB app only listens for datagrams | Datagrams on every network, or to addresses the user gives | Built |
| The EFB app announces itself, as ForeFlight does on UDP port 63093 | Send datagrams straight to it | Planned |
| The Windows firewall blocks port 49002 | The installer adds the rule, and the window says when no phone has connected | Planned |

The simulator side sets itself up too: MSFS on the same computer needs no settings, and X-Plane is
found by its own announcement. The simplest setup is to run the companion on the simulator's
computer.

## Modules

| Module | One job | State |
|---|---|---|
| `model` | The aircraft data types, in SI units and degrees | Built |
| `settings` | The user's choices, in a TOML file | Built |
| `efb::message` | Write the three text messages; one of the two places that use feet and knots | Built |
| `efb::output` | Every way out to an app, behind one `send` | Built |
| `efb::direct` | The direct connection on TCP port 49002 | Built |
| `efb::announce` | Announce the direct connection on the local network | Built |
| `efb::destination` | Work out which addresses to send datagrams to | Built |
| `efb::sender` | Send a datagram to every address | Built |
| `efb::session` | One app's connection: messages out, lag and feedback in | Built |
| `efb::report` | Read the lines an app sends | Built |
| `efb::apps` | The list of connected apps | Built |
| `simulator` | The latest news from a simulator, and when it is too old to use | Built |
| `wire` | Read simulator packets without ever going past the end | Built |
| `xplane` | Find X-Plane, ask for the aircraft and the traffic, read the replies | Built |
| `status` | The whole connection in one picture, for the window or command line | Built |
| `demo` | A made-up aircraft, to test a phone without a simulator | Built |
| `feed` | Send the simulator, or the demo, at the chosen rates and publish the status | Built |
| `bin/cli` | The command line program | Built |
| `simconnect` | Speak the SimConnect protocol over a named pipe or TCP | Built |
| `monitor` | Turn counters into the status: rates, ages, bandwidth | Built |
| `journal` | Keep the last log messages for the screen | Built |
| `service` | The feed, the control connection and the settings they share | Built |
| `control` | Let a screen in another process show and change the companion | Built |
| `tui` | The terminal screen | Built |
| `units` | Feet, knots and miles, for the messages and the screen | Built |
| `engine` | Choose the simulator to follow when more than one is running | Built |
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

The cost is that Microsoft does not document the packet layout. Tests compare our packets with ones
captured from node-simconnect, and read replies from a fake server. Each
release is checked against the real MSFS.

### One process, async input and output

[Tokio](https://tokio.rs) runs every link and the output on a few threads. The window runs on the main thread and only reads
the status. A slow window can never delay the data.

### One companion, any number of screens

The companion is one process. Screens join it over TCP port 49003, which accepts connections from
this computer only. It sends the status as one line of JSON a second, and takes two requests: use
these settings, and stop.

- `run` is a companion with a terminal screen. When one is already running, it joins that one.
- `start` runs it in the background, and `stop` ends it. Phones stay connected while screens come
  and go.
- The desktop window will be one more screen on the same connection. It needs nothing new from the
  companion.

A setting changed on a screen is used at once and kept in the settings file. Only what it touches
starts again, so changing a rate does not disconnect a phone. A line that is not a request ends the
connection, because a web page can make a browser send to a port on its own computer.

### The window: egui

[egui](https://github.com/emilk/egui) gives one program per system with no web view to ship. The
command line program is built from the same library, for a PC without a screen and for tests.

## Rules for the data

- **Wrong is worse than missing.** A value no aircraft can have is not sent. The app on the phone
  then says that the data stopped.
- **A pause is not a flight.** MSFS goes on sending while it is paused, with the speed it had. The
  same place twice at flying speed is not fresh data, so it goes stale and the pause shows.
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
| Sends without knowing if anyone hears it, so setup is hard to get right ([#77](https://github.com/astenlund/fs2ff/issues/77), [#100](https://github.com/astenlund/fs2ff/issues/100)) | The phone finds the computer and connects to it |
| Finds a ForeFlight device by its own announcement | Do the same |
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
- Merging it builds the Windows and Linux programs, adds checksums and signed build
  provenance, creates the `v` tag, and publishes the GitHub release.

### Quality gates

These follow Vela Air and the Pyronix integration, using the Rust equivalents.

| Gate | Tool |
|---|---|
| Format and lint | `rustfmt`; `clippy` pedantic with warnings as errors |
| Tests | `cargo test` on Windows and Linux; property tests with `proptest` |
| Coverage | `cargo llvm-cov`, 99 % of library lines |
| Dependencies | `cargo-deny`: known faults, licences the GPL accepts, trusted sources; daily |
| Secrets | `gitleaks` |
| Code scanning | CodeQL |
| Licences | `reuse lint` |
| Workflows | `actionlint` and `zizmor`; actions pinned by commit |
| File size | `tools/check_module_size.py` |

## Build order

1. **Foundation** (built): direct connection, discovery, datagrams, settings, demo flight, CI and
   the release workflow.
2. **X-Plane link** (built): tested against a fake X-Plane. The real X-Plane 11 is still to check.
3. **MSFS link** (built): tested against a fake server. The real MSFS 2020 has been read in flight.
4. **Engine** (built): automatic choice of simulator.
5. **Terminal screen and background mode** (built).
6. **Window**: the branded app, with settings, the address and QR code, and the installer.
7. **Version 0.1.0**: the first release.

Later: macOS, GDL90 output for other EFB apps, a tray icon, an update check,
and code signing for Windows and macOS.
