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
    Aurora,
    Cyberpunk,
}

impl VisualizerTheme {
    pub const ALL: [VisualizerTheme; 2] = [
        VisualizerTheme::Aurora,
        VisualizerTheme::Cyberpunk,
    ];

    pub fn id(self) -> &'static str {
        match self {
            VisualizerTheme::Aurora => "aurora",
            VisualizerTheme::Cyberpunk => "cyberpunk",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VisualizerTheme::Aurora => "Aurora",
            VisualizerTheme::Cyberpunk => "Cyberpunk",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cyberpunk" => VisualizerTheme::Cyberpunk,
            _ => VisualizerTheme::Aurora,
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            VisualizerTheme::Aurora => AURORA_PALETTE,
            VisualizerTheme::Cyberpunk => CYBERPUNK_PALETTE,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visualizer_themes_cycle_aurora_and_cyberpunk() {
        assert_eq!(VisualizerTheme::Aurora.next(), VisualizerTheme::Cyberpunk);
        assert_eq!(VisualizerTheme::Cyberpunk.next(), VisualizerTheme::Aurora);
        assert_eq!(VisualizerTheme::Aurora.prev(), VisualizerTheme::Cyberpunk);
        assert_eq!(VisualizerTheme::Cyberpunk.prev(), VisualizerTheme::Aurora);
        assert_eq!(VisualizerTheme::from_id("cyberpunk"), VisualizerTheme::Cyberpunk);
        assert_eq!(VisualizerTheme::from_id("unknown"), VisualizerTheme::Aurora);
    }
}
