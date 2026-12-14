use computharp_core::input::TouchpadFrame;
use evdev::raw_stream::RawDevice;
use evdev::{AbsInfo, AbsoluteAxisCode as Abs, EventSummary, InputEvent, KeyCode, PropType, SynchronizationCode as Syn};
use std::fs::OpenOptions;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant, UNIX_EPOCH};
use nix::libc;
use nix::time::{clock_gettime, ClockId};

nix::ioctl_read_buf!(read_slots, b'E', 0x0a, i32);
nix::ioctl_write_ptr!(set_clock, b'E', 0xa0, libc::c_int);

fn slot_values(device: &RawDevice, axis: Abs, count: usize) -> Result<Vec<i32>, String> {
    let mut values = vec![0; count + 1];
    values[0] = i32::from(axis.0);
    // EVIOCGMTSLOTS expects the axis code followed by one i32 per slot.
    unsafe { read_slots(device.as_raw_fd(), &mut values) }
        .map_err(|error| format!("Could not read touchpad slots: {error}"))?;
    Ok(values[1..].to_vec())
}

#[derive(Clone, Copy, Default)]
struct Slot {
    id: Option<i32>,
    generation: u64,
    x: Option<i32>,
    y: Option<i32>,
    palm: bool,
}

struct Frames {
    slots: Vec<Slot>,
    slot: usize,
    primary: Option<(usize, i32)>,
    touching: bool,
    blocked: bool,
    initial_blocked: bool,
    next_generation: u64,
    x: AbsInfo,
    y: AbsInfo,
}

impl Frames {
    fn event(&mut self, event: InputEvent, at: Duration) -> Result<Option<TouchpadFrame>, String> {
        match event.destructure() {
            EventSummary::Synchronization(_, Syn::SYN_DROPPED, _) => {
                return Err("Touchpad input overflow; capture released. Reselect the touchpad play mode.".into());
            }
            EventSummary::AbsoluteAxis(_, Abs::ABS_MT_SLOT, value) => {
                self.slot = usize::try_from(value).ok().filter(|&slot| slot < self.slots.len())
                    .ok_or("Touchpad supplied an invalid contact slot")?;
            }
            EventSummary::AbsoluteAxis(_, Abs::ABS_MT_TRACKING_ID, value) => {
                // Unchanged slot coordinates need not be resent for a new contact.
                self.slots[self.slot].id = (value >= 0).then_some(value);
                if value >= 0 {
                    self.next_generation = self.next_generation.checked_add(1)
                        .ok_or("Touchpad contact identity exhausted")?;
                    self.slots[self.slot].generation = self.next_generation;
                }
            }
            EventSummary::AbsoluteAxis(_, Abs::ABS_MT_POSITION_X, value) => {
                self.slots[self.slot].x = Some(value);
            }
            EventSummary::AbsoluteAxis(_, Abs::ABS_MT_POSITION_Y, value) => {
                self.slots[self.slot].y = Some(value);
            }
            EventSummary::AbsoluteAxis(_, Abs::ABS_MT_TOOL_TYPE, value) => {
                self.slots[self.slot].palm = value == 2;
            }
            EventSummary::Key(_, KeyCode::BTN_TOUCH, value) => self.touching = value != 0,
            EventSummary::Synchronization(_, Syn::SYN_REPORT, _) => {
                let contacts = self.contacts();
                if !self.touching { self.initial_blocked = false; }
                let contact_ids = if self.initial_blocked { Vec::new() } else {
                    self.slots.iter().filter(|slot| self.touching && !slot.palm
                        && slot.id.is_some() && slot.x.is_some() && slot.y.is_some())
                        .map(|slot| slot.generation).collect()
                };
                return Ok(Some(TouchpadFrame { position: self.position(), contacts, contact_ids, at }));
            }
            _ => {}
        }
        Ok(None)
    }

    fn contacts(&self) -> Vec<(f64, f64)> {
        if !self.touching {
            return Vec::new();
        }
        let normalize = |value: i32, info: AbsInfo| {
            ((f64::from(value) - f64::from(info.minimum()))
                / (f64::from(info.maximum()) - f64::from(info.minimum()))).clamp(0.0, 1.0)
        };
        self.slots.iter().filter(|slot| slot.id.is_some() && !slot.palm)
            .filter_map(|slot| Some((
                normalize(slot.x?, self.x),
                normalize(slot.y?, self.y),
            )))
            .collect()
    }

