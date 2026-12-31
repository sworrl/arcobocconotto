use anyhow::Result;
use chrono::Utc;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use arco_core::{config_file, write_json_atomic, Color};

const MAX_CACHED_TRACKS: usize = 2000;
const MAX_CACHED_ALBUMS: usize = 1000;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AlbumArtColors {
    pub palette: Vec<String>,
    pub highlight_hex: String,
    pub spectrum_cols: Vec<String>,
    pub spectrum_top_cols: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CachedArtEntry {
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub bpm: f64,
    #[serde(default)]
    pub energy: f64,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub album_art_url: String,
    #[serde(default)]
    pub palette: Vec<String>,
    #[serde(default)]
    pub highlight_hex: String,
    #[serde(default)]
    pub spectrum_cols: Vec<String>,
    #[serde(default)]
    pub spectrum_top_cols: Vec<String>,
    #[serde(default)]
    pub art_source: String,
    #[serde(default)]
    pub hit_count: u64,
    #[serde(default)]
    pub last_played_unix: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MusicArtCacheStats {
    pub cached_tracks: usize,
    pub cached_albums: usize,
    pub track_hits: u64,
    pub album_hits: u64,
    pub live_fetches: u64,
}

#[derive(Debug, Clone)]
pub enum CacheLookup {
    TrackHit(CachedArtEntry),
    AlbumHit(CachedArtEntry),
    Miss,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedArtCache {
    #[serde(default)]
    tracks: HashMap<String, CachedArtEntry>,
    #[serde(default)]
    albums: HashMap<String, CachedArtEntry>,
    #[serde(default)]
    track_hits: u64,
    #[serde(default)]
    album_hits: u64,
    #[serde(default)]
    live_fetches: u64,
}

struct MusicArtCache {
    path: PathBuf,
    loaded: bool,
    data: PersistedArtCache,
}

impl MusicArtCache {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            loaded: false,
            data: PersistedArtCache::default(),
        }
    }

    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Ok(raw) = std::fs::read_to_string(&self.path) {
            if let Ok(parsed) = serde_json::from_str::<PersistedArtCache>(&raw) {
                self.data = parsed;
            }
        }
    }

    fn save(&self) -> Result<()> {
        write_json_atomic(&self.path, &self.data, false)
    }

    fn prune(&mut self) {
        if self.data.tracks.len() > MAX_CACHED_TRACKS {
            let mut items: Vec<(String, i64)> = self
                .data
                .tracks
                .iter()
                .map(|(k, v)| (k.clone(), v.last_played_unix))
                .collect();
            items.sort_by_key(|(_, ts)| *ts);
            let drop_n = items.len().saturating_sub(MAX_CACHED_TRACKS);
            for (k, _) in items.into_iter().take(drop_n) {
                self.data.tracks.remove(&k);
            }
        }
        if self.data.albums.len() > MAX_CACHED_ALBUMS {
            let mut items: Vec<(String, i64)> = self
                .data
                .albums
                .iter()
                .map(|(k, v)| (k.clone(), v.last_played_unix))
                .collect();
            items.sort_by_key(|(_, ts)| *ts);
            let drop_n = items.len().saturating_sub(MAX_CACHED_ALBUMS);
            for (k, _) in items.into_iter().take(drop_n) {
                self.data.albums.remove(&k);
            }
        }
    }

    fn lookup(&mut self, artist: &str, title: &str, album: &str) -> CacheLookup {
        self.ensure_loaded();
        let now_u = Utc::now().timestamp();
        let tk = track_cache_key(artist, title);
        if !tk.is_empty() {
            if let Some(entry) = self.data.tracks.get_mut(&tk) {
                entry.hit_count = entry.hit_count.saturating_add(1);
                entry.last_played_unix = now_u;
                self.data.track_hits = self.data.track_hits.saturating_add(1);
                return CacheLookup::TrackHit(entry.clone());
            }
        }
        let ak = album_cache_key(artist, album);
        if !ak.is_empty() {
            if let Some(entry) = self.data.albums.get_mut(&ak) {
                entry.hit_count = entry.hit_count.saturating_add(1);
                entry.last_played_unix = now_u;
                self.data.album_hits = self.data.album_hits.saturating_add(1);
                let mut out = entry.clone();
                out.art_source = "cache_album".to_string();
                return CacheLookup::AlbumHit(out);
            }
        }
        let alb_norm = normalize_cache_token(album);
        if !alb_norm.is_empty() {
            let mut matched_key: Option<String> = None;
            let mut unique = true;
            for (k, v) in &self.data.albums {
                if normalize_cache_token(&v.album) == alb_norm {
                    if matched_key.is_some() {
                        unique = false;
                        break;
                    }
                    matched_key = Some(k.clone());
                }
            }
            if unique {
                if let Some(k) = matched_key {
                    if let Some(entry) = self.data.albums.get_mut(&k) {
                        entry.hit_count = entry.hit_count.saturating_add(1);
                        entry.last_played_unix = now_u;
                        self.data.album_hits = self.data.album_hits.saturating_add(1);
                        let mut out = entry.clone();
                        out.art_source = "cache_album".to_string();
                        return CacheLookup::AlbumHit(out);
                    }
                }
            }
        }
        CacheLookup::Miss
    }

    fn store(&mut self, mut entry: CachedArtEntry) {
        self.ensure_loaded();
        let now_u = Utc::now().timestamp();
        entry.last_played_unix = now_u;
        if entry.hit_count == 0 {
            entry.hit_count = 1;
        }
        let has_colors = !entry.palette.is_empty() || !entry.spectrum_cols.is_empty();
        let tk = track_cache_key(&entry.artist, &entry.title);
        if !tk.is_empty() && has_colors {
            self.data.tracks.insert(tk, entry.clone());
        }
        let ak = album_cache_key(&entry.artist, &entry.album);
        if !ak.is_empty() && has_colors {
            let mut alb_entry = entry;
            alb_entry.title.clear();
            alb_entry.bpm = 0.0;
            alb_entry.duration_ms = 0;
            self.data.albums.insert(ak, alb_entry);
        }
        self.prune();
        let _ = self.save();
    }

    fn stats(&mut self) -> MusicArtCacheStats {
        self.ensure_loaded();
        MusicArtCacheStats {
            cached_tracks: self.data.tracks.len(),
            cached_albums: self.data.albums.len(),
            track_hits: self.data.track_hits,
            album_hits: self.data.album_hits,
            live_fetches: self.data.live_fetches,
        }
    }

    fn clear(&mut self) -> Result<MusicArtCacheStats> {
        self.loaded = true;
        self.data = PersistedArtCache::default();
        self.save()?;
        Ok(self.stats())
    }
}

