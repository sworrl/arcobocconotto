# arcobocconotto

Multi-device RGB lighting daemon, WebUI, system tray, and CLI written in Rust (12 workspace crates, 4 core binaries plus a bundled setup installer). It drives OpenRGB SDK devices, per-key USB HID keyboards (Clevo, Redragon, Wooting, QMK/VIA/Keychron), ecosystem SDKs (Razer Chroma, SteelSeries GameSense), Linux sysfs laptop backlights, network LED strips (WLED DRGB, DDP, Art-Net 4), rear exhaust strips, gamepads, audio-reactive visualizers, live weather lighting, and per-game profiles from one local service.

Name comes from *arcobaleno* (rainbow) and *bocconotto* (a Southern Italian pastry).

## Live demo

`music_spectrum` reacting live to Spotify playback with album-art color extraction and dynamic palette expansion on a Clevo per-key RGB keyboard (`048d:8910`).

![Live music_spectrum demo driven by album-art dynamic palette](docs/media/music-spectrum-demo.gif)

[Watch full 720p MP4 with audio](docs/media/music-spectrum-demo.mp4)

| Landscape view | Portrait view |
| --- | --- |
| ![Per-key RGB spectrum reacting to album art (landscape)](docs/media/music-spectrum-landscape.jpg) | ![Per-key RGB spectrum reacting to album art (portrait)](docs/media/music-spectrum-portrait.jpg) |

## One-line install

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/sworrl/arcobocconotto/main/install.ps1 | iex
```

Windows options:

```powershell
# Portable zip without registry/startup entries
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/sworrl/arcobocconotto/main/install.ps1))) -Portable

# Uninstall
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/sworrl/arcobocconotto/main/install.ps1))) -Uninstall
```

Linux (`x86_64` downloads the release tarball when published; otherwise builds from source with `git` and `cargo`):

```sh
curl -fsSL https://raw.githubusercontent.com/sworrl/arcobocconotto/main/install.sh | sh
```

Both installers verify SHA-256 checksums against `SHA256SUMS.txt` / `SHA256SUMS-linux.txt` from the [GitHub Releases](https://github.com/sworrl/arcobocconotto/releases) page before installing.

After install, open `http://127.0.0.1:8000/`. On first visit with no accounts configured, `/setup` prompts you to create a WebUI login (stored with Argon2id).

## What is included

- **12 Rust crates** in `rust/` producing `arcobocconotto` (daemon + HTTP/WebSocket server), `rgb-tray` (desktop tray companion), `rgbctl` (HMAC-signed CLI), `redragon-bridge` (standalone USB HID bridge), and `arcobocconotto-setup` (installer/updater).
- **165 catalog themes** (`rgbctl list`): 117 animated palettes, 10 game tactical HUDs, 27 reactive typing/gamepad modes, and 13 music theme entries.
- **12 audio-reactive visualizers** (`music_spectrum`, `music_waterfall`, `music_bass_pulse`, `music_neon_equalizer`, `music_vu_meter`, `music_concert_rhythm`, `music_synthwave_audio`, `music_subwoofer_heat`, `music_frequency_rain`, `music_ambient_swell`, `music_strobe_rave`, `album_art_ambient`).
- **Dynamic music palette engine**: auto-expands flat/2-tone album covers, supports persistent custom `extra_colors`, blends any catalog theme with live album art, and drives real-time `reactive` / `drift` / `beat_shift` / `static` color motion across all 12 music modes.
- **Auto-Music underlying dynamic theme adoption**: automatically adopts the live color motion, reactive touch physics, and bespoke Shift/Caps modifiers of whatever theme Auto-Music launches on top of, while preserving pure black FFT troughs.
- **Bespoke Shift & Caps Lock modifiers**: covers all 204 registered animated, reactive, music, game, and weather themes with 14 spatial transforms, left/right Shift directional sweeps, edge bursts, and Combo Overdrive.
- **Low-CPU idle & thermal optimization**: adaptive idle frame pacing, frame deduplication, in-memory exhaust telemetry, and relaxed disconnected-bridge probing (~32 MB RAM, ~0.1% total system CPU at idle).
- **Multi-keyboard and multi-platform output hub**: syncs frames across native USB HID keyboards, universal OpenRGB SDK servers with 2D matrix mapping, Razer Chroma REST SDK, SteelSeries GameSense GG, Linux `/sys/class/leds`, HID LampArray `0x59` detection, and UDP LED strips (WLED DRGB, DDP, Art-Net 4).
- **Live weather engine** (9 weather modes): solar/lunar ephemeris, atmospheric optics, stormglass forecast, Kp geomagnetic aurora index, lightning flashes, and semaphore/morse display.
- **Automatic game, emulator, and desktop app tracking**: scans local Steam libraries, RetroArch playlists, ES-DE XML gamelists, and foreground windows, with bespoke reactive themes for installed Steam games, input-mode awareness (`pad`, `kbm`, `hybrid`), 12 mechanics profiles, local Steam `librarycache` artwork palette extraction, and optional live screen color sync.
- **HTTP and WebSocket API** with Argon2id session login, HMAC-SHA512 request signing with replay protection, and 6-digit PIN mobile pairing.
- **Windows and Linux support**: WASAPI loopback/mic/line-in and PulseAudio/PipeWire capture, Windows Media SMTC and Linux MPRIS (`playerctl`) track metadata, Windows Run key / Task Scheduler and Linux systemd user units / `.desktop` autostart.

