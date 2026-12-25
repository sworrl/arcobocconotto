# arcobocconotto Android Companion App Specification & Development Guide

This guide provides the complete architectural blueprint, protocol specifications, API documentation, and reference code for developing the native **arcobocconotto Android Companion App**.

---

## 1. System Overview

The **arcobocconotto Android App** serves as the wireless remote controller, live audio visualizer screen, and notification synchronizer for the centralized **arcobocconotto RGB Lighting Fleet**.

```mermaid
graph TD
    subgraph "Android Device"
        App[Android App / Jetpack Compose]
        NSD[mDNS Discovery]
        SecStore[EncryptedSharedPreferences]
        WSClient[WebSocket Coroutine Client]
        HTTPClient[OkHttp REST Client]
    end

    subgraph "Local Network (WiFi / LAN)"
        mDNS["_arcobocconotto._tcp (Port 8000)"]
    end

    subgraph "arcobocconotto Controller (CT 100)"
        Daemon[arcobocconotto Daemon]
        PairMgr[Pairing Manager / SAS 6-Digit PIN]
        WSHub[WebSocket Hub / Event Broker]
        REST[REST API / Bearer & HMAC Auth]
        Engine[Effects & Motion Physics Engine]
    end

    subgraph "Hardware Rig"
        RAM[ENE 4x DRAM]
        GPU[ASUS Aura GPU]
        KBD[Redragon K762 PRO 126-LED]
        Mouse[Razer Basilisk V3 11-LED]
        Fans[ARGB Headers & Case Fans]
    end

    NSD -->|Locate Service| mDNS
    mDNS --> Daemon
    App -->|Pairing Handshake| PairMgr
    SecStore -->|Store Auth Token| WSClient
    WSClient <-->|2-Way Realtime Comms /ws| WSHub
    HTTPClient -->|REST Controls /api/*| REST
    REST --> Engine
    WSHub --> Engine
    Engine --> RAM
    Engine --> GPU
    Engine --> KBD
    Engine --> Mouse
    Engine --> Fans
```

---

## 2. Key App Features to Build

### 1. Bluetooth-Style Network Pairing ("Pair like BT")
* **Zero-Configuration Discovery**: Automatic discovery via Android `NsdManager` (`_arcobocconotto._tcp.local`) with manual IP fallback.
* **6-Digit Numeric Comparison Code (SAS)**: Both the Android app and the Desktop / Web UI display the exact same 6-digit verification code (e.g. `482-915`) for visual confirmation.
* **Encrypted Credential Storage**: Upon verification, the server issues a 256-bit secure Bearer token stored in Android `EncryptedSharedPreferences` / KeyStore.

### 2. Live Dashboard & Fleet Remote
* **Real-time Status Sync**: Live WebSocket state stream showing currently active effect, speed, args, and color palette.
* **One-Tap Blackout / Power**: Quick toggle to power off all LEDs or wake to the previous preset.
* **Global Brightness / Intensity**: Real-time slider controlling overall fleet illumination intensity.

### 3. 100+ Bespoke Theme Browser
* **Interactive Category Pills**: Filter by *Cyberpunk & Sci-Fi*, *Anime & Vocaloid*, *Gaming Legends*, *Cosmic & Space*, *Neon & Music*, *Nature*, etc.
* **Real-time Search Bar**: Filter themes by name, description, or color tag.
* **Multi-Color Preview Swatches**: Renders authentic multi-stop gradient pills for every theme.
* **Instant Activation**: Tap to launch any theme instantly across the rig.

### 4. Real-time Music Visualizer Screen
* **Live 8-Band Equalizer Stream**: 30 FPS WebSocket feed of frequency bands (Sub-bass, Bass, Low-mids, Mids, High-mids, Presence, Brilliance, Air) and Beat transients.
* **Audio Visualizer Themes**: Select from 10 bespoke music visualizers (*RGB Spectrum Equalizer*, *Bass Kick Strobe Pulse*, *Cyberpunk Neon Equalizer*, *Analog Studio VU Meter*, *Miku Concert Live Rhythm*, *Outrun Waveform*, etc.).
* **Spotify Auto-Mode Toggle**: Switch on/off the automatic Spotify detection that enters music mode and restores previous lighting when Spotify stops.

### 5. Granular Zone & Color Picker
* **Interactive Rig Diagram**: Visual interactive map of RAM, GPU, Case Fans, Motherboard, Redragon Keyboard, and Razer Mouse.
* **Custom Color Palette**: HSV color wheel, hex code write-in, and 12 curated solid presets (*Crypton Teal*, *Hot Magenta*, *Electric Purple*, *Golden Amber*, etc.).

### 6. Mobile Notification RGB Synchronizer
* **Phone Event Lighting**: Trigger customizable RGB flash patterns on the PC rig when the phone receives:
  * Incoming Phone Calls
  * SMS & Messaging apps (WhatsApp, Signal, Telegram)
  * Priority alarms & timers

### 7. Continuous Atmospheric Weather Engine & Nonverbal Semaphore Signaling
* **Always-On Realtime Weather Engine**:
  * Ingests Open-Meteo observations & NWS forecast models (Temperature, Feels-Like, Humidity, Pressure, Wind Speed & Gusts, Cloud Canopy, Precipitation).
  * Auto-geolocates via IP or accepts mobile phone GPS coordinates (`POST /api/weather`).
