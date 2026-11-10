//! UDP phone touch receiver for Computharp.
//! Listens on port 20103 and parses phone touch data.
//! Expected format: dev=DEVICE&phone_ip=IP&touch_count=N&touch0_x=X&touch0_y=Y&touch0_vel_x=VX&touch0_vel_y=VY...

use computharp_core::Instrument;
use std::net::UdpSocket;
use std::thread;

/// Parsed touch data from the phone app.
#[derive(Debug, Clone)]
pub struct PhoneTouchData {
    pub touch_count: i32,
    pub touch0_x: f64,
    pub touch0_y: f64,
    pub touch0_vel_x: f64,
    pub touch0_vel_y: f64,
    pub touch1_x: f64,
    pub touch1_y: f64,
    pub touch1_vel_x: f64,
    pub touch1_vel_y: f64,
    pub device_name: String,
    pub phone_ip: String,
}

/// UDP receiver for phone touch input.
pub struct PhoneTouchReceiver {
    _thread: thread::JoinHandle<()>,
}

impl PhoneTouchReceiver {
    /// Create a new UDP receiver on the given port.
    pub fn new(port: u16, instrument: std::sync::Arc<std::sync::Mutex<Instrument>>) -> std::io::Result<Self> {
        let socket = UdpSocket::bind(("0.0.0.0", port))?;
        socket.set_read_timeout(Some(std::time::Duration::from_millis(100)))?;

        let instrument_clone = instrument.clone();
        let thread = thread::spawn(move || {
            let mut buf = [0u8; 1024];
            loop {
                match socket.recv_from(&mut buf) {
                    Ok((len, _addr)) => {
                        let data = String::from_utf8_lossy(&buf[..len]);
                        if let Some(touch_data) = parse_touch_data(&data) {
                            let mut inst = instrument_clone.lock().unwrap();
                            inst.phone_touch_active = touch_data.touch_count > 0;
                            inst.phone_note_velocity = (touch_data.touch0_x * 127.0) as u8;
                        }
                    }
                    Err(_) => continue, // Timeout, keep looping
                }
            }
        });

        Ok(Self { _thread: thread })
    }
}

/// Parse the raw UDP string into PhoneTouchData.
fn parse_touch_data(line: &str) -> Option<PhoneTouchData> {
    if line.is_empty() {
        return None;
    }

    let mut data = PhoneTouchData {
        touch_count: 0,
        touch0_x: 0.0,
        touch0_y: 0.0,
        touch0_vel_x: 0.0,
        touch0_vel_y: 0.0,
        touch1_x: 0.0,
        touch1_y: 0.0,
        touch1_vel_x: 0.0,
        touch1_vel_y: 0.0,
        device_name: String::new(),
        phone_ip: String::new(),
    };

    for pair in line.split('&') {
        let mut kv = pair.split('=');
        let key = kv.next()?;
        let value = kv.next()?;

        match key {
            "dev" => data.device_name = value.to_string(),
            "phone_ip" => data.phone_ip = value.to_string(),
            "touch_count" => data.touch_count = value.parse().unwrap_or(0),
            "touch0_x" => data.touch0_x = value.parse().unwrap_or(0.0),
            "touch0_y" => data.touch0_y = value.parse().unwrap_or(0.0),
            "touch0_vel_x" => data.touch0_vel_x = value.parse().unwrap_or(0.0),
            "touch0_vel_y" => data.touch0_vel_y = value.parse().unwrap_or(0.0),
            "touch1_x" => data.touch1_x = value.parse().unwrap_or(0.0),
            "touch1_y" => data.touch1_y = value.parse().unwrap_or(0.0),
            "touch1_vel_x" => data.touch1_vel_x = value.parse().unwrap_or(0.0),
            "touch1_vel_y" => data.touch1_vel_y = value.parse().unwrap_or(0.0),
            _ => {}
        }
    }

    Some(data)
}