    fn position(&mut self) -> Option<(f64, f64)> {
        if !self.touching {
            self.primary = None;
            self.blocked = false;
            return None;
        }
        if self.blocked {
            return None;
        }
        if let Some((index, id)) = self.primary {
            if self.slots[index].id != Some(id) || self.slots[index].palm {
                self.primary = None;
                self.blocked = true;
                return None;
            }
        } else {
            self.primary = self.slots.iter().enumerate()
                .find_map(|(index, slot)| slot.id.filter(|_| !slot.palm).map(|id| (index, id)));
        }
        let (index, _) = self.primary?;
        let slot = self.slots[index];
        let normalize = |value: i32, info: AbsInfo| {
            ((f64::from(value) - f64::from(info.minimum()))
                / (f64::from(info.maximum()) - f64::from(info.minimum()))).clamp(0.0, 1.0)
        };
        Some((normalize(slot.x?, self.x), normalize(slot.y?, self.y)))
    }
}

pub struct TouchpadInput {
    device: RawDevice,
    frames: Frames,
    pub name: String,
    kernel_origin: Duration,
    time_origin: Duration,
}

impl TouchpadInput {
    /// Opens and exclusively captures the sole readable type-B touchpad.
    pub fn capture(clock: Instant) -> Result<Self, String> {
        let mut candidates: Vec<_> = evdev::enumerate()
            .filter(|(_, device)| {
                device.properties().contains(PropType::POINTER)
                    && !device.properties().contains(PropType::DIRECT)
                    && device.supported_keys().is_some_and(|keys| keys.contains(KeyCode::BTN_TOOL_FINGER))
                    && device.supported_absolute_axes().is_some_and(|axes| {
                        [Abs::ABS_MT_SLOT, Abs::ABS_MT_TRACKING_ID,
                            Abs::ABS_MT_POSITION_X, Abs::ABS_MT_POSITION_Y]
                            .iter().all(|axis| axes.contains(*axis))
                    })
            })
            .collect();
        if candidates.len() != 1 {
            return Err(format!("Expected one readable multitouch touchpad, found {}. Check /dev/input permissions; multiple touchpads are not yet supported.", candidates.len()));
        }
        let (path, _) = candidates.remove(0);
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK)
            .open(&path).map_err(|error| format!("Touchpad {}: {error}", path.display()))?;
        let mut device = RawDevice::from_fd(file.into())
            .map_err(|error| format!("Could not open touchpad: {error}"))?;
        let info: Vec<_> = device.get_absinfo()
            .map_err(|error| format!("Could not read touchpad axes: {error}"))?.collect();
        let axis = |code| info.iter().find(|(axis, _)| *axis == code).map(|(_, info)| *info)
            .ok_or_else(|| format!("Missing touchpad axis {code:?}"));
        let x = axis(Abs::ABS_MT_POSITION_X)?;
        let y = axis(Abs::ABS_MT_POSITION_Y)?;
        let slots = axis(Abs::ABS_MT_SLOT)?;
        if x.maximum() <= x.minimum() || y.maximum() <= y.minimum()
            || slots.minimum() != 0 || !(0..64).contains(&slots.maximum())
            || !(0..=slots.maximum()).contains(&slots.value())
        {
            return Err("Touchpad has unsupported coordinate ranges or contact slots".into());
        }
        let touching = device.get_key_state()
            .map_err(|error| format!("Could not read touchpad contact: {error}"))?
            .contains(KeyCode::BTN_TOUCH);
        let name = device.name().unwrap_or("Touchpad").to_owned();
        let count = slots.maximum() as usize + 1;
        let xs = slot_values(&device, Abs::ABS_MT_POSITION_X, count)?;
        let ys = slot_values(&device, Abs::ABS_MT_POSITION_Y, count)?;
        let ids = slot_values(&device, Abs::ABS_MT_TRACKING_ID, count)?;
        let tools = if device.supported_absolute_axes()
            .is_some_and(|axes| axes.contains(Abs::ABS_MT_TOOL_TYPE))
        {
            slot_values(&device, Abs::ABS_MT_TOOL_TYPE, count)?
        } else {
            vec![0; count]
        };
        let initial_slots = (0..count).map(|index| Slot {
            id: (ids[index] >= 0).then_some(ids[index]),
            generation: index as u64 + 1,
            x: Some(xs[index]), y: Some(ys[index]), palm: tools[index] == 2,
        }).collect();
        // Request monotonic evdev timestamps before receiving movement frames.
        unsafe { set_clock(device.as_raw_fd(), &libc::CLOCK_MONOTONIC) }
            .map_err(|error| format!("Could not set touchpad event clock: {error}"))?;
        let kernel_now = clock_gettime(ClockId::CLOCK_MONOTONIC)
            .map_err(|error| format!("Could not read touchpad event clock: {error}"))?;
        let kernel_origin = Duration::new(kernel_now.tv_sec() as u64, kernel_now.tv_nsec() as u32);
        let time_origin = clock.elapsed();
        device.grab().map_err(|error| format!("Could not capture {name}: {error}"))?;
        Ok(Self {
            device,
            frames: Frames {
                slots: initial_slots,
                slot: slots.value() as usize,
                primary: None,
                touching,
                // Never treat a finger already resting on the pad as a fresh onset.
                blocked: touching,
                initial_blocked: touching,
                next_generation: count as u64,
                x, y,
            },
            name,
            kernel_origin,
            time_origin,
        })
    }

    pub fn poll(&mut self) -> Result<Vec<TouchpadFrame>, String> {
        let mut frames = Vec::new();
        loop {
            let events = match self.device.fetch_events() {
                Ok(events) => events,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(format!("Touchpad input: {error}")),
            };
            let mut received = false;
            for event in events {
                received = true;
                // Preserve event spacing even when several hardware frames arrive in one poll.
                let stamp = event.timestamp().duration_since(UNIX_EPOCH)
                    .map_err(|error| format!("Invalid touchpad timestamp: {error}"))?;
                let at = if stamp >= self.kernel_origin {
                    self.time_origin.saturating_add(stamp - self.kernel_origin)
                } else {
                    self.time_origin.saturating_sub(self.kernel_origin - stamp)
                };
                if let Some(frame) = self.frames.event(event, at)? {
                    frames.push(frame);
                }
            }
            if !received {
                return Err("Touchpad input closed; capture released".into());
            }
        }
        Ok(frames)
    }
}

