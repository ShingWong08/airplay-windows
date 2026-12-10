<div align="center">

<img src="docs/images/readme/icon.svg" alt="airplay-windows icon" width="160">

# airplay-windows

An AirPlay **Screen Mirroring** receiver for Windows, written in Rust. Pick this PC in the
iPad's Control Center and the iPad's screen appears in a window. One exe, no Bonjour,
iTunes or FFmpeg to install, and the picture is decoded on the GPU from start to finish.

[![Release](https://img.shields.io/github/v/release/ShingWong08/airplay-windows?include_prereleases&sort=semver)](https://github.com/ShingWong08/airplay-windows/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![Windows 10/11 x64](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D4)
![Tested on iPadOS 26](https://img.shields.io/badge/tested%20on-iPadOS%2026-555555)

[Usage](#usage) · [Settings](#settings) · [Build from source](#build-from-source) · [Design notes](SKILLS.md)

</div>

## Features

- **Nothing to install.** Bonjour goes through the DNS-SD service built into Windows, so
  the iPad finds the PC without Apple's Bonjour or iTunes.
- **GPU from decode to screen.** Media Foundation decodes H.264 on Direct3D 11, a video
  processor scales the frame straight into the window's swap chain, and the picture never
  goes through CPU memory.
- **Decoding never waits for the screen.** Frames are decoded on one thread and drawn on
  another, so a 60 Hz panel cannot slow the iPad's stream down.
- **A small frame buffer against Wi-Fi bursts.** Up to 3 frames wait and are drawn in
  order, so two frames arriving together do not cost one of them.
- **Keyboard menu in the console.** Live frame rate, bitrate, decode time and round trip
  for the iPad, plus this PC's GPUs, screens and decoders.
- **Settings that apply without a restart.** Display size, frame rate cap, GPU, scaling,
  buffer, full screen and always-on-top, saved to `settings.ini` as you change them.
- **Borderless full screen.** F11 or a double-click; Esc leaves.
- **Logs that explain every end.** One file per run with every request, a statistics line
  per second, and why each mirror and the program ended, crashes included.
- **Drops are found, quiet connections are kept.** TCP keepalive notices a vanished iPad in
  about 20 seconds; a silent but present iPad is never cut off.

## Requirements

| Requirement | Why |
|---|---|
| Windows 10 or 11, x64 | Media Foundation, Direct3D 11 and the built-in DNS-SD API. Tested on Windows 11 IoT Enterprise LTSC 2024. |
| A GPU with Direct3D 11 H.264 decoding | Decoding and drawing stay on the GPU. Pictures beyond the hardware limit fall back to the CPU, at about 20 fps. |
| The iPad and the PC on the same network, set to **Private** in Windows | The iPad finds the receiver by multicast DNS, which Windows blocks on public networks. |
| Firewall access for **Private networks** | The iPad connects to TCP 7000 and to the ports the receiver opens for each mirror. |

> [!NOTE]
> There is no [release](https://github.com/ShingWong08/airplay-windows/releases) yet: build
> the exe from source (below). It ends up in `target\release\airplay-windows.exe`.

## Usage

1. Run `target\release\airplay-windows.exe`. On the first run Windows Firewall asks about
   the program: allow it on **Private networks**.
2. On the iPad, open **Control Center → Screen Mirroring** and pick the name on the home
   page's status line. By default that is the PC's Windows name.
3. The iPad's screen appears in a window. **F11** or a double-click switches full screen;
   **Esc** leaves it.
4. Closing the mirror window ends only this mirror: the receiver keeps waiting for the
   iPad. To quit, choose **Quit** on the home page, press **Ctrl+C**, or close the console.

**If the iPad does not list the PC**

- The network must be **Private** in Windows, and the firewall must allow the program.
- The **System** page lists every IPv4 address of the PC; one of them must be on the
  iPad's network (a VPN adds another).
- At start the log says `Advertised …_airplay._tcp.local` and `Advertised …_raop._tcp.local`.
  Without them the Bonjour registration failed, and the log says why.
- If another AirPlay program holds TCP 7000, the receiver stops at start with that error.

> [!WARNING]
> There is no sound. The iPad sends audio while mirroring (AAC-ELD), but Windows has no
> decoder for it and this receiver does not play it, so neither the iPad nor the PC makes a
> sound.

### The console menu

| Key | Does |
|---|---|
| ↑ ↓ Home End PgUp PgDn | Select |
| Enter or Space | Open, choose, tick |
| ← → | Switch a setting's value in place; elsewhere ← goes back |
| Esc | Back to the home page (Backspace too). On the home page it first moves to **Quit**; a second Esc quits. |

| Page | Shows |
|---|---|
| Home | What the receiver is doing, one row per page, and the latest five log lines |
| iPad | Name, model, iPadOS and AirPlay versions, address. While mirroring: picture size, codec, frames received / shown / encoded per second, bitrate, decode time, network round trip |
| System | PC name, addresses, Windows, processor, memory, each GPU with its hardware decode formats, each screen with its refresh rate, whether H.264 / HEVC / AV1 decoders are installed, where the log and settings files are |
| Settings | See below |
| Log | Every message of this run; while the last line is selected it follows new ones |

When input or output is redirected (`airplay-windows.exe > out.txt`), there is no menu and
log lines are printed one by one.

## Settings

Every change on the **Settings** page is saved at once to `settings.ini` next to the exe.
You can also edit the file and restart. A line the receiver cannot read is reported in the
log, and that setting keeps its default.

| Setting | `settings.ini` | Values | Default | Applies |
|---|---|---|---|---|
| Receiver name | `name` | Any text up to 63 bytes, no `.`; empty uses the PC name | empty | After a restart |
| Display size | `size` | `screen`, or `WIDTHxHEIGHT` from 320 to 8192 | `screen` | Next iPad connection |
| Max frame rate | `maxFps` | `30`, `60`, `120` | `120` | Next iPad connection |
| GPU | `gpu` | A GPU's full name as Windows reports it; empty lets Windows choose | empty | Next mirror |
| Scaling quality | `quality` | `fast`, `best` | `fast` | Next mirror |
| Frame buffer | `buffer` | `1`, `2`, `3` frames | `2` | Next mirror |
| Scaling mode | `scaling` | `fit` (black bars), `fill` (crop), `stretch` | `fit` | Next mirror |
| Start full screen | `fullScreen` | `on`, `off` | `off` | Next mirror |
| Always on top | `onTop` | `on`, `off` | `off` | Next mirror |

```ini
name =
size = screen
maxFps = 120
gpu =
quality = fast
buffer = 2
scaling = fit
fullScreen = off
onTop = off
```

**What the receiver cannot set**

- **Bitrate.** The iPad picks it; AirPlay mirroring has no field for the receiver to ask
  for one. A larger display size and frame rate raise it indirectly. Measured: up to about
  12 Mbit/s.
- **More than 60 fps.** The receiver offers 120, but iPadOS 26.6.2 reports
  `encoderCurrentFPS: 60` in the stream. Treat 60 as the ceiling.
- **HEVC.** The protocol allows it, but Windows needs the HEVC Video Extensions for a
  decoder. The LTSC test machine has none, so it is untested and not offered.
- **AV1.** AirPlay mirroring does not use it.

### Frame buffer

Wi-Fi often delivers two frames within one screen refresh. Frames wait in order and each
refresh draws one; when the buffer is full, the oldest frame is dropped so the picture
never falls behind. With 60 fps of 1920×880 arriving in pairs:

| Frame buffer | Shown per second (average) | Delay |
|---|---|---|
| 1 frame | 43 | Lowest |
| 2 frames (default) | 54 | Up to two frames |
| 3 frames | 57 | Up to three frames |

Intel UHD 630 and GTX 1650 Ti gave the same numbers.

## Logs

Each run writes `logs\<start time>.log` next to the exe, for example
`target\release\logs\2026-12-09_04-18-01.log`. It holds the system facts and settings read
at start, every request and reply (keys appear only as their length), one statistics line
per second while mirroring, and how the program ended. When a mirror drops, the newest log
is the place to look.

```text
Received 60 fps, shown 54 fps, 7.3 Mbit/s, decode average 0.2 ms, slowest 0.3 ms, longest wait 17 ms, other packets 0
```

Every mirror ends with a line saying why:

| Log line | Means | Level |
|---|---|---|
| `Mirroring ended (iPad asked to stop)` | The iPad sent TEARDOWN | Info |
| `Mirroring ended (mirror window closed)` | Someone closed the window | Info |
| `Mirroring ended (control connection ended)` | The iPad's control connection closed | Info |
| `Mirroring lost (iPad closed the video stream)` | The stream ended with no stop asked for | Warning |
| `Mirroring lost (iPad reset the connection)` | The connection was reset | Warning |
| `Mirroring lost (connection lost: …)` | Keepalive found the iPad gone, or Windows gave up | Warning |
| `Mirroring failed: …` | Decoding failed or a packet was malformed (often a wrong key) | Error |

A WSA 10053 error right after TEARDOWN is not a drop: the receiver closes the video
connection itself when the iPad asks to stop.

## Build from source

Rust stable on the `x86_64-pc-windows-gnu` toolchain. No Visual Studio and no C compiler
are needed, and every dependency is pure Rust.

```powershell
git clone https://github.com/ShingWong08/airplay-windows.git
cd airplay-windows
$env:Path += ";$env:USERPROFILE\.cargo\bin"
cargo build --release
```

| Command | Does |
|---|---|
| `cargo build --release` | Builds `target\release\airplay-windows.exe` |
| `cargo test --workspace` | Runs the 45 unit tests, FairPlay's reference vectors included |
| `cargo clippy --workspace --all-targets` | Lints |
| `cargo fmt --all` | Formats |
| `cd tools\mirrortest; cargo build --release` | Builds the test tool, which plays an MP4 through the real mirror path as if an iPad sent it ([details](SKILLS.md#test-tool-mirrortest)) |

`.\start.ps1` runs the same commands from a menu (run, build, test, clippy, fmt, mirrortest,
and doctor to check the setup) and finds cargo in `.cargo\bin` without the PATH line. Its
commands, options and colours are the `$Settings` block at the top of the file.

The `windows` crate stays at 0.59, and `Cargo.lock` keeps `windows-result` 0.3.0 and
`windows-strings` 0.3.0: later releases link through raw-dylib, which on the GNU toolchain
needs MinGW's assembler. For the same reason, no dependency may pull in `windows-link`
(`cargo tree -i windows-link` must print nothing).

Stop the receiver before rebuilding: Windows locks a running exe.

`Cleanup.ps1` deletes everything a build or an editor left behind: both `target` folders
(over 1 GB after a few builds, the exe and its logs included) and leftovers such as
`*.rs.bk`, `*.orig` and `Thumbs.db`. On its own it opens a tick list; `-DryRun` lists what
it would delete, and `-Yes` deletes without asking.

```powershell
.\Cleanup.ps1 -DryRun
.\Cleanup.ps1 -Yes
```

If Windows refuses to run scripts (for example in a downloaded ZIP), use
`powershell -ExecutionPolicy Bypass -File .\Cleanup.ps1` (or `.\start.ps1`).

## How it works

The receiver presents itself as an Apple TV 3. The iPad exchanges keys through FairPlay
and sends AES-encrypted H.264.

| Part | Where | What it does |
|---|---|---|
| Discovery | `src/bonjour.rs` | Advertises `_airplay._tcp` and `_raop._tcp` through Windows' DNS-SD; Windows withdraws them when the program ends |
| Control connection | `src/rtsp/` | RTSP on TCP 7000: `/info`, pair-verify, FairPlay setup, `SETUP`, `TEARDOWN`, TCP keepalive |
| FairPlay | `fairplay/` | Turns the 72-byte `ekey` into the stream key |
| Video stream | `src/mirror/` | Reads packets, decrypts in place, rewrites NAL lengths as start codes, counts statistics |
| Decode and draw | `src/video/` | Picks the GPU, H.264 decoder, video processor, scaling modes, presenter thread and flip-model swap chain |
| Window | `src/window.rs` | Shown only while mirroring; borderless full screen; closing it ends the mirror |
| Menu | `src/console/` | One thread owns the console and redraws on events; nothing polls |
| Settings, identity, log | `src/settings.rs`, `src/receiver.rs`, `src/log.rs` | `settings.ini`, a device ID that stays the same across runs, and the log file |

[SKILLS.md](SKILLS.md) has the protocol details, every design decision and the measurements
behind them.

## Support

Found a bug or a drop you cannot explain? Open an
[issue](https://github.com/ShingWong08/airplay-windows/issues) and attach the newest file
from `logs\`.

<a href="https://star-history.com/#ShingWong08/airplay-windows&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=ShingWong08/airplay-windows&type=Date&theme=dark">
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=ShingWong08/airplay-windows&type=Date">
    <img alt="Star history" src="https://api.star-history.com/svg?repos=ShingWong08/airplay-windows&type=Date">
  </picture>
</a>

## License

[MIT](LICENSE), except `fairplay/`, which is copied from the
[shairplay](https://github.com/metaneutrons/shairplay-rust) crate 0.13.0 and stays under
LGPL-3.0-or-later; it derives from the GPL-3.0 playfair library (see
[fairplay/PROVENANCE.md](fairplay/PROVENANCE.md)). Distributing the exe means meeting the
LGPL's terms for that part.

AirPlay, iPad and iPadOS are trademarks of Apple Inc. This project is not affiliated with or
endorsed by Apple.