## Supported keyboards, ecosystems, and network protocols

| Platform / Device | Transport | Protocol / Notes |
| --- | --- | --- |
| Clevo per-key RGB keyboard (`048d:8910`) | USB HID | Direct `20x6` per-key matrix, brightness floor/ceiling, idle sleep dimming |
| Clevo rear exhaust strips (`048d:8911`) | USB HID | `2x16` LEDs with thermal, scanner, wave, afterburner, and keyboard sync modes |
| Redragon K762 PRO (`258a:019d` / `0150` / `0040`) | USB HID / `redragon-bridge` | 126 LEDs, wired USB priority with rate limiting and frame deduplication |
| Wooting keyboards (`31e3:*`, legacy `03eb:ff01/ff02`) | USB HID | Direct V2 raw RGB565 buffer (`0xD0 0xDA 0x0B`), supports One, Two, LE, HE, 60HE/60HE+/v2, 80HE/80HE+, UwU RGB |
| QMK / VIA / Keychron (OpenRGB firmware) | Raw HID (`0xFF60`/`0x61`) | Handshakes `QMK_OPENRGB_GET_PROTOCOL_VERSION`, reads `(x, y)` LED coords, switches to Direct mode, chunks 20 LEDs per 65-byte report |
| Universal OpenRGB SDK (Corsair, Logitech, Razer, SteelSeries, HyperX, ASUS, Ducky, Glorious, Cooler Master, MSI, EVision/Sonix, RAM, GPUs, fans) | TCP (`6742` or custom `host:port`) | Negotiates protocol v0..v3, parses zones + `matrix_map` grids, maps `21x6` matrix proportionally onto any keyboard, strip, mouse, RAM, or headset |
| Razer Chroma REST SDK | HTTP (`127.0.0.1:54235`) | Optional `CHROMA_CUSTOM2` (`8x24` BGR grid + `6x22` key override grid), opt-in via WebUI or CLI |
| SteelSeries GameSense / GG | HTTP (`coreProps.json`) | Auto-discovers local GG port, binds `rgb-per-key-zones` `bitmap` mode, streams `22x6` (132-element) RGB frames |
| Linux laptop backlights | sysfs (`/sys/class/leds/*kbd_backlight*`) | Multicolor LED class (`multi_intensity` for ASUS, Tuxedo, Framework, Clevo) and zoned `color_left/center/right` (System76, legacy Tuxedo) |
| Windows Dynamic Lighting / HID LampArray | USB HID (`0x59` / `0x01`) | Enumerates LampArray devices in `/api/platforms` and WebUI status |
| WLED strips and matrices | UDP (`21324`) | WLED Realtime DRGB (`[2, timeout_sec, R, G, B, ...]`, up to 490 LEDs) |
| Distributed Display Protocol (DDP) | UDP (`4048`) | 10-byte DDP v1 header, chunked at 480 RGB LEDs per packet with `PUSH` flag on final chunk |
| Art-Net 4 DMX | UDP (`6454`) | `OpOutput` (`0x5000`), ProtVer 14, chunked at 170 RGB LEDs (510 channels) per universe |
| Razer Basilisk V3 | Direct HID / OpenRGB | Logo, scroll wheel, and underglow strip zones |
| 8BitDo Ultimate 2 Wireless | USB / BLE HID | Theme sync, reactive HUD, and wake-on-input |
| Thermals | NVML / InsydeDCHU (Windows) | CPU/GPU temperature and load telemetry for thermal and exhaust modes |

