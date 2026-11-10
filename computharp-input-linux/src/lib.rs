//! Linux evdev keyboard source for Computharp.
//! Stub implementation — reads /dev/input/event* devices for raw keyboard input.
//! Implements the KeyboardSource trait for cross-platform support.
//!
//! NOTE: This is a placeholder. On Linux, proper evdev integration requires
//! the `evdev` crate and typically root permissions to access /dev/input/event*.
//! This stub compiles but returns no events until properly implemented.

use computharp_core::input::{KeyboardSource, RawKeyEvent};
use computharp_core::keyboard::KeyPressState;
use std::sync::mpsc;
use std::thread;

/// Linux implementation of KeyboardSource using evdev.
pub struct EvdevInput {
    receiver: mpsc::Receiver<RawKeyEvent>,
}

impl EvdevInput {
    /// Create a new EvdevInput.
    ///
    /// Currently returns an input with no active device readers.
    /// To fully implement, open /dev/input/event* devices and spawn
    /// a read thread for each, sending RawKeyEvent values via the sender.
    pub fn new() -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();

        // Spawn a thread that scans /dev/input/event* devices
        let _sender = sender;
        thread::spawn(move || {
            // TODO: Implement evdev device reading
            // For now, this thread does nothing — events will not be delivered
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });

        Ok(Self { receiver })
    }
}

impl KeyboardSource for EvdevInput {
    fn poll_events(&mut self) -> Vec<RawKeyEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.receiver.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Drop for EvdevInput {
    fn drop(&mut self) {
        // Threads run until process exits
    }
}
