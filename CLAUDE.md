# airplay-windows

AirPlay screen-mirroring receiver for Windows, in Rust. Video only (H.264, GPU decode); audio is
accepted but not played. README.md is the user introduction; SKILLS.md has the protocol,
every design decision and the measurements.

## Build

- Toolchain: Rust stable, host `x86_64-pc-windows-gnu`, installed without PATH changes:
  `$env:Path += ";$env:USERPROFILE\.cargo\bin"` first. No Visual Studio, so no C compiler: keep
  every dependency pure Rust.
- `windows` stays at 0.59 and Cargo.lock keeps `windows-result` 0.3.0 / `windows-strings` 0.3.0.
  Newer ones link via raw-dylib, which on GNU needs MinGW's `as.exe` (the bundled `dlltool` fails).
  Do not add crates that pull `windows-link` (check `cargo tree`); this is also why randomness
  comes from `BCryptGenRandom` instead of `getrandom`.
- `cargo build --release`, `cargo test --workspace`, `cargo clippy --workspace --all-targets`,
  `cargo fmt --all`.
- `start.ps1` runs those cargo commands from a menu (cargo found in `.cargo\bin`);
  `Cleanup.ps1` deletes both target folders (exe and logs included) and editor leftovers,
  `-DryRun` lists them, `-Yes` skips the question. What each offers is its `$Settings` block.
  Keep both ASCII: Windows PowerShell 5.1 misreads a BOM-less file.
- `fairplay/` is third-party code (shairplay 0.13.0, LGPL-3.0-or-later), changed only in module
  paths, error type and `decrypt` visibility. Do not restyle it.

## Logging and diagnosis

- Report through `detail!` (file only), `info!`, `warning!` and `error!` from `src/log.rs`, never
  `println!`/`eprintln!`: only the console thread writes to the console, because a console text
  selection blocks every writer, and a blocked connection thread drops the iPad. `log` keeps the
  last 500 lines for the menu and prints itself only before `console::start`.
- Each run writes `logs\<start time>.log` next to the exe (`target\release\logs\`). When the
  user reports a drop or crash, read the newest one first: it has every request and reply, a
  statistics line per second while mirroring, and how the program ended.
- Never log key material; `describeBody` prints binary plist data as its length only.

## Design notes

- lib + bin: `src/main.rs` only starts the parts in order; everything else is in the lib so the
  harness (`tools/mirrortest`, its own workspace with a path dependency on this one) runs the
  real code.
  `mirrortest <mp4> <mode> [setting=value ...]` writes its own settings.ini first.
- One small file per job; a folder per area (`rtsp/`, `mirror/`, `video/`, `system/`,
  `console/`, `console/pages/`). Keep new code in that shape rather than growing a file.
- The console thread owns the screen: alternate screen buffer, redrawn on `console::Event`
  (a key from the input thread, or `console::changed()` after a log line, statistics or
  system facts). Nothing polls. Pages rebuild their rows from shared state on every frame.
- Settings live in `settings.ini` next to the exe (`settings::current()`); each is read where
  it is used, so a change applies at the next connection or mirror without restarting.
- GPU "auto" is DXGI adapter 0, which on this laptop is the Intel UHD 630, not the GTX 1650 Ti.
  Both gave the same shown fps at 1920×880.
- Decoding never waits for the screen: `video/` decodes on the mirror thread and draws on a
  presenter thread paced by the swap chain's frame-latency waitable object. Drawing on the
  decode thread locked the whole stream to the 60 Hz panel (measured), and a slower receiver
  makes iOS's stream fall behind.
- Up to `settings.buffer` (1–3, default 2) decoded frames wait and are drawn in order with
  Present interval 1. With 60 fps arriving in pairs (`mirrortest <mp4> pairs`) the screen drew
  about 43 / 54 / 57 fps for buffer 1 / 2 / 3, on either GPU.
- Every requested stop goes through `mirror::Connection::stop(reason)`. The read that the stop
  breaks (EOF or WSA 10053, depending on timing) is then logged as that end, at info level. A
  lost connection is a warning; only decode or stream faults are errors.
- No read timeouts on RTSP connections: iOS keeps its event connection silent while mirroring.
  TCP keepalive (`rtsp::keepAlive`) finds a vanished iPad instead.
- `/info` offers `settings.maxFps` (default 120; refreshRate is its inverse). iPadOS 26.6.2
  still encodes at 60: the type-5 packet in the stream reports `encoderCurrentFPS: 60`. Treat
  60 as the ceiling.
- H.264 only. HEVC mirroring needs Windows' HEVC decoder MFT, which this LTSC install lacks, so
  it cannot be tested here; AirPlay mirroring has no AV1, and the iPad chooses the bitrate.

## Code style
- Rust one-line forms (`if` as a value, iterator chains): allow
- Functions and variables are camelCase (`#![allow(non_snake_case)]` in lib.rs and main.rs), per the
  user's style; types PascalCase, constants UPPER_SNAKE.
- Every function has the user's docstring format in `///` comments; errors go under `Errors:`.
- Everything is English: user-facing messages, log lines, settings.ini comments, docs, comments
  and docstrings. `console/text.rs` still measures East Asian wide characters as two columns,
  since an iPad's name can be Chinese, and wraps details at spaces.
