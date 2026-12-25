package com.example.arcobocconotto.network

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import okhttp3.*
import java.io.IOException
import java.util.UUID
import java.util.concurrent.TimeUnit

// --- Connection Constants ---

object ArcobocconottoConfig {
    const val DEFAULT_LAN_URL = "http://192.0.2.10:8000"
    const val DEFAULT_LAN_WS = "ws://192.0.2.10:8000/ws"
    const val PUBLIC_HTTPS_URL = "https://rgb.example.com"
    const val PUBLIC_WSS_WS = "wss://rgb.example.com/ws"
    const val MDNS_SERVICE_TYPE = "_arcobocconotto._tcp"
    const val DEFAULT_PORT = 8000
}

// --- Models ---

@Serializable
data class PairInitRequest(
    val client_id: String,
    val device_name: String,
    val platform: String,
    val app_version: String
)

@Serializable
data class PairInitResponse(
    val session_id: String,
    val code: String,
    val display_code: String,
    val expires_in: Int,
    val server_name: String
)

@Serializable
data class PairVerifyRequest(
    val session_id: String,
    val code: String
)

@Serializable
data class PairVerifyResponse(
    val status: String,
    val device_id: String,
    val device_name: String,
    val api_key_id: String,
    val auth_token: String,
    val server_version: String,
    val ws_endpoint: String
)

@Serializable
data class WSMessage(
    val type: String,
    val id: String? = null,
    val reply_to: String? = null,
    val payload: kotlinx.serialization.json.JsonElement? = null
)

@Serializable
data class AudioSpectrum(
    val level: Float,
    val beat: Float,
    val bands: List<Float>
)

@Serializable
data class NotificationEvent(
    val color: String,
    val style: String,
    val zones: List<String>? = null,
    val duration_ms: Int = 1800
)

@Serializable
data class TrackMetadata(
    val title: String = "",
    val artist: String = "",
    val album: String = "",
    val genre: String = "",
    val bpm: Double = 0.0,
    val energy: Double = 0.0,
    val duration_ms: Long = 0,
    val album_art_url: String = "",
    val palette: List<String> = emptyList(),
    val style_hint: String = "",
    val is_playing: Boolean = false,
    val source: String = "android_app"
)

@Serializable
data class DynamicZone(
    val index: Int,
    val name: String,
    val device_type: String, // "ram", "gpu", "mouse", "fan", "mobo", "keyboard"
    val target: String,
    val led_count: Int,
    val is_connected: Boolean = true,
    val device_id: Int = 0,
    val zone_id: Int = 0
)

@Serializable
data class ZonesResponse(
    val total_zones: Int = 0,
    val zones: List<DynamicZone> = emptyList()
)

@Serializable
data class WeatherLocation(
    val city: String = "",
    val region: String = "",
    val country: String = "",
    val latitude: Double = 0.0,
    val longitude: Double = 0.0,
    val timezone: String = ""
)

@Serializable
data class CurrentWeather(
    val temperature_c: Double = 0.0,
    val temperature_f: Double = 0.0,
    val feels_like_c: Double = 0.0,
    val feels_like_f: Double = 0.0,
    val humidity_percent: Int = 0,
    val pressure_hpa: Double = 0.0,
    val wind_speed_kmh: Double = 0.0,
    val wind_speed_mph: Double = 0.0,
    val wind_direction_deg: Double = 0.0,
    val cloud_cover_percent: Int = 0,
    val precipitation_mm: Double = 0.0,
    val weather_code: Int = 0,
    val is_day: Boolean = true,
    val condition: String = "",
    val condition_category: String = "",
    val last_updated: String = ""
)

@Serializable
data class WeatherAlert(
    val id: String = "",
    val severity: String = "warning",
    val event: String = "",
    val headline: String = "",
    val description: String = "",
    val color_hex: String = "FF0033",
    val morse_code: String = "",
    val starts_at: String = "",
    val expires_at: String = ""
)

@Serializable
data class SemaphoreAspect(
    val symbol: String = "",
    val left_angle: Double = 0.0,
    val right_angle: Double = 0.0,
    val primary_hex: String = "00BFFF",
    val accent_hex: String = "FFD700",
    val meaning: String = ""
)

