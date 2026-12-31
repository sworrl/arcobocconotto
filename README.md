# arcobocconotto

Multi-device RGB lighting daemon, WebUI, system tray, and CLI written in Rust (12 workspace crates, 4 core binaries plus a bundled setup installer). It drives OpenRGB SDK devices, per-key USB HID keyboards, rear exhaust strips, gamepads, audio-reactive spectrum visualizers, live weather lighting, and per-game profiles from one local service.

Name comes from *arcobaleno* (rainbow) and *bocconotto* (a Southern Italian pastry).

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
- **Live weather engine** (9 weather modes): solar/lunar ephemeris, atmospheric optics, stormglass forecast, Kp geomagnetic aurora index, lightning flashes, and semaphore/morse display.
- **Automatic game, emulator, and desktop app tracking**: scans local Steam libraries, RetroArch playlists, ES-DE XML gamelists, and foreground windows, with bespoke reactive themes for installed Steam games, input-mode awareness (`pad`, `kbm`, `hybrid`), 12 mechanics profiles, local Steam `librarycache` artwork palette extraction, and optional live screen color sync.
- **49 HTTP and WebSocket API routes** with Argon2id session login, HMAC-SHA512 request signing with replay protection, and 6-digit PIN mobile pairing.
- **Windows and Linux support**: WASAPI loopback/mic/line-in and PulseAudio/PipeWire capture, Windows Media SMTC and Linux MPRIS (`playerctl`) track metadata, Windows Run key / Task Scheduler and Linux systemd user units / `.desktop` autostart.

## Audio visualizer and 2-stage auto-gain

`music_spectrum` and the other equalizer modes run on a 4096-pt Hann-windowed FFT (`11.72 Hz` bin spacing at `48 kHz`) in `rust/crates/arco-audio/src/dsp.rs`:

- 20 non-overlapping logarithmic bands spanning `30 Hz..16 kHz` with fractional-bin power integration and spectral tilt (`-1.5 dB` to `+5.0 dB`).
- **Stage 1 (shared wideband RMS AGC)**: measures 4096-sample ring RMS against `-16.0 dBFS` (`0.35s` upward attack, `1.8s` downward release, instant snap after `1.5s` silence) and applies one scalar gain (`-12.0` to `+42.0 dB` on loopback, `+24.0 dB` max on room mic) across the FFT input. Quiet Windows volume levels (`-72 dBFS` gate) stay active without changing relative dB ratios between frequency columns.
- **Stage 2 (adaptive shared spectral window)**: tracks a shared ceiling and floor across the 20 tilt-adjusted band levels each frame (`[20/sens, 42/sens]` dB span, clamped inside `[14, 26]` min and `[24, 50]` max). Compressed mixes still fill all 6 keyboard rows while silent bands stay off.
- Turn it off anytime in the WebUI (`Auto-Gain: ON/OFF`, which also displays live applied dB) or via CLI (`rgbctl music auto_gain off`). When off, it falls back to the manual `global_ref_db` + fixed span mapping.
- **Palette sources and live album-art caching** (in `rust/crates/arco-effects/src/music.rs`, `rust/crates/arco-media/src/art_cache.rs`, and `rust/crates/arco-media/src/sync.rs`): extracts a 4-color ambient palette, bright `highlight_hex`, and 20 horizontal/vertical cover slices (`spectrum_cols` / `spectrum_top_cols`) so `music_spectrum` and `music_waterfall` color-code every bar and peak cap to the cover art without fading into dark backgrounds. Looks up missing cover art across Deezer, Apple iTunes Search, MusicBrainz + Cover Art Archive, and TheAudioDB. Caches played tracks and albums persistently at `~/.config/arcobocconotto/music_art_cache.json` (up to 2,000 tracks and 1,000 albums) so replays and other songs from the same album hit immediately. Inspect or reset via `rgbctl music cache [status|clear]` or `/api/music/cache`.
- Supports `auto`, `loopback`, `room_mic`, `line_in`, and `spotify_connect` (BPM-clock synthesis when audio is playing remotely).

## Per-game reactive themes and live screen color sync

Steam games route through the reactive `game_generative` engine (`rust/crates/arco-hid/src/game_theme.rs`, `rust/crates/arco-games/src/artwork.rs`, `rust/crates/arco-hid/src/screen_sampler.rs`, and `rust/crates/arco-effects/src/reactive.rs`):

