# airplay-windows: everything to know

This file keeps all of the project's knowledge in one place: usage, settings, AirPlay protocol
details, every design decision and its reason, measurements, build constraints, how to test,
known limits, and answers to questions already asked. README.md is the introduction for users
and CLAUDE.md holds the rules for Claude; this file covers both, plus the protocol and the
measurements.

Last updated: 2026-12-09, version 0.2.0.

---

## 1. What this is

An AirPlay **Screen Mirroring** receiver for Windows, written in Rust. Pick the PC's name in the
iPad's Control Center and the iPad's screen appears in a window on the PC.

- Video only, no sound.
- One exe; no Bonjour, iTunes or FFmpeg to install.
- The picture is decoded in GPU hardware (Media Foundation + Direct3D 11) and stays in GPU
  memory until it is on screen.

Written and tested for this setup:

| Item | Spec |
|---|---|
| iPad | M5 iPad Pro (`iPad17,4`), iPadOS 26.6.2 (build 23G90), AirPlay `sourceVersion` 960.13.1 |
| PC | Laptop, Intel Core i5-9300H, 8 threads, 7.8 GB memory |
| Windows | Windows 11 IoT Enterprise LTSC 2024 24H2 (build 26100) |
| GPUs | Intel UHD Graphics 630 (DXGI adapter 0, i.e. "Auto"), NVIDIA GeForce GTX 1650 Ti |
| Screen | 1920 × 1080 |
| Toolchain | Rust stable, `x86_64-pc-windows-gnu`, no Visual Studio, no C compiler |

---

## 2. Usage

1. Run `target\release\airplay-windows.exe`. On the first run Windows Firewall asks: allow it
   on **Private networks**.
2. Put the iPad and the PC on the same network, and set that network to **Private** in Windows.
   The **System** page lists every IPv4 address of the PC; one of them should be on the iPad's
   subnet (a VPN adds another address).
3. iPad: Control Center → Screen Mirroring → pick the name on the home page's status line (by
   default the Windows PC name).
4. The picture appears in the window.
5. Closing the mirror window ends only this mirror; the program keeps waiting for the iPad. To
   quit: choose **Quit** on the home page, press Ctrl+C, or close the console.

### Mirror window keys

| Action | Does |
|---|---|
| F11 or double-click | Toggle full screen (a borderless window, not exclusive full screen) |
| Esc | Leave full screen |
| Close the window | End this mirror; the log says "Mirroring ended (mirror window closed)" |

### Console menu

The same layout as the user's own PowerShell tool (mcp.ps1):

- the title in cyan;
- the selected row starts with `>`, black on grey; other rows are indented two spaces;
- lines that are too long are cut with `...`;
- the selected row's details in dark grey under the list (at most 4 lines, wrapped at spaces);
- the last line lists the keys; when the list does not fit it adds "line n / N".

| Key | Does |
|---|---|
| ↑ ↓ Home End PgUp PgDn | Select |
| Enter or Space | Open, choose, tick |
| ← → | On the Settings page, switch a value in place; elsewhere ← goes back |
| Esc | Back to the home page (Backspace too); on the home page it first jumps to **Quit**, and a second press quits |

Pages:

| Page | Content |
|---|---|
| Home | Status line (while waiting, it says how to pick the PC on the iPad), five rows (iPad, System, Settings, Log, Quit), the latest five log lines |
| iPad | Name, model, system (iPadOS when the model starts with iPad), AirPlay version, address, state; while mirroring also picture, codec, frame rate (received / shown / iPad encoder), bitrate, decode time, network round trip |
| System | PC name, network addresses, Windows, processor, memory, each GPU (video memory, hardware decode formats), each screen (resolution, Hz), whether H.264 / HEVC / AV1 decoders are installed, log file, settings file |
| Settings | See section 3 |
| Log | Every log line of this run (the "detail" level goes to the file only); while the last line is selected it follows new lines |

When input or output is redirected (e.g. `airplay-windows.exe > out.txt`) there is no menu and
log lines are printed one by one.

---

## 3. Settings

Every change on the Settings page is written at once to `settings.ini` next to the exe (e.g.
`target\release\settings.ini`). The file can also be edited by hand, then the program
restarted. A missing file is written with the defaults; a line that cannot be read logs a
warning and that setting keeps its default.

