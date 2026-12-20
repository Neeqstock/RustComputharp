//! Windows Raw Input keyboard source for Computharp.
//! Uses the Windows Raw Input API (RegisterRawInputDevices + WM_INPUT)
//! to discriminate between multiple physical keyboards.

#![cfg(target_os = "windows")]

use computharp_core::input::{KeyboardSource, RawKeyEvent, NUMPAD_ENTER};
use computharp_core::keyboard::KeyPressState;
use std::ptr::null_mut;
use std::sync::mpsc;
use std::sync::OnceLock;
use std::thread;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::{
    GetRawInputDeviceInfoA, GetRawInputData, RegisterRawInputDevices, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEKEYBOARD,
    RAW_INPUT_DEVICE_INFO_COMMAND, HRAWINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostQuitMessage,
    RegisterClassW, TranslateMessage, MSG, WNDCLASSW, WS_EX_TOOLWINDOW,
    WM_INPUT, WM_DESTROY,
};
use windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE;
use windows::core::PCWSTR;

const WINDOW_CLASS: &str = "ComputharpRawInputWindow";

fn normalize_key(code: u16, flags: u16) -> u16 {
    match (code, flags & 0x02 != 0) {
        (0x0D, true) => NUMPAD_ENTER,
        (0x11, true) => 0xA3,
        (0x11, false) => 0xA2,
        (0x12, true) => 0xA5,
        (0x12, false) => 0xA4,
        _ => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_control_and_keypad_enter_use_extended_flag_for_both_edges() {
        for release in [0, 1] {
            assert_eq!(normalize_key(0x11, release), 0xA2);
            assert_eq!(normalize_key(0x11, release | 0x02), 0xA3);
            assert_eq!(normalize_key(0x12, release), 0xA4);
            assert_eq!(normalize_key(0x12, release | 0x02), 0xA5);
            assert_eq!(normalize_key(0x0D, release), 0x0D);
            assert_eq!(normalize_key(0x0D, release | 0x02), NUMPAD_ENTER);
            assert_eq!(normalize_key(0x6A, release), 0x6A);
        }
    }
}

/// Windows implementation of KeyboardSource using Raw Input API.
pub struct WindowsRawInput {
    _thread: thread::JoinHandle<()>,
    receiver: mpsc::Receiver<RawKeyEvent>,
}

/// Global sender set by the input thread so the window proc can send events.
static EVENT_SENDER: OnceLock<mpsc::Sender<RawKeyEvent>> = OnceLock::new();

impl WindowsRawInput {
    /// Raw Input already receives events from newly attached keyboards.
    pub fn refresh(&mut self) -> std::io::Result<()> { Ok(()) }

    /// Create a new WindowsRawInput with its own background message window.
    pub fn new() -> windows::core::Result<Self> {
        let (sender, receiver) = mpsc::channel();

        // Set the global sender before starting the thread
        EVENT_SENDER
            .set(sender)
            .map_err(|_| windows::core::Error::from_win32())?;

        let thread = thread::spawn(|| {
            if let Err(e) = run_input_thread() {
                eprintln!("Raw input thread error: {}", e);
            }
        });

        Ok(Self { _thread: thread, receiver })
    }
}

impl KeyboardSource for WindowsRawInput {
    fn poll_events(&mut self) -> Vec<RawKeyEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.receiver.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Drop for WindowsRawInput {
    fn drop(&mut self) {
        // The input thread runs until the process exits. This is acceptable
        // for a desktop application.
    }
}

/// Background thread entry point: creates a hidden window, registers raw input,
/// and runs a message loop.
fn run_input_thread() -> windows::core::Result<()> {
    unsafe {
        let hinstance = HINSTANCE(null_mut());

        // Register window class
        let class_name: Vec<u16> = WINDOW_CLASS.encode_utf16().collect();
        let class_name = PCWSTR::from_raw(class_name.as_ptr());
        let wnd_class = WNDCLASSW {
            lpfnWndProc: Some(input_window_proc),
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wnd_class);

        // Create hidden message-only window
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name,
            PCWSTR::null(),
            WINDOW_STYLE(0), // No visible styles
            0, 0, 0, 0,
            Some(HWND(null_mut())),
            None,
            Some(hinstance),
            None,
        )?;

        if hwnd.is_invalid() {
            return Err(windows::core::Error::from_win32());
        }

        // Register for raw keyboard input
        let rid = [RAWINPUTDEVICE {
            usUsagePage: 0x01, // Generic desktop
            usUsage: 0x06,     // Keyboard
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        }];

        RegisterRawInputDevices(
            &rid,
            std::mem::size_of::<RAWINPUTDEVICE>() as u32,
        )
        .map_err(|_e| windows::core::Error::from_win32())?;

        // Message loop
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, Some(HWND(null_mut())), 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        Ok(())
    }
}

/// Window procedure for the hidden input window.
extern "system" fn input_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_INPUT => {
            handle_raw_input(lparam);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0); }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Process a WM_INPUT message and extract raw key events.
fn handle_raw_input(lparam: LPARAM) {
    unsafe {
        let mut size: u32 = 0;
        let _ = GetRawInputData(
            HRAWINPUT(lparam.0 as *mut _),
            RID_INPUT,
            None,
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );

        if size == 0 {
            return;
        }

        let mut buffer = vec![0u8; size as usize];
        let read = GetRawInputData(
            HRAWINPUT(lparam.0 as *mut _),
            RID_INPUT,
            Some(buffer.as_mut_ptr() as *mut _),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );

        if read == 0 || read as u32 != size {
            return;
        }

        let raw: &RAWINPUT = &*(buffer.as_ptr() as *const RAWINPUT);

        if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
            let keyboard = raw.data.keyboard;
            let device_name = get_device_name(Some(raw.header.hDevice));

            let state = if keyboard.Flags & 0x01 == 0x01 {
                // RI_KEY_BREAK = key release
                KeyPressState::Up
            } else {
                KeyPressState::Down
            };

            let event = RawKeyEvent {
                device_name,
                key_code: normalize_key(keyboard.VKey, keyboard.Flags),
                state,
            };

            // Send to main thread via the global sender
            if let Some(sender) = EVENT_SENDER.get() {
                let _ = sender.send(event);
            }
        }
    }
}

/// Get the device name for a raw input device handle.
fn get_device_name(h_device: Option<windows::Win32::Foundation::HANDLE>) -> String {
    unsafe {
        let mut size: u32 = 0;
        let _ = GetRawInputDeviceInfoA(
            h_device,
            RAW_INPUT_DEVICE_INFO_COMMAND(0x20000007), // RIDI_DEVICENAME
            None,
            &mut size,
        );

        if size == 0 {
            return "Unknown".to_string();
        }

        let mut buffer = vec![0u8; size as usize];
        let result = GetRawInputDeviceInfoA(
            h_device,
            RAW_INPUT_DEVICE_INFO_COMMAND(0x20000007),
            Some(buffer.as_mut_ptr() as *mut _),
            &mut size,
        );

        if result == 0 {
            return "Unknown".to_string();
        }

        let len = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
        String::from_utf8_lossy(&buffer[..len]).to_string()
    }
}
