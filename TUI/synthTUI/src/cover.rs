use anyhow::{Context, Result, bail};
use image::{RgbImage, imageops::FilterType};
use std::time::Duration;

const DEFAULT_COVER_MAX_DIM: u32 = 128;

#[derive(Debug, Clone)]
pub struct CoverArt {
    pub width: u32,
    pub height: u32,
    rgb: RgbImage,
}

impl CoverArt {
    pub fn from_bytes(bytes: &[u8], max_dim: u32) -> Result<Self> {
        let img = image::load_from_memory(bytes).context("failed to decode cover art image")?;
        let max_dim = max_dim.max(1);
        let resized = if img.width() > max_dim || img.height() > max_dim {
            img.resize(max_dim, max_dim, FilterType::Lanczos3)
        } else {
            img
        };
        let rgb = resized.to_rgb8();
        let (width, height) = rgb.dimensions();
        if width == 0 || height == 0 {
            bail!("decoded cover art has zero dimensions");
        }
        Ok(Self { width, height, rgb })
    }

    /// Downscales the stored cover directly to `target_w * target_h * 3` RGB bytes using `Lanczos3`.
    pub fn resample(&self, target_w: u32, target_h: u32) -> Vec<u8> {
        if self.width == 0 || self.height == 0 || target_w == 0 || target_h == 0 {
            return Vec::new();
        }
        if self.width == target_w && self.height == target_h {
            return self.rgb.as_raw().clone();
        }
        image::imageops::resize(&self.rgb, target_w, target_h, FilterType::Lanczos3).into_raw()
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
    use image::{ImageFormat, Rgb};
    use std::io::Cursor;

    #[test]
    fn decodes_synthetic_png_and_resamples_exact_corners() {
        let mut img = RgbImage::new(2, 2);
        img.put_pixel(0, 0, Rgb([255, 0, 0]));
        img.put_pixel(1, 0, Rgb([0, 255, 0]));
        img.put_pixel(0, 1, Rgb([0, 0, 255]));
        img.put_pixel(1, 1, Rgb([255, 255, 0]));

        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let art = CoverArt::from_bytes(&png_bytes, 128).unwrap();
        assert_eq!((art.width, art.height), (2, 2));
        let grid = art.resample(2, 2);
        assert_eq!(
            grid,
            vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]
        );
        assert!(art.resample(0, 2).is_empty());
    }

    #[test]
    fn downscales_with_lanczos3_preserving_aspect() {
        let img = RgbImage::from_pixel(256, 128, Rgb([100, 150, 200]));
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let art = CoverArt::from_bytes(&png_bytes, 128).unwrap();
        assert_eq!((art.width, art.height), (128, 64));
        let grid = art.resample(12, 12);
        assert_eq!(grid.len(), 12 * 12 * 3);
        assert_eq!(&grid[0..3], &[100, 150, 200]);
    }
}