impl Drop for TouchpadInput {
    fn drop(&mut self) {
        if let Err(error) = self.device.ungrab() {
            eprintln!("Could not release touchpad capture: {error}");
        }
        // Closing the file descriptor also releases EVIOCGRAB, including after a panic.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames() -> Frames {
        Frames {
            slots: vec![Slot::default(); 2], slot: 0, primary: None,
            touching: false, blocked: false,
            initial_blocked: false,
            next_generation: 0,
            x: AbsInfo::new(0, 0, 1000, 0, 0, 10),
            y: AbsInfo::new(0, 0, 500, 0, 0, 10),
        }
    }

    fn abs(frames: &mut Frames, axis: Abs, value: i32) {
        frames.event(InputEvent::new(evdev::EventType::ABSOLUTE.0, axis.0, value), Duration::ZERO).unwrap();
    }

    fn report(frames: &mut Frames) -> Option<(f64, f64)> {
        frames.event(InputEvent::new(evdev::EventType::SYNCHRONIZATION.0, Syn::SYN_REPORT.0, 0),
            Duration::ZERO).unwrap().unwrap().position
    }

    fn report_contacts(frames: &mut Frames) -> Vec<(f64, f64)> {
        frames.event(InputEvent::new(evdev::EventType::SYNCHRONIZATION.0, Syn::SYN_REPORT.0, 0),
            Duration::ZERO).unwrap().unwrap().contacts
    }

