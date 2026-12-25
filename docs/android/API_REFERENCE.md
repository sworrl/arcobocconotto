# arcobocconotto REST API Reference for Android

This document specifies the complete REST API for the **arcobocconotto RGB Controller**. All endpoints accept and return `application/json`.

---

## Live Connection Strings & Endpoints

| Environment | Base URL | WebSocket URL | Latency | Description |
| :--- | :--- | :--- | :--- | :--- |
| **Local WiFi / LAN (Direct)** | `http://192.0.2.10:8000` | `ws://192.0.2.10:8000/ws` | `< 1ms` | **Recommended for Android App on home WiFi** |
| **Public HTTPS / WSS** | `https://rgb.example.com` | `wss://rgb.example.com/ws` | `~15ms` | Remote access via reverse proxy / Cloudflare |

### Authentication Methods

#### 1. Paired Mobile Bearer Token (Standard Mobile Auth)
Pass the token returned from `/api/pair/verify`:
```http
Authorization: Bearer <auth_token>
```
*Quick Curl Test with Bearer Token:*
```bash
curl -H "Authorization: Bearer <auth_token>" http://192.0.2.10:8000/api/status
```

#### 2. Pre-Shared HMAC-SHA512 (Direct / Scripting Auth)
* Key ID: `local-cli`
* Secret: `50c41ac450a673b3c51b6e629eb58773190ee0d5aea7e170ed5731e620e00ab9a935af4849f7357f3a2714e0f70116b9605120ac8b67d29618670a9421cd1e58`
* Required Headers:
  * `X-Api-Key-Id`: `local-cli`
  * `X-Timestamp`: `<unix_timestamp>`
  * `X-Signature`: `HMAC-SHA512(Secret, timestamp + "\n" + method + "\n" + path + "\n" + sha512(body))`

---

## 1. Mobile Pairing Endpoints

### `POST /api/pair/init` [Public]
Initiates a new pairing session and generates a 6-digit numeric comparison code.

* **Request Body**:
```json
{
  "client_id": "c9a8f21e-7b54-4a0e-91c2-3e2840b12d55",
  "device_name": "Pixel 9 Pro",
  "platform": "Android 15",
  "app_version": "1.0.0"
}
```
* **Response (HTTP 200 OK)**:
```json
{
  "session_id": "sess_b719d9e649895d9e3aaa108f1e9fb173",
  "code": "482915",
  "display_code": "482-915",
  "expires_in": 120,
  "server_name": "arcobocconotto"
}
```

---

### `POST /api/pair/verify` [Public]
Verifies the 6-digit code and provisions permanent client credentials.

* **Request Body**:
```json
{
  "session_id": "sess_b719d9e649895d9e3aaa108f1e9fb173",
  "code": "482915"
}
```
* **Response (HTTP 200 OK)**:
```json
{
  "status": "paired",
  "device_id": "dev_pixel-9-pro_3ba128",
  "device_name": "Pixel 9 Pro",
  "api_key_id": "android-dev_pixel-9-pro_3ba128",
  "auth_token": "67108598de3cc4f3805c2734f154347b80ba529d65c12ee915b7dccf972b4c87",
  "server_version": "2.1.0",
  "ws_endpoint": "/ws"
}
```

---

## 2. Lighting & Dynamic Zone Endpoints

### `GET /api/status` [Authenticated]
Returns the currently running effect and the complete live dynamic zone map.

* **Response (HTTP 200 OK)**:
```json
{
  "current_effect": "miku_magical_mirai",
  "zones": [
    { "index": 0, "name": "Host RAM Stick 1 (ENE DRAM)", "device_type": "ram", "target": "host", "led_count": 5, "is_connected": true },
    { "index": 4, "name": "ASUS Aura GPU", "device_type": "gpu", "target": "guest", "led_count": 1, "is_connected": true },
    { "index": 8, "name": "Case ARGB Fans (Mobo Header 1)", "device_type": "fan", "target": "guest", "led_count": 16, "is_connected": true },
    { "index": 16, "name": "Redragon K762 PRO Keyboard (21x6 Grid)", "device_type": "keyboard", "target": "keyboard", "led_count": 126, "is_connected": true }
  ]
}
```

---

### `GET /api/fleet/zones` (or `GET /api/zones`) [Authenticated]
**IMPORTANT FOR ANDROID CLIENT**: Query this endpoint (or inspect the WebSocket `welcome` payload) dynamically to render the mobile rig zone UI. **Do NOT hardcode the zone indices or LED counts in Android code!**