| On the Settings page | ini key | Values | Default | Applies |
|---|---|---|---|---|
| Receiver name | `name` | Any text, at most 63 bytes, no "."; empty uses the PC name | empty | After a restart |
| Display size | `size` | `screen`, or `WIDTHxHEIGHT` (`×` and `*` also accepted), 320 to 8192 each | `screen` | Next iPad connection |
| Max frame rate | `maxFps` | `30`, `60`, `120` | `120` | Next iPad connection |
| GPU | `gpu` | The GPU's full name as Windows reports it; empty lets Windows choose | empty | Next mirror |
| Scaling quality | `quality` | `fast` (speed first), `best` (quality first) | `fast` | Next mirror |
| Frame buffer | `buffer` | `1`, `2`, `3` (frames) | `2` | Next mirror |
| Scaling mode | `scaling` | `fit` (keep aspect ratio, black bars), `fill` (fill, crop the rest), `stretch` | `fit` | Next mirror |
| Start full screen | `fullScreen` | `on`, `off` (also `true`, `false`) | `off` | Next mirror |
| Always on top | `onTop` | `on`, `off` | `off` | Next mirror |

The last row of the Settings page, "Restore defaults", sets everything back. Display size's
"Custom..." takes any size.

The default `settings.ini`:

```ini
# AirPlay Screen Mirroring receiver settings. Change them on the program's Settings page, or edit this file and restart the program.
# name: the name in the iPad's list; empty uses the PC name.
name =
# size: the display size told to the iPad. screen follows this PC's screen, or write e.g. 1920x1080.
size = screen
# maxFps: 30, 60 or 120.
maxFps = 120
# gpu: the GPU that decodes and draws, by name; empty lets Windows choose.
gpu =
# quality: scaling quality, fast (speed first) or best (quality first).
quality = fast
# buffer: frame buffer, 1, 2 or 3 frames.
buffer = 2
# scaling: fit (keep aspect ratio), fill (crop to fill) or stretch.
scaling = fit
# fullScreen: go full screen when mirroring starts; onTop: keep the mirror window on top. on or off.
fullScreen = off
onTop = off
```

What each setting really does:

- **Display size**: written into `/info`'s `displays`. The iPad encodes within this size at its
  own aspect ratio, e.g. at 1920×1080 the iPad sends 1440×1080 (4:3) or 1920×1080. Larger is
  sharper but needs more bandwidth and decode time.
- **Max frame rate**: written into `/info`'s `maxFPS` and `refreshRate` (= 1 / maxFps in
  seconds, as an Apple TV writes it). iPadOS 26.6.2 still sends 60 when offered 120.
- **GPU**: finds the DXGI adapter by name; if it is not found, logs a warning and uses the
  Windows default. Decoding and drawing use the same GPU.
- **Scaling quality**: the video processor's `D3D11_VIDEO_USAGE_OPTIMAL_SPEED` or
  `OPTIMAL_QUALITY`; the effect depends on the driver. The iPad's encoding quality is not
  affected.
- **Frame buffer**: see the table in section 4.
- **Scaling mode**: sets the video processor's source and target rectangles
  (`video/placement.rs`).
- **Full screen, always on top**: applied to the window by the main thread when mirroring starts.

---

## 4. Codec, bitrate, frame rate: what can and cannot be done

### Why still H.264 only

| Question | Answer |
|---|---|
| Can it use AV1? | No. iPad screen mirroring never sends AV1, and asking for it does nothing. (This PC has an AV1 decoder, which the System page shows, but it is of no use.) |
| Can it use HEVC? | The protocol can (earlier research: turn on feature bit 42 and change the codec settings to hvc1), but Windows needs the "HEVC Video Extensions" for an HEVC decoder (MFT). This PC's LTSC install has none; both GPUs could decode HEVC in hardware, but without a decoder it cannot be tested, so it is not done. The System page's HEVC row says so. |
| Can the bitrate be set? | No. The iPad decides it; AirPlay mirroring has no field for the receiver to set a bitrate. Display size and max frame rate affect it indirectly. Measured: the iPad sends up to about 12 Mbit/s. |
| Can the picture quality be set? | The iPad decides its encoding quality. "Scaling quality" only affects how the PC scales the picture to the window. |
| Can it do 120 fps? | No. `/info` already tells the iPad it may send 120, but iPadOS 26.6.2 writes `encoderCurrentFPS: 60` in the stream's statistics packet. 60 is the iPadOS mirroring limit and the receiver cannot change it; whether the iPad's own screen drops to 60 Hz while mirroring is also up to iPadOS. |