@Serializable
data class CelestialPosition(
    val sun_altitude_deg: Double = 0.0,
    val sun_azimuth_deg: Double = 0.0,
    val sun_x: Double = 10.0,
    val sun_y: Double = 2.5,
    val is_sun_up: Boolean = true,
    val solar_phase: String = "Day",
    val moon_altitude_deg: Double = 0.0,
    val moon_azimuth_deg: Double = 0.0,
    val moon_x: Double = 10.0,
    val moon_y: Double = 2.5,
    val is_moon_up: Boolean = false,
    val moon_phase_fraction: Double = 0.0,
    val moon_illumination: Double = 0.0,
    val moon_phase_name: String = "New Moon"
)

@Serializable
data class AtmosphericOptics(
    val has_solar_halo_22deg: Boolean = false,
    val has_sundogs_parhelia: Boolean = false,
    val has_rainbow_42deg: Boolean = false,
    val rainbow_azimuth_deg: Double = 0.0,
    val rainbow_intensity: Double = 0.0,
    val turbidity_index: Double = 1.0,
    val sky_reddening_factor: Double = 0.0,
    val crepuscular_ray_power: Double = 0.0
)

@Serializable
data class SpaceWeather(
    val kp_index: Double = 2.0,
    val geomagnetic_scale: String = "G0 (Quiet)",
    val aurora_active: Boolean = false,
    val aurora_green_oxygen: Double = 0.0,
    val aurora_crimson_nitro: Double = 0.0,
    val solar_wind_speed_kms: Double = 350.0,
    val solar_flare_class: String = "Normal",
    val radio_blackout_active: Boolean = false
)

@Serializable
data class StormglassState(
    val morphology: String = "Clear Liquid",
    val crystallinity: Double = 0.0,
    val forecast: String = "Fair, settled weather",
    val color_hex: String = "00F0FF"
)

@Serializable
data class ICSFlag(
    val code: String = "UW",
    val name: String = "Uniform-Whiskey",
    val type: String = "phrase",
    val colors_hex: List<String> = listOf("FF0000", "FFFFFF", "0055FF"),
    val description: String = "I wish you a pleasant voyage"
)

@Serializable
data class WeatherData(
    val location: WeatherLocation = WeatherLocation(),
    val current: CurrentWeather = CurrentWeather(),
    val celestial: CelestialPosition = CelestialPosition(),
    val optics: AtmosphericOptics = AtmosphericOptics(),
    val space_weather: SpaceWeather = SpaceWeather(),
    val stormglass: StormglassState = StormglassState(),
    val ics_flag: ICSFlag = ICSFlag(),
    val pressure_history: List<Double> = emptyList(),
    val alerts: List<WeatherAlert> = emptyList(),
    val semaphore: SemaphoreAspect = SemaphoreAspect(),
    val palette: List<String> = emptyList()
)

// --- Secure Token Storage ---

class TokenStore(context: Context) {
    private val masterKey = MasterKey.Builder(context)
        .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
        .build()

    private val prefs = EncryptedSharedPreferences.create(
        context,
        "arcobocconotto_secure_prefs",
        masterKey,
        EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
        EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM
    )

    var serverUrl: String?
        get() = prefs.getString("server_url", "http://192.0.2.10:8000")
        set(v) = prefs.edit().putString("server_url", v).apply()

    var authToken: String?
        get() = prefs.getString("auth_token", null)
        set(v) = prefs.edit().putString("auth_token", v).apply()

    var deviceId: String?
        get() = prefs.getString("device_id", null)
        set(v) = prefs.edit().putString("device_id", v).apply()

    val isPaired: Boolean
        get() = !authToken.isNullOrEmpty()

    fun clear() {
        prefs.edit().clear().apply()
    }
}

// --- mDNS Discovery ---

class NsdDiscoveryHelper(private val context: Context) {
    private val nsdManager = context.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val _discoveredServers = MutableStateFlow<List<String>>(emptyList())
    val discoveredServers: StateFlow<List<String>> = _discoveredServers.asStateFlow()