External integrations config is stored at `~/.config/arcobocconotto/platforms.json`. The hub runs on a dedicated non-blocking background thread (`arco-platform-hub`) so slower network or HTTP sinks never stall primary keyboard rendering.

### Upstream protocol references

- OpenRGB SDK (`NetworkProtocol.h` / `QMKOpenRGBController`): https://gitlab.com/CalcProgrammer1/OpenRGB
- QMK Raw HID (`0xFF60` / `0x61`): https://docs.qmk.fm/features/rawhid
- Wooting RGB SDK (`wooting-usb.c` / `wooting-usb.h`): https://github.com/WootingKb/wooting-rgb-sdk
- Razer Chroma REST SDK (`CHROMA_CUSTOM2`): https://assets.razerzone.com/dev_portal/REST/html/index.html
- SteelSeries GameSense SDK (`coreProps.json` / `bitmap`): https://github.com/SteelSeries/gamesense-sdk
- WLED UDP Realtime (DRGB port `21324`): https://kno.wled.ge/interfaces/udp-realtime/
- Distributed Display Protocol (DDP port `4048`): http://www.3waylabs.com/ddp/
- Art-Net 4 Specification (`OpOutput` port `6454`): https://art-net.org.uk/
- USB HID Lighting and Illumination (Usage Page `0x59`, LampArray): https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/dynamic-lighting-devices
- Linux Multicolor LED Class (`multi_intensity`): https://docs.kernel.org/leds/leds-class-multicolor.html

Note on ASUS Aura motherboard and ARGB headers: their firmware blanks briefly on every Direct-mode update. Hold-solid or hardware-native modes avoid flicker on those headers.

## Audio visualizer, dynamic palettes, and 2-stage auto-gain

`music_spectrum` and the other equalizer modes run on a 4096-pt Hann-windowed FFT (`11.72 Hz` bin spacing at `48 kHz`) in `rust/crates/arco-audio/src/dsp.rs`:

- 20 non-overlapping logarithmic bands spanning `30 Hz..16 kHz` with fractional-bin power integration and spectral tilt (`-1.5 dB` to `+5.0 dB`).
- **Stage 1 (shared wideband RMS AGC)**: measures 4096-sample ring RMS against `-16.0 dBFS` (`0.35s` upward attack, `1.8s` downward release, instant snap after `1.5s` silence) and applies one scalar gain (`-12.0` to `+42.0 dB` on loopback, `+24.0 dB` max on room mic) across the FFT input.
- **Stage 2 (adaptive shared spectral window)**: tracks a shared ceiling and floor across the 20 tilt-adjusted band levels each frame (`[20/sens, 42/sens]` dB span, clamped inside `[14, 26]` min and `[24, 50]` max).
- Turn auto-gain off anytime in the WebUI (`Auto-Gain: ON/OFF`, showing live applied dB) or via `rgbctl music auto_gain off`.
- **Album-art extraction and persistent cache** (`rust/crates/arco-media/src/art_cache.rs`, `rust/crates/arco-media/src/sync.rs`): extracts a 4-color ambient palette, bright `highlight_hex`, and 20 horizontal/vertical cover slices (`spectrum_cols` / `spectrum_top_cols`). Queries Deezer, Apple iTunes Search, MusicBrainz + Cover Art Archive, and TheAudioDB when cover art is missing. Stores played tracks and albums persistently at `~/.config/arcobocconotto/music_art_cache.json` (up to 2,000 tracks and 1,000 albums).
- **Dynamic palette expansion and motion** (`rust/crates/arco-effects/src/music.rs`):
  - `auto_expand_palette` (on by default): measures circular hue spread and saturation on the 20 extracted cover columns; when a cover is monochrome or 2-tone, lifts chroma and weaves analogous + split-complementary accents into flat stretches while leaving vivid covers alone.
  - `extra_colors`: persistent user hex colors woven across all 20 columns and bar tops on top of album art.
  - `blend_theme` + `blend_theme_mix`: blends any theme from `MUSIC_THEMES` or `ALL_THEMES` with live album art (`0%` to `100%`).
  - `color_motion` (`reactive`, `drift`, `beat_shift`, `static`) + `color_motion_speed` (`0.1..=3.0`): circular ribbon drift, beat-stepped harmonic shifts, and audio-reactive band coloring (bass warms lower columns, snare pulses mid highlights, hi-hat shimmers bar tops).
  - `auto_adopt_underlying_theme` (default `true`) + `underlying_theme_mix` (default `0.72`): when Auto-Music activates over any non-music dynamic theme (reactive touch, animated, game, weather, or builtin), it adopts that theme's evolving 20-column motion, reactive keypress effects (keeping untouched FFT troughs pure black), and bespoke Shift/Caps modifiers. You can also force adoption manually via `blend_theme: "underlying"`.