Measured iPad stream: H.264 High profile, level 4.2; 1440×1080 or 1920×1080; up to about
12 Mbit/s; 60 fps, far fewer while the picture is still.

### Frame buffer and skipped frames

The PC draws decoded frames in order, one per screen refresh (Present interval 1). Wi-Fi often
delivers two frames within one refresh, so a few frames may wait; when the queue is full, a new
frame drops the oldest one, so the picture never falls further behind.

Test tool sending 60 fps of 1920×880, frames arriving in pairs (`mirrortest <mp4> pairs`):

| Frame buffer | Shown per second (average) | Lowest | Delay |
|---|---|---|---|
| 1 frame | 43 | 36–37 | Lowest |
| 2 frames (default) | 54 | 41–50 | Up to two frames |
| 3 frames | 57 | 53–54 | Up to three frames |

Intel UHD 630 and GTX 1650 Ti gave the same results (within 1.5 frames between runs), so the
GPU setting matters little on this PC.

Earlier only the newest frame was kept (the same as buffer 1); with a real iPad sending 60 fps
the PC sometimes drew only 36.

---

## 5. Common questions

### The log shows WSA 10053. Did the iPad drop?

No. When the iPad stops mirroring it first sends `TEARDOWN`, and the receiver then closes the
video connection (`mirror::Connection::stop`). The read in progress ends with EOF or WSA 10053
("connection aborted by software on this host"), depending on timing. 10053 is the receiver's
own close. This case is now logged as info "Mirroring ended (iPad asked to stop)", not as a red
error.

### The picture stutters inside Goodnotes

Confirmed on 2026-12-09 to be Goodnotes' own problem; mirroring itself is fine.

### The iPad cannot find the PC

- Windows must set the network to Private, and the firewall must allow this program.
- One of the System page's network addresses must be on the iPad's subnet.
- At start the log says "Advertised …_airplay._tcp.local" and "Advertised …_raop._tcp.local";
  without them the Bonjour registration failed and the log says why.
- If another AirPlay program holds TCP 7000, the program reports an error at once.

### Why a mirror ended, as the log says it

| Log line | Means | Level |
|---|---|---|
| Mirroring ended (iPad asked to stop) | The iPad sent TEARDOWN | Info |
| Mirroring ended (mirror window closed) | Someone closed the mirror window | Info |
| Mirroring ended (control connection ended) | The iPad's control connection closed; the line before says whether it closed normally or was lost | Info |
| Mirroring lost (iPad closed the video stream) | Nobody asked to stop, but the stream hit EOF | Warning (yellow) |
| Mirroring lost (iPad reset the connection) | The connection was reset | Warning (yellow) |
| Mirroring lost (connection lost: …) | Keepalive found the iPad gone, or Windows gave up on the connection | Warning (yellow) |
| Mirroring failed: … | Decoding failed or a packet was malformed (common cause: wrong key) | Error (red) |

Each line ends with a summary: how long it lasted and the average frames per second.

### Why the program ended, as the log says it

`Program ended (Quit chosen in the menu)`, `(Ctrl+C pressed)`, `(console window closed)`,
`(Windows signing out or shutting down)`; a crash logs
`Program crashed: exception 0x… at <DLL path> + 0x…`, and the console prints "The program
crashed; the log file has the details."

---

## 6. The AirPlay protocol (the parts this program uses)

This is legacy (AirPlay 1 style) screen mirroring: the receiver poses as an Apple TV 3, iOS
exchanges keys through FairPlay, and the picture is encrypted H.264.

### 6.1 Being found: Bonjour

Two services are advertised through Windows' built-in DNS-SD API (`DnsServiceRegister`);
Windows withdraws them when the program ends.

`<name>._airplay._tcp.local`, TXT:

| Key | Value |
|---|---|
| `deviceid` | 6 bytes derived from the SHA-512 of the PC name, marked as a locally administered MAC, e.g. `FE:6C:80:6A:72:6A` |
| `features` | `0x527FFEE6` |
| `flags` | `0x4` |
| `model` | `AppleTV3,2` |
| `pk` | Ed25519 public key (hex) |
| `pi` | A UUID derived from the PC name |
| `srcvers` | `220.68` |
| `vv` | `2` |