- **Input-mode awareness**: each profile declares `pad`, `kbm`, or `hybrid`. Pad-primary titles (for example `STAR WARS: Galactic Racer`, `Forza Horizon 5`, `Rocket League`, `ELDEN RING`, `Hades`, `Hollow Knight`, `skate.`) keep WASD highlights off and turn the full 20x6 matrix into a reactive canvas with controller wave overlays. KBM-primary titles light movement, weapon, or hotbar keys and trigger mouse-click bursts. Hybrid profiles shift based on recent input.
- **12 mechanics profiles**: `podracer` (dual engine rails, lateral steering slipstream, airbrake crimson wash), `sim_racer` (RPM shift-light tach row), `arena_racer`, `fps_tactical`, `fps_arena`, `mecha`, `souls_action`, `open_world_hybrid`, `space_flight` (artificial horizon tilt), `builder_tactical`, `trick_arcade`, and `chill_audio_table`.
- **Steam artwork extraction**: reads local `<Steam>/appcache/librarycache/<appid>/` files (including nested hash subdirectories), skips neutral gray logo pixels, caches palettes per app ID outside config write locks, and fills `artwork_palette` for Steam entries (and full palettes for unknown games).
- **Live screen color sync (Windows)**: captures a `24x12` top-down DIBSection via Win32 GDI `COLORONCOLOR` `StretchBlt` at ~8 Hz only while a game effect is active, applies EMA smoothing, extracts 4 saturated level colors, and fades cleanly back to the bespoke and Steam artwork palette on dark/black frames. Toggle in the WebUI (`Screen Colors: ON/OFF`) or via `rgbctl games screen on|off|blend <0..100>`.
- **Local drives only**: `available_drives()` skips `DRIVE_REMOTE` network shares so unavailable mapped SMB drives never stall `games scan`.

## Hardware support

| Device | Transport | Notes |
| --- | --- | --- |
| OpenRGB SDK servers (host and guest) | TCP (`127.0.0.1:6742` / SSH tunnels) | RAM, GPU, motherboard, ARGB fan/case headers |
| Clevo per-key RGB keyboard (`048d:8910`) | USB HID (`20x6` matrix) | Direct per-key streaming, brightness floor/ceiling, idle sleep dimming |
| Clevo rear exhaust strips (`048d:8911`) | USB HID (`2x16` LEDs) | Thermal, scanner, wave, afterburner, or keyboard sync modes |
| Redragon K762 PRO (`126` LEDs) | USB HID / `redragon-bridge` | Wired USB priority with rate limiting and deduplication |
| Razer Basilisk V3 | OpenRGB / Razer HID | Logo, scroll wheel, and underglow strip zones |
| 8BitDo Ultimate 2 Wireless | USB / Bluetooth LE HID | Theme sync, reactive HUD, and wake-on-input |
| Thermals | NVML / InsydeDCHU (Windows) | CPU/GPU temperature and load telemetry for thermal/exhaust modes |

Note on ASUS Aura motherboard and ARGB headers: their firmware blanks briefly on every Direct-mode update. Hold-solid or hardware-native modes avoid flicker on those headers.

## CLI (`rgbctl`)

Config and auto-generated local API credentials live in `~/.config/arcobocconotto/` (`config.json`, `secrets.json`, `audio_music.json`, `state.json`). You can also override with `ARCOBOCCONOTTO_URL`, `ARCOBOCCONOTTO_KEY_ID`, and `ARCOBOCCONOTTO_API_SECRET`.

```sh
rgbctl status
rgbctl list
rgbctl start music_spectrum
rgbctl start weather_metrics
rgbctl stop                          # blackout mode
rgbctl resume                        # restore previous effect
rgbctl blackout                      # toggle blackout
rgbctl notify 00F0FF --style pulse --zones keyboard --duration 1800
rgbctl music auto_gain on            # or off
rgbctl music cache status            # or clear
rgbctl music source loopback         # auto | loopback | room_mic | line_in | spotify_connect
rgbctl music sensitivity 1.25
rgbctl music beat 1.35
rgbctl games scan
rgbctl games screen on               # or off, or blend 0..100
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

Android client docs, REST reference, pairing flow, and WebSocket protocol specs live in [docs/android/README.md](docs/android/README.md).

## Repository layout

```text
install.ps1                   Windows one-line installer and updater
install.sh                    Linux one-line installer (release tarball or source fallback)
rust/
  Cargo.toml                  Workspace manifest (12 crates, edition 2024)
  crates/
    arco-core/                Shared types, config, Argon2id/HMAC auth, pairing, notifications
    arco-hid/                 OpenRGB, Clevo 048d:8910/8911, Redragon, Razer, 8BitDo, thermals
    arco-audio/               WASAPI / PulseAudio capture, 4096-pt FFT, 2-stage auto-gain DSP
    arco-media/               SMTC / MPRIS metadata, album-art palette extraction, music sync
    arco-weather/             Ephemeris, optics, weather telemetry, alerts, semaphore/morse
    arco-games/               Steam/Epic/RetroArch/ES-DE scanner and foreground app tracker
    arco-effects/             145-theme catalog, 12 music modes, weather, reactive HUDs, engine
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
```

Package Windows release binaries (unsigned unless `-CertThumbprint` or `ARCO_CERT_THUMBPRINT` is set):

```powershell
powershell -ExecutionPolicy Bypass -File rust\dist\package.ps1
# Or with Authenticode signing and immediate install:
powershell -ExecutionPolicy Bypass -File rust\dist\package.ps1 -CertThumbprint <THUMBPRINT> -Deploy
```

Package and install on Linux:

```sh
bash rust/dist/install.sh --install
```

## License

MIT. See [LICENSE](LICENSE).