* **Response (HTTP 200 OK)**:
```json
{
  "total_zones": 17,
  "zones": [
    { "index": 0, "name": "Host RAM Stick 1 (ENE DRAM)", "device_type": "ram", "target": "host", "led_count": 5, "is_connected": true, "device_id": 0, "zone_id": 0 },
    { "index": 1, "name": "Host RAM Stick 2 (ENE DRAM)", "device_type": "ram", "target": "host", "led_count": 5, "is_connected": true, "device_id": 1, "zone_id": 0 },
    { "index": 2, "name": "Host RAM Stick 3 (ENE DRAM)", "device_type": "ram", "target": "host", "led_count": 5, "is_connected": true, "device_id": 2, "zone_id": 0 },
    { "index": 3, "name": "Host RAM Stick 4 (ENE DRAM)", "device_type": "ram", "target": "host", "led_count": 5, "is_connected": true, "device_id": 3, "zone_id": 0 },
    { "index": 4, "name": "ASUS Aura GPU", "device_type": "gpu", "target": "guest", "led_count": 1, "is_connected": true, "device_id": 0, "zone_id": 0 },
    { "index": 5, "name": "Razer Basilisk V3 Logo", "device_type": "mouse", "target": "guest", "led_count": 1, "is_connected": true, "device_id": 1, "zone_id": 0 },
    { "index": 6, "name": "Razer Basilisk V3 Scroll Wheel", "device_type": "mouse", "target": "guest", "led_count": 1, "is_connected": true, "device_id": 1, "zone_id": 1 },
    { "index": 7, "name": "Razer Basilisk V3 Underglow Strip", "device_type": "mouse", "target": "guest", "led_count": 9, "is_connected": true, "device_id": 1, "zone_id": 2 },
    { "index": 8, "name": "Case ARGB Fans (Mobo Header 1)", "device_type": "fan", "target": "guest", "led_count": 16, "is_connected": true, "device_id": 3, "zone_id": 1 },
    { "index": 9, "name": "Motherboard Onboard Aura", "device_type": "mobo", "target": "guest", "led_count": 2, "is_connected": true, "device_id": 3, "zone_id": 0 },
    { "index": 10, "name": "Mobo ARGB Header 2", "device_type": "fan", "target": "guest", "led_count": 16, "is_connected": true, "device_id": 3, "zone_id": 2 },
    { "index": 11, "name": "Mobo ARGB Header 3", "device_type": "fan", "target": "guest", "led_count": 16, "is_connected": true, "device_id": 3, "zone_id": 3 },
    { "index": 12, "name": "Aura Addressable Box Header 1", "device_type": "fan", "target": "guest", "led_count": 16, "is_connected": true, "device_id": 2, "zone_id": 0 },
    { "index": 13, "name": "Aura Addressable Box Header 2", "device_type": "fan", "target": "guest", "led_count": 16, "is_connected": true, "device_id": 2, "zone_id": 1 },
    { "index": 14, "name": "Aura Addressable Box Header 3", "device_type": "fan", "target": "guest", "led_count": 16, "is_connected": true, "device_id": 2, "zone_id": 2 },
    { "index": 15, "name": "Aura Addressable Box Header 4", "device_type": "fan", "target": "guest", "led_count": 16, "is_connected": true, "device_id": 2, "zone_id": 3 },
    { "index": 16, "name": "Redragon K762 PRO Keyboard (21x6 Grid)", "device_type": "keyboard", "target": "keyboard", "led_count": 126, "is_connected": true, "device_id": 0, "zone_id": 0 }
  ]
}
```

---

### `POST /api/zone/{index}/color` [Authenticated]
Sets the color for a single specific dynamic zone.

* **Path Parameter**: `index` (0 to 16)
* **Request Body**:
```json
{
  "color": "#39C5BB"
}
```
*(Or per-LED array: `{ "colors": ["#39C5BB", "#FF007F", "#39C5BB", ...] }`)*
* **Response (HTTP 200 OK)**:
```json
{
  "ok": true,
  "zone_index": 8,
  "zone_name": "Case ARGB Fans (Mobo Header 1)",
  "led_count": 16
}
```

---

### `GET /api/effects` [Authenticated]
Returns the complete list of built-in effects, 100 bespoke curated themes, and 10 music visualizers.