`<deviceid without colons>@<name>._raop._tcp.local`, TXT: `ch=2 cn=0,1,2,3 da=true et=0,3,5
ft=0x527FFEE6 am=AppleTV3,2 md=0,1,2 pk=… sf=0x4 sr=44100 ss=16 sv=false tp=UDP txtvers=1
vn=65537 vs=220.68 vv=2`.

Bit 27 of `features` (legacy pairing) is off, so iOS skips pair-setup and pair-verify. deviceid
and pi are the same on every run, so the iPad recognises the receiver; the Ed25519 key is made
anew on each run.

### 6.2 Control connection: RTSP, TCP 7000

Listens on IPv4 and IPv6 (IPv6 failing only logs a warning). One thread per connection, with
TCP keepalive and `TCP_NODELAY`, and no read timeout.

| Request | Handling |
|---|---|
| `GET /info` | Binary plist: `deviceID`, `macAddress`, `name`, `model`, `sourceVersion`, `features`, `statusFlags` 68, `vv` 2, `pi`, `pk`, `keepAliveLowPower`, `keepAliveSendStatsAsBody`, `displays` (`width`/`height`/`widthPixels`/`heightPixels` from the settings, `refreshRate` = 1/maxFps, `maxFPS`, `features` 14 etc.), `audioFormats`, `audioLatencies`. If the request's `qualifier` holds `txtAirPlay`, it answers with the two TXT records instead. |
| `POST /pair-setup` | A 32-byte public key gets our Ed25519 public key back; any other body means PIN pairing and gets an error. |
| `POST /pair-verify` | Step 1 (first byte 1): the iPad's X25519 and Ed25519 public keys; we answer with our X25519 public key and an AES-CTR-encrypted signature. Step 2 (first byte 0): decrypt with the same CTR stream and verify the iPad's signature. The iPad does not actually do this step. |
| `POST /fp-setup` | FairPlay handshake (`fairplay/`), two round trips. |
| `SETUP` (with `ekey`) | The 72-byte `ekey` is decrypted through FairPlay into a 16-byte key. With pair-verify, stream key = first 16 bytes of SHA-512(FairPlay key ‖ shared secret); otherwise it is the FairPlay key. Reads the iPad's `name`, `model`, `osVersion`, `osBuildVersion`, `sourceVersion`. Answers `eventPort` 7000 and a UDP `timingPort`. |
| `SETUP` (with `streams`) | Type 110 (video): opens a TCP port, answers `dataPort`, starts the mirror thread. Type 96 (audio): opens two UDP ports, answers `dataPort` and `controlPort`, never reads them. |
| `TEARDOWN` | No body, or type 110 in `streams`: stop the mirror (reason "iPad asked to stop"). Stopping audio only is ignored. |
| `GET_PARAMETER` | Answers `volume: 0.000000`. |
| `/feedback`, `RECORD`, `SET_PARAMETER`, `FLUSH`, `/audioMode` | Answer 200. |
| Anything else | Answer 200 and log a warning "unhandled request". |

A request whose handling fails gets 500 and an error in the log. Request bodies are capped at
1 MB.

The video stream's keys:

```
key = first 16 bytes of SHA-512("AirPlayStreamKey" + streamConnectionID + stream key)
iv  = first 16 bytes of SHA-512("AirPlayStreamIV"  + streamConnectionID + stream key)
```

`streamConnectionID` is joined as decimal text; iOS writes an unsigned 64-bit value, and when
the plist reads it as negative its bits are kept.

TCP keepalive: probing starts after 10 silent seconds, one probe every 2 seconds, and 5
unanswered probes drop the connection, so a vanished iPad is found in about 20 seconds. iOS's
event connection stays silent while mirroring, so a read timeout cannot be used.

### 6.3 Video stream: TCP, the dataPort from SETUP

The iPad must connect within 10 seconds of the SETUP reply, or it counts as a failure. Each
packet:

```
128-byte header:
  bytes 0–3  payload size (u32, little endian), at most 16 MB accepted
  byte 4     type
  byte 5     0x10 for a key frame
payload (size from the header)
```

| Type | Payload | Handling |
|---|---|---|
| 0 | One frame: NAL units, each behind a 4-byte length; AES-128-CTR encrypted, with one continuous CTR across the whole stream (across packets) | Decrypted in place, lengths replaced with start codes `00 00 00 01`, fed to the decoder. Every frame must be decrypted, key frames included, or the CTR falls out of step. |
| 1 | avcC record (not encrypted) with SPS and PPS | SPS and PPS are taken out, turned into start-code form and fed to the decoder; profile and level are logged. |
| 5 | The iPad's own statistics, a plist | Reads `encoderCurrentFPS` and `rttAvg`, shown on the iPad page. |
| Others (e.g. 2) | Heartbeat | Only counted. |

