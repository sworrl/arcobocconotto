use image::imageops::FilterType;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use arco_core::{Color, GameGenerativeTheme};
use arco_hid::rebuild_event_map_from_palette;

static ARTWORK_CACHE: LazyLock<Mutex<HashMap<String, Option<[Color; 4]>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static STEAM_ROOTS: LazyLock<Mutex<Option<Vec<PathBuf>>>> = LazyLock::new(|| Mutex::new(None));

#[cfg(windows)]
fn registry_steam_path() -> Option<PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_VALUE_TYPE,
    };
    let sub: Vec<u16> = "Software\\Valve\\Steam\0".encode_utf16().collect();
    let val_name: Vec<u16> = "SteamPath\0".encode_utf16().collect();
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut hkey) }.is_err() {
        return None;
    }
    let mut val_type = REG_VALUE_TYPE::default();
    let mut buf = [0u8; 1024];
    let mut sz = buf.len() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut sz),
        )
    };
    let _ = unsafe { RegCloseKey(hkey) };
    if ok.is_err() || sz < 2 {
        return None;
    }
    let u16_len = (sz as usize) / 2;
    let wide: Vec<u16> = buf[..u16_len * 2]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    let s = String::from_utf16_lossy(&wide).trim().replace('/', "\\");
    if s.is_empty() {
        None
    } else {
        let p = PathBuf::from(s);
        if p.is_dir() { Some(p) } else { None }
    }
}

#[cfg(not(windows))]
fn registry_steam_path() -> Option<PathBuf> {
    None
}

pub fn discover_steam_roots(home: &Path, drives: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if p.is_dir() && !roots.iter().any(|r| r == &p) {
            roots.push(p);
        }
    };
    if let Some(rp) = registry_steam_path() {
        push_unique(rp);
    }
    for cand in [
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".steam/root"),
    ] {
        push_unique(cand);
    }
    for d in drives {
        push_unique(d.join("Steam"));
        push_unique(d.join(r"Program Files (x86)\Steam"));
    }
    roots
}

fn cached_steam_roots() -> Vec<PathBuf> {
    let mut g = STEAM_ROOTS.lock().unwrap();
    if let Some(ref r) = *g {
        return r.clone();
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let drives = crate::platform::available_drives();
    let roots = discover_steam_roots(&home, &drives);
    *g = Some(roots.clone());
    roots
}

pub fn find_steam_artwork_paths(steam_roots: &[PathBuf], app_id: &str) -> (Option<PathBuf>, Option<PathBuf>) {
    let aid = app_id.trim();
    if aid.is_empty() {
        return (None, None);
    }
    let mut logo: Option<PathBuf> = None;
    let mut hero: Option<(u8, PathBuf)> = None;

    let consider_file = |path: PathBuf, logo: &mut Option<PathBuf>, hero: &mut Option<(u8, PathBuf)>| {
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else { return };
        let low = fname.to_lowercase();
        if !low.ends_with(".png") && !low.ends_with(".jpg") && !low.ends_with(".jpeg") {
            return;
        }
        if low == "logo.png" || low == format!("{aid}_logo.png") {
            if logo.is_none() {
                *logo = Some(path);
            }
            return;
        }
        let rank = if low == "library_header.jpg" || low == "library_header.png" || low == format!("{aid}_library_header.jpg") {
            1
        } else if low == "header.jpg" || low == "header.png" || low == format!("{aid}_header.jpg") {
            2
        } else if low == "library_capsule.jpg" || low == "library_capsule.png" || low == "library_600x900.jpg" || low == format!("{aid}_library_600x900.jpg") {
            3
        } else if low == "library_hero.jpg" || low == "library_hero.png" || low == format!("{aid}_library_hero.jpg") {
            4
        } else {
            return;
        };
        if hero.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
            *hero = Some((rank, path));
        }
    };

    for root in steam_roots {
        let cache_dir = root.join("appcache").join("librarycache");
        if !cache_dir.is_dir() {
            continue;
        }
        let app_dir = cache_dir.join(aid);
        if app_dir.is_dir() {
            if let Ok(ents) = fs::read_dir(&app_dir) {
                for ent in ents.flatten() {
                    let p = ent.path();
                    if p.is_file() {
                        consider_file(p, &mut logo, &mut hero);
                    } else if p.is_dir() {
                        // Newer Steam client nests files under <appid>/<sha>/
                        if let Ok(sub_ents) = fs::read_dir(&p) {
                            for sub in sub_ents.flatten() {
                                let sp = sub.path();
                                if sp.is_file() {
                                    consider_file(sp, &mut logo, &mut hero);
                                }
                            }
                        }
                    }
                }
            }
        }
        for name in [
            format!("{aid}_logo.png"),
            format!("{aid}_library_hero.jpg"),
            format!("{aid}_library_header.jpg"),
            format!("{aid}_header.jpg"),
            format!("{aid}_library_600x900.jpg"),
        ] {
            let p = cache_dir.join(name);
            if p.is_file() {
                consider_file(p, &mut logo, &mut hero);
            }
        }
        if logo.is_some() && hero.as_ref().map(|(r, _)| *r == 1).unwrap_or(false) {
            break;
        }
    }

    (logo, hero.map(|(_, p)| p))
}

