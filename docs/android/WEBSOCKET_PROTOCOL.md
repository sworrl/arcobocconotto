# arcobocconotto 2-Way WebSocket Protocol

The WebSocket endpoint provides a bi-directional, full-duplex JSON stream between the **arcobocconotto Daemon** and the **Android App**.

---

## 1. Connection & Authentication

### Endpoint
* **URL**: `ws://<server-ip>:8000/ws?token=<auth_token>`
* **Secure TLS**: `wss://rgb.example.com/ws?token=<auth_token>`

### Authentication
Pass the 256-bit token issued during pairing in the query string `?token=<auth_token>` or via the `Authorization: Bearer <auth_token>` HTTP upgrade header.

---

## 2. Message Envelope Format

All frames are encoded as UTF-8 JSON text messages adhering to this envelope:

```json
{
  "type": "string",
  "id": "optional_client_request_id",
  "reply_to": "optional_reply_request_id",
  "payload": { ... }
}
```

---

## 3. Server-to-Client Messages (Pushes & Telemetry)

### 1. `welcome`
Sent immediately upon successful connection.
```json
{
  "type": "welcome",
  "payload": {
    "server_name": "arcobocconotto",
    "server_version": "2.1.0",
    "current_effect": "cyberpunk_city",
    "device_id": "dev_pixel-9-pro_3ba128",
    "device_name": "Pixel 9 Pro",
    "timestamp": 1787221108
  }
}
```

### 2. `status_change`
Broadcast whenever the active lighting effect changes.
```json
{
  "type": "status_change",
  "payload": {
    "current_effect": "evangelion_01"
  }
}
```

### 3. `audio_spectrum` (Live Equalizer Stream)
Broadcast at **30 FPS** while music/audio is playing. The Android app uses this to draw animated bouncing equalizer bars, glow rings, and beat pulses.
```json
{
  "type": "audio_spectrum",
  "payload": {
    "level": 0.58,
    "beat": 1.0,
    "bands": [
      0.88,
      0.65,
      0.42,
      0.31,
      0.22,
      0.49,
      0.71,
      0.85
    ]
  }
}
```
* `level`: RMS overall volume ($0.0 \text{ to } 1.0$).
* `beat`: Kick drum / transient spike ($1.0$ on hit, decaying smoothly to $0.0$).
* `bands`: 8 frequency bands (Sub-bass, Bass, Low-mids, Mids, High-mids, Presence, Brilliance, Air).

### 4. `notification_flash`
Broadcast whenever an alert flash is executed on the rig.
```json
{
  "type": "notification_flash",
  "payload": {
    "color": "5865F2",
    "style": "triple_flash",
    "zones": ["all"],
    "duration_ms": 1800
  }
}
```

### 5. `track_changed` (ID3 & Album Art Update)
Broadcast whenever track metadata or album art palette is updated.
```json
{
  "type": "track_changed",
  "payload": {
    "title": "Blinding Lights",
    "artist": "The Weeknd",
    "album": "After Hours",
    "genre": "Synthwave",
    "bpm": 171.0,
    "album_art_url": "https://i.scdn.co/image/ab67616d0000b2738863bc11d2aa12b54f5aeb36",
    "palette": ["#FF0055", "#00F0FF", "#FFE600", "#110022"],
    "style_hint": "music_synthwave_audio",
    "is_playing": true
  }
}
```

### 6. `weather_update` (Live Sky & Atmosphere)
Broadcast whenever meteorological conditions, temperature, or semaphore flags update.
```json
{
  "type": "weather_update",
  "payload": {
    "location": { "city": "New York, New York", "latitude": 40.7128, "longitude": -74.0060 },
    "current": {
      "temperature_f": 69.8,
      "feels_like_f": 69.3,
      "condition": "Partly Cloudy Night",
      "humidity_percent": 54,
      "wind_speed_mph": 2.7,
      "is_day": false
    },
    "semaphore": {
      "symbol": "FAIR-NIGHT",
      "meaning": "Clear Celestial Night"
    },
    "palette": ["1A1A3A", "4682B4", "C0C0C0", "000022"]
  }
}
```

### 7. `weather_alert` (Severe Weather Warning)
Broadcast on emergency weather alerts with Morse optical telegraph sequences.
```json
{
  "type": "weather_alert",
  "payload": {
    "id": "alert_1787223116",
    "event": "Tornado Warning",
    "severity": "emergency",
    "color_hex": "FF0033",
    "morse_code": "- --- .-. -. .- -.. ---   .-- .- .-. -. .. -. --."
  }
}
```

### 8. `ack` / `error`
Standard request responses.
```json
{
  "type": "ack",
  "reply_to": "req_eff_1",
  "payload": {
    "started": "cyberpunk_city"
  }
}
```

---

## 4. Client-to-Server Messages (Remote Controls)

### 1. `set_effect` (Start Theme or Effect)
```json
{
  "type": "set_effect",
  "id": "req_101",
  "payload": {
    "name": "synthwave_sunset",
    "args": []
  }
}
```

### 2. `set_color` (Set Solid Color)
```json
{
  "type": "set_color",
  "id": "req_102",
  "payload": {
    "color": "00F0FF"
  }
}
```
*(Or pass RGB integers: `{ "r": 0, "g": 240, "b": 255 }`)*

### 3. `notify` (Trigger Mobile Alert Flash)
```json
{
  "type": "notify",
  "id": "req_103",
  "payload": {
    "color": "25D366",
    "style": "triple_flash",
    "zones": ["all"],
    "duration_ms": 1800
  }
}
```

### 4. `blackout` / `stop` (Power Off)
```json
{
  "type": "blackout",
  "id": "req_104"
}
```

### 5. `set_track_metadata` (Push Active Track Info & ID3 Tags)
```json
{
  "type": "set_track_metadata",
  "id": "req_105",
  "payload": {
    "title": "Blinding Lights",
    "artist": "The Weeknd",
    "album": "After Hours",
    "genre": "Synthwave",
    "bpm": 171.0,
    "album_art_url": "https://i.scdn.co/image/ab67616d0000b2738863bc11d2aa12b54f5aeb36",
    "palette": ["#FF0055", "#00F0FF", "#FFE600", "#110022"],
    "style_hint": "music_synthwave_audio",
    "is_playing": true
  }
}
```

### 6. `set_album_palette` (Update Dynamic Visualizer Palette)
```json
{
  "type": "set_album_palette",
  "id": "req_106",
  "payload": {
    "palette": ["#FF0055", "#00F0FF", "#FFE600", "#110022"],
    "apply_mode": "ambient"
  }
}
```

### 5. `ping` / `pong` (Keep-Alive)
```json
{
  "type": "ping",
  "id": "ping_1"
}
```
*Server replies with:*
```json
{
  "type": "pong",
  "reply_to": "ping_1",
  "payload": { "timestamp": 1787221108 }
}
```

---

## 5. Reconnection & Resilience Guidelines

1. **Heartbeat Interval**: Send `ping` every **25 seconds** if no other frames are sent.
2. **Read Timeout**: If no frame is received within **60 seconds**, assume network dropped and reconnect.
3. **Exponential Backoff with Jitter**:
   * Initial retry delay: $1.0\text{s}$
   * Backoff multiplier: $1.5\times$ (max $30\text{s}$)
   * Add $\pm 20\%$ randomized jitter to prevent thundering herd.
