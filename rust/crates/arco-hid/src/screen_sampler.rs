use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    LazyLock, Mutex,
};
use std::time::{Duration, Instant};

use arco_core::Color;

pub const SAMPLE_W: usize = 24;
pub const SAMPLE_H: usize = 12;

#[derive(Debug, Clone, Serialize)]
pub struct ScreenColorStatus {
    pub enabled: bool,
    pub blend: f64,
    pub active: bool,
    pub valid: bool,
    pub validity: f64,
    pub palette_hex: Vec<String>,
    pub last_sample_ms: f64,
}

#[derive(Debug, Clone)]
pub struct ScreenColorSnapshot {
    pub enabled: bool,
    pub blend: f64,
    pub valid: bool,
    pub validity: f64,
    pub grid: [[Color; 21]; 6],
    pub palette: [Color; 4],
    pub avg_color: Color,
    pub last_sample_ms: f64,
}

impl Default for ScreenColorSnapshot {
    fn default() -> Self {
        Self {
            enabled: true,
            blend: 0.72,
            valid: false,
            validity: 0.0,
            grid: [[Color::BLACK; 21]; 6],
            palette: [Color::BLACK; 4],
            avg_color: Color::BLACK,
            last_sample_ms: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RawScreenAnalysis {
    pub valid: bool,
    pub grid: [[Color; 21]; 6],
    pub palette: [Color; 4],
    pub avg_color: Color,
}

struct SamplerState {
    enabled: bool,
    blend: f64,
    valid: bool,
    validity: f64,
    seeded: bool,
    smooth_grid: [[[f64; 3]; 21]; 6],
    smooth_pal: [[f64; 3]; 4],
    grid: [[Color; 21]; 6],
    palette: [Color; 4],
    avg_color: Color,
    last_sample_ms: f64,
    lease_until: Instant,
}

impl SamplerState {
    fn new() -> Self {
        Self {
            enabled: true,
            blend: 0.72,
            valid: false,
            validity: 0.0,
            seeded: false,
            smooth_grid: [[[0.0; 3]; 21]; 6],
            smooth_pal: [[0.0; 3]; 4],
            grid: [[Color::BLACK; 21]; 6],
            palette: [Color::BLACK; 4],
            avg_color: Color::BLACK,
            last_sample_ms: 0.0,
            lease_until: Instant::now() - Duration::from_secs(10),
        }
    }

    fn apply_analysis(&mut self, analysis: Option<RawScreenAnalysis>, sample_ms: f64) {
        self.last_sample_ms = sample_ms;
        let Some(raw) = analysis else {
            self.validity *= 0.78;
            if self.validity < 0.02 {
                self.validity = 0.0;
                self.valid = false;
            }
            return;
        };
        if !raw.valid {
            self.validity *= 0.78;
            if self.validity < 0.02 {
                self.validity = 0.0;
                self.valid = false;
            }
            return;
        }
        self.valid = true;
        self.validity = (self.validity + 0.25).min(1.0);
        self.avg_color = raw.avg_color;

        let g_alpha = if self.seeded { 0.28 } else { 1.0 };
        let p_alpha = if self.seeded { 0.22 } else { 1.0 };
        for r in 0..6 {
            for c in 0..21 {
                let px = raw.grid[r][c];
                let s = &mut self.smooth_grid[r][c];
                s[0] += (px.r as f64 - s[0]) * g_alpha;
                s[1] += (px.g as f64 - s[1]) * g_alpha;
                s[2] += (px.b as f64 - s[2]) * g_alpha;
                self.grid[r][c] = Color::new(
                    s[0].clamp(0.0, 255.0).round() as u8,
                    s[1].clamp(0.0, 255.0).round() as u8,
                    s[2].clamp(0.0, 255.0).round() as u8,
                );
            }
        }
        for i in 0..4 {
            let px = raw.palette[i];
            let s = &mut self.smooth_pal[i];
            s[0] += (px.r as f64 - s[0]) * p_alpha;
            s[1] += (px.g as f64 - s[1]) * p_alpha;
            s[2] += (px.b as f64 - s[2]) * p_alpha;
            self.palette[i] = Color::new(
                s[0].clamp(0.0, 255.0).round() as u8,
                s[1].clamp(0.0, 255.0).round() as u8,
                s[2].clamp(0.0, 255.0).round() as u8,
            );
        }
        self.seeded = true;
    }
}

static SAMPLER_STARTED: AtomicBool = AtomicBool::new(false);
static SAMPLER: LazyLock<Mutex<SamplerState>> = LazyLock::new(|| Mutex::new(SamplerState::new()));

pub fn set_screen_color_config(enabled: bool, blend: f64) {
    let mut g = SAMPLER.lock().unwrap();
    g.enabled = enabled;
    g.blend = blend.clamp(0.0, 1.0);
    if !enabled {
        g.valid = false;
        g.validity = 0.0;
    }
}

pub fn get_screen_color_config() -> (bool, f64) {
    let g = SAMPLER.lock().unwrap();
    (g.enabled, g.blend)
}

pub fn mark_screen_sampler_active() {
    {
        let mut g = SAMPLER.lock().unwrap();
        g.lease_until = Instant::now() + Duration::from_millis(1500);
    }
    if !SAMPLER_STARTED.swap(true, Ordering::SeqCst) {
        std::thread::Builder::new()
            .name("arco-screen-sampler".to_string())
            .spawn(sampler_thread_main)
            .ok();
    }
}

pub fn get_screen_color_snapshot() -> ScreenColorSnapshot {
    let g = SAMPLER.lock().unwrap();
    let leased = g.lease_until > Instant::now();
    let active_valid = g.enabled && leased && g.valid && g.validity > 0.01;
    ScreenColorSnapshot {
        enabled: g.enabled,
        blend: g.blend,
        valid: active_valid,
        validity: if g.enabled && leased { g.validity } else { 0.0 },
        grid: g.grid,
        palette: g.palette,
        avg_color: g.avg_color,
        last_sample_ms: g.last_sample_ms,
    }
}

pub fn get_screen_color_status() -> ScreenColorStatus {
    let g = SAMPLER.lock().unwrap();
    let leased = g.lease_until > Instant::now();
    let active = g.enabled && leased;
    ScreenColorStatus {
        enabled: g.enabled,
        blend: g.blend,
        active,
        valid: active && g.valid,
        validity: if active { g.validity } else { 0.0 },
        palette_hex: if active && g.valid {
            g.palette.iter().map(|c| c.to_hash_hex()).collect()
        } else {
            Vec::new()
        },
        last_sample_ms: g.last_sample_ms,
    }
}

fn boost_vibrancy(r: f64, g: f64, b: f64) -> Color {
    let base = Color::new(
        r.clamp(0.0, 255.0).round() as u8,
        g.clamp(0.0, 255.0).round() as u8,
        b.clamp(0.0, 255.0).round() as u8,
    );
    let (h, s, v) = base.to_hsv_unit();
    if s > 0.08 && v > 0.06 {
        let boosted_s = (s * 1.22).clamp(0.0, 1.0);
        let boosted_v = (v * 1.12).clamp(0.0, 1.0);
        Color::from_hsv_unit(h, boosted_s, boosted_v)
    } else {
        base
    }
}

pub fn analyze_bgra_frame(bgra: &[u8], w: usize, h: usize) -> RawScreenAnalysis {
    let expected = w.saturating_mul(h).saturating_mul(4);
    if w == 0 || h == 0 || bgra.len() < expected {
        return RawScreenAnalysis {
            valid: false,
            grid: [[Color::BLACK; 21]; 6],
            palette: [Color::BLACK; 4],
            avg_color: Color::BLACK,
        };
    }

    let total_px = (w * h) as f64;
    let mut non_black = 0usize;
    let mut sum_max = 0.0f64;
    let mut sum_r = 0.0f64;
    let mut sum_g = 0.0f64;
    let mut sum_b = 0.0f64;

    // 512 color buckets (3-bit per channel)
    let mut bins = [(0.0f64, 0.0f64, 0.0f64, 0.0f64, 0u32); 512];
    let mut dark_acc = (0.0f64, 0.0f64, 0.0f64, 0u32);

    for i in 0..(w * h) {
        let off = i * 4;
        let b = bgra[off] as f64;
        let g = bgra[off + 1] as f64;
        let r = bgra[off + 2] as f64;
        let mx = r.max(g).max(b);
        let mn = r.min(g).min(b);
        if mx >= 16.0 {
            non_black += 1;
        }
        sum_max += mx;
        sum_r += r;
        sum_g += g;
        sum_b += b;

        if mx < 75.0 && mx >= 8.0 {
            dark_acc.0 += r;
            dark_acc.1 += g;
            dark_acc.2 += b;
            dark_acc.3 += 1;
        }

        let sat = if mx > 1.0 { (mx - mn) / mx } else { 0.0 };
        let val = mx / 255.0;
        let weight = 0.25 + 2.4 * sat.powf(1.3) * val;

        let br = ((bgra[off + 2] >> 5) as usize) & 7;
        let bg = ((bgra[off + 1] >> 5) as usize) & 7;
        let bb = ((bgra[off] >> 5) as usize) & 7;
        let bi = (br << 6) | (bg << 3) | bb;
        bins[bi].0 += r * weight;
        bins[bi].1 += g * weight;
        bins[bi].2 += b * weight;
        bins[bi].3 += weight;
        bins[bi].4 += 1;
    }

    let valid_ratio = non_black as f64 / total_px;
    let mean_max = sum_max / total_px;
    if valid_ratio < 0.06 || mean_max < 10.0 {
        return RawScreenAnalysis {
            valid: false,
            grid: [[Color::BLACK; 21]; 6],
            palette: [Color::BLACK; 4],
            avg_color: Color::BLACK,
        };
    }

    let avg_color = boost_vibrancy(sum_r / total_px, sum_g / total_px, sum_b / total_px);

    // Downsample to 21x6 matrix
    let mut grid = [[Color::BLACK; 21]; 6];
    for row in 0..6usize {
        let y0 = (row * h) / 6;
        let y1 = (((row + 1) * h) / 6).max(y0 + 1).min(h);
        for col in 0..21usize {
            let x0 = (col * w) / 21;
            let x1 = (((col + 1) * w) / 21).max(x0 + 1).min(w);
            let mut cr = 0.0f64;
            let mut cg = 0.0f64;
            let mut cb = 0.0f64;
            let mut cnt = 0.0f64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let off = (y * w + x) * 4;
                    cb += bgra[off] as f64;
                    cg += bgra[off + 1] as f64;
                    cr += bgra[off + 2] as f64;
                    cnt += 1.0;
                }
            }
            if cnt > 0.0 {
                grid[row][col] = boost_vibrancy(cr / cnt, cg / cnt, cb / cnt);
            }
        }
    }

    // Extract 4 dominant vibrant colors (3 foreground + 1 dark anchor)
    let mut cands: Vec<(f64, f64, f64, f64)> = bins
        .iter()
        .filter(|b| b.4 > 0 && b.3 > 0.01)
        .map(|b| {
            let col = boost_vibrancy(b.0 / b.3, b.1 / b.3, b.2 / b.3);
            (col.r as f64, col.g as f64, col.b as f64, b.3)
        })
        .collect();
    cands.sort_by(|a, b| b.3.total_cmp(&a.3));

    let mut picked: Vec<Color> = Vec::with_capacity(4);
    for (r, g, b, _) in cands {
        let far_enough = picked.iter().all(|p| {
            let dr = r - p.r as f64;
            let dg = g - p.g as f64;
            let db = b - p.b as f64;
            (dr * dr + dg * dg + db * db).sqrt() >= 58.0
        });
        if far_enough {
            picked.push(Color::new(
                r.clamp(0.0, 255.0).round() as u8,
                g.clamp(0.0, 255.0).round() as u8,
                b.clamp(0.0, 255.0).round() as u8,
            ));
            if picked.len() == 3 {
                break;
            }
        }
    }
    if picked.is_empty() {
        picked.push(avg_color);
    }
    while picked.len() < 3 {
        let last = *picked.last().unwrap();
        picked.push(Color::new(
            (last.b as f64 * 0.72 + 28.0).min(255.0) as u8,
            (last.r as f64 * 0.72 + 24.0).min(255.0) as u8,
            (last.g as f64 * 0.78 + 34.0).min(255.0) as u8,
        ));
    }
    let anchor = if dark_acc.3 > 0 {
        let inv = 1.0 / dark_acc.3 as f64;
        Color::new(
            (dark_acc.0 * inv * 0.65).clamp(6.0, 90.0).round() as u8,
            (dark_acc.1 * inv * 0.65).clamp(6.0, 90.0).round() as u8,
            (dark_acc.2 * inv * 0.65).clamp(8.0, 100.0).round() as u8,
        )
    } else {
        picked[0].scale(0.22)
    };
    let palette = [picked[0], picked[1], picked[2], anchor];

    RawScreenAnalysis {
        valid: true,
        grid,
        palette,
        avg_color,
    }
}

#[cfg(windows)]
fn sampler_thread_main() {
    use std::ffi::c_void;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        COLORONCOLOR, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetSystemMetrics, GetWindowRect, IsIconic, IsWindowVisible,
        SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    unsafe {
        let hdc_mem = CreateCompatibleDC(None);
        if hdc_mem.is_invalid() {
            return;
        }
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SAMPLE_W as i32,
            biHeight: -(SAMPLE_H as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: (SAMPLE_W * SAMPLE_H * 4) as u32,
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(hbmp) = CreateDIBSection(Some(hdc_mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(hdc_mem);
            return;
        };
        if hbmp.is_invalid() || bits.is_null() {
            let _ = DeleteDC(hdc_mem);
            return;
        }
        let _old_obj = SelectObject(hdc_mem, hbmp.into());
        let _ = SetStretchBltMode(hdc_mem, COLORONCOLOR);
        let byte_len = SAMPLE_W * SAMPLE_H * 4;

        loop {
            let should_sample = {
                let g = SAMPLER.lock().unwrap();
                g.enabled && g.lease_until > Instant::now()
            };
            if !should_sample {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }

            let t0 = Instant::now();
            let mut src_x = 0i32;
            let mut src_y = 0i32;
            let mut src_w = GetSystemMetrics(SM_CXSCREEN).max(1);
            let mut src_h = GetSystemMetrics(SM_CYSCREEN).max(1);

            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(src_w);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(src_h);

            let hwnd = GetForegroundWindow();
            if !hwnd.is_invalid() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_ok() {
                    let rw = rect.right - rect.left;
                    let rh = rect.bottom - rect.top;
                    if rw >= 320 && rh >= 200 {
                        let cl_l = rect.left.max(vx);
                        let cl_t = rect.top.max(vy);
                        let cl_r = rect.right.min(vx + vw);
                        let cl_b = rect.bottom.min(vy + vh);
                        if cl_r - cl_l >= 320 && cl_b - cl_t >= 200 {
                            src_x = cl_l;
                            src_y = cl_t;
                            src_w = cl_r - cl_l;
                            src_h = cl_b - cl_t;
                        }
                    }
                }
            }

            let hdc_screen = GetDC(None);
            let analysis = if !hdc_screen.is_invalid() {
                let ok = StretchBlt(
                    hdc_mem,
                    0,
                    0,
                    SAMPLE_W as i32,
                    SAMPLE_H as i32,
                    Some(hdc_screen),
                    src_x,
                    src_y,
                    src_w,
                    src_h,
                    SRCCOPY,
                )
                .as_bool();
                ReleaseDC(None, hdc_screen);
                if ok {
                    let slice = std::slice::from_raw_parts(bits as *const u8, byte_len);
                    Some(analyze_bgra_frame(slice, SAMPLE_W, SAMPLE_H))
                } else {
                    None
                }
            } else {
                None
            };

            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            {
                let mut g = SAMPLER.lock().unwrap();
                g.apply_analysis(analysis, ms);
            }
            std::thread::sleep(Duration::from_millis(125));
        }

        #[allow(unreachable_code)]
        {
            SelectObject(hdc_mem, _old_obj);
            let _ = DeleteObject(hbmp.into());
            let _ = DeleteDC(hdc_mem);
        }
    }
}

#[cfg(not(windows))]
fn sampler_thread_main() {
    loop {
        let should_sample = {
            let g = SAMPLER.lock().unwrap();
            g.enabled && g.lease_until > Instant::now()
        };
        if !should_sample {
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        {
            let mut g = SAMPLER.lock().unwrap();
            g.apply_analysis(None, 0.0);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyze_bgra_extracts_vibrant_level_palette_and_grid() {
        let mut frame = vec![0u8; SAMPLE_W * SAMPLE_H * 4];
        for y in 0..SAMPLE_H {
            for x in 0..SAMPLE_W {
                let off = (y * SAMPLE_W + x) * 4;
                if y < SAMPLE_H / 2 {
                    // Top half: plasma cyan sky (B=255, G=220, R=10)
                    frame[off] = 255;
                    frame[off + 1] = 220;
                    frame[off + 2] = 10;
                    frame[off + 3] = 255;
                } else {
                    // Bottom half: twin-sun amber desert (B=20, G=150, R=255)
                    frame[off] = 20;
                    frame[off + 1] = 150;
                    frame[off + 2] = 255;
                    frame[off + 3] = 255;
                }
            }
        }
        let res = analyze_bgra_frame(&frame, SAMPLE_W, SAMPLE_H);
        assert!(res.valid);
        let top = res.grid[0][10];
        let bot = res.grid[5][10];
        assert!(top.b > top.r, "top should be cyan-dominant, got {:?}", top);
        assert!(bot.r > bot.b, "bottom should be amber-dominant, got {:?}", bot);
        let has_cyan = res.palette.iter().any(|c| c.b > 180 && c.g > 150 && c.r < 80);
        let has_amber = res.palette.iter().any(|c| c.r > 180 && c.g > 90 && c.b < 80);
        assert!(has_cyan, "palette should include cyan: {:?}", res.palette);
        assert!(has_amber, "palette should include amber: {:?}", res.palette);
    }

    #[test]
    fn dark_frame_triggers_fallback_validity_decay() {
        let mut st = SamplerState::new();
        let mut bright = vec![0u8; SAMPLE_W * SAMPLE_H * 4];
        for px in bright.chunks_exact_mut(4) {
            px[0] = 255;
            px[1] = 120;
            px[2] = 20;
            px[3] = 255;
        }
        let ok = analyze_bgra_frame(&bright, SAMPLE_W, SAMPLE_H);
        assert!(ok.valid);
        st.apply_analysis(Some(ok), 0.5);
        st.apply_analysis(Some(analyze_bgra_frame(&bright, SAMPLE_W, SAMPLE_H)), 0.5);
        let v_before = st.validity;
        assert!(v_before >= 0.45);

        let dark = vec![0u8; SAMPLE_W * SAMPLE_H * 4];
        let dark_res = analyze_bgra_frame(&dark, SAMPLE_W, SAMPLE_H);
        assert!(!dark_res.valid);
        for _ in 0..20 {
            st.apply_analysis(Some(dark_res.clone()), 0.4);
        }
        assert!(!st.valid);
        assert_eq!(st.validity, 0.0);
    }
}
