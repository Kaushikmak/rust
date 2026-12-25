use anyhow::{Context, Result, bail};
use image::imageops::FilterType;
use std::time::Duration;

pub type Palette = [(u8, u8, u8); 6];

pub const AURORA_PALETTE: Palette = [
    (128, 214, 202), // teal
    (132, 208, 232), // cyan
    (138, 218, 176), // emerald
    (152, 162, 228), // indigo
    (148, 222, 208), // seafoam
    (168, 202, 236), // soft aqua
];

pub const CYBERPUNK_PALETTE: Palette = [
    (255, 62, 165),  // hot neon magenta
    (0, 232, 255),   // electric cyan
    (232, 255, 82),  // acid yellow-lime
    (176, 86, 255),  // synth violet
    (255, 118, 72),  // neon coral
    (92, 186, 255),  // ice blue
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualizerTheme {
    CoverArt,
    Aurora,
    Cyberpunk,
    Off,
}

impl VisualizerTheme {
    pub const ALL: [VisualizerTheme; 4] = [
        VisualizerTheme::CoverArt,
        VisualizerTheme::Aurora,
        VisualizerTheme::Cyberpunk,
        VisualizerTheme::Off,
    ];

    pub fn id(self) -> &'static str {
        match self {
            VisualizerTheme::CoverArt => "cover",
            VisualizerTheme::Aurora => "aurora",
            VisualizerTheme::Cyberpunk => "cyberpunk",
            VisualizerTheme::Off => "off",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VisualizerTheme::CoverArt => "Cover Art",
            VisualizerTheme::Aurora => "Aurora",
            VisualizerTheme::Cyberpunk => "Cyberpunk",
            VisualizerTheme::Off => "Off",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cover" => VisualizerTheme::CoverArt,
            "cyberpunk" => VisualizerTheme::Cyberpunk,
            "aurora" => VisualizerTheme::Aurora,
            "off" => VisualizerTheme::Off,
            _ => VisualizerTheme::CoverArt,
        }
    }

    pub fn fixed_palette(self) -> Option<Palette> {
        match self {
            VisualizerTheme::CoverArt | VisualizerTheme::Off => None,
            VisualizerTheme::Aurora => Some(AURORA_PALETTE),
            VisualizerTheme::Cyberpunk => Some(CYBERPUNK_PALETTE),
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Extracts a faithful 6-stop color palette directly from an album cover using
/// deterministic farthest-first k-means (k = 6) in RGB space.
/// Preserves the cover's real hues and vibrancy while lifting pitch-black colors
/// just enough to glow visibly on dark `#121212` backgrounds.
pub fn extract_cover_palette(bytes: &[u8]) -> Result<Palette> {
    let img = image::load_from_memory(bytes).context("failed to decode cover art")?;
    let small = img.resize_exact(48, 48, FilterType::Triangle).to_rgb8();

    let mut samples: Vec<[f32; 3]> = small
        .pixels()
        .map(|p| [p.0[0] as f32, p.0[1] as f32, p.0[2] as f32])
        .filter(|&[r, g, b]| {
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            // Skip pure black borders and pure blown-out white backgrounds when possible.
            luma > 18.0 && (luma < 245.0 || max - min > 12.0)
        })
        .collect();

    if samples.len() < 12 {
        samples = small
            .pixels()
            .map(|p| [p.0[0] as f32, p.0[1] as f32, p.0[2] as f32])
            .collect();
    }
    if samples.is_empty() {
        return Ok(AURORA_PALETTE);
    }

    // Deterministic farthest-first k-means seeding (starts at the most vibrant/bright pixel).
    let mut centers: Vec<[f32; 3]> = Vec::with_capacity(6);
    let seed = samples
        .iter()
        .copied()
        .max_by(|a, b| pixel_vividness(*a).total_cmp(&pixel_vividness(*b)))
        .unwrap_or([140.0, 180.0, 220.0]);
    centers.push(seed);

    while centers.len() < 6 {
        let next = samples
            .iter()
            .copied()
            .max_by(|a, b| {
                let da = nearest_dist_sq(*a, &centers);
                let db = nearest_dist_sq(*b, &centers);
                (da * (1.0 + pixel_vividness(*a) * 0.004))
                    .total_cmp(&(db * (1.0 + pixel_vividness(*b) * 0.004)))
            })
            .unwrap_or(seed);
        centers.push(next);
    }

    // Run 8 k-means refinement iterations.
    let mut counts = [0u32; 6];
    for _ in 0..8 {
        let mut sums = [[0.0f32; 3]; 6];
        counts = [0; 6];
        for &p in &samples {
            let mut best = 0;
            let mut best_d = f32::MAX;
            for (ci, &c) in centers.iter().enumerate() {
                let d = dist_sq(p, c);
                if d < best_d {
                    best_d = d;
                    best = ci;
                }
            }
            sums[best][0] += p[0];
            sums[best][1] += p[1];
            sums[best][2] += p[2];
            counts[best] += 1;
        }
        for ci in 0..6 {
            if counts[ci] > 0 {
                let n = counts[ci] as f32;
                centers[ci] = [sums[ci][0] / n, sums[ci][1] / n, sums[ci][2] / n];
            }
        }
    }

    // Order clusters by prominence with vibrant colors lifted slightly so dark covers still glow.
    let mut order: Vec<usize> = (0..6).collect();
    order.sort_by(|&a, &b| counts[b].cmp(&counts[a]));

    let mut out = [(0u8, 0u8, 0u8); 6];
    for (slot, &ci) in out.iter_mut().zip(order.iter()) {
        *slot = polish_for_dark_bg(centers[ci]);
    }
    Ok(out)
}

fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    dr * dr + dg * dg + db * db
}

fn nearest_dist_sq(p: [f32; 3], centers: &[[f32; 3]]) -> f32 {
    centers
        .iter()
        .map(|&c| dist_sq(p, c))
        .fold(f32::MAX, f32::min)
}

fn pixel_vividness(p: [f32; 3]) -> f32 {
    let max = p[0].max(p[1]).max(p[2]);
    let min = p[0].min(p[1]).min(p[2]);
    let chroma = max - min;
    chroma * 1.5 + max * 0.25
}

/// Preserves the album's real hue & richness while keeping extreme blacks/whites legible on `#121212`.
fn polish_for_dark_bg(rgb: [f32; 3]) -> (u8, u8, u8) {
    let (mut r, mut g, mut b) = (rgb[0] / 255.0, rgb[1] / 255.0, rgb[2] / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;

    // Lift near-black tones so dark albums still glow vibrantly against the charcoal canvas.
    if luma < 0.36 {
        let lift = 0.36 - luma;
        let boost = if max > 0.05 { (0.48 / max).min(2.2) } else { 1.0 };
        r = (r * boost).max(r + lift * 0.8);
        g = (g * boost).max(g + lift * 0.8);
        b = (b * boost).max(b + lift * 0.8);
    }

    // Gently rein in pure blinding white so text on top stays high-contrast.
    let new_luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if new_luma > 0.82 {
        let scale = 0.82 / new_luma;
        r *= scale;
        g *= scale;
        b *= scale;
    }

    // Subtle vibrancy push when color isn't pure gray.
    if max - min > 0.06 {
        let avg = (r + g + b) / 3.0;
        r = avg + (r - avg) * 1.18;
        g = avg + (g - avg) * 1.18;
        b = avg + (b - avg) * 1.18;
    }

    (
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

pub async fn fetch_cover_palette(url: &str) -> Result<Palette> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()?;
    let resp = client.get(url).send().await.context("cover fetch failed")?;
    if !resp.status().is_success() {
        bail!("cover HTTP {}", resp.status());
    }
    let bytes = resp.bytes().await.context("cover body read failed")?;
    tokio::task::spawn_blocking(move || extract_cover_palette(&bytes))
        .await
        .context("palette extraction panicked")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::io::Cursor;

    fn encode_png(img: &RgbImage) -> Vec<u8> {
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn extracts_real_dominant_red_and_cyan_from_cover() {
        let mut img = RgbImage::new(32, 32);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 16 {
                Rgb([230, 28, 45])
            } else {
                Rgb([20, 195, 235])
            };
        }
        let palette = extract_cover_palette(&encode_png(&img)).unwrap();
        let has_red = palette.iter().any(|&(r, g, b)| r > 180 && g < 90 && b < 100);
        let has_cyan = palette.iter().any(|&(r, g, b)| r < 100 && g > 150 && b > 190);
        assert!(has_red && has_cyan, "expected vibrant red and cyan in {palette:?}");
    }

    #[test]
    fn visualizer_themes_cycle_cover_aurora_cyberpunk_off() {
        assert_eq!(VisualizerTheme::CoverArt.next(), VisualizerTheme::Aurora);
        assert_eq!(VisualizerTheme::Aurora.next(), VisualizerTheme::Cyberpunk);
        assert_eq!(VisualizerTheme::Cyberpunk.next(), VisualizerTheme::Off);
        assert_eq!(VisualizerTheme::Off.next(), VisualizerTheme::CoverArt);
        assert_eq!(VisualizerTheme::CoverArt.prev(), VisualizerTheme::Off);
        assert_eq!(VisualizerTheme::from_id("cover"), VisualizerTheme::CoverArt);
        assert_eq!(VisualizerTheme::from_id("aurora"), VisualizerTheme::Aurora);
        assert_eq!(VisualizerTheme::from_id("cyberpunk"), VisualizerTheme::Cyberpunk);
        assert_eq!(VisualizerTheme::from_id("off"), VisualizerTheme::Off);
    }
}