static ART_CACHE: LazyLock<Mutex<MusicArtCache>> =
    LazyLock::new(|| Mutex::new(MusicArtCache::new(config_file("music_art_cache.json"))));

pub fn normalize_cache_token(s: &str) -> String {
    let cleaned = clean_search_token(s).to_lowercase();
    let mut out = String::with_capacity(cleaned.len());
    let mut last_space = true;
    for ch in cleaned.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

pub fn clean_search_token(s: &str) -> String {
    let norm_dash = s
        .replace(['\u{2013}', '\u{2014}', '\u{2212}'], "-")
        .replace('\u{00a0}', " ");
    let mut t = norm_dash.trim().to_string();

    for marker in [
        " (feat.", " (ft.", " (featuring ", " (with ", " [",
        " (remaster", " (20", " (19", " (deluxe", " (bonus", " (expanded",
        " (live", " (radio edit", " (single version", " (mono)", " (stereo)",
    ] {
        let low = t.to_lowercase();
        if let Some(pos) = low.find(marker) {
            if pos > 0 {
                t.truncate(pos);
            }
        }
    }
    for suffix in [
        " - remastered", " - 20", " - 19", " - live", " - radio edit",
        " - single version", " - deluxe", " - bonus track", " - mono",
        " - stereo", " - acoustic", " - instrumental",
    ] {
        let low = t.to_lowercase();
        if let Some(pos) = low.find(suffix) {
            if pos > 0 {
                t.truncate(pos);
            }
        }
    }
    if let Some((first, _)) = t.split_once(',') {
        let f = first.trim();
        if !f.is_empty() && f.len() >= 2 {
            t = f.to_string();
        }
    }
    t.trim().to_string()
}

pub fn track_cache_key(artist: &str, title: &str) -> String {
    let t = normalize_cache_token(title);
    if t.is_empty() {
        return String::new();
    }
    let a = normalize_cache_token(artist);
    if a.is_empty() {
        t
    } else {
        format!("{a}::{t}")
    }
}

pub fn album_cache_key(artist: &str, album: &str) -> String {
    let alb = normalize_cache_token(album);
    if alb.is_empty() {
        return String::new();
    }
    let a = normalize_cache_token(artist);
    if a.is_empty() {
        format!("album::{alb}")
    } else {
        format!("{a}::{alb}")
    }
}

pub fn lookup_track_or_album(artist: &str, title: &str, album: &str) -> CacheLookup {
    ART_CACHE.lock().unwrap().lookup(artist, title, album)
}

pub fn store_cached_art_entry(entry: CachedArtEntry) {
    ART_CACHE.lock().unwrap().store(entry);
}

pub fn record_live_art_fetch() {
    let mut g = ART_CACHE.lock().unwrap();
    g.ensure_loaded();
    g.data.live_fetches = g.data.live_fetches.saturating_add(1);
}

pub fn get_music_art_cache_stats() -> MusicArtCacheStats {
    ART_CACHE.lock().unwrap().stats()
}

pub fn clear_music_art_cache() -> Result<MusicArtCacheStats> {
    ART_CACHE.lock().unwrap().clear()
}

fn color_to_hex(c: Color) -> String {
    format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

fn lift_led_color(r: f64, g: f64, b: f64, sat_boost: f64, min_peak: f64) -> Color {
    let c = Color::new(
        r.clamp(0.0, 255.0).round() as u8,
        g.clamp(0.0, 255.0).round() as u8,
        b.clamp(0.0, 255.0).round() as u8,
    );
    let (h, s, v) = c.to_hsv_unit();
    let new_s = if s > 0.08 { (s * sat_boost).clamp(0.0, 1.0) } else { s };
    let new_v = v.max(min_peak / 255.0).clamp(0.0, 1.0);
    Color::from_hsv_unit(h, new_s, new_v)
}

pub fn extract_album_art_colors_from_bytes(bytes: &[u8]) -> Option<AlbumArtColors> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let rgb = decoded.to_rgb8();
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 {
        return None;
    }

    // 1. Dominant 4-color palette + bright highlight hue from 36 hue bins.
    let mut bins = [(0.0f64, 0.0f64, 0.0f64, 0.0f64, 0usize); 36];
    let mut neutral = (0.0f64, 0.0f64, 0.0f64, 0usize);
    let mut best_chroma = (0.0f64, Color::new(255, 220, 120));
    let sx = (w / 36).max(1) as usize;
    let sy = (h / 36).max(1) as usize;
    for y in (0..h).step_by(sy) {
        for x in (0..w).step_by(sx) {
            let p = rgb.get_pixel(x, y);
            let (rf, gf, bf) = (p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
            let max_c = rf.max(gf).max(bf);
            let min_c = rf.min(gf).min(bf);
            let d = max_c - min_c;
            let sat = if max_c > 0.0 { d / max_c } else { 0.0 };
            if sat < 0.16 || max_c < 0.14 {
                neutral.0 += p[0] as f64;
                neutral.1 += p[1] as f64;
                neutral.2 += p[2] as f64;
                neutral.3 += 1;
                continue;
            }
            let chroma_score = sat * sat * max_c;
            if chroma_score > best_chroma.0 {
                best_chroma = (chroma_score, Color::new(p[0], p[1], p[2]));
            }
            let hue = if d > 0.0 {
                let raw = if (max_c - rf).abs() < f64::EPSILON {
                    60.0 * ((gf - bf) / d).rem_euclid(6.0)
                } else if (max_c - gf).abs() < f64::EPSILON {
                    60.0 * (((bf - rf) / d) + 2.0)
                } else {
                    60.0 * (((rf - gf) / d) + 4.0)
                };
                raw.rem_euclid(360.0)
            } else {
                0.0
            };
            let bi = ((hue / 10.0) as usize) % 36;
            let wt = sat * sat * 1.8 + (1.0 - (max_c - 0.68).abs()) * 0.6;
            bins[bi].0 += p[0] as f64 * wt;
            bins[bi].1 += p[1] as f64 * wt;
            bins[bi].2 += p[2] as f64 * wt;
            bins[bi].3 += wt;
            bins[bi].4 += 1;
        }
    }

    let mut cands: Vec<(Color, f64)> = bins
        .iter()
        .filter(|b| b.4 > 0 && b.3 > 0.0)
        .map(|b| {
            let col = lift_led_color(b.0 / b.3, b.1 / b.3, b.2 / b.3, 1.12, 195.0);
            (col, b.3 * (1.0 + 0.05 * b.4 as f64))
        })
        .collect();
    cands.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut picked: Vec<Color> = Vec::with_capacity(4);
    for (c, _) in cands {
        let far = picked.iter().all(|p| {
            let dr = c.r as f64 - p.r as f64;
            let dg = c.g as f64 - p.g as f64;
            let db = c.b as f64 - p.b as f64;
            (dr * dr + dg * dg + db * db).sqrt() >= 60.0
        });
        if far {
            picked.push(c);
            if picked.len() == 3 {
                break;
            }
        }
    }
    if picked.is_empty() {
        picked.push(Color::new(0xE8, 0xF0, 0xFF));
        picked.push(Color::new(0x64, 0xB5, 0xF6));
        picked.push(Color::new(0xFF, 0xD5, 0x4F));
    }
    while picked.len() < 3 {
        let last = *picked.last().unwrap();
        let (lh, ls, lv) = last.to_hsv_unit();
        picked.push(Color::from_hsv_unit((lh + 0.34) % 1.0, ls.max(0.72), lv.max(0.88)));
    }

    let bg = if neutral.3 > 0 && (neutral.0 + neutral.1 + neutral.2) / (neutral.3 as f64) < 95.0 {
        let inv = 0.45 / neutral.3 as f64;
        Color::new(
            (neutral.0 * inv).clamp(8.0, 64.0).round() as u8,
            (neutral.1 * inv).clamp(8.0, 64.0).round() as u8,
            (neutral.2 * inv).clamp(10.0, 72.0).round() as u8,
        )
    } else {
        Color::new(
            ((picked[0].r as f64 * 0.14).max(6.0)).round() as u8,
            ((picked[0].g as f64 * 0.14).max(6.0)).round() as u8,
            ((picked[0].b as f64 * 0.16).max(12.0)).round() as u8,
        )
    };
    let palette_cols = [picked[0], picked[1], picked[2], bg];

    let hi_src = if best_chroma.0 > 0.01 { best_chroma.1 } else { picked[0] };
    let highlight = lift_led_color(hi_src.r as f64, hi_src.g as f64, hi_src.b as f64, 1.15, 240.0);

    // 2. 20-column horizontal + vertical album-art slice extraction.
    let small = decoded.resize_exact(20, 6, FilterType::Triangle).to_rgb8();
    let mut spectrum_cols = Vec::with_capacity(20);
    let mut spectrum_top_cols = Vec::with_capacity(20);

    for col in 0..20usize {
        let fallback = picked[(col * 3) / 20];
        let sample_band = |row_start: u32, row_end: u32, min_peak: f64| -> Color {
            let mut sr = 0.0f64;
            let mut sg = 0.0f64;
            let mut sb = 0.0f64;
            let mut sw = 0.0f64;
            let mut max_raw = 0.0f64;
            for row in row_start..row_end {
                let p = small.get_pixel(col as u32, row);
                let rf = p[0] as f64;
                let gf = p[1] as f64;
                let bf = p[2] as f64;
                let mx = rf.max(gf).max(bf);
                let mn = rf.min(gf).min(bf);
                max_raw = max_raw.max(mx);
                let sat = if mx > 1.0 { (mx - mn) / mx } else { 0.0 };
                let wt = 0.35 + 2.2 * sat;
                sr += rf * wt;
                sg += gf * wt;
                sb += bf * wt;
                sw += wt;
            }
            let (mut ar, mut ag, mut ab) = if sw > 0.0 {
                (sr / sw, sg / sw, sb / sw)
            } else {
                (fallback.r as f64, fallback.g as f64, fallback.b as f64)
            };
            // Dark cover borders stay visible by blending smoothly into vibrant cover palette.
            if max_raw < 42.0 {
                let mix = ((42.0 - max_raw) / 42.0).max(0.65).clamp(0.0, 0.92);
                ar = ar * (1.0 - mix) + fallback.r as f64 * mix;
                ag = ag * (1.0 - mix) + fallback.g as f64 * mix;
                ab = ab * (1.0 - mix) + fallback.b as f64 * mix;
            }
            lift_led_color(ar, ag, ab, 1.18, min_peak)
        };

        let base_c = sample_band(2, 6, 175.0);
        let mut top_c = sample_band(0, 3, 215.0);
        let diff = ((top_c.r as i32 - base_c.r as i32).abs()
            + (top_c.g as i32 - base_c.g as i32).abs()
            + (top_c.b as i32 - base_c.b as i32).abs()) as f64;
        if diff < 36.0 {
            top_c = top_c.blend(highlight, 0.28);
        }
        spectrum_cols.push(color_to_hex(base_c));
        spectrum_top_cols.push(color_to_hex(top_c));
    }

    Some(AlbumArtColors {
        palette: palette_cols.iter().copied().map(color_to_hex).collect(),
        highlight_hex: color_to_hex(highlight),
        spectrum_cols,
        spectrum_top_cols,
    })
}

pub fn load_test_cache_from_path(path: &Path) -> (usize, usize) {
    let mut c = MusicArtCache::new(path.to_path_buf());
    let s = c.stats();
    (s.cached_tracks, s.cached_albums)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, ImageFormat, Rgb};
    use std::io::Cursor;

    #[test]
    fn extract_album_art_colors_maps_20_columns_and_bright_highlight() {
        let img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_fn(60, 30, |x, y| {
            if y < 6 {
                Rgb([255, 220, 40]) // bright gold top strip
            } else if x < 20 {
                Rgb([245, 25, 30]) // left red
            } else if x < 40 {
                Rgb([25, 235, 60]) // middle green
            } else {
                Rgb([30, 75, 250]) // right blue
            }
        });
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        let art = extract_album_art_colors_from_bytes(buf.get_ref()).expect("art colors");
        assert_eq!(art.palette.len(), 4);
        assert_eq!(art.spectrum_cols.len(), 20);
        assert_eq!(art.spectrum_top_cols.len(), 20);

        let c0 = Color::from_hex(&art.spectrum_cols[0], Color::BLACK);
        let c10 = Color::from_hex(&art.spectrum_cols[10], Color::BLACK);
        let c19 = Color::from_hex(&art.spectrum_cols[19], Color::BLACK);
        assert!(c0.r > c0.g && c0.r > c0.b, "col 0 should be red: {:?}", c0);
        assert!(c10.g > c10.r && c10.g > c10.b, "col 10 should be green: {:?}", c10);
        assert!(c19.b > c19.r && c19.b > c19.g, "col 19 should be blue: {:?}", c19);

        let hi = Color::from_hex(&art.highlight_hex, Color::BLACK);
        assert!(hi.r.max(hi.g).max(hi.b) >= 200, "highlight should be bright: {:?}", hi);

        // Dark-border cover protection keeps dark columns visible
        let border_img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::from_fn(40, 20, |x, _| {
            if x < 10 {
                Rgb([5, 5, 5])
            } else {
                Rgb([255, 60, 180])
            }
        });
        let mut bbuf = Cursor::new(Vec::new());
        border_img.write_to(&mut bbuf, ImageFormat::Png).unwrap();
        let bart = extract_album_art_colors_from_bytes(bbuf.get_ref()).expect("border art");
        let b0 = Color::from_hex(&bart.spectrum_cols[0], Color::BLACK);
        assert!(b0.r.max(b0.g).max(b0.b) >= 120, "black border column should stay lifted: {:?}", b0);
    }

    #[test]
    fn disk_cache_replays_track_and_shares_album_art_across_songs() {
        let path = std::env::temp_dir().join(format!("arco_music_cache_test_{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let cols: Vec<String> = (0..20).map(|i| format!("{:02X}80FF", i * 12)).collect();
        {
            let mut cache = MusicArtCache::new(path.clone());
            cache.store(CachedArtEntry {
                artist: "Daft Punk".to_string(),
                album: "Discovery".to_string(),
                title: "One More Time (Remastered 2001)".to_string(),
                genre: "Electronic".to_string(),
                bpm: 123.0,
                palette: vec!["FF40A0".into(), "00E5FF".into(), "FFD000".into(), "120820".into()],
                highlight_hex: "FFD000".to_string(),
                spectrum_cols: cols.clone(),
                spectrum_top_cols: cols.clone(),
                art_source: "deezer".to_string(),
                ..Default::default()
            });
            match cache.lookup("daft punk", "One More Time", "Discovery") {
                CacheLookup::TrackHit(e) => {
                    assert_eq!(e.spectrum_cols, cols);
                    assert_eq!(e.bpm, 123.0);
                }
                other => panic!("expected TrackHit, got {:?}", other),
            }
            match cache.lookup("Daft Punk", "Aerodynamic", "Discovery") {
                CacheLookup::AlbumHit(e) => {
                    assert_eq!(e.spectrum_cols, cols);
                    assert_eq!(e.art_source, "cache_album");
                }
                other => panic!("expected AlbumHit, got {:?}", other),
            }
        }
        // Reload from disk and verify persistence
        let mut reloaded = MusicArtCache::new(path.clone());
        match reloaded.lookup("Daft Punk", "Harder Better Faster Stronger", "Discovery") {
            CacheLookup::AlbumHit(e) => {
                assert_eq!(e.palette[0], "FF40A0");
                assert_eq!(e.spectrum_cols.len(), 20);
            }
            other => panic!("expected persisted AlbumHit, got {:?}", other),
        }
        let _ = std::fs::remove_file(&path);
    }
}