- Supports `auto`, `loopback`, `room_mic`, `line_in`, and `spotify_connect` (BPM-clock synthesis when audio is playing remotely).

## Per-game reactive themes and live screen color sync

Steam games route through the reactive `game_generative` engine (`rust/crates/arco-hid/src/game_theme.rs`, `rust/crates/arco-games/src/artwork.rs`, `rust/crates/arco-hid/src/screen_sampler.rs`, and `rust/crates/arco-effects/src/reactive.rs`):

- **Input-mode awareness**: each profile declares `pad`, `kbm`, or `hybrid`. Pad-primary titles turn the full `20x6` matrix into a reactive canvas with controller wave overlays; KBM-primary titles highlight movement, weapon, or hotbar keys and trigger mouse-click bursts.
- **12 mechanics profiles**: `podracer`, `sim_racer`, `arena_racer`, `fps_tactical`, `fps_arena`, `mecha`, `souls_action`, `open_world_hybrid`, `space_flight`, `builder_tactical`, `trick_arcade`, and `chill_audio_table`.
- **Steam artwork extraction**: reads local `<Steam>/appcache/librarycache/<appid>/` files (including nested hash subdirectories), filters neutral grays, and caches palettes per app ID.
- **Live screen color sync (Windows)**: captures a `24x12` top-down DIBSection via Win32 GDI `COLORONCOLOR` `StretchBlt` at ~8 Hz only while a game effect is active, applies EMA smoothing, and falls back smoothly on dark frames.
- **Game + Music Fusion**: Auto-Music yields to active games instead of switching away from them, and hands back to `music_spectrum` cleanly when you exit a game while music is still playing. Five modes (`full`, `spectrum_overlay`, `beat_mechanics`, `zone_split`, `off`) layer the live 20-band FFT underlay and peak caps beneath game mechanics, drive thrusters/perimeter shock/wave ripples from `kick`/`snare`/`hihat`, sync peripherals to beat energy, and blend dynamic album-art palettes (`game_music_spectrum_mix`, `game_music_beat_mix`, `game_music_palette_mix`). Trigger can be `any_audio` (default) or `media_only`.
- **Local drives only**: `available_drives()` skips `DRIVE_REMOTE` network shares so offline mapped SMB drives never stall `games scan`.

## CLI (`rgbctl`)

Config and auto-generated local API credentials live in `~/.config/arcobocconotto/` (`config.json`, `secrets.json`, `audio_music.json`, `platforms.json`, `state.json`). You can also override with `ARCOBOCCONOTTO_URL`, `ARCOBOCCONOTTO_KEY_ID`, and `ARCOBOCCONOTTO_API_SECRET`.