    #[test]
    fn coherent_frames_keep_primary_and_do_not_jump_to_another_finger() {
        let mut f = frames();
        f.touching = true;
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, 10);
        abs(&mut f, Abs::ABS_MT_POSITION_X, 200);
        assert_eq!(report(&mut f), None);
        abs(&mut f, Abs::ABS_MT_POSITION_Y, 250);
        assert_eq!(report(&mut f), Some((0.2, 0.5)));
        abs(&mut f, Abs::ABS_MT_SLOT, 1);
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, 11);
        abs(&mut f, Abs::ABS_MT_POSITION_X, 900);
        abs(&mut f, Abs::ABS_MT_POSITION_Y, 500);
        assert_eq!(report(&mut f), Some((0.2, 0.5)));
        abs(&mut f, Abs::ABS_MT_SLOT, 0);
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, -1);
        assert_eq!(report(&mut f), None);
        assert_eq!(report(&mut f), None);
        f.touching = false;
        report(&mut f);
        abs(&mut f, Abs::ABS_MT_SLOT, 1);
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, -1);
        f.touching = true;
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, 12);
        abs(&mut f, Abs::ABS_MT_POSITION_X, 800);
        abs(&mut f, Abs::ABS_MT_POSITION_Y, 100);
        assert_eq!(report(&mut f), Some((0.8, 0.2)));
    }

    #[test]
    fn existing_contact_and_palms_are_not_onsets_and_overflow_is_an_error() {
        let mut f = frames();
        f.touching = true;
        f.blocked = true;
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, 3);
        abs(&mut f, Abs::ABS_MT_POSITION_X, 200);
        abs(&mut f, Abs::ABS_MT_POSITION_Y, 250);
        assert_eq!(report(&mut f), None);
        f.blocked = false;
        abs(&mut f, Abs::ABS_MT_TOOL_TYPE, 2);
        assert_eq!(report(&mut f), None);
        let dropped = InputEvent::new(evdev::EventType::SYNCHRONIZATION.0, Syn::SYN_DROPPED.0, 0);
        assert!(f.event(dropped, Duration::ZERO).is_err());
    }

    #[test]
    fn new_contact_can_reuse_unchanged_slot_coordinates() {
        let mut f = frames();
        f.slots[0] = Slot { id: None, generation: 0, x: Some(200), y: Some(250), palm: false };
        f.touching = true;
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, 4);
        abs(&mut f, Abs::ABS_MT_POSITION_X, 300);
        assert_eq!(report(&mut f), Some((0.3, 0.5)));
    }

    #[test]
    fn visual_contacts_include_every_finger_and_exclude_palms_independently_of_primary() {
        let mut f = frames();
        f.touching = true;
        f.slots[0] = Slot { id: Some(10), generation: 10, x: Some(200), y: Some(250), palm: false };
        f.slots[1] = Slot { id: Some(11), generation: 11, x: Some(900), y: Some(500), palm: false };
        let frame = f.event(
            InputEvent::new(evdev::EventType::SYNCHRONIZATION.0, Syn::SYN_REPORT.0, 0),
            Duration::ZERO,
        ).unwrap().unwrap();
        assert_eq!(frame.position, Some((0.2, 0.5)), "Musical control stays on the primary finger");
        assert_eq!(frame.contacts, [(0.2, 0.5), (0.9, 1.0)]);

        f.slots[1].palm = true;
        assert_eq!(report_contacts(&mut f), [(0.2, 0.5)]);
        f.touching = false;
        assert!(report_contacts(&mut f).is_empty());
    }

    #[test]
    fn tracking_ids_distinguish_replacement_and_exclude_palms_and_initial_contacts() {
        let mut f = frames();
        f.touching = true;
        f.slots[0] = Slot { id: Some(10), generation: 10, x: Some(200), y: Some(250), palm: false };
        f.slots[1] = Slot { id: Some(11), generation: 11, x: Some(900), y: Some(500), palm: true };
        f.next_generation = 11;
        let event = || InputEvent::new(evdev::EventType::SYNCHRONIZATION.0, Syn::SYN_REPORT.0, 0);
        assert_eq!(f.event(event(), Duration::ZERO).unwrap().unwrap().contact_ids, [10]);
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, -1);
        abs(&mut f, Abs::ABS_MT_TRACKING_ID, 10);
        let frame = f.event(event(), Duration::ZERO).unwrap().unwrap();
        assert_eq!(frame.contact_ids, [12]);
        f.initial_blocked = true;
        assert!(f.event(event(), Duration::ZERO).unwrap().unwrap().contact_ids.is_empty());
        f.touching = false;
        f.event(event(), Duration::ZERO).unwrap();
        f.touching = true;
        assert_eq!(f.event(event(), Duration::ZERO).unwrap().unwrap().contact_ids, [12]);
    }

    #[test]
    #[ignore = "Briefly grabs the real touchpad twice; requires exclusive device access"]
    fn real_touchpad_can_be_captured_and_released() {
        let clock = Instant::now();
        drop(TouchpadInput::capture(clock).expect("First touchpad capture"));
        drop(TouchpadInput::capture(clock).expect("Touchpad must be released for recapture"));
    }
}
