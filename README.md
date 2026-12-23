# Vela Air Companion

[![CI](https://github.com/DigitalisCloudServices/VelaAir-Companion/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/DigitalisCloudServices/VelaAir-Companion/actions/workflows/ci.yml)

A free desktop app that connects your flight simulator to Vela Air on your phone or tablet. It is
being written for X-Plane 11 and 12 and Microsoft Flight Simulator 2020 and 2024. The first release
will be for Windows, with a Linux build. macOS comes later, and can be built from source meanwhile.

> **Early development.** There is no release yet. The link to Microsoft Flight Simulator works with
> the real MSFS 2020. The link to X-Plane is built, but has not been tried with the real simulator.

**For simulation only.** Never use simulator data for real navigation.

## Try the demo flight

You need [Rust](https://rustup.rs).

1. Put the computer and the phone on the same Wi-Fi network.
2. In Vela Air, open the flight simulator link, choose X-Plane and connect.
3. Run `cargo run -- demo`. Allow it through the firewall if you are asked.

An aircraft circles west of Oxford until you press Ctrl+C. If nothing appears, send straight to the
phone with its own address: `cargo run -- demo --send-to 192.168.1.20`.

## Use Microsoft Flight Simulator

Run `cargo run -- run` on the same computer. There is nothing to set up in the simulator, and it does
not matter which you start first.

To read it from another computer, the simulator's `SimConnect.xml` must have an IPv4 entry with the
scope `global`. Then give its address: `cargo run -- run --msfs 192.168.1.5:500`.

## Use X-Plane

1. Start X-Plane. In version 12, open **Settings > Network** and choose **Accept incoming
   connections**. If X-Plane already sends to an EFB from that page, turn that off.
2. Run `cargo run -- run` on the same computer.

X-Plane on another computer is found by itself on most networks. If it is not, give its address:
`cargo run -- run --xplane 192.168.1.5:49000`.

## The screen

The program shows the simulator, your aircraft, each connected app with its lag and data rate, the
traffic around you, and the addresses an app can use to connect. The settings at the bottom left can
be changed while it runs: `↑` and `↓` choose one, `←` and `→` change it, and `Enter` edits the
addresses. They are kept for next time. `q` closes it.

`--plain` prints a line every five seconds instead.

### In the background

| Command | What it does |
|---|---|
| `cargo run -- start` | Starts it in the background, so you can close the terminal |
| `cargo run -- run` | Shows the one in the background. `q` closes only the screen. |
| `cargo run -- stop` | Stops it |

## Other apps

Other EFB apps that read simulator data on UDP port 49002 should work too.

The program also announces itself on the local network and accepts direct connections on TCP port
49002. The next Vela Air version uses that; see
[Connecting](docs/ARCHITECTURE.md#connecting).

## How it works

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Contributing

Work lands on the `dev` branch. [AGENTS.md](AGENTS.md) has the rules for people and coding agents.

## Licence

The code is free software under the [GNU General Public License, version 3 or later](LICENSE). You
may use, change and share it, and sell copies, as long as you pass on the source under the same
licence.

The licence does not cover the Vela Air name and logo. See [TRADEMARKS.md](TRADEMARKS.md) before you
publish a changed version.

Not affiliated with Laminar Research, Microsoft or Asobo Studio.