* **Response (HTTP 200 OK)**:
```json
{
  "effects": [
    "arcobocconotto_master",
    "argb_runner",
    "audio_push",
    "blade_runner",
    "breathe",
    "chaser",
    "cyberpunk_city",
    "matrix_rain",
    "music_spectrum",
    "music_bass_pulse",
    "off",
    "solid"
  ],
  "themes": [
    {
      "id": "cyberpunk_city",
      "name": "Night City (Cyberpunk 2077)",
      "category": "Cyberpunk & Sci-Fi",
      "description": "High-contrast neon yellow, trauma team cyan, hot magenta, and deep night cobalt",
      "palette_hex": ["FFE600", "00F0FF", "FF007F", "001133"]
    },
    {
      "id": "music_spectrum",
      "name": "RGB Spectrum Equalizer",
      "category": "🎵 Music & Visualizer",
      "description": "Full-frequency 8-band equalizer mapped spatially across Fans, RAM, GPU, Keyboard, and Mouse",
      "palette_hex": ["FF0000", "FF7700", "FFFF00", "00FF00", "00FFFF", "0055FF", "8800FF", "FF007F"]
    }
  ]
}
```

---

### `POST /api/effect/{name}` [Authenticated]
Starts a specified lighting effect or theme.

* **Path Parameter**: `name` (e.g. `cyberpunk_city`, `solid`, `music_bass_pulse`)
* **Query Parameters** (optional):
  * `args`: Array of string arguments (e.g. `?args=00F0FF` for solid color)
* **Response (HTTP 200 OK)**:
```json
{
  "started": "cyberpunk_city",
  "args": null
}
```

---

### `POST /api/stop` [Authenticated]
Halts active lighting and blacks out all hardware LEDs.

* **Response (HTTP 200 OK)**:
```json
{
  "stopped": true
}
```

---

### `POST /api/notify` [Authenticated]
Triggers an alert flash on the PC rig (ideal for mobile notification forwarders).

* **Request Body**:
```json
{
  "color": "FF0055",
  "style": "triple_flash",
  "zones": ["all"],
  "duration_ms": 1800
}
```
* **Styles**: `pulse`, `double_strobe`, `triple_flash`, `solid`, `comet`, `rainbow`
* **Zones**: `all`, `fans`, `ram`, `mouse`, `keyboard`, `mobo`, `gpu`, `peripherals`, `desk`
* **Response (HTTP 200 OK)**:
```json
{
  "notified": true,
  "color": "FF0055",
  "style": "triple_flash",
  "zones": ["all"],
  "duration_ms": 1800
}
```

---

### `POST /api/audio` [Authenticated]
Pushes real-time audio FFT analysis to drive music visualizer themes.

* **Request Body**:
```json
{
  "level": 0.65,
  "beat": 1.0,
  "bands": [0.85, 0.62, 0.45, 0.38, 0.29, 0.51, 0.74, 0.88]
}
```
* **Response (HTTP 200 OK)**:
```json
{
  "ok": true
}
```

---

### `POST /api/music/track` [Authenticated]
Ingests live track metadata, ID3 tags, BPM, and dominant album art palette from the Android media player or desktop.

* **Request Body**:
```json
{
  "title": "Blinding Lights",
  "artist": "The Weeknd",
  "album": "After Hours",
  "genre": "Synthwave",
  "bpm": 171.0,
  "energy": 0.85,
  "duration_ms": 200040,
  "album_art_url": "https://i.scdn.co/image/ab67616d0000b2738863bc11d2aa12b54f5aeb36",
  "palette": ["#FF0055", "#00F0FF", "#FFE600", "#110022"],
  "style_hint": "music_synthwave_audio",
  "is_playing": true,
  "source": "android_app"
}
```
* **Response (HTTP 200 OK)**:
```json
{
  "ok": true,
  "title": "Blinding Lights",
  "artist": "The Weeknd",
  "genre": "Synthwave",
  "style_hint": "music_synthwave_audio",
  "palette": ["#FF0055", "#00F0FF", "#FFE600", "#110022"]
}
```

---

### `GET /api/music/track` [Authenticated]
Returns the currently active track metadata and extracted album art palette.

* **Response (HTTP 200 OK)**:
```json
{
  "title": "Blinding Lights",
  "artist": "The Weeknd",
  "album": "After Hours",
  "genre": "Synthwave",
  "bpm": 171.0,
  "energy": 0.85,
  "duration_ms": 200040,
  "album_art_url": "https://i.scdn.co/image/ab67616d0000b2738863bc11d2aa12b54f5aeb36",
  "palette": ["#FF0055", "#00F0FF", "#FFE600", "#110022"],
  "style_hint": "music_synthwave_audio",
  "is_playing": true,
  "source": "android_app",
  "last_update": "2026-08-20T10:24:11Z"
}
```