pub fn extract_palette_from_image_file(path: &Path, prefer_opaque_logo: bool) -> Option<Vec<Color>> {
    let bytes = fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let small = img.resize_exact(48, 48, FilterType::Triangle).to_rgba8();

    let mut bins = [(0.0f64, 0.0f64, 0.0f64, 0.0f64, 0u32); 512];
    for px in small.pixels() {
        let [r, g, b, a] = px.0;
        if prefer_opaque_logo && a < 128 {
            continue;
        }
        let rf = r as f64;
        let gf = g as f64;
        let bf = b as f64;
        let mx = rf.max(gf).max(bf);
        let mn = rf.min(gf).min(bf);
        if mx < 22.0 {
            continue;
        }
        let sat = (mx - mn) / mx;
        if prefer_opaque_logo && sat < 0.16 {
            continue;
        }
        let val = mx / 255.0;
        let alpha_w = if prefer_opaque_logo { a as f64 / 255.0 } else { 1.0 };
        let w = (0.18 + 2.6 * sat.powf(1.15) * val) * alpha_w;
        let bi = (((r >> 5) as usize) << 6) | (((g >> 5) as usize) << 3) | ((b >> 5) as usize);
        bins[bi].0 += rf * w;
        bins[bi].1 += gf * w;
        bins[bi].2 += bf * w;
        bins[bi].3 += w;
        bins[bi].4 += 1;
    }

    let mut cands: Vec<(Color, f64)> = bins
        .iter()
        .filter(|b| b.4 > 0 && b.3 > 0.01)
        .map(|b| {
            let mut r = b.0 / b.3;
            let mut g = b.1 / b.3;
            let mut bl = b.2 / b.3;
            let mx = r.max(g).max(bl);
            if mx > 8.0 && mx < 185.0 {
                let gain = (225.0 / mx).min(2.2);
                r = (r * gain).min(255.0);
                g = (g * gain).min(255.0);
                bl = (bl * gain).min(255.0);
            }
            let c = Color::new(
                r.clamp(0.0, 255.0).round() as u8,
                g.clamp(0.0, 255.0).round() as u8,
                bl.clamp(0.0, 255.0).round() as u8,
            );
            (c, b.3)
        })
        .collect();
    cands.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut picked: Vec<Color> = Vec::with_capacity(4);
    for (c, _) in cands {
        let far = picked.iter().all(|p| {
            let dr = c.r as f64 - p.r as f64;
            let dg = c.g as f64 - p.g as f64;
            let db = c.b as f64 - p.b as f64;
            (dr * dr + dg * dg + db * db).sqrt() >= 62.0
        });
        if far {
            picked.push(c);
            if picked.len() == 4 {
                break;
            }
        }
    }
    if picked.is_empty() {
        None
    } else {
        Some(picked)
    }
}

fn build_quad_from_sources(logo_cols: Option<Vec<Color>>, hero_cols: Option<Vec<Color>>) -> Option<[Color; 4]> {
    let mut picked: Vec<Color> = Vec::with_capacity(4);
    let mut push_distinct = |c: Color| {
        if picked.len() >= 3 {
            return;
        }
        let far = picked.iter().all(|p| {
            let dr = c.r as f64 - p.r as f64;
            let dg = c.g as f64 - p.g as f64;
            let db = c.b as f64 - p.b as f64;
            (dr * dr + dg * dg + db * db).sqrt() >= 56.0
        });
        if far {
            picked.push(c);
        }
    };

    if let Some(ref lc) = logo_cols {
        for &c in lc.iter().take(2) {
            push_distinct(c);
        }
    }
    if let Some(ref hc) = hero_cols {
        for &c in hc.iter().take(3) {
            push_distinct(c);
        }
    }
    if let Some(ref lc) = logo_cols {
        for &c in lc {
            push_distinct(c);
        }
    }
    if picked.is_empty() {
        return None;
    }
    while picked.len() < 3 {
        let last = *picked.last().unwrap();
        let (h, s, v) = last.to_hsv_unit();
        picked.push(Color::from_hsv_unit((h + 0.36) % 1.0, s.max(0.70), v.max(0.85)));
    }
    let deep_bg = hero_cols
        .as_ref()
        .and_then(|hc| hc.last().copied())
        .map(|c| c.scale(0.28))
        .unwrap_or_else(|| picked[0].scale(0.22));
    let bg = Color::new(
        deep_bg.r.max(10),
        deep_bg.g.max(10),
        deep_bg.b.max(14),
    );
    Some([picked[0], picked[1], picked[2], bg])
}

