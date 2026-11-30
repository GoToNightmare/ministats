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
- **Where the memory is**: the memory popup accounts for all of the installed memory, and
  for what macOS has compressed or moved to disk.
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
| RAM | App memory + wired + compressed, as in Activity Monitor | Memory pressure; where the installed memory is; what the processes add up to; memory per process |
| SSD | Used share of the startup disk | Bytes read and written per second |
| Network | Bytes per second over Wi-Fi and Ethernet | Bytes per second per process |

A temperature is two figures: the average of all the sensors the CPU or the GPU has, and the
hottest one of them.

### The memory popup

```text
Memory by process · 16 GB installed

Memory pressure             Normal

In use                     11.2 GB
  App memory                6.1 GB
  Wired (system)            2.3 GB
  Compressed                2.8 GB
Available                   4.5 GB
  Free                      0.9 GB
  Cached files              3.6 GB
Not usable by macOS         0.3 GB

Processes at full size     15.4 GB
  Compressed or swapped     8.2 GB
    takes in memory         2.8 GB
    takes on disk (swap)    1.9 GB

 2.1 GB  Safari
 1.4 GB  WindowServer
```

The same popup on a Mac with 48 GB of memory, with every line explained in a sentence:

![The memory popup, with an arrow from a short explanation to each of its lines](docs/memory-popup-explained.png)

In more detail, **Memory pressure** is macOS's own verdict on whether it is short of memory:
Normal, Warning or Critical, the green, yellow and red of Activity Monitor's graph.

The next group is where the installed memory is. Its three unindented lines add up to what
is installed, and the indented lines under a line add up to it.

| Line | What it is |
| --- | --- |
| In use | What the menu bar's percentage is a share of |
| App memory | Memory that apps hold and that sits in memory as it is |
| Wired (system) | Memory the system holds and can neither move nor compress |
| Compressed | The space taken by the memory that macOS has compressed |
| Available | What an app can still get without anything being compressed |
| Free | Memory nothing is using |
| Cached files | Files kept in memory in case they are needed again, and given up as soon as anything else needs the memory |
| Not usable by macOS | Installed memory that macOS does not manage |

The last group is about the list of processes below it. A process is listed at its full
size, as in Activity Monitor's Memory column: the part of its memory that macOS has
compressed, or moved to the swap files on disk, counts as if it were still in memory as it
was. That is why the processes together can hold more memory than the Mac has.

| Line | What it is |
| --- | --- |
| Processes at full size | Every process's memory added together |
| Compressed or swapped | The part of that which is not in memory as it was |
| takes in memory | The room that part really takes in memory: the Compressed line again |
| takes on disk (swap) | The room it takes in the swap files |

The lines about processes are less exact than the others: they are measured a moment
earlier, and `top` rounds a process of many gigabytes to a whole gigabyte. The two "takes"
lines are counted for the Mac as a whole, not added up over the processes, so they show
roughly how much room the compressed or swapped part takes rather than fitting it exactly.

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