---

## 7. Program structure

lib + exe: `src/main.rs` (47 lines) starts the parts in order; everything else is in the lib
(`src/lib.rs`), so the test tool can use it directly.

Start order (`main.rs`): open the log → DPI awareness → `MFStartup` → read settings → create
the identity and mirror window → gather system facts in the background → listen on TCP 7000 →
advertise Bonjour → start the menu → the main thread runs the window message loop.

| File | Does |
|---|---|
| `src/main.rs` | Start-up |
| `src/lib.rs` | Module list and the `Result` type |
| `src/log.rs` | `detail!` / `info!` / `warning!` / `error!`; the log file; the latest 500 lines; handling Ctrl+C, console close and crashes |
| `src/receiver.rs` | Identity: name, deviceID, pairingID, Ed25519 key, screen size; `randomBytes` (BCryptGenRandom) |
| `src/settings.rs` | `settings.ini` reading and writing, `current()`, `change()`, `parseSize()` |
| `src/ipad.rs` | The connected iPad and mirror statistics, read by the menu |
| `src/bonjour.rs` | DNS-SD advertising and TXT records |
| `src/window.rs` | Mirror window: create, show (full screen, on top), hide, title, F11 / double-click / Esc, close |
| `src/rtsp/mod.rs` | Listening, one `Session` per connection, request routing |
| `src/rtsp/message.rs` | RTSP request and reply format, `describeBody` (binary data logged as its length only) |
| `src/rtsp/info.rs` | `GET /info` |
| `src/rtsp/pairing.rs` | pair-setup, pair-verify, fp-setup |
| `src/rtsp/setup.rs` | `SETUP`, `TEARDOWN`, starting the mirror thread |
| `src/rtsp/keepalive.rs` | TCP keepalive |
| `fairplay/` | FairPlay (third party, see section 15) |
| `src/mirror/mod.rs` | Accepting the video connection, reading packets, decrypting, stopping and end reasons |
| `src/mirror/annexb.rs` | NAL lengths to start codes, avcC parsing |
| `src/mirror/statistics.rs` | Per-second statistics, window title, the iPad's statistics packet |
| `src/video/mod.rs` | `Player`: the handoff (queue) between decoder and presenter thread |
| `src/video/device.rs` | Choosing the GPU by name, creating the D3D11 device |
| `src/video/decoder.rs` | Media Foundation H.264 decoder (D3D11 hardware decoding) |
| `src/video/processor.rs` | D3D11 video processor (NV12 → BGRA, BT.709 limited range) |
| `src/video/placement.rs` | Rectangles for fit, fill and stretch |
| `src/video/presenter.rs` | Presenter thread and flip-model swap chain |
| `src/system/mod.rs` | Gathers system facts once in the background, `get()` |
| `src/system/machine.rs` | Windows version (registry), processor, memory |
| `src/system/gpu.rs` | GPUs, hardware decode formats, screens and Hz |
| `src/system/decoders.rs` | Whether H.264, HEVC and AV1 decoders are installed (MFTEnumEx) |
| `src/system/network.rs` | Network addresses |
| `src/console/mod.rs` | Menu thread, events, plain printing when there is no menu |
| `src/console/terminal.rs` | Alternate screen buffer, VT output, console size |
| `src/console/keys.rs` | Key-reading thread (ReadConsoleInputW) |
| `src/console/list.rs` | Selection and scrolling |
| `src/console/text.rs` | Column width (East Asian wide characters take two), cutting, wrapping at spaces |
| `src/console/render.rs` | Laying out a page |
| `src/console/pages/` | One file per page: `home`, `ipad`, `system`, `settings`, `events`; `mod.rs` handles moving between pages |

### Threads

| Thread | Does |
|---|---|
| Main thread | Window message loop; showing, hiding and full screen all happen here |
| Accept × 2 | One each for IPv4 and IPv6 |
| One per control connection | Reads requests, replies |
| Mirror thread (one per mirror) | Reads packets, decrypts, decodes |
| Presenter thread (one per mirror) | Waits for the screen, draws frames |
| Menu thread | The only thread that writes to the console; redraws only on events |
| Key thread | Reads console input and turns it into events |
| System facts thread | Runs once at start and ends |

