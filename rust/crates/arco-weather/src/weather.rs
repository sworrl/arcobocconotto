use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, LazyLock, Mutex, RwLock,
};
use std::time::Duration;

use arco_core::{config_file, write_json_atomic};

use crate::celestial::{calculate_celestial_position, CelestialPosition};
use crate::optics::{
    compute_atmospheric_optics, compute_space_weather_scale, compute_stormglass, AtmosphericOptics,
    ICSFlag, SpaceWeather, StormglassState, ICS_FLAGS,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherLocation {
    pub city: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default)]
    pub timezone: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CurrentWeather {
    pub temperature_c: f64,
    pub temperature_f: f64,
    pub feels_like_c: f64,
    pub feels_like_f: f64,
    #[serde(rename = "humidity_percent")]
    pub humidity: i32,
    pub pressure_hpa: f64,
    pub surface_pressure_hpa: f64,
    pub wind_speed_kmh: f64,
    pub wind_speed_mph: f64,
    pub wind_direction_deg: f64,
    pub wind_gusts_mph: f64,
    #[serde(rename = "cloud_cover_percent")]
    pub cloud_cover: i32,
    pub cloud_cover_low: i32,
    pub cloud_cover_mid: i32,
    pub cloud_cover_high: i32,
    #[serde(rename = "cape_j_kg")]
    pub cape: f64,
    pub distant_storm_active: bool,
    #[serde(rename = "distant_storm_azimuth_deg")]
    pub distant_storm_azimuth: f64,
    pub distant_storm_intensity: f64,
    pub precipitation_mm: f64,
    pub weather_code: i32,
    pub is_day: bool,
    pub condition: String,
    #[serde(rename = "condition_category")]
    pub condition_cat: String,
    pub aqi: i32,
    pub kp_index: f64,
    pub last_updated: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemaphoreAspect {
    pub symbol: String,
    pub left_angle: f64,
    pub right_angle: f64,
    pub primary_hex: String,
    pub accent_hex: String,
    pub meaning: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WeatherAlert {
    pub id: String,
    pub event: String,
    pub severity: String,
    pub headline: String,
    #[serde(default)]
    pub expires: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherConfig {
    pub auto_detect_location: bool,
    pub latitude: f64,
    pub longitude: f64,
    pub city_name: String,
    pub units: String,
    pub poll_interval_min: i32,
    pub enable_alerts_flash: bool,
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self {
            auto_detect_location: true,
            latitude: 40.7128,
            longitude: -74.0060,
            city_name: "Auto-Detect".to_string(),
            units: "imperial".to_string(),
            poll_interval_min: 5,
            enable_alerts_flash: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherCondition {
    pub code: i32,
    pub name: String,
    pub category: String,
    pub description: String,
    pub icon: String,
    pub palette_hex: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherData {
    pub location: WeatherLocation,
    pub current: CurrentWeather,
    pub celestial: CelestialPosition,
    pub optics: AtmosphericOptics,
    #[serde(rename = "space_weather")]
    pub space: SpaceWeather,
    pub stormglass: StormglassState,
    pub semaphore: SemaphoreAspect,
    #[serde(rename = "ics_flag")]
    pub ics: ICSFlag,
    pub alerts: Vec<WeatherAlert>,
    pub pressure_history: Vec<f64>,
    pub palette: Vec<String>,
}

pub fn classify_wmo(code: i32, is_day: bool) -> WeatherCondition {
    match code {
        0 | 1 => {
            if is_day {
                WeatherCondition { code, name: "Clear & Sunny".into(), category: "clear".into(), description: "Brilliant daylight sunshine with radiant golden beams".into(), icon: "SUN".into(), palette_hex: vec!["FFD700".into(), "00BFFF".into(), "FFA500".into(), "FFFFFF".into(), "0055FF".into()] }
            } else {
                WeatherCondition { code, name: "Clear Starlight Night".into(), category: "clear_night".into(), description: "Deep celestial indigo night with sparkling silver stars".into(), icon: "NIGHT".into(), palette_hex: vec!["000033".into(), "4B0082".into(), "00F0FF".into(), "E0FFFF".into(), "FFFFFF".into()] }
            }
        }
        2 => {
            if is_day {
                WeatherCondition { code, name: "Partly Cloudy".into(), category: "cloudy".into(), description: "Scattered sunbeams breaking through billowing white clouds".into(), icon: "PARTLY".into(), palette_hex: vec!["00BFFF".into(), "FFFFFF".into(), "FFE600".into(), "B0C4DE".into()] }
            } else {
                WeatherCondition { code, name: "Partly Cloudy Night".into(), category: "cloudy_night".into(), description: "Moonlight silver edges drifting behind nocturnal clouds".into(), icon: "CLOUD".into(), palette_hex: vec!["1A1A3A".into(), "4682B4".into(), "C0C0C0".into(), "000022".into()] }
            }
        }
        3 => WeatherCondition { code, name: "Overcast Sky".into(), category: "overcast".into(), description: "Uniform slate-gray layered stratus cloud canopy".into(), icon: "OVERCAST".into(), palette_hex: vec!["708090".into(), "A9A9A9".into(), "4A5568".into(), "E2E8F0".into()] },
        45 | 48 => WeatherCondition { code, name: "Dense Fog / Mist".into(), category: "fog".into(), description: "Diffused amber-white low-visibility mist shroud".into(), icon: "FOG".into(), palette_hex: vec!["DCDCDC".into(), "B8860B".into(), "A9A9A9".into(), "E6E6FA".into()] },
        51 | 53 | 55 | 56 | 57 => WeatherCondition { code, name: "Light Drizzle".into(), category: "drizzle".into(), description: "Gentle misting raindrops and glistening wet pavement".into(), icon: "DRIZZLE".into(), palette_hex: vec!["4682B4".into(), "00CED1".into(), "87CEEB".into(), "2F4F4F".into()] },
        61 | 63 | 80 | 81 => WeatherCondition { code, name: "Steady Rain".into(), category: "rain".into(), description: "Continuous cascading rainfall streaks and puddle ripples".into(), icon: "RAIN".into(), palette_hex: vec!["0055FF".into(), "00F0FF".into(), "1E90FF".into(), "001133".into(), "FFFFFF".into()] },
        65 | 66 | 67 | 82 => WeatherCondition { code, name: "Torrential Downpour".into(), category: "heavy_rain".into(), description: "Heavy deluge with surging rainfall sheets".into(), icon: "DOWNPOUR".into(), palette_hex: vec!["002288".into(), "0088FF".into(), "00FFFF".into(), "000033".into(), "FFFFFF".into()] },
        71 | 73 | 77 | 85 => WeatherCondition { code, name: "Snow Flurries".into(), category: "snow".into(), description: "Crisp crystalline white snowflakes floating gently".into(), icon: "SNOW".into(), palette_hex: vec!["FFFFFF".into(), "E0FFFF".into(), "B0E0E6".into(), "87CEEB".into()] },
        75 | 86 => WeatherCondition { code, name: "Blizzard / Heavy Snow".into(), category: "blizzard".into(), description: "Howling arctic whiteout gale with swirling snow drifts".into(), icon: "BLIZZARD".into(), palette_hex: vec!["FFFFFF".into(), "00FFFF".into(), "E0F7FA".into(), "002244".into()] },
        95 | 96 | 99 => WeatherCondition { code, name: "Severe Thunderstorm & Lightning".into(), category: "storm".into(), description: "Dark convective supercell clouds with violent lightning strobes".into(), icon: "STORM".into(), palette_hex: vec!["4B0082".into(), "FF0055".into(), "FFE600".into(), "00FFFF".into(), "FFFFFF".into()] },
        _ => WeatherCondition { code, name: "Atmospheric Sky".into(), category: "clear".into(), description: "Live ambient meteorological conditions".into(), icon: "SKY".into(), palette_hex: vec!["00F0FF".into(), "0055FF".into(), "FFE600".into(), "FFFFFF".into()] },
    }
}

pub fn compute_semaphore(cond: &WeatherCondition, _wind_kmh: f64, is_day: bool) -> SemaphoreAspect {
    match cond.category.as_str() {
        "storm" => SemaphoreAspect { symbol: "STORM-WARN".into(), left_angle: 45.0, right_angle: 225.0, primary_hex: "FF0033".into(), accent_hex: "FFE600".into(), meaning: "Gale / Severe Thunderstorm Warning (Hazardous Conditions)".into() },
        "heavy_rain" | "rain" => SemaphoreAspect { symbol: "RAIN-FALL".into(), left_angle: 135.0, right_angle: 225.0, primary_hex: "0088FF".into(), accent_hex: "00F0FF".into(), meaning: "Active Precipitation / Rain Inbound".into() },
        "snow" | "blizzard" => SemaphoreAspect { symbol: "FROST-COLD".into(), left_angle: 315.0, right_angle: 225.0, primary_hex: "E0FFFF".into(), accent_hex: "00CED1".into(), meaning: "Winter Weather / Freezing Advisory".into() },
        "fog" => SemaphoreAspect { symbol: "FOG-HAZE".into(), left_angle: 90.0, right_angle: 270.0, primary_hex: "B8860B".into(), accent_hex: "DCDCDC".into(), meaning: "Low Visibility / Fog Barrier".into() },
        _ if is_day => SemaphoreAspect { symbol: "FAIR-DAY".into(), left_angle: 45.0, right_angle: 315.0, primary_hex: "00BFFF".into(), accent_hex: "FFD700".into(), meaning: "Fair Weather / Clear Visibility".into() },
        _ => SemaphoreAspect { symbol: "FAIR-NIGHT".into(), left_angle: 45.0, right_angle: 315.0, primary_hex: "4B0082".into(), accent_hex: "00F0FF".into(), meaning: "Clear Celestial Night".into() },
    }
}

pub fn text_to_morse(text: &str) -> String {
    let parts: Vec<&str> = text
        .to_uppercase()
        .chars()
        .filter_map(|c| match c {
            'A' => Some(".-"), 'B' => Some("-..."), 'C' => Some("-.-."), 'D' => Some("-.."),
            'E' => Some("."), 'F' => Some("..-."), 'G' => Some("--."), 'H' => Some("...."),
            'I' => Some(".."), 'J' => Some(".---"), 'K' => Some("-.-"), 'L' => Some(".-.."),
            'M' => Some("--"), 'N' => Some("-."), 'O' => Some("---"), 'P' => Some(".--."),
            'Q' => Some("--.-"), 'R' => Some(".-."), 'S' => Some("..."), 'T' => Some("-"),
            'U' => Some("..-"), 'V' => Some("...-"), 'W' => Some(".--"), 'X' => Some("-..-"),
            'Y' => Some("-.--"), 'Z' => Some("--.."), '0' => Some("-----"), '1' => Some(".----"),
            '2' => Some("..---"), '3' => Some("...--"), '4' => Some("....-"), '5' => Some("....."),
            '6' => Some("-...."), '7' => Some("--..."), '8' => Some("---.."), '9' => Some("----."),
            ' ' => Some(" "), _ => None,
        })
        .collect();
    parts.join(" ")
}

fn determine_ics_flag(cond: &WeatherCondition, wind_mph: f64, alerts: &[WeatherAlert]) -> ICSFlag {
    if !alerts.is_empty() {
        return ICS_FLAGS["NC"].clone();
    }
    let key = if wind_mph >= 64.0 { "HURRICANE" }
    else if wind_mph >= 48.0 { "STORM" }
    else if wind_mph >= 34.0 { "GALE" }
    else if wind_mph >= 18.0 { "CRAFT" }
    else if cond.category == "fog" { "D" }
    else if cond.category == "storm" { "U" }
    else { "UW" };
    ICS_FLAGS.get(key).cloned().unwrap_or_default()
}

pub type WeatherUpdateHook = Arc<dyn Fn(&WeatherData) + Send + Sync>;

static GLOBAL_WEATHER: LazyLock<RwLock<Option<Arc<WeatherManager>>>> = LazyLock::new(|| RwLock::new(None));

pub fn set_global_weather_manager(mgr: Arc<WeatherManager>) {
    *GLOBAL_WEATHER.write().unwrap() = Some(mgr);
}

pub fn get_global_weather_data() -> WeatherData {
    if let Some(mgr) = GLOBAL_WEATHER.read().unwrap().as_ref() {
        return mgr.get_data();
    }
    default_weather_data(&WeatherConfig::default())
}

pub fn default_weather_data(cfg: &WeatherConfig) -> WeatherData {
    let cel = calculate_celestial_position(cfg.latitude, cfg.longitude, Utc::now());
    let current = CurrentWeather {
        temperature_c: 21.0,
        temperature_f: 70.0,
        feels_like_c: 21.0,
        feels_like_f: 70.0,
        humidity: 50,
        pressure_hpa: 1013.25,
        surface_pressure_hpa: 1013.25,
        wind_speed_mph: 5.0,
        wind_speed_kmh: 8.0,
        cloud_cover: 20,
        is_day: cel.is_sun_up,
        condition: "Clear Sky".into(),
        condition_cat: "clear".into(),
        weather_code: 0,
        last_updated: Utc::now().to_rfc3339(),
        ..Default::default()
    };
    let cond = classify_wmo(0, current.is_day);
    WeatherData {
        location: WeatherLocation {
            city: "Auto-Detecting...".into(),
            region: String::new(),
            country: String::new(),
            latitude: cfg.latitude,
            longitude: cfg.longitude,
            timezone: String::new(),
        },
        optics: compute_atmospheric_optics(&current, &cel, 35, 2.0),
        space: compute_space_weather_scale(2.0),
        stormglass: compute_stormglass(70.0, 1013.25, 50.0, 5.0),
        semaphore: compute_semaphore(&cond, 8.0, current.is_day),
        ics: ICS_FLAGS["UW"].clone(),
        alerts: Vec::new(),
        pressure_history: vec![1013.2, 1013.4, 1013.1, 1013.5, 1013.25],
        palette: vec!["00F0FF".into(), "FFE600".into(), "0055FF".into(), "FFFFFF".into()],
        current,
        celestial: cel,
    }
}

pub struct WeatherManager {
    cfg_path: PathBuf,
    cfg: RwLock<WeatherConfig>,
    data: Mutex<WeatherData>,
    http: reqwest::Client,
    hook: Mutex<Option<WeatherUpdateHook>>,
}

impl WeatherManager {
    pub fn load_or_create(path: impl AsRef<Path>) -> Arc<Self> {
        let p = if path.as_ref().as_os_str().is_empty() {
            config_file("weather.json")
        } else {
            path.as_ref().to_path_buf()
        };
        let cfg = fs::read_to_string(&p)
            .ok()
            .and_then(|s| serde_json::from_str::<WeatherConfig>(&s).ok())
            .unwrap_or_default();
        let data = default_weather_data(&cfg);
        Arc::new(Self {
            cfg_path: p,
            cfg: RwLock::new(cfg),
            data: Mutex::new(data),
            http: reqwest::Client::builder().timeout(Duration::from_secs(12)).build().unwrap_or_default(),
            hook: Mutex::new(None),
        })
    }

    pub fn set_on_update(&self, hook: WeatherUpdateHook) {
        *self.hook.lock().unwrap() = Some(hook);
    }

    pub fn get_config(&self) -> WeatherConfig {
        self.cfg.read().unwrap().clone()
    }

    pub fn get_data(&self) -> WeatherData {
        let mut g = self.data.lock().unwrap();
        g.celestial = calculate_celestial_position(g.location.latitude, g.location.longitude, Utc::now());
        g.clone()
    }

    pub fn set_data(&self, data: WeatherData) {
        *self.data.lock().unwrap() = data.clone();
        if let Some(h) = self.hook.lock().unwrap().as_ref() {
            h(&data);
        }
    }

    pub fn add_alert(&self, alert: WeatherAlert) {
        let snapshot = {
            let mut g = self.data.lock().unwrap();
            g.alerts.push(alert);
            g.clone()
        };
        if let Some(h) = self.hook.lock().unwrap().as_ref() {
            h(&snapshot);
        }
    }

    pub fn clear_alerts(&self) {
        let snapshot = {
            let mut g = self.data.lock().unwrap();
            g.alerts.clear();
            g.clone()
        };
        if let Some(h) = self.hook.lock().unwrap().as_ref() {
            h(&snapshot);
        }
    }

    pub fn update_config(self: &Arc<Self>, cfg: WeatherConfig, rt: &tokio::runtime::Handle) -> anyhow::Result<()> {
        *self.cfg.write().unwrap() = cfg.clone();
        write_json_atomic(&self.cfg_path, &cfg, false)?;
        let me = Arc::clone(self);
        rt.spawn(async move { me.fetch_weather().await; });
        Ok(())
    }

    pub fn start(self: &Arc<Self>, rt: &tokio::runtime::Handle) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let me = Arc::clone(self);
        rt.spawn(async move {
            me.fetch_weather().await;
            while !stop_c.load(Ordering::Relaxed) {
                let mins = me.cfg.read().unwrap().poll_interval_min.max(1) as u64;
                tokio::time::sleep(Duration::from_secs(mins * 60)).await;
                if stop_c.load(Ordering::Relaxed) {
                    break;
                }
                me.fetch_weather().await;
            }
        });
        stop
    }

    pub async fn fetch_weather(&self) {
        let cfg = self.get_config();
        let (mut lat, mut lon, mut city) = (cfg.latitude, cfg.longitude, cfg.city_name.clone());

        if cfg.auto_detect_location || (lat == 0.0 && lon == 0.0) {
            if let Ok(resp) = self.http.get("http://ip-api.com/json/?fields=status,city,regionName,country,lat,lon,timezone").send().await {
                if let Ok(v) = resp.json::<serde_json::Value>().await {
                    if v.get("status").and_then(|s| s.as_str()) == Some("success") {
                        if let (Some(la), Some(lo)) = (v.get("lat").and_then(|x| x.as_f64()), v.get("lon").and_then(|x| x.as_f64())) {
                            lat = la;
                            lon = lo;
                            let c = v.get("city").and_then(|x| x.as_str()).unwrap_or("");
                            let r = v.get("regionName").and_then(|x| x.as_str()).unwrap_or("");
                            city = format!("{c}, {r}");
                            let mut g = self.data.lock().unwrap();
                            g.location = WeatherLocation {
                                city: city.clone(),
                                region: r.to_string(),
                                country: v.get("country").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                                latitude: lat,
                                longitude: lon,
                                timezone: v.get("timezone").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                            };
                        }
                    }
                }
            }
        }

        let om_url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,weather_code,cloud_cover,cloud_cover_low,cloud_cover_mid,cloud_cover_high,pressure_msl,surface_pressure,wind_speed_10m,wind_direction_10m,wind_gusts_10m,cape&hourly=weather_code,cape&timezone=auto"
        );
        let Ok(resp) = self.http.get(om_url).send().await else { return };
        if !resp.status().is_success() {
            return;
        }
        let Ok(om) = resp.json::<serde_json::Value>().await else { return };
        let Some(cur) = om.get("current") else { return };

        let temp_c = cur.get("temperature_2m").and_then(|x| x.as_f64()).unwrap_or(20.0);
        let feels_c = cur.get("apparent_temperature").and_then(|x| x.as_f64()).unwrap_or(temp_c);
        let temp_f = temp_c * 9.0 / 5.0 + 32.0;
        let feels_f = feels_c * 9.0 / 5.0 + 32.0;
        let is_day = cur.get("is_day").and_then(|x| x.as_i64()).unwrap_or(1) == 1;
        let wmo = cur.get("weather_code").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
        let wind_kmh = cur.get("wind_speed_10m").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let wind_mph = wind_kmh * 0.621371;
        let gusts_mph = cur.get("wind_gusts_10m").and_then(|x| x.as_f64()).unwrap_or(0.0) * 0.621371;
        let wind_dir = cur.get("wind_direction_10m").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let cape = cur.get("cape").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let cl_high = cur.get("cloud_cover_high").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
        let p_msl = cur.get("pressure_msl").and_then(|x| x.as_f64()).unwrap_or(1013.25);
        let hum = cur.get("relative_humidity_2m").and_then(|x| x.as_i64()).unwrap_or(50) as i32;

        let cond = classify_wmo(wmo, is_day);
        let mut storm_act = cape > 300.0 || (cl_high > 10 && cape > 150.0);
        let mut storm_int = if storm_act { (cape / 1200.0).clamp(0.25, 1.0) } else { 0.0 };
        if let Some(arr) = om.pointer("/hourly/weather_code").and_then(|v| v.as_array()) {
            for code in arr.iter().take(4).filter_map(|v| v.as_i64()) {
                if (80..=99).contains(&code) {
                    storm_act = true;
                    storm_int = storm_int.max(0.6);
                }
            }
        }
        let storm_az = if wind_dir > 0.0 { (wind_dir + 180.0) % 360.0 } else { 85.0 };

        // Fetch AQI + Space Kp concurrently
        let aq_url = format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.4}&longitude={lon:.4}&current=us_aqi,pm2_5");
        let (aq_r, kp_r) = tokio::join!(
            self.http.get(aq_url).send(),
            self.http.get("https://services.swpc.noaa.gov/products/noaa-planetary-k-index.json").send()
        );
        let (mut aqi, mut pm25) = (35i32, 2.0f64);
        if let Ok(r) = aq_r {
            if let Ok(v) = r.json::<serde_json::Value>().await {
                if let Some(a) = v.pointer("/current/us_aqi").and_then(|x| x.as_i64()) {
                    if a > 0 { aqi = a as i32; }
                }
                pm25 = v.pointer("/current/pm2_5").and_then(|x| x.as_f64()).unwrap_or(2.0);
            }
        }
        let mut kp = 2.0f64;
        if let Ok(r) = kp_r {
            if let Ok(arr) = r.json::<Vec<serde_json::Value>>().await {
                if let Some(last) = arr.last() {
                    if let Some(v) = last.get("Kp").and_then(|x| x.as_f64()) {
                        kp = v;
                    }
                }
            }
        }

        let cel = calculate_celestial_position(lat, lon, Utc::now());
        let sem = compute_semaphore(&cond, wind_kmh, is_day);
        let current = CurrentWeather {
            temperature_c: (temp_c * 10.0).round() / 10.0,
            temperature_f: (temp_f * 10.0).round() / 10.0,
            feels_like_c: (feels_c * 10.0).round() / 10.0,
            feels_like_f: (feels_f * 10.0).round() / 10.0,
            humidity: hum,
            pressure_hpa: p_msl,
            surface_pressure_hpa: cur.get("surface_pressure").and_then(|x| x.as_f64()).unwrap_or(p_msl),
            wind_speed_kmh: (wind_kmh * 10.0).round() / 10.0,
            wind_speed_mph: (wind_mph * 10.0).round() / 10.0,
            wind_direction_deg: wind_dir,
            wind_gusts_mph: (gusts_mph * 10.0).round() / 10.0,
            cloud_cover: cur.get("cloud_cover").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
            cloud_cover_low: cur.get("cloud_cover_low").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
            cloud_cover_mid: cur.get("cloud_cover_mid").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
            cloud_cover_high: cl_high,
            cape,
            distant_storm_active: storm_act,
            distant_storm_azimuth: storm_az,
            distant_storm_intensity: storm_int,
            precipitation_mm: cur.get("precipitation").and_then(|x| x.as_f64()).unwrap_or(0.0),
            weather_code: wmo,
            is_day,
            condition: cond.name.clone(),
            condition_cat: cond.category.clone(),
            aqi,
            kp_index: kp,
            last_updated: Utc::now().to_rfc3339(),
        };

        let snapshot = {
            let mut g = self.data.lock().unwrap();
            if !city.is_empty() { g.location.city = city; }
            g.location.latitude = lat;
            g.location.longitude = lon;
            if let Some(tz) = om.get("timezone").and_then(|x| x.as_str()) {
                g.location.timezone = tz.to_string();
            }
            g.optics = compute_atmospheric_optics(&current, &cel, aqi, pm25);
            g.space = compute_space_weather_scale(kp);
            g.stormglass = compute_stormglass(temp_f, p_msl, hum as f64, wind_mph);
            g.ics = determine_ics_flag(&cond, wind_mph, &g.alerts);
            g.semaphore = sem;
            g.palette = cond.palette_hex;
            g.current = current;
            g.celestial = cel;
            g.pressure_history.push((p_msl * 10.0).round() / 10.0);
            if g.pressure_history.len() > 12 {
                let d = g.pressure_history.len() - 12;
                g.pressure_history.drain(0..d);
            }
            g.clone()
        };
        if let Some(h) = self.hook.lock().unwrap().as_ref() {
            h(&snapshot);
        }
    }
}
