//! Linux evdev keyboard source for Computharp.
//! Reads every keyboard under /dev/input/event* (needs membership of the `input` group)
//! and emits events with Windows VK codes, as the core expects.

#[cfg(target_os = "linux")]
mod touchpad;
#[cfg(target_os = "linux")]
pub use touchpad::TouchpadInput;

#[cfg(target_os = "linux")]
mod imp {
    use computharp_core::input::{KeyboardSource, RawKeyEvent, NUMPAD_ENTER};
    use computharp_core::keyboard::KeyPressState;
    use evdev::{Device, EventSummary, KeyCode};
    use std::os::fd::AsRawFd;
    use std::path::Path;
    pub struct EvdevInput {
        devices: Vec<(String, Device)>,
    }

    impl EvdevInput {
        pub fn new() -> std::io::Result<Self> {
            Ok(Self { devices: Self::enumerate_keyboards()? })
        }

        fn enumerate_keyboards() -> std::io::Result<Vec<(String, Device)>> {
            let mut devices = Vec::new();
            for (path, device) in evdev::enumerate() {
                let is_keyboard = device
                    .supported_keys()
                    .is_some_and(|k| k.contains(KeyCode::KEY_A) && k.contains(KeyCode::KEY_SPACE));
                if !is_keyboard {
                    continue;
                }
                let name = stable_device_name(&path, &[
                    Path::new("/dev/input/by-id"),
                    Path::new("/dev/input/by-path"),
                ]);
                devices.push((name, device));
            }
            if devices.is_empty() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "no readable keyboard in /dev/input (is the user in the `input` group?)",
                ));
            }
            Ok(devices)
        }

        pub fn refresh(&mut self) -> std::io::Result<()> {
            self.devices = Self::enumerate_keyboards()?;
            Ok(())
        }
    }

    fn stable_device_name(path: &Path, alias_dirs: &[&Path]) -> String {
        let canonical = std::fs::canonicalize(path).ok();
        if let Some(canonical) = canonical {
            for directory in alias_dirs {
                let Ok(entries) = std::fs::read_dir(directory) else { continue };
                let mut aliases = entries.filter_map(Result::ok).map(|entry| entry.path()).collect::<Vec<_>>();
                aliases.sort();
                for alias in aliases {
                    if std::fs::canonicalize(&alias).ok().as_deref() == Some(canonical.as_path()) {
                        return alias.display().to_string();
                    }
                }
            }
        }
        path.display().to_string()
    }

    fn evdev_to_vk(code: KeyCode) -> Option<u16> {
        use KeyCode as K;
        Some(match code {
            K::KEY_A => 0x41, K::KEY_B => 0x42, K::KEY_C => 0x43, K::KEY_D => 0x44, K::KEY_E => 0x45,
            K::KEY_F => 0x46, K::KEY_G => 0x47, K::KEY_H => 0x48, K::KEY_I => 0x49, K::KEY_J => 0x4A,
            K::KEY_K => 0x4B, K::KEY_L => 0x4C, K::KEY_M => 0x4D, K::KEY_N => 0x4E, K::KEY_O => 0x4F,
            K::KEY_P => 0x50, K::KEY_Q => 0x51, K::KEY_R => 0x52, K::KEY_S => 0x53, K::KEY_T => 0x54,
            K::KEY_U => 0x55, K::KEY_V => 0x56, K::KEY_W => 0x57, K::KEY_X => 0x58, K::KEY_Y => 0x59,
            K::KEY_Z => 0x5A,
            K::KEY_1 => 0x31, K::KEY_2 => 0x32, K::KEY_3 => 0x33, K::KEY_4 => 0x34, K::KEY_5 => 0x35,
            K::KEY_6 => 0x36, K::KEY_7 => 0x37, K::KEY_8 => 0x38, K::KEY_9 => 0x39, K::KEY_0 => 0x30,
            K::KEY_F1 => 0x70, K::KEY_F2 => 0x71, K::KEY_F3 => 0x72, K::KEY_F4 => 0x73,
            K::KEY_F5 => 0x74, K::KEY_F6 => 0x75, K::KEY_F7 => 0x76, K::KEY_F8 => 0x77,
            K::KEY_F9 => 0x78, K::KEY_F10 => 0x79, K::KEY_F11 => 0x7A, K::KEY_F12 => 0x7B,
            K::KEY_COMMA => 0xBC, K::KEY_DOT => 0xBE, K::KEY_SLASH => 0xBD,
            K::KEY_SEMICOLON => 0xC0, K::KEY_APOSTROPHE => 0xDE, K::KEY_BACKSLASH => 0xBF,
            K::KEY_GRAVE => 0xDC, K::KEY_102ND => 0xE2,
            K::KEY_LEFTBRACE => 0xBA, K::KEY_RIGHTBRACE => 0xBB,
            K::KEY_MINUS => 0xDB, K::KEY_EQUAL => 0xDD,
            K::KEY_LEFTCTRL => 0xA2, K::KEY_RIGHTCTRL => 0xA3, K::KEY_LEFTALT => 0xA4,
            K::KEY_RIGHTALT => 0xA5, K::KEY_LEFTSHIFT => 0xA0, K::KEY_RIGHTSHIFT => 0xA1,
            K::KEY_LEFTMETA => 0x5B, K::KEY_RIGHTMETA => 0x5C,
            K::KEY_COMPOSE => 0x5D, K::KEY_SPACE => 0x20,
            K::KEY_LEFT => 0x25, K::KEY_UP => 0x26, K::KEY_RIGHT => 0x27, K::KEY_DOWN => 0x28,
            K::KEY_CAPSLOCK => 0x14, K::KEY_TAB => 0x09, K::KEY_ENTER => 0x0D,
            K::KEY_KPENTER => NUMPAD_ENTER,
            K::KEY_BACKSPACE => 0x08, K::KEY_ESC => 0x1B, K::KEY_SYSRQ => 0x2C,
            K::KEY_INSERT => 0x2D, K::KEY_DELETE => 0x2E, K::KEY_HOME => 0x24, K::KEY_END => 0x23,
            K::KEY_PAGEUP => 0x21, K::KEY_PAGEDOWN => 0x22, K::KEY_NUMLOCK => 0x90,
            K::KEY_KPPLUS => 0x6B, K::KEY_KPMINUS => 0x6D, K::KEY_KPSLASH => 0x6F,
            K::KEY_KPASTERISK => 0x6A, K::KEY_KPDOT => 0x6E,
            K::KEY_KP0 => 0x60, K::KEY_KP1 => 0x61, K::KEY_KP2 => 0x62, K::KEY_KP3 => 0x63,
            K::KEY_KP4 => 0x64, K::KEY_KP5 => 0x65, K::KEY_KP6 => 0x66, K::KEY_KP7 => 0x67,
            K::KEY_KP8 => 0x68, K::KEY_KP9 => 0x69,
            _ => return None,
        })
    }

    impl KeyboardSource for EvdevInput {
        fn poll_events(&mut self) -> Vec<RawKeyEvent> {
            let mut result = Vec::new();
            self.devices.retain_mut(|(name, device)| {
                let mut descriptor = nix::libc::pollfd {
                    fd: device.as_raw_fd(), events: nix::libc::POLLIN, revents: 0,
                };
                // A zero-timeout poll keeps the following evdev read non-blocking without
                // losing evdev's SYN_DROPPED recovery state on EAGAIN.
                let ready = unsafe { nix::libc::poll(&mut descriptor, 1, 0) };
                if ready < 0 {
                    eprintln!("Keyboard {name}: poll failed: {}", std::io::Error::last_os_error());
                    return true;
                }
                if descriptor.revents & (nix::libc::POLLERR | nix::libc::POLLHUP | nix::libc::POLLNVAL) != 0 {
                    eprintln!("Keyboard {name}: input device disconnected");
                    return false;
                }
                if ready == 0 || descriptor.revents & nix::libc::POLLIN == 0 { return true; }
                match device.fetch_events() {
                    Ok(events) => for event in events {
                        if let EventSummary::Key(_, code, value) = event.destructure() {
                            let state = match value {
                                0 => KeyPressState::Up,
                                1 => KeyPressState::Down,
                                _ => continue,
                            };
                            if let Some(key_code) = evdev_to_vk(code) {
                                result.push(RawKeyEvent { device_name: name.clone(), key_code, state });
                            }
                        }
                    },
                    Err(error) => { eprintln!("Keyboard {name}: {error}"); return false; }
                }
                true
            });
            result
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn italian_physical_keys_map_to_distinct_original_key_codes() {
            assert_eq!(evdev_to_vk(KeyCode::KEY_MINUS), Some(0xDB));
            assert_eq!(evdev_to_vk(KeyCode::KEY_LEFTBRACE), Some(0xBA));
            assert_eq!(evdev_to_vk(KeyCode::KEY_SEMICOLON), Some(0xC0));
            assert_eq!(evdev_to_vk(KeyCode::KEY_GRAVE), Some(0xDC));
            assert_eq!(evdev_to_vk(KeyCode::KEY_102ND), Some(0xE2));
            assert_eq!(evdev_to_vk(KeyCode::KEY_ENTER), Some(0x0D));
            assert_eq!(evdev_to_vk(KeyCode::KEY_KPENTER), Some(NUMPAD_ENTER));
            assert_eq!(evdev_to_vk(KeyCode::KEY_RIGHTMETA), Some(0x5C));
        }

        #[test]
        fn keyboard_alias_is_used_as_a_stable_device_identifier() {
            let directory = std::env::temp_dir().join(format!("computharp-device-id-{}", std::process::id()));
            let by_id = directory.join("by-id");
            let by_path = directory.join("by-path");
            std::fs::create_dir_all(&by_id).unwrap();
            std::fs::create_dir(&by_path).unwrap();
            let device = directory.join("event4");
            std::fs::write(&device, b"").unwrap();
            let id_alias = by_id.join("usb-keyboard-event-kbd");
            let path_alias = by_path.join("pci-usb-1-event-kbd");
            std::os::unix::fs::symlink(&device, &id_alias).unwrap();
            std::os::unix::fs::symlink(&device, &path_alias).unwrap();

            assert_eq!(
                stable_device_name(&device, &[by_id.as_path(), by_path.as_path()]),
                id_alias.display().to_string(),
            );
            std::fs::remove_file(&id_alias).unwrap();
            assert_eq!(
                stable_device_name(&device, &[by_id.as_path(), by_path.as_path()]),
                path_alias.display().to_string(),
            );
            assert_eq!(
                stable_device_name(&device, &[std::path::Path::new("/missing")]),
                device.display().to_string(),
            );

            std::fs::remove_file(&path_alias).unwrap();
            std::fs::remove_file(&device).unwrap();
            std::fs::remove_dir(&by_id).unwrap();
            std::fs::remove_dir(&by_path).unwrap();
            std::fs::remove_dir(directory).unwrap();
        }
    }
}

#[cfg(target_os = "linux")]
pub use imp::EvdevInput;
