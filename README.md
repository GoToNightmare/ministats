# MiniStats

A tiny system monitor for the macOS menu bar, written in Rust. CPU, GPU, memory, disk and
network as plain text, with per-process details one click away.

![platform](https://img.shields.io/badge/platform-macOS%2011%2B-lightgrey)
![language](https://img.shields.io/badge/language-Rust-orange)
![license](https://img.shields.io/badge/license-MIT-blue)

```text
↓1.2 MB ↑ 30 KB  SSD 71%  RAM 61%  GPU  3%  CPU 12%
```

## Features

- **Five menu bar items**: network, disk, memory, GPU and CPU, each a few characters of text.
- **Per-process popups**: click an item to see the 20 processes using the most of it, with
  the rest added up on a last line.
- **Per-core CPU load**: the CPU popup draws a bar for every core, grouped by kind of core.
- **CPU and GPU temperature**: shown in the CPU and GPU popups, and read only while one of
  them is open.
- **Light on resources**: about 0.2% of one core and under 20 MB of memory while idle on an
  Apple silicon Mac.
- **No settings, no telemetry, no network access.**

```text
CPU by process (100% = one core)

Temperature  54 °C average, 61 °C hottest

Performance cores
 5 [#########...........]  45%
 6 [####................]  22%
 7 [##..................]   9%
 8 [#...................]   4%

Efficiency cores
 1 [###.................]  15%
 2 [##..................]  11%
 3 [#...................]   6%
 4 [#...................]   3%

  38.2%  WindowServer
  12.5%  Safari
   4.1%  Finder
```

## Why it is light

- The menu bar refreshes every 5 seconds, and an item is redrawn only when its text changed.
- A popup's contents are collected only while that popup is open.
- While the screen is locked, the display is asleep or the Mac is sleeping, no timer runs at
  all.

## Requirements

- macOS 11 or later. Developed and tested on Apple silicon with macOS 27; other versions are
  untested.
- A [Rust toolchain](https://www.rust-lang.org/tools/install) to build it.

## Install

```sh
git clone https://github.com/GoToNightmare/ministats.git
cd ministats
./build.sh
open target/MiniStats.app
```

To keep it, copy `target/MiniStats.app` to `/Applications`. To start it at login, add it under
System Settings → General → Login Items.

The build is signed locally (ad hoc), which is enough to run it on the Mac that built it.

## Usage

Click any item to open its popup. Quit from the bottom of any popup.

```sh
target/release/ministats --once          # print one reading and exit
target/release/ministats --list cpu      # print a popup's contents: cpu, gpu, memory, disk, network
target/release/ministats --print         # run the menu bar and log every refresh and popup event
```

`MINISTATS_INTERVAL` sets the seconds between refreshes (default 5):

```sh
open --env MINISTATS_INTERVAL=2 target/MiniStats.app
```

## What the numbers mean

| Item | Menu bar | Popup |
| --- | --- | --- |
| CPU | Share of all cores that was busy | Temperature; a bar per core; processes in percent of one core |
| GPU | Utilisation reported by the graphics driver | Temperature; each process's share of GPU time |
| RAM | App memory + wired + compressed, as in Activity Monitor | What the memory in use is made of, and how much is free; memory per process |
| SSD | Used share of the startup disk | Bytes read and written per second |
| Network | Bytes per second over Wi-Fi and Ethernet | Bytes per second per process |

The memory in use is always more than the listed processes add up to. The memory popup shows
where the rest is: in the processes that are not listed, in the system itself, and in memory
that apps have freed but macOS has not taken back yet.

A temperature is two figures: the average of all the sensors the CPU or the GPU has, and the
hottest one of them.

## Limitations

- macOS only.
- The disk popup lists only your own processes: macOS does not let an app read the disk
  activity of system processes.
- On a MacBook with a notch, macOS silently hides the leftmost menu bar items when the menu
  bar is full. The items are ordered with that in mind: network goes first, and CPU and
  memory, on the right, go last. `--print` reports whether each item is visible.
- Temperatures are found by the way Apple's own chips name their sensors, and were checked
  on a single Apple silicon Mac. On a Mac that names them differently, the line is left out
  or covers only some of the sensors.
- There is no settings window. The refresh interval is the only option.

## How it works

The menu bar readings come straight from the system: Mach host statistics for CPU and memory,
the IOKit registry for the GPU, `statfs` for disk space and the kernel's interface list for
network traffic. The popups also run `ps`, `top` and `nettop`, which may read every process,
and ask the System Management Controller, the chip that watches the Mac's sensors, for the
temperatures.

```
src/
  main.rs       command line
  metrics/      what is measured: one file per section, no knowledge of how it is shown
  view/         how it is shown
    sections/   the text of each section, one file per section
    menu_bar/   the menu bar items, popups, and pausing while locked or asleep
    cli.rs      the terminal commands
  ffi/          bindings to macOS (Mach, IOKit, the sensor chip, CoreFoundation, Grand Central
                Dispatch)
```

## Development

```sh
cargo test      # unit tests
cargo clippy    # lints
cargo fmt       # formatting
```

## Acknowledgements

Inspired by [Stats](https://github.com/exelban/stats), whose definitions of memory and disk
usage MiniStats follows.

## License

[MIT](LICENSE)