    private val discoveryListener = object : NsdManager.DiscoveryListener {
        override fun onDiscoveryStarted(serviceType: String) {}
        override fun onServiceFound(serviceInfo: NsdServiceInfo) {
            if (serviceInfo.serviceType.contains("_arcobocconotto._tcp")) {
                nsdManager.resolveService(serviceInfo, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {}
                    override fun onServiceResolved(resolved: NsdServiceInfo) {
                        val host = resolved.host.hostAddress
                        val port = resolved.port
                        val url = "http://$host:$port"
                        _discoveredServers.update { (it + url).distinct() }
                    }
                })
            }
        }
        override fun onServiceLost(serviceInfo: NsdServiceInfo) {}
        override fun onDiscoveryStopped(serviceType: String) {}
        override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {}
        override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
    }

    fun startDiscovery() {
        nsdManager.discoverServices("_arcobocconotto._tcp", NsdManager.PROTOCOL_DNS_SD, discoveryListener)
    }

    fun stopDiscovery() {
        try { nsdManager.stopServiceDiscovery(discoveryListener) } catch (_: Exception) {}
    }
}

// --- Main Arcobocconotto Client ---

class ArcobocconottoClient(
    private val context: Context,
    private val scope: CoroutineScope
) {
    private val json = Json { ignoreUnknownKeys = true }
    val tokenStore = TokenStore(context)

    private val httpClient = OkHttpClient.Builder()
        .connectTimeout(5, TimeUnit.SECONDS)
        .readTimeout(10, TimeUnit.SECONDS)
        .build()

    private var webSocket: WebSocket? = null

    // State streams
    private val _connectionState = MutableStateFlow(false)
    val isConnected: StateFlow<Boolean> = _connectionState.asStateFlow()

    private val _activeEffect = MutableStateFlow("off")
    val activeEffect: StateFlow<String> = _activeEffect.asStateFlow()

    private val _audioSpectrum = MutableSharedFlow<AudioSpectrum>(extraBufferCapacity = 1)
    val audioSpectrum: SharedFlow<AudioSpectrum> = _audioSpectrum.asSharedFlow()

    private val _notificationEvents = MutableSharedFlow<NotificationEvent>(extraBufferCapacity = 10)
    val notificationEvents: SharedFlow<NotificationEvent> = _notificationEvents.asSharedFlow()

    private val _trackMetadata = MutableStateFlow<TrackMetadata?>(null)
    val trackMetadata: StateFlow<TrackMetadata?> = _trackMetadata.asStateFlow()

    private val _dynamicZones = MutableStateFlow<List<DynamicZone>>(emptyList())
    val dynamicZones: StateFlow<List<DynamicZone>> = _dynamicZones.asStateFlow()

    private val _weatherData = MutableStateFlow<WeatherData?>(null)
    val weatherData: StateFlow<WeatherData?> = _weatherData.asStateFlow()

    // --- 1. Pairing Flow ---

    suspend fun initiatePairing(serverUrl: String, deviceName: String): PairInitResponse = withContext(Dispatchers.IO) {
        val req = PairInitRequest(
            client_id = UUID.randomUUID().toString(),
            device_name = deviceName,
            platform = "Android ${android.os.Build.VERSION.RELEASE}",
            app_version = "1.0.0"
        )
        val body = RequestBody.create(
            MediaType.get("application/json"),
            json.encodeToString(req)
        )
        val request = Request.Builder()
            .url("$serverUrl/api/pair/init")
            .post(body)
            .build()

        httpClient.newCall(request).execute().use { response ->
            if (!response.isSuccessful) throw IOException("Pair init failed: HTTP ${response.code()}")
            val resStr = response.body()?.string() ?: throw IOException("Empty response")
            json.decodeFromString<PairInitResponse>(resStr)
        }
    }

    suspend fun verifyPairing(serverUrl: String, sessionId: String, code: String): PairVerifyResponse = withContext(Dispatchers.IO) {
        val req = PairVerifyRequest(session_id = sessionId, code = code)
        val body = RequestBody.create(
            MediaType.get("application/json"),
            json.encodeToString(req)
        )
        val request = Request.Builder()
            .url("$serverUrl/api/pair/verify")
            .post(body)
            .build()

        httpClient.newCall(request).execute().use { response ->
            if (!response.isSuccessful) throw IOException("Verification failed: HTTP ${response.code()}")
            val resStr = response.body()?.string() ?: throw IOException("Empty response")
            val verified = json.decodeFromString<PairVerifyResponse>(resStr)

            // Save credentials
            tokenStore.serverUrl = serverUrl
            tokenStore.authToken = verified.auth_token
            tokenStore.deviceId = verified.device_id
            verified
        }
    }

    // --- 2. Live 2-Way WebSocket ---

    fun connectWebSocket() {
        val token = tokenStore.authToken ?: return
        val baseUrl = tokenStore.serverUrl ?: return
        val wsUrl = baseUrl.replace("http://", "ws://").replace("https://", "wss://") + "/ws?token=$token"

        val request = Request.Builder().url(wsUrl).build()

        webSocket = httpClient.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                _connectionState.value = true
                startHeartbeat()
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                try {
                    val msg = json.decodeFromString<WSMessage>(text)
                    handleIncomingWS(msg)
                } catch (_: Exception) {}
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                _connectionState.value = false
                reconnectWebSocket()
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                _connectionState.value = false
                reconnectWebSocket()
            }
        })
    }

    private fun handleIncomingWS(msg: WSMessage) {
        when (msg.type) {
            "welcome", "status_change" -> {
                msg.payload?.let { pl ->
                    // extract current_effect
                    val effectName = pl.toString().substringAfter("current_effect\":\"").substringBefore("\"")
                    if (effectName.isNotEmpty()) _activeEffect.value = effectName

                    // extract dynamic zones list if present
                    try {
                        val zonesJson = pl.toString().substringAfter("\"zones\":").substringBefore(",\"device_id\"")
                        if (zonesJson.startsWith("[")) {
                            val zonesList = json.decodeFromString<List<DynamicZone>>(zonesJson)
                            _dynamicZones.value = zonesList
                        }
                    } catch (_: Exception) {}
                }
            }
            "audio_spectrum" -> {
                msg.payload?.let { pl ->
                    try {
                        val spec = json.decodeFromString<AudioSpectrum>(pl.toString())
                        _audioSpectrum.tryEmit(spec)
                    } catch (_: Exception) {}
                }
            }
            "notification_flash" -> {
                msg.payload?.let { pl ->
                    try {
                        val notif = json.decodeFromString<NotificationEvent>(pl.toString())
                        _notificationEvents.tryEmit(notif)
                    } catch (_: Exception) {}
                }
            }
            "track_changed" -> {
                msg.payload?.let { pl ->
                    try {
                        val meta = json.decodeFromString<TrackMetadata>(pl.toString())
                        _trackMetadata.value = meta
                    } catch (_: Exception) {}
                }
            }
            "weather_update" -> {
                msg.payload?.let { pl ->
                    try {
                        val wData = json.decodeFromString<WeatherData>(pl.toString())
                        _weatherData.value = wData
                    } catch (_: Exception) {}
                }
            }
            "weather_alert" -> {
                msg.payload?.let { pl ->
                    try {
                        val alert = json.decodeFromString<WeatherAlert>(pl.toString())
                        _weatherData.value?.let { curr ->
                            _weatherData.value = curr.copy(alerts = curr.alerts + alert)
                        }
                    } catch (_: Exception) {}
                }
            }
        }
    }

    suspend fun fetchDynamicZones(): List<DynamicZone> = withContext(Dispatchers.IO) {
        val token = tokenStore.authToken ?: return@withContext emptyList()
        val baseUrl = tokenStore.serverUrl ?: return@withContext emptyList()
        val request = Request.Builder()
            .url("$baseUrl/api/fleet/zones")
            .header("Authorization", "Bearer $token")
            .get()
            .build()

        httpClient.newCall(request).execute().use { response ->
            if (!response.isSuccessful) return@withContext emptyList()
            val resStr = response.body()?.string() ?: return@withContext emptyList()
            val parsed = json.decodeFromString<ZonesResponse>(resStr)
            _dynamicZones.value = parsed.zones
            parsed.zones
        }
    }

    suspend fun fetchWeatherData(): WeatherData? = withContext(Dispatchers.IO) {
        val token = tokenStore.authToken ?: return@withContext null
        val baseUrl = tokenStore.serverUrl ?: return@withContext null
        val request = Request.Builder()
            .url("$baseUrl/api/weather")
            .header("Authorization", "Bearer $token")
            .get()
            .build()

        httpClient.newCall(request).execute().use { response ->
            if (!response.isSuccessful) return@withContext null
            val resStr = response.body()?.string() ?: return@withContext null
            val parsed = json.decodeFromString<WeatherData>(resStr)
            _weatherData.value = parsed
            parsed
        }
    }

    suspend fun setZoneColor(zoneIndex: Int, hexColor: String) = withContext(Dispatchers.IO) {
        val token = tokenStore.authToken ?: return@withContext
        val baseUrl = tokenStore.serverUrl ?: return@withContext
        val body = RequestBody.create(
            MediaType.get("application/json"),
            """{"color":"$hexColor"}"""
        )
        val request = Request.Builder()
            .url("$baseUrl/api/zone/$zoneIndex/color")
            .header("Authorization", "Bearer $token")
            .post(body)
            .build()

        httpClient.newCall(request).execute().close()
    }

    fun setEffect(effectName: String) {
        val payload = json.parseToJsonElement("""{"name":"$effectName"}""")
        val msg = WSMessage(type = "set_effect", id = UUID.randomUUID().toString(), payload = payload)
        webSocket?.send(json.encodeToString(msg))
    }

    fun setSolidColor(hexColor: String) {
        val payload = json.parseToJsonElement("""{"color":"$hexColor"}""")
        val msg = WSMessage(type = "set_color", id = UUID.randomUUID().toString(), payload = payload)
        webSocket?.send(json.encodeToString(msg))
    }

    fun blackout() {
        val msg = WSMessage(type = "blackout", id = UUID.randomUUID().toString())
        webSocket?.send(json.encodeToString(msg))
    }

    fun sendNotification(color: String, style: String = "triple_flash") {
        val payload = json.parseToJsonElement("""{"color":"$color","style":"$style","zones":["all"]}""")
        val msg = WSMessage(type = "notify", id = UUID.randomUUID().toString(), payload = payload)
        webSocket?.send(json.encodeToString(msg))
    }

    fun pushTrackMetadata(meta: TrackMetadata) {
        val payload = json.encodeToJsonElement(TrackMetadata.serializer(), meta)
        val msg = WSMessage(type = "set_track_metadata", id = UUID.randomUUID().toString(), payload = payload)
        webSocket?.send(json.encodeToString(msg))
    }

    fun pushAlbumPalette(palette: List<String>, applyMode: String = "visualizer") {
        val palJson = palette.joinToString(prefix = "[\"", separator = "\",\"", postfix = "\"]")
        val payload = json.parseToJsonElement("""{"palette":$palJson,"apply_mode":"$applyMode"}""")
        val msg = WSMessage(type = "set_album_palette", id = UUID.randomUUID().toString(), payload = payload)
        webSocket?.send(json.encodeToString(msg))
    }

    fun pushWeatherData(data: WeatherData) {
        val payload = json.encodeToJsonElement(WeatherData.serializer(), data)
        val msg = WSMessage(type = "set_weather", id = UUID.randomUUID().toString(), payload = payload)
        webSocket?.send(json.encodeToString(msg))
    }

    fun addWeatherAlert(alert: WeatherAlert) {
        val payload = json.encodeToJsonElement(WeatherAlert.serializer(), alert)
        val msg = WSMessage(type = "add_weather_alert", id = UUID.randomUUID().toString(), payload = payload)
        webSocket?.send(json.encodeToString(msg))
    }

    private fun startHeartbeat() {
        scope.launch {
            while (_connectionState.value) {
                delay(25_000)
                val pingMsg = WSMessage(type = "ping", id = UUID.randomUUID().toString())
                webSocket?.send(json.encodeToString(pingMsg))
            }
        }
    }

    private fun reconnectWebSocket() {
        scope.launch {
            delay(3000)
            if (!_connectionState.value && tokenStore.isPaired) {
                connectWebSocket()
            }
        }
    }

    fun disconnect() {
        webSocket?.close(1000, "Client disconnect")
        _connectionState.value = false
    }
}
