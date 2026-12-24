use anyhow::{Context, Result, bail};
use image::imageops::FilterType;
use std::time::Duration;

const DEFAULT_COVER_MAX_DIM: u32 = 64;

#[derive(Debug, Clone)]
pub struct CoverArt {
    pub width: u32,
    pub height: u32,
    /// RGB pixels in row-major order, len == (width * height * 3)
    pixels: Vec<u8>,
}

impl CoverArt {
    pub fn from_bytes(bytes: &[u8], max_dim: u32) -> Result<Self> {
        let img = image::load_from_memory(bytes).context("failed to decode cover art image")?;
        let max_dim = max_dim.max(1);
        let resized = if img.width() > max_dim || img.height() > max_dim {
            img.resize(max_dim, max_dim, FilterType::Triangle)
        } else {
            img
        };
        let rgb = resized.to_rgb8();
        let (width, height) = rgb.dimensions();
        if width == 0 || height == 0 {
            bail!("decoded cover art has zero dimensions");
        }
        Ok(Self {
            width,
            height,
            pixels: rgb.into_raw(),
        })
    }

    /// Sample pixel RGB bilinearly for target `(x, y)` inside `(target_w, target_h)`.
    pub fn sample_rgb(&self, x: u32, y: u32, target_w: u32, target_h: u32) -> [u8; 3] {
        if self.width == 0 || self.height == 0 || target_w == 0 || target_h == 0 {
            return [0, 0, 0];
        }
        let max_x = (self.width - 1) as f32;
        let max_y = (self.height - 1) as f32;
        let u = (((x as f32 + 0.5) / target_w as f32) * self.width as f32 - 0.5).clamp(0.0, max_x);
        let v = (((y as f32 + 0.5) / target_h as f32) * self.height as f32 - 0.5).clamp(0.0, max_y);

        let x0 = u.floor() as u32;
        let y0 = v.floor() as u32;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = u - x0 as f32;
        let ty = v - y0 as f32;

        let p00 = self.pixel_at(x0, y0);
        let p10 = self.pixel_at(x1, y0);
        let p01 = self.pixel_at(x0, y1);
        let p11 = self.pixel_at(x1, y1);

        let mut out = [0u8; 3];
        for c in 0..3 {
            let top = p00[c] as f32 + (p10[c] as f32 - p00[c] as f32) * tx;
            let bot = p01[c] as f32 + (p11[c] as f32 - p01[c] as f32) * tx;
            out[c] = (top + (bot - top) * ty).round().clamp(0.0, 255.0) as u8;
        }
        out
    }

    fn pixel_at(&self, x: u32, y: u32) -> [u8; 3] {
        let idx = ((y * self.width + x) * 3) as usize;
        [self.pixels[idx], self.pixels[idx + 1], self.pixels[idx + 2]]
    }
}

pub async fn fetch_cover_art(url: &str) -> Result<CoverArt> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .context("failed to build cover art HTTP client")?;
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("failed to fetch cover art: {url}"))?;
    if !resp.status().is_success() {
        bail!("cover art HTTP {}", resp.status());
    }
    let bytes = resp.bytes().await.context("failed reading cover art body")?;
    tokio::task::spawn_blocking(move || CoverArt::from_bytes(&bytes, DEFAULT_COVER_MAX_DIM))
        .await
        .context("cover art decode task panicked")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    #[test]
    fn decodes_synthetic_png_and_samples_corners() {
        let mut img = RgbImage::new(2, 2);
        img.put_pixel(0, 0, Rgb([255, 0, 0]));
        img.put_pixel(1, 0, Rgb([0, 255, 0]));
        img.put_pixel(0, 1, Rgb([0, 0, 255]));
        img.put_pixel(1, 1, Rgb([255, 255, 0]));

        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let art = CoverArt::from_bytes(&png_bytes, 64).unwrap();
        assert_eq!((art.width, art.height), (2, 2));
        assert_eq!(art.sample_rgb(0, 0, 2, 2), [255, 0, 0]);
        assert_eq!(art.sample_rgb(1, 0, 2, 2), [0, 255, 0]);
        assert_eq!(art.sample_rgb(0, 1, 2, 2), [0, 0, 255]);
        assert_eq!(art.sample_rgb(1, 1, 2, 2), [255, 255, 0]);
    }

    #[test]
    fn downscales_to_max_dim_preserving_aspect() {
        let img = RgbImage::from_pixel(128, 64, Rgb([100, 150, 200]));
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let art = CoverArt::from_bytes(&png_bytes, 64).unwrap();
        assert_eq!((art.width, art.height), (64, 32));
        assert_eq!(art.sample_rgb(0, 0, 10, 10), [100, 150, 200]);
    }
}
