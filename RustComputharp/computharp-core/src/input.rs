use crate::keyboard::KeyPressState;

/// Distinguishes the extended numpad Enter key from the main Return key.
pub const NUMPAD_ENTER: u16 = 0x10D;

/// One coherent touchpad frame. Coordinates are normalized to 0..=1;
/// positive Y runs from the top to the bottom of the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchpadFrame {
    pub position: Option<(f64, f64)>,
    pub at: std::time::Duration,
}

/// A raw key event from a physical keyboard.
/// The device_name is used to discriminate between multiple keyboards.
#[derive(Debug, Clone)]
pub struct RawKeyEvent {
    pub device_name: String,
    pub key_code: u16,
    pub state: KeyPressState,
}

/// Trait for raw keyboard input sources.
/// Implemented per-OS: Windows (Raw Input API), Linux (evdev), macOS (IOKit).
/// Core depends only on this trait — no OS-specific code.
pub trait KeyboardSource: Send + 'static {
    /// Poll for new raw key events. Returns all pending events.
    fn poll_events(&mut self) -> Vec<RawKeyEvent>;
}