---

## 8. Design decisions and why

**Picture path**

- **Decoding never waits for the screen.** The mirror thread decodes and another thread draws,
  using the swap chain's frame-latency waitable object to decide when. Drawing on the decode
  thread used to lock the whole stream to the 60 Hz panel (measured), and a slow receiver makes
  iOS's stream fall behind.
- **Draw in order, Present interval 1.** With interval 0, a new frame presented before the next
  refresh overwrites the previous one, which never appears.
- **Queue limit = the frame buffer setting (1–3, default 2).** When full, the oldest is dropped.
  Numbers in section 4.
- **Swap chain**: flip discard, 2 buffers (one on screen, one being drawn),
  `SetMaximumFrameLatency(1)`, `DXGI_MWA_NO_ALT_ENTER` (Alt+Enter's exclusive full screen would
  fight F11's borderless full screen).
- **Wait for the screen at most 100 ms.** A screen that takes no frame for 100 ms means the
  window is not being drawn at all (e.g. minimised), so the frame is presented straight away.
- **Decoded pictures stay on the GPU.** The decoder outputs D3D11 textures and the video
  processor scales them straight into the swap chain, with no trip through CPU memory. The
  decoder keeps (buffer + 1) extra output surfaces so queued frames are not overwritten.
- **Colour**: BT.709, 16–235 limited range, which is how iOS encodes mirroring.
- **GPU "Auto" is DXGI adapter 0**, which on this laptop is the Intel UHD 630.

**Connections**

- **No read timeout on control connections**: iOS's event connection stays silent while
  mirroring. TCP keepalive is used instead.
- **Every requested stop goes through `mirror::Connection::stop(reason)`.** Only the first
  reason counts. The stop makes the read in progress fail (EOF or 10053), which is then logged
  as info because someone asked to stop. A drop nobody asked for is a warning; only decode or
  stream-format faults are errors.
- **One device mirrors at a time.** A second one fails when its `Player` is created and never
  touches the first one's window.

**Console and log**

- **Only the menu thread writes to the console.** Selecting text in the console blocks every
  thread that writes to it, and a blocked connection thread makes the iPad drop. So other
  threads only put log lines in memory (the latest 500) and notify the menu thread.
- **Event-driven, no polling.** Keys, log lines, statistics, system facts and console resizes
  each send an event; a batch of events redraws once.
- **Alternate screen buffer** (`ESC[?1049h`), so the console is restored on exit;
  `ESC[?2026h` lets terminals that support it show a whole page at once, without flicker.
- **Pages rebuild from shared state on every redraw**, so nothing shown is stale.
- **The log file is written line by line at once**, so the last line before a crash is there.
- **User-facing text is English.** Details wrap at spaces; text without spaces (an iPad named
  in Chinese, say) still wraps by column, and wide characters count as two columns.

**Settings and identity**

- **Each setting is read where it is used** (`settings::current()`), so a change applies at the
  next connection or mirror without a restart. The name is the exception, because Bonjour
  advertises only at start.
- **deviceID and pairingID are derived from the PC name**, the same on every run, so the iPad
  recognises the receiver.
- **Randomness comes from `BCryptGenRandom`**, not the `getrandom` crate (it pulls in
  `windows-link`, see section 9).
- **Window operations happen on the main thread** (a `WM_APP+1` message), because the window's
  place before full screen is kept in a thread-local.

---

## 9. Building

```powershell
$env:Path += ";$env:USERPROFILE\.cargo\bin"
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
```

- Rust is installed but not on PATH; run the first line in every new shell.
- **No C compiler** (no Visual Studio): every dependency must be pure Rust.
- **The `windows` crate stays at 0.59**, and `Cargo.lock` keeps `windows-result` 0.3.0 and
  `windows-strings` 0.3.0. Later versions link through raw-dylib, which on the GNU toolchain
  needs MinGW's `as.exe` (the bundled `dlltool` fails).
- **Never add a crate that pulls in `windows-link`.** After adding a dependency, check with
  `cargo tree -i windows-link`; it must print "nothing to print".
- Before rebuilding release, make sure the program is not running: `Get-Process airplay-windows`.
  A running exe is locked.

Dependencies: `aes`, `ctr`, `ed25519-dalek`, `x25519-dalek`, `sha2`, `plist`, `windows` 0.59,
plus the local `fairplay/`.

---

## 10. Code style

- Functions and variables in camelCase (`lib.rs` and `main.rs` have `#![allow(non_snake_case)]`),
  types PascalCase, constants UPPER_SNAKE, each constant with a comment above saying why it has
  that value.
- Every function has the user's docstring format (`///`): a one-line summary, `Parameters:`
  (`Mandatory:` / `Optional:`), `Returns:`, `Errors:`, and `Example:` when useful.
- Loop variables are named `eachX`; no single-letter names; guard clauses first.
- Rust one-line forms (`if` as a value, iterator chains) are allowed.
- User-facing text, comments and docstrings are all English.
- Log only through `detail!`, `info!`, `warning!`, `error!`, never `println!` / `eprintln!`.
- **Never log key material.** `describeBody` logs binary plist data as its length only.
- One file does one job, one folder covers one area; keep new code in that shape rather than
  growing a file.
- `fairplay/` is third-party code; do not restyle it.

---

## 11. Log and diagnosis

Each run writes a log file into `logs\` next to the exe, named by its start time, e.g.
`target\release\logs\2026-12-09_04-18-01.log`. It is UTF-8; in Windows PowerShell 5.1 read it
with `-Encoding UTF8` so non-ASCII names (an iPad named in Chinese, say) come out right.

Contents:

- one line of system facts at start (Windows, processor, GPUs and the formats they decode in
  hardware, decoders);
- the settings read; what Bonjour advertised;
- every connection: when `#number` connected, every request and reply (keys as their length
  only), when and why it closed;
