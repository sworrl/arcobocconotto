# Bluetooth-Style Network Pairing Specification ("Pair like BT")

This document specifies the secure, zero-friction pairing protocol between the **arcobocconotto Daemon** and the **Android Companion App**. The protocol mirrors modern Bluetooth Numeric Comparison (SAS / Short Authentication String) pairing over local IP networks (WiFi / LAN).

---

## 1. Sequence Diagram

```mermaid
sequenceDiagram
    autonumber
    participant Android as Android App
    participant Server as arcobocconotto Daemon
    participant User as Desktop User / System Tray

    Note over Android,Server: Phase 1: Network Discovery
    Android->>Server: mDNS Query: _arcobocconotto._tcp.local
    Server-->>Android: mDNS Response: 192.0.2.10:8000 (arcobocconotto Rig)

    Note over Android,Server: Phase 2: Pairing Initiation
    Android->>Server: POST /api/pair/init { client_id, device_name, platform, app_version }
    Server->>Server: Generate session_id & 6-digit Code (e.g. 482915, TTL=120s)
    Server->>User: Desktop Alert: "Android 'Pixel 9 Pro' wants to pair. Code: 482-915"
    Server-->>Android: HTTP 200 { session_id, code: "482915", display_code: "482-915", expires_in: 120 }

    Note over Android,User: Phase 3: Visual Confirmation ("Pair like BT")
    Android->>Android: Display modal: "Confirm Code: 482-915"
    User->>Android: User verifies code matches on both PC and Phone, taps [Pair]

    Note over Android,Server: Phase 4: Verification & Token Issuance
    Android->>Server: POST /api/pair/verify { session_id, code: "482915" }
    Server->>Server: Validate session & code, Generate 256-bit Auth Token
    Server->>Server: Persist device in paired_devices.json
    Server-->>Android: HTTP 200 { status: "paired", device_id, auth_token, ws_endpoint: "/ws" }
    Android->>Android: Store auth_token securely in EncryptedSharedPreferences

    Note over Android,Server: Phase 5: Authenticated Live WebSocket Session
    Android->>Server: WebSocket Connect: ws://<server>:8000/ws?token=<auth_token>
    Server-->>Android: WS Frame { type: "welcome", payload: { current_effect, ... } }
```

---

## 2. Protocol Phases & Endpoints

### Phase 1: Network Discovery (mDNS / Zeroconf)
* **Service Type**: `_arcobocconotto._tcp.local`
* **Port**: `8000` (or configured HTTP API port)
* **TXT Records**:
  * `name`: Friendly host name (e.g. `Arcobocconotto RGB Rig`)
  * `version`: Daemon version (e.g. `2.1.0`)
  * `id`: Unique host identifier (e.g. `ct100-arcobocconotto`)
* **Fallback**: The Android app must also allow manual entry of `IP:Port` or Hostname URL (e.g. `http://192.0.2.10:8000` or `https://rgb.example.com`).

---

### Phase 2: Pairing Initiation (`POST /api/pair/init`)
The Android app calls this unauthenticated endpoint to request a new pairing session.

#### Request
* **Endpoint**: `POST /api/pair/init`
* **Headers**: `Content-Type: application/json`
* **Body**:
```json
{
  "client_id": "c9a8f21e-7b54-4a0e-91c2-3e2840b12d55",
  "device_name": "Pixel 9 Pro",
  "platform": "Android 15",
  "app_version": "1.0.0"
}
```

#### Response (HTTP 200 OK)
```json
{
  "session_id": "sess_b719d9e649895d9e3aaa108f1e9fb173",
  "code": "482915",
  "display_code": "482-915",
  "expires_in": 120,
  "server_name": "arcobocconotto"
}
```

#### Behavior:
1. Server generates a cryptographically random 6-digit numeric code (`000000` to `999999`) and a session ID (`sess_<hex32>`).
2. Server stores the session in memory with a **120-second TTL**.
3. Server emits a desktop notification / prompt on the host machine:
   `"Android Device Pairing Request: 'Pixel 9 Pro' wants to connect. Pairing Code: 482-915"`

---

### Phase 3: Visual Confirmation ("Pair like BT")
* Both the Android app screen and the host PC screen display the exact same 6-digit code `482-915`.
* The user checks that the code on the phone matches the code displayed by the desktop system tray notification.
* The user taps **"Confirm / Pair"** on the Android app (or enters the code if manual entry mode is used).

---

### Phase 4: Verification & Provisioning (`POST /api/pair/verify`)
The Android app submits the session ID and code to finalize pairing.

#### Request
* **Endpoint**: `POST /api/pair/verify`
* **Headers**: `Content-Type: application/json`
* **Body**:
```json
{
  "session_id": "sess_b719d9e649895d9e3aaa108f1e9fb173",
  "code": "482915"
}
```

#### Response (HTTP 200 OK)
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

#### Error Responses:
* `HTTP 401 Unauthorized` `{ "error": "invalid verification code" }`
* `HTTP 401 Unauthorized` `{ "error": "pairing session has expired (TTL 120s)" }`
* `HTTP 400 Bad Request` `{ "error": "missing session_id or code" }`

---

## 3. Storage & Subsequent Authentication

### Android KeyStore & Token Storage
Upon successful pairing:
1. Save `auth_token`, `device_id`, `api_key_id`, and `server_url` into Android **`EncryptedSharedPreferences`**:
   ```kotlin
   val masterKey = MasterKey.Builder(context)
       .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
       .build()

   val sharedPreferences = EncryptedSharedPreferences.create(
       context,
       "arcobocconotto_secure_prefs",
       masterKey,
       EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
       EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM
   )
   ```

### Authenticating Future Requests
* **REST Calls**: Include header `Authorization: Bearer <auth_token>`.
* **WebSocket**: Connect to `ws://<server>:8000/ws?token=<auth_token>` (or send `Authorization: Bearer <auth_token>` during handshake).

---

## 4. Device Revocation & Unpairing

* To unpair from the phone: Android app simply clears its local `EncryptedSharedPreferences`.
* To revoke from the host: Desktop user or CLI runs `rgbctl devices revoke <device_id>` or calls `DELETE /api/devices/{id}`.
