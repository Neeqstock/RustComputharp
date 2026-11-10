/// Simple RGB color with alpha, used by core to avoid GUI dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl RgbaColor {
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_gray(gray: u8) -> Self {
        Self { r: gray, g: gray, b: gray, a: 255 }
    }

    pub const RED: RgbaColor = RgbaColor { r: 255, g: 0, b: 0, a: 255 };
    pub const BLUE: RgbaColor = RgbaColor { r: 0, g: 0, b: 255, a: 255 };
    pub const YELLOW: RgbaColor = RgbaColor { r: 255, g: 255, b: 0, a: 255 };
    pub const GREEN_YELLOW: RgbaColor = RgbaColor { r: 173, g: 255, b: 47, a: 255 };
    pub const CORAL: RgbaColor = RgbaColor { r: 255, g: 127, b: 80, a: 255 };
    pub const DARK_GRAY: RgbaColor = RgbaColor { r: 64, g: 64, b: 64, a: 255 };
    pub const BLACK: RgbaColor = RgbaColor { r: 0, g: 0, b: 0, a: 255 };
    pub const WHITE: RgbaColor = RgbaColor { r: 255, g: 255, b: 255, a: 255 };
    pub const PURPLE: RgbaColor = RgbaColor { r: 128, g: 0, b: 128, a: 255 };
    pub const ORANGE: RgbaColor = RgbaColor { r: 255, g: 165, b: 0, a: 255 };

}

impl Default for RgbaColor {
    fn default() -> Self {
        Self::from_gray(0)
    }
}