- mirror start: `Mirroring started: <iPad name> (<GPU>)`, codec profile and level, picture size;
- one line per second while mirroring, e.g.
  `Received 60 fps, shown 54 fps, 7.3 Mbit/s, decode average 0.2 ms, slowest 0.3 ms, longest wait 17 ms, other packets 0`
  - Received: frames per second the iPad sent; shown: frames per second drawn on screen;
    longest wait: the longest gap between two packets (network);
- how the mirror ended (the table in section 5); how the program ended.

When the user reports a drop or a crash, read the newest log file first and look for the
"Mirroring lost" or "connection lost" line.

Levels, as tagged in the file: `DETAIL` (file only), `INFO`, `WARN` (yellow in the console),
`ERROR` (red).

---

## 12. Testing

### Unit tests (45)

`cargo test --workspace`: 31 in this program, 14 in `fairplay/`. They cover:

- pair-verify signatures verified both ways; `/info` contents; SETUP using the FairPlay key
  without pair-verify; a negative `streamConnectionID` read as unsigned;
- NAL lengths to start codes, avcC parsing; reading the iPad's statistics packet;
- `settings.ini` written and read back the same, bad lines keeping defaults, the ways to write
  a size;
- the rectangles of the three scaling modes; deviceID is a locally administered MAC, the UUID
  has five groups; Windows name and build;
- Hz rounded the way screens are sold, UTF-16 text stopping at 0; wide-character width (e.g.
  "ヾ(*´∀ ˋ*)ﾉ" = 11), cutting, and wrapping at spaces;
- the menu: the selected row is marked and detailed, long lists scroll and say which line,
  selection stays within the list, keys move between pages and back;
- FairPlay's reference vectors.

### Test tool: mirrortest

A separate crate in `tools/mirrortest`, with a path dependency on this project's lib. It
encrypts and packs an MP4 the way the iPad does and sends it over TCP into `mirror::run`,
skipping FairPlay and RTSP. It is its own workspace, so the receiver's `cargo test --workspace`
does not build it.

```powershell
cd tools\mirrortest
cargo build --release
.\target\release\mirrortest.exe <video.mp4> <mode> [setting=value ...]
```

| Mode | Does |
|---|---|
| `paced` (default) | One frame every 33 ms (about 30 fps) |
| `pairs` | 60 fps on average, but frames sent two at a time (simulating Wi-Fi) |
| A number, e.g. `60`, `120` | A steady frame rate |
| `fast` | No pacing, to measure decode speed |
| `close` | Closes the window at frame 30 |
| `teardown` | Stops as TEARDOWN would at frame 30, while data keeps pouring in |
| `minimize` | 60 fps, minimises at frame 120, restores at frame 360 |

