use anyhow::{Context, Result, bail};
use image::imageops::FilterType;
use std::time::Duration;

pub type Palette = [(u8, u8, u8); 6];

pub const DEFAULT_CRAYON_PALETTE: Palette = [
    (244, 178, 152), // peach
    (236, 156, 178), // blush
    (190, 166, 232), // lavender
    (148, 198, 235), // sky
    (148, 218, 184), // mint
    (238, 214, 146), // butter
];

const HUE_BINS: usize = 12;
const SAMPLE_SIZE: u32 = 32;
const SAT_MIN: f32 = 0.42;
const SAT_MAX: f32 = 0.68;
const LIGHT_MIN: f32 = 0.68;
const LIGHT_MAX: f32 = 0.80;

#[derive(Default, Clone, Copy)]
struct HueBin {
    weight: f32,
    cos_sum: f32,
    sin_sum: f32,
    sat_sum: f32,
    light_sum: f32,
}

/// Extracts a soft pastel 6-color crayon palette from encoded cover art bytes.
/// Falls back to `DEFAULT_CRAYON_PALETTE` for monochrome / near-black / near-white images.
pub fn extract_pastel_palette(bytes: &[u8]) -> Result<Palette> {
    let img = image::load_from_memory(bytes).context("failed to decode cover art for palette")?;
    let small = img
        .resize_exact(SAMPLE_SIZE, SAMPLE_SIZE, FilterType::Triangle)
        .to_rgb8();

    let mut bins = [HueBin::default(); HUE_BINS];
    for p in small.pixels() {
        let (h, s, l) = rgb_to_hsl(p.0[0], p.0[1], p.0[2]);
        if l < 0.08 || l > 0.94 || s < 0.08 {
            continue;
        }
        let weight = s * (0.4 + 0.6 * (1.0 - (l - 0.5).abs() * 2.0));
        let idx = (((h / 360.0) * HUE_BINS as f32).floor() as usize).min(HUE_BINS - 1);
        let rad = h.to_radians();
        bins[idx].weight += weight;
        bins[idx].cos_sum += rad.cos() * weight;
        bins[idx].sin_sum += rad.sin() * weight;
        bins[idx].sat_sum += s * weight;
        bins[idx].light_sum += l * weight;
    }

    let mut candidates: Vec<(f32, f32, f32, f32)> = bins
        .iter()
        .filter(|b| b.weight > 1e-4)
        .map(|b| {
            let hue = b.sin_sum.atan2(b.cos_sum).to_degrees().rem_euclid(360.0);
            let sat = b.sat_sum / b.weight;
            let light = b.light_sum / b.weight;
            (b.weight, hue, sat, light)
        })
        .collect();

    if candidates.is_empty() {
        return Ok(DEFAULT_CRAYON_PALETTE);
    }

    candidates.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut chosen: Vec<(f32, f32, f32)> = Vec::with_capacity(6);
    for &(_, hue, sat, light) in &candidates {
        if chosen.len() == 6 {
            break;
        }
        if chosen.iter().all(|&(h, _, _)| hue_distance(h, hue) >= 28.0) {
            chosen.push((hue, sat, light));
        }
    }
    if chosen.len() < 6 {
        for &(_, hue, sat, light) in &candidates {
            if chosen.len() == 6 {
                break;
            }
            if !chosen.iter().any(|&(h, _, _)| hue_distance(h, hue) < 12.0) {
                chosen.push((hue, sat, light));
            }
        }
    }

    // Fill remaining stops with gentle harmonious hue offsets from the dominant color.
    let (dom_h, dom_s, dom_l) = chosen[0];
    const OFFSETS: [f32; 6] = [32.0, -32.0, 68.0, -68.0, 148.0, -148.0];
    for offset in OFFSETS {
        if chosen.len() == 6 {
            break;
        }
        let h = (dom_h + offset).rem_euclid(360.0);
        if chosen.iter().all(|&(eh, _, _)| hue_distance(eh, h) >= 20.0) {
            chosen.push((h, dom_s, dom_l));
        }
    }
    while chosen.len() < 6 {
        let i = chosen.len();
        let h = (dom_h + i as f32 * 45.0).rem_euclid(360.0);
        chosen.push((h, dom_s, dom_l));
    }

    let mut out = DEFAULT_CRAYON_PALETTE;
    for (i, (h, s, l)) in chosen.into_iter().take(6).enumerate() {
        out[i] = hsl_to_rgb(h, s.clamp(SAT_MIN, SAT_MAX), l.clamp(LIGHT_MIN, LIGHT_MAX));
    }
    Ok(out)
}