```sh
rgbctl status
rgbctl list
rgbctl start music_spectrum
rgbctl start weather_metrics
rgbctl stop                                    # blackout mode
rgbctl resume                                  # restore previous effect
rgbctl blackout                                # toggle blackout
rgbctl notify 00F0FF --style pulse --zones keyboard --duration 1800

# Music, auto-gain, cache, and dynamic palettes
rgbctl music auto_gain on                      # or off
rgbctl music cache status                      # or clear
rgbctl music source loopback                   # auto | loopback | room_mic | line_in | spotify_connect
rgbctl music sensitivity 1.25
rgbctl music beat 1.35
rgbctl music palette status
rgbctl music palette add 00F0FF FF00AA         # or remove / set / clear
rgbctl music motion reactive                   # static | drift | beat_shift | reactive
rgbctl music speed 1.0                         # 0.1..3.0
rgbctl music expand on                         # or off
rgbctl music blend cyberpunk_city 35           # or off
rgbctl music adopt on 72                       # or off; adopt underlying dynamic theme in Auto-Music
rgbctl music fusion full                       # full | spectrum_overlay | beat_mechanics | zone_split | off
rgbctl music fusion_trigger any_audio          # any_audio | media_only
rgbctl music fusion_mix 52 70 35               # spectrum% beat% palette%

# External keyboards, ecosystems, and network strips
rgbctl platforms status
rgbctl platforms rescan
rgbctl platforms enable wooting                # wooting | qmk | razer_chroma | steelseries | linux_sysfs
rgbctl platforms disable razer_chroma
rgbctl platforms openrgb add 127.0.0.1:6742    # or remove
rgbctl platforms net add desk wled_drgb 192.0.2.50 21324 60 keyboard
rgbctl platforms net add wall ddp 192.0.2.51 4048 144 ambient
rgbctl platforms net add stage artnet 192.0.2.52 6454 170 exhaust
rgbctl platforms net remove desk

# Games, hardware zones, and pairing
rgbctl games scan
rgbctl games screen on                         # or off, or blend 0..100
rgbctl brightness vibrant
rgbctl exhaust temp_gpu
rgbctl controller overlay
rgbctl pair init "My Phone"
rgbctl devices list
rgbctl user set admin "your-password"
```

## Auth and API

Every `/api/*` request accepts one of:
- A browser session cookie from `/login` (Argon2id password hash, `HttpOnly`, `SameSite=Lax`).
- HMAC-SHA512 signed headers (`X-Api-Key-Id`, `X-Timestamp`, `X-Signature`, optional `X-Nonce`) with timestamp window checks and replay rejection.
- A paired mobile bearer token from the 6-digit PIN flow (`/api/pair/init` and `/api/pair/verify`).

Key platform and music endpoints:
- `GET /api/platforms`, `POST /api/platforms`, `POST /api/platforms/rescan`
- `POST /api/platforms/network`, `DELETE /api/platforms/network/{name}`
- `GET /api/music/status`, `POST /api/music/config`, `POST /api/music/palette` (`mode`: `add | remove | set | clear`, or direct override)
- `GET /api/music/cache`, `POST /api/music/cache/clear`

Android client docs, REST reference, pairing flow, and WebSocket protocol specs live in [docs/android/README.md](docs/android/README.md).

## Repository layout

```text
install.ps1                   Windows one-line installer and updater
install.sh                    Linux one-line installer (release tarball or source fallback)
rust/
  Cargo.toml                  Workspace manifest (12 crates, edition 2024)
  crates/
    arco-core/                Shared types, config, Argon2id/HMAC auth, pairing, notifications
    arco-hid/                 OpenRGB, Clevo 048d:8910/8911, Redragon, Wooting, QMK, sysfs, Chroma, GameSense, WLED/DDP/Art-Net, Razer, 8BitDo, thermals
    arco-audio/               WASAPI / PulseAudio capture, 4096-pt FFT, 2-stage auto-gain DSP
    arco-media/               SMTC / MPRIS metadata, 4-DB album-art lookup, persistent cache, music sync
    arco-weather/             Ephemeris, optics, weather telemetry, alerts, semaphore/morse
    arco-games/               Steam/Epic/RetroArch/ES-DE scanner, artwork extractor, foreground app tracker
    arco-effects/             165-theme catalog, 12 music modes, dynamic palettes, 27 reactive modes, weather, engine
    arco-server/              Axum REST API, WebSocket hub, embedded WebUI
    arco-cli/                 rgbctl CLI client
    arco-tray/                Native Windows/Linux system tray app (rgb-tray)
    arco-daemon/              arcobocconotto daemon and redragon-bridge binaries
    arco-setup/               Single-EXE bundled installer and uninstaller
  dist/
    package.ps1               Windows release build, optional Authenticode signing, zip, checksums
    install.sh                Linux release builder and local installer
docs/android/                 Mobile pairing, REST, WebSocket, and Kotlin reference docs
infra/                        Example systemd, nginx, sshd, and desktop unit templates
local-audio-visualizer/       Optional standalone Python PipeWire -> POST /api/direct client
pkg/, main.go, go.mod         Legacy Go implementation (superseded by rust/)
```

## Building and testing

Requirements: Rust stable (`rustup`), plus `libgtk-3-dev`, `libayatana-appindicator3-dev`, `libxdo-dev`, and `pkg-config` on Linux.

```sh
cd rust
cargo test --workspace
cargo build --release
```

## License

MIT