---

### `POST /api/music/palette` [Authenticated]
Applies a custom extracted album art color palette dynamically across all music visualizers or as static ambient lighting.

* **Request Body**:
```json
{
  "palette": ["#FF0055", "#00F0FF", "#FFE600", "#110022"],
  "apply_mode": "ambient"
}
```
* `apply_mode`: `"visualizer"` (updates music visualizers in real-time) or `"ambient"` (activates `album_art_ambient` soft ambient projection).
* **Response (HTTP 200 OK)**:
```json
{
  "ok": true,
  "palette": ["#FF0055", "#00F0FF", "#FFE600", "#110022"]
}
```

---

## 3. Atmospheric Weather & Optical Semaphore Endpoints

### `GET /api/weather` [Authenticated]
Returns real-time high-resolution meteorological observations, current sky conditions, severe alerts, optical semaphore aspect, and dynamic hardware color palette.

* **Response (HTTP 200 OK)**:
```json
{
  "location": {
    "city": "New York, New York",
    "region": "New Mexico",
    "country": "United States",
    "latitude": 40.7128,
    "longitude": -74.0060,
    "timezone": "America/Denver"
  },
  "current": {
    "temperature_c": 21.0,
    "temperature_f": 69.8,
    "feels_like_c": 20.7,
    "feels_like_f": 69.3,
    "humidity_percent": 54,
    "pressure_hpa": 1014.2,
    "wind_speed_kmh": 4.3,
    "wind_speed_mph": 2.7,
    "wind_direction_deg": 180,
    "wind_gusts_mph": 5.1,
    "cloud_cover_percent": 30,
    "precipitation_mm": 0.0,
    "weather_code": 2,
    "is_day": false,
    "condition": "Partly Cloudy Night",
    "condition_category": "cloudy_night",
    "last_updated": "2026-08-20T10:51:53Z"
  },
  "semaphore": {
    "symbol": "FAIR-NIGHT",
    "left_angle": 45.0,
    "right_angle": 315.0,
    "primary_hex": "4B0082",
    "accent_hex": "00F0FF",
    "meaning": "Clear Celestial Night"
  },
  "alerts": [],
  "palette": ["1A1A3A", "4682B4", "C0C0C0", "000022"]
}
```

---

### `POST /api/weather` [Authenticated]
Allows the Android app to push phone GPS location, barometric pressure, and ambient sensor readings directly to the rig.

* **Request Body**: Accepts full `WeatherData` JSON structure.
* **Response (HTTP 200 OK)**: `{ "ok": true }`

---

### `POST /api/weather/alert` [Authenticated]
Injects a severe weather advisory/warning and triggers an immediate optical strobe flash on the rig with optical Morse code broadcast.

* **Request Body**:
```json
{
  "event": "Tornado Warning",
  "severity": "emergency",
  "color_hex": "FF0033",
  "morse_code": "- --- .-. -. .- -.. ---   .-- .- .-. -. .. -. --."
}
```
* **Response (HTTP 200 OK)**: Returns created alert object.

---

### `DELETE /api/weather/alert` [Authenticated]
Clears active severe weather alerts.

* **Response (HTTP 200 OK)**: `{ "ok": true }`

---

## 3. Device Management Endpoints

### `GET /api/devices` [Authenticated]
Lists all paired mobile and external client devices.

* **Response (HTTP 200 OK)**:
```json
{
  "devices": [
    {
      "id": "dev_pixel-9-pro_3ba128",
      "name": "Pixel 9 Pro",
      "platform": "Android 15",
      "app_version": "1.0.0",
      "key_id": "android-dev_pixel-9-pro_3ba128",
      "paired_at": "2026-08-20T10:18:04Z",
      "last_seen": "2026-08-20T10:19:30Z",
      "last_ip": "192.0.2.21"
    }
  ]
}
```

---

### `DELETE /api/devices/{id}` [Authenticated]
Revokes an existing paired device.

* **Path Parameter**: `id` (e.g. `dev_pixel-9-pro_3ba128`)
* **Response (HTTP 200 OK)**:
```json
{
  "revoked": true
}
```

---

### `POST /api/devices/{id}/rename` [Authenticated]
Renames a paired device.

* **Request Body**: `{ "name": "Work Pixel 9" }`
* **Response (HTTP 200 OK)**:
```json
{
  "renamed": true
}
```