Settings are written as in `settings.ini`, e.g. `gpu=NVIDIA GeForce GTX 1650 Ti buffer=3
scaling=fill`. Each run rewrites the test tool's own `settings.ini`, so nothing carries over
from the previous run. The last line `PASSED=true` means the mirror ended normally and the
window still exists and is hidden. The frames shown per second come from its log file
(`tools\mirrortest\target\release\logs\`): read "shown N fps" in the statistics lines. (Logs
written before the switch to English say "繪製 N fps" instead.)

Test videos:

| Video | Size | Use |
|---|---|---|
| Any 1920×880 H.264 MP4 (the measurements below used a game's 1905-frame login video) | 1920×880 | Speed and buffer tests |
| `C:\Windows\SystemApps\Microsoft.Windows.CloudExperienceHost_cw5n1h2txyewy\media\oobe-intro.mp4` (part of Windows 11) | 4500×3000, 121 frames | Beyond the hardware decode limit, so the CPU decodes it at about 20 fps |

Note: someone may be using the PC during tests. When the window is covered or minimised,
drawing drops to 9–10 fps (the 100 ms wait limit) or runs unpaced; those numbers say nothing
about the receiver.

---

## 13. Measurements

### Real iPad (2026-12-09, version 0.1, log `2026-12-09_01-18-18.log`)

- Found the PC, exchanged keys through FairPlay, decrypted and showed the picture.
- Two mirrors, about 2 minutes in all, with no drop: one ended by closing the window, one by
  stopping on the iPad.
- The iPad sent 60 fps, `encoderCurrentFPS: 60`.
- The iPad did not do pair-verify, so pair-verify is covered by unit tests only.
- The user later said the stutter in Goodnotes is Goodnotes' own problem.

### Test tool

| Test | Result |
|---|---|
| 120 fps of 1920×880 (a ProMotion iPad's rate) | Everything received, 0.5–0.7 ms decode per frame, no backlog |
| Unpaced | Over 700 fps decoded, the queue always full, no decoder errors |
| Pairs, buffer 1 / 2 / 3 | 43 / 54 / 57 fps shown (the same on both GPUs) |
| 4500×3000 | CPU decoding, about 20–23 fps |
| Intel or NVIDIA chosen | The log names that GPU; the same results |
| Fill + best quality + full screen + on top | Completed normally |
| Window closed mid-mirror | Video connection closed within 35 ms, window hidden, program keeps running |
| TEARDOWN mid-mirror | Logged "Mirroring ended (iPad asked to stop)", no error |
| A connection left idle for 36 seconds | Still answers (it used to be dropped after 30 seconds) |
| Drawing and decoding on one thread (old design) | The whole stream locked to 60 fps |
| mDNS query | `_airplay._tcp` PTR, SRV and TXT all answered; withdrawal packets sent at exit |

### Menu (0.2.0)

Run in a terminal, the home page correctly showed the PC name, its LAN address, the GPUs and the
settings; ending with Ctrl+C logged "Program ended (Ctrl+C pressed)". (Measured while the text
was still in Chinese; the English version has passed the unit tests but has not been run on a
real console yet.)

---

## 14. Not done, not tried, and later

Not done:

- **Sound.** The iPad sends audio while mirroring (AAC-ELD), but Windows has no built-in
  decoder; fdk-aac (a C library) would have to be compiled, and this PC has no C compiler. So
  neither the iPad nor the PC makes a sound.
- **HEVC** (section 4). Needs a Windows with an HEVC decoder to test.
- PIN pairing, AirPlay 2 HomeKit pairing, and video-only AirPlay (e.g. casting from YouTube).
- Several devices mirroring at once.

Not tried:

- 0.2.0 (split modules, menu, settings, GPU choice) and the English text have not mirrored a
  real iPad yet. Next time, "received" and "shown" on the iPad page should be close; if they
  differ clearly, set the frame buffer to 3.
- The menu has not been driven page by page with a real keyboard; keys are covered by unit
  tests only.

---

## 15. License

The project's own code, `tools/mirrortest` included, is MIT (`LICENSE`). `fairplay/` is copied from the [shairplay](https://github.com/metaneutrons/shairplay-rust)
crate 0.13.0, licensed LGPL-3.0-or-later, changed only in module paths, error type and the
visibility of `decrypt`. It derives from the GPL-3.0 playfair library; see
`fairplay/PROVENANCE.md` for the legal situation. Personal use is fine; distributing the exe
means meeting the LGPL's requirements for that part.