pub async fn fetch_cover_palette(url: &str) -> Result<Palette> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .context("failed to build palette HTTP client")?;
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("failed to fetch cover thumbnail: {url}"))?;
    if !resp.status().is_success() {
        bail!("cover thumbnail HTTP {}", resp.status());
    }
    let bytes = resp
        .bytes()
        .await
        .context("failed reading cover thumbnail body")?;
    tokio::task::spawn_blocking(move || extract_pastel_palette(&bytes))
        .await
        .context("palette extraction task panicked")?
}

fn hue_distance(a: f32, b: f32) -> f32 {
    let diff = (a - b).abs().rem_euclid(360.0);
    diff.min(360.0 - diff)
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;
    let l = (max + min) * 0.5;
    if delta <= 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = delta / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if (max - rf).abs() <= 1e-6 {
        60.0 * (((gf - bf) / delta).rem_euclid(6.0))
    } else if (max - gf).abs() <= 1e-6 {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - ((hp.rem_euclid(2.0)) - 1.0).abs());
    let (r1, g1, b1) = if hp < 1.0 {
        (c, x, 0.0)
    } else if hp < 2.0 {
        (x, c, 0.0)
    } else if hp < 3.0 {
        (0.0, c, x)
    } else if hp < 4.0 {
        (0.0, x, c)
    } else if hp < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = l - c * 0.5;
    (
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    fn encode_png(img: &RgbImage) -> Vec<u8> {
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .unwrap();
        buf
    }

    #[test]
    fn vibrant_red_blue_png_becomes_soft_pastel_palette() {
        let mut img = RgbImage::new(32, 32);
        for y in 0..32 {
            for x in 0..32 {
                let color = if x < 16 {
                    Rgb([255, 0, 0])
                } else {
                    Rgb([0, 60, 255])
                };
                img.put_pixel(x, y, color);
            }
        }
        let palette = extract_pastel_palette(&encode_png(&img)).unwrap();
        let mut has_red = false;
        let mut has_blue = false;
        for &(r, g, b) in &palette {
            let (h, s, l) = rgb_to_hsl(r, g, b);
            assert!(
                (0.40..=0.70).contains(&s),
                "saturation {s} out of soft pastel bounds for ({r},{g},{b})"
            );
            assert!(
                (0.66..=0.82).contains(&l),
                "lightness {l} out of soft pastel bounds for ({r},{g},{b})"
            );
            if hue_distance(h, 0.0) < 30.0 {
                has_red = true;
            }
            if hue_distance(h, 226.0) < 35.0 {
                has_blue = true;
            }
        }
        assert!(has_red && has_blue, "expected red and blue hues in {palette:?}");
    }

    #[test]
    fn monochrome_images_fall_back_to_default_palette() {
        let black = RgbImage::from_pixel(16, 16, Rgb([5, 5, 5]));
        assert_eq!(
            extract_pastel_palette(&encode_png(&black)).unwrap(),
            DEFAULT_CRAYON_PALETTE
        );

        let gray = RgbImage::from_pixel(16, 16, Rgb([128, 128, 128]));
        assert_eq!(
            extract_pastel_palette(&encode_png(&gray)).unwrap(),
            DEFAULT_CRAYON_PALETTE
        );
    }
}