* **Nonverbal Communication & Semaphore Aspect Signals**:
  * **Optical Semaphore (Flag Semaphore & Maritime Pennants)**: Dynamic angular vector signaling (e.g. `FAIR-DAY`, `RAIN-FALL`, `FROST-COLD`, `STORM-WARN`) rendered directly across the physical hardware zones.
  * **Optical Morse Code Telegraphy**: High-priority alert dits & dahs (e.g. `TOR` for Tornado, `FLD` for Flood, `SOS`) broadcast on mouse scroll wheels and keyboard matrix.
  * **Aviation METAR Flight Categories & Thermal Spectrums**: Intuitive temperature heatmaps across RAM sticks and celestial sun/moon vectors on GPU.
* **Severe Weather Warning System**:
  * Immediate triple-flash emergency broadcast on Tornado, Flash Flood, Blizzard, or Severe Thunderstorm warnings.
  * Dedicated atmospheric lighting modes: `weather_live`, `weather_thunderstorm`, `weather_blizzard`, `weather_rain`, `weather_aurora_solar`, and `weather_semaphore`.

---

## 3. Recommended Android Tech Stack

* **Language**: Kotlin 2.0+
* **UI Framework**: Jetpack Compose with Material 3
* **Concurrency**: Kotlin Coroutines & `StateFlow` / `SharedFlow`
* **Networking & WebSockets**: OkHttp 4.12+ (or Ktor Client)
* **JSON Serialization**: `kotlinx.serialization` (or Moshi)
* **Security & Storage**: AndroidX Security (`EncryptedSharedPreferences` backed by Android KeyStore)
* **Service Discovery**: Android `NsdManager` (Network Service Discovery for mDNS)

---

---

## 4. Live Environment & Connection Strings

Use these exact connection strings and parameters for developing, pairing, and testing the Android client:

### Primary Server Endpoints (Daemon on Proxmox CT 100)
| Target / Service | Connection String / URL | Protocol | Notes |
| :--- | :--- | :--- | :--- |
| **Local LAN REST Base URL** | `http://192.0.2.10:8000` | HTTP | Sub-millisecond latency on local WiFi |
| **Local LAN WebSocket URL** | `ws://192.0.2.10:8000/ws` | WS | Full duplex real-time event & audio stream |
| **Public HTTPS REST URL** | `https://rgb.example.com` | HTTPS | Secure reverse proxy for remote access |
| **Public WSS WebSocket URL** | `wss://rgb.example.com/ws` | WSS | Secure WebSocket via Cloudflare / Nginx |
| **mDNS Service Type** | `_arcobocconotto._tcp.local` | mDNS / DNS-SD | Port `8000`, auto-discovered by `NsdManager` |

### Pre-Configured HMAC / Direct API Key (Optional)
If connecting directly without the interactive pairing flow:
* **`X-Api-Key-Id`**: `local-cli`
* **`API_SECRET`**: `50c41ac450a673b3c51b6e629eb58773190ee0d5aea7e170ed5731e620e00ab9a935af4849f7357f3a2714e0f70116b9605120ac8b67d29618670a9421cd1e58`

### Hardware Zone Map (17 Zones, 150+ LEDs)
| Zone Index | Device Description | LED Count | Hardware Location / Transport |
| :--- | :--- | :--- | :--- |
| **0 .. 3** | ENE DRAM x4 Sticks | 5 LEDs × 4 = 20 | Host (`192.0.2.20:6742` $\rightarrow$ tunnel `7743`) |
| **4** | ASUS Aura GPU | 1 LED | Guest (`192.0.2.21:6742` $\rightarrow$ tunnel `7742`) |
| **5 .. 7** | Razer Basilisk V3 (Logo, Wheel, Underglow) | 11 LEDs (1+1+9) | Guest (`192.0.2.21:6742` $\rightarrow$ tunnel `7742`) |
| **8** | Case Fans (Mobo ARGB Header 1) | 16 LEDs | Guest (`192.0.2.21:6742` $\rightarrow$ tunnel `7742`) |
| **9** | Motherboard Onboard Aura | 2 LEDs | Guest (`192.0.2.21:6742` $\rightarrow$ tunnel `7742`) |
| **10 .. 11** | Mobo ARGB Headers 2 & 3 | 16 LEDs × 2 = 32 | Guest (`192.0.2.21:6742` $\rightarrow$ tunnel `7742`) |
| **12 .. 15** | Aura Addressable Box Headers 1-4 | 16 LEDs × 4 = 64 | Guest (`192.0.2.21:6742` $\rightarrow$ tunnel `7742`) |
| **16** | Redragon K762 PRO Keyboard | 126 LEDs (21×6 grid) | Guest USB HID (`192.0.2.21:7744` $\rightarrow$ tunnel `7744`) |

---

## 5. Documentation Index

* [Pairing Specification (`PAIRING_SPEC.md`)](PAIRING_SPEC.md): Complete step-by-step Bluetooth-like network pairing handshake.
* [REST API Reference (`API_REFERENCE.md`)](API_REFERENCE.md): Full OpenAPI endpoint specifications, schemas, and error codes.
* [WebSocket 2-Way Protocol (`WEBSOCKET_PROTOCOL.md`)](WEBSOCKET_PROTOCOL.md): Bi-directional JSON message catalog, event streams, and reconnection policies.
* [Kotlin Client Reference Implementation (`android_client_reference.kt`)](android_client_reference.kt): Ready-to-use production Kotlin implementation.