pub fn get_cached_steam_artwork_palette(app_id: &str) -> Option<[Color; 4]> {
    let aid = app_id.trim();
    if aid.is_empty() {
        return None;
    }
    ARTWORK_CACHE.lock().unwrap().get(aid).copied().flatten()
}

pub fn get_steam_artwork_palette(app_id: &str) -> Option<[Color; 4]> {
    let aid = app_id.trim();
    if aid.is_empty() {
        return None;
    }
    if let Some(hit) = ARTWORK_CACHE.lock().unwrap().get(aid).copied() {
        return hit;
    }
    let roots = cached_steam_roots();
    let (logo_path, hero_path) = find_steam_artwork_paths(&roots, aid);
    let logo_cols = logo_path
        .as_deref()
        .and_then(|p| extract_palette_from_image_file(p, true));
    let hero_cols = hero_path
        .as_deref()
        .and_then(|p| extract_palette_from_image_file(p, false));
    let quad = build_quad_from_sources(logo_cols, hero_cols);
    ARTWORK_CACHE.lock().unwrap().insert(aid.to_string(), quad);
    quad
}

pub fn enrich_theme_with_steam_artwork(theme: &mut GameGenerativeTheme, steam_app_id: &str) {
    let aid = steam_app_id.trim();
    if aid.is_empty() {
        return;
    }
    let Some(quad) = get_steam_artwork_palette(aid) else {
        return;
    };
    apply_artwork_quad(theme, quad);
}

pub fn enrich_theme_with_cached_artwork(theme: &mut GameGenerativeTheme, steam_app_id: &str) {
    let aid = steam_app_id.trim();
    if aid.is_empty() {
        return;
    }
    let Some(quad) = get_cached_steam_artwork_palette(aid) else {
        return;
    };
    apply_artwork_quad(theme, quad);
}

fn apply_artwork_quad(theme: &mut GameGenerativeTheme, quad: [Color; 4]) {
    theme.artwork_palette = quad.iter().map(|c| c.to_hash_hex()).collect();
    if theme.palette_source == "procedural" || theme.palette_source.is_empty() {
        theme.ambient_palette = quad;
        theme.ambient_hex = std::array::from_fn(|i| quad[i].to_hash_hex());
        theme.palette_source = "steam_art".to_string();
        rebuild_event_map_from_palette(theme);
    } else if theme.palette_source == "bespoke" {
        theme.palette_source = "bespoke+steam_art".to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn extract_steam_logo_and_hero_from_nested_hash_dir() {
        let dir = std::env::temp_dir().join(format!("arco_steam_art_{}", std::process::id()));
        let nested = dir.join("appcache").join("librarycache").join("4078430").join("deadbeef");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&nested).unwrap();

        let logo_path = nested.join("logo.png");
        let logo_img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(64, 64, |x, y| {
            if (16..48).contains(&x) && (16..48).contains(&y) {
                Rgba([255, 145, 20, 255]) // bright amber emblem
            } else {
                Rgba([0, 0, 0, 0]) // transparent background
            }
        });
        logo_img.save(&logo_path).unwrap();

        let hero_path = nested.join("library_hero.jpg");
        let hero_img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(64, 64, |_, y| {
            if y < 32 {
                Rgba([10, 210, 255, 255]) // cyan sky
            } else {
                Rgba([25, 30, 85, 255]) // deep indigo
            }
        });
        image::DynamicImage::ImageRgba8(hero_img).to_rgb8().save(&hero_path).unwrap();

        let (found_logo, found_hero) = find_steam_artwork_paths(&[dir.clone()], "4078430");
        assert_eq!(found_logo.as_deref(), Some(logo_path.as_path()));
        assert_eq!(found_hero.as_deref(), Some(hero_path.as_path()));

        let lcols = extract_palette_from_image_file(&logo_path, true).expect("logo palette");
        assert!(lcols[0].r > 180 && lcols[0].g > 90 && lcols[0].b < 80, "logo should pick amber: {:?}", lcols);

        let hcols = extract_palette_from_image_file(&hero_path, false).expect("hero palette");
        assert!(hcols.iter().any(|c| c.b > 180 && c.g > 150), "hero should pick cyan: {:?}", hcols);

        let quad = build_quad_from_sources(Some(lcols), Some(hcols)).expect("quad");
        assert_eq!(quad.len(), 4);

        let _ = fs::remove_dir_all(&dir);
    }
}
