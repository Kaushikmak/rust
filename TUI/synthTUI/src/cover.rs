use anyhow::{Context, Result, bail};
use image::{DynamicImage, imageops::FilterType};
use ratatui_image::picker::Picker;
use std::{io::IsTerminal, time::Duration};

const DEFAULT_COVER_MAX_DIM: u32 = 640;

#[derive(Debug, Clone)]
pub struct CoverArt {
    image: DynamicImage,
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
        if resized.width() == 0 || resized.height() == 0 {
            bail!("decoded cover art has zero dimensions");
        }
        Ok(Self { image: resized })
    }

    pub fn into_dynamic_image(&self) -> DynamicImage {
        self.image.clone()
    }
}

/// Probes the terminal for Kitty/Sixel/iTerm2 graphics support and cell pixel size.
/// Must be called before entering the crossterm input loop.
/// Falls back cleanly to `Picker::halfblocks()` on non-TTYs, `TERM=dumb`, or probe errors.
pub fn detect_picker() -> Picker {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Picker::halfblocks();
    }
    if std::env::var("TERM").is_ok_and(|t| t == "dumb") {
        return Picker::halfblocks();
    }
    Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks())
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
    fn decodes_synthetic_png_preserving_dimensions() {
        let mut img = RgbImage::new(2, 2);
        img.put_pixel(0, 0, Rgb([255, 0, 0]));
        img.put_pixel(1, 0, Rgb([0, 255, 0]));
        img.put_pixel(0, 1, Rgb([0, 0, 255]));
        img.put_pixel(1, 1, Rgb([255, 255, 0]));

        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let art = CoverArt::from_bytes(&png_bytes, 640).unwrap();
        let decoded = art.into_dynamic_image();
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
        assert_eq!(decoded.to_rgb8().get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(decoded.to_rgb8().get_pixel(1, 1).0, [255, 255, 0]);
    }

    #[test]
    fn downscales_with_lanczos3_preserving_aspect() {
        let img = RgbImage::from_pixel(800, 400, Rgb([100, 150, 200]));
        let mut png_bytes = Vec::new();
        img.write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
            .unwrap();

        let art = CoverArt::from_bytes(&png_bytes, 640).unwrap();
        let decoded = art.into_dynamic_image();
        assert_eq!((decoded.width(), decoded.height()), (640, 320));
        assert_eq!(decoded.to_rgb8().get_pixel(0, 0).0, [100, 150, 200]);
    }
}
