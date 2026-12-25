//! Connects raw keyboard input, the instrument and MIDI output to the iced GUI.

mod mappings;
mod settings;
mod clock_output;

use computharp_core::input::{KeyboardSource, RawKeyEvent};
use computharp_core::keyboard::KeyPressState;
use computharp_core::console::{ConsoleEvent, EditKey, LearnAxis as ConsoleLearnAxis};
#[cfg(any(test, not(target_os = "linux")))]
use computharp_core::midi::MidiPort;
use computharp_core::output_guard::OutputGuard;
use computharp_core::pfp::PfpConfig;
use computharp_core::view_model::{BowModeView as Mode, ControlSource};
use computharp_core::Instrument;
#[cfg(target_os = "linux")]
mod jack_transport;
use computharp_gui_iced::{IcedAdapter, Message as GuiMessage, MidiInputSelection, LearnTarget, PfpControls, TouchpadControls};
#[cfg(test)]
use computharp_core::view_model::BowModeView;
use computharp_midi_midir::{MidirClockInput, MidirInput, MidirPort};
use iced::widget::text;
use iced::{Element, Subscription, Task};
use std::time::{Duration, Instant};

const DESIGN_WIDTH: f64 = computharp_gui_iced::DESIGN_WIDTH as f64;
const DESIGN_HEIGHT: f64 = 725.0;
const INITIAL_WIDTH: f32 = 1500.0;
const INITIAL_HEIGHT: f32 = 725.0;
const CONSOLE_REPEAT_DELAY: Duration = Duration::from_millis(400);
const CONSOLE_REPEAT_INTERVAL: Duration = Duration::from_millis(35);

#[derive(Default)]
struct ConsoleRepeat {
    held: Vec<(String, u16, Option<Duration>)>,
}

#[derive(Default)]
struct KeyboardCapture {
    background: bool,
    toggle_decorations: bool,
    toggle_fullscreen: bool,
    refresh_keyboards: bool,
    held: Vec<(String, u16)>,
    blocked: Vec<(String, u16)>,
    bank_enter_seen: bool,
    suppress_bank_enter: bool,
}

impl KeyboardCapture {
    fn accept(&mut self, event: &RawKeyEvent, instrument: &mut Instrument, focused: bool) -> bool {
        let key = (event.device_name.clone(), event.key_code);
        let down = event.state == KeyPressState::Down;
        let repeated = self.held.contains(&key);
        let menu_key = (event.device_name.clone(), 0x5D);
        let menu = self.held.contains(&menu_key) && !self.blocked.contains(&menu_key);
        if down {
            if !repeated { self.held.push(key.clone()); }
        } else {
            self.held.retain(|held| *held != key);
        }
        if !focused && !self.background {
            if down && !self.blocked.contains(&key) { self.blocked.push(key.clone()); }
            if !down { self.blocked.retain(|blocked| *blocked != key); }
            return false;
        }
        let enter = matches!(event.key_code, 0x0D | computharp_core::input::NUMPAD_ENTER);
        if down && enter && instrument.transient_prompt_open() {
            self.bank_enter_seen = true;
        } else if down && !instrument.transient_prompt_open() {
            self.bank_enter_seen = false;
        }
        if self.suppress_bank_enter && down {
            self.suppress_bank_enter = false;
            if enter {
                self.blocked.push(key);
                return false;
            }
        }
        if self.blocked.contains(&key) {
            if !down { self.blocked.retain(|blocked| *blocked != key); }
            return false;
        }
        let assigned = [&instrument.primary_keyboard, &instrument.secondary_keyboard].iter()
            .any(|keyboard| keyboard.raw_device_name.as_deref() == Some(event.device_name.as_str()));
        if focused && menu && assigned && down && !repeated
            && !instrument.console_editing() && instrument.arpeggiator_editor_pending().is_none()
        {
            let legends = instrument.keyboard_display().legends;
            let action = [0x46, 0x57, 0x54, 0x42, 0x52].into_iter()
                .find(|&letter| legends.shortcut_key(letter) == event.key_code);
            match action {
                Some(0x46) => self.toggle_fullscreen = !self.toggle_fullscreen,
                Some(0x57) => self.toggle_decorations = !self.toggle_decorations,
                Some(0x54) => instrument.toggle_transparency(),
                Some(0x52) => self.refresh_keyboards = true,
                Some(0x42) => {
                    self.background = !self.background;
                    let message = if self.background {
                        "Keyboard background capture ON (Menu + B to disable)"
                    } else { "Keyboard background capture OFF" };
                    eprintln!("{message}");
                    instrument.set_console_message(Some(message.into()));
                }
                _ => {}
            }
            if action.is_some() {
                self.blocked.push(key);
                return false;
            }
        }
        if event.key_code == 0x1B {
            if focused && down && !repeated {
                if instrument.console_editing() {
                    instrument.console_edit_key(EditKey::Cancel);
                } else {
                    instrument.toggle_console();
                }
            }
            return false;
        }
        true
    }

    fn suspend(&mut self) {
        self.blocked.clone_from(&self.held);
        self.bank_enter_seen = false;
        self.suppress_bank_enter = false;
    }
}

impl ConsoleRepeat {
    fn accept(&mut self, event: &RawKeyEvent, instrument: &Instrument, now: Duration) -> bool {
        let held = self.held.iter().position(|(device, code, _)| device == &event.device_name && *code == event.key_code);
        if event.state == KeyPressState::Up {
            if let Some(index) = held { self.held.remove(index); }
            return true;
        }
        if !instrument.console_active() { return true; }
        if held.is_some() { return false; }
        let repeats = match event.key_code {
            0x26 | 0x28 | 0x6B | 0x6D => true,
            0x25 | 0x27 => {
                let view = instrument.console_view();
                view.entries.get(view.cursor).is_some_and(|entry| entry.editable)
            }
            _ => false,
        };
        self.held.push((event.device_name.clone(), event.key_code,
            (repeats && !instrument.console_editing()).then_some(now + CONSOLE_REPEAT_DELAY)));
        true
    }

    fn tick(&mut self, instrument: &mut Instrument, now: Duration) {
        if !instrument.console_active() {
            self.held.clear();
            return;
        }
        for (device, code, next) in &mut self.held {
            if instrument.console_editing() {
                *next = None;
                continue;
            }
            if matches!(*code, 0x25 | 0x27) {
                let view = instrument.console_view();
                if !view.entries.get(view.cursor).is_some_and(|entry| entry.editable) {
                    *next = None;
                    continue;
                }
            }
            if next.is_some_and(|next| now >= next) {
                instrument.process_key_event(device, *code, KeyPressState::Down);
                *next = Some(now + CONSOLE_REPEAT_INTERVAL);
            }
        }
    }
}

fn initial_window_width() -> f32 {
    (f64::from(INITIAL_WIDTH) / fit_scale(f64::from(INITIAL_WIDTH), f64::from(INITIAL_HEIGHT))) as f32
}

fn fit_scale(width: f64, height: f64) -> f64 {
    (width / DESIGN_WIDTH).min(height / DESIGN_HEIGHT)
}

#[cfg(target_os = "linux")]
use computharp_input_linux::EvdevInput as PlatformInput;
#[cfg(target_os = "windows")]
use computharp_input_windows::WindowsRawInput as PlatformInput;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
compile_error!("Computharp currently supports keyboard input only on Linux and Windows");

struct ComputharpApp {
    instrument: Option<Instrument>,
    input: Option<PlatformInput>,
    error: Option<String>,
    gui: IcedAdapter,
    midi_input: Option<MidirInput>,
    arp_clock: Option<ClockBackend>,
    clock_output: Option<clock_output::ClockOutput>,
    clock_output_enabled: bool,
    arp_clock_input: settings::MidiInputSetting,
    pfp: PfpControls,
    pfp_mappings: [PfpConfig; 4],
    clock: Instant,
    last_input_check: Duration,
    input_since: Duration,
    focused: bool,
    escape_down: bool,
    console_enter_down: bool,
    console_repeat: ConsoleRepeat,
    keyboard_capture: KeyboardCapture,
    ui_scale: f64,
    window_width: f32,
    window: settings::WindowSettings,
    window_ready: bool,
    window_query_in_flight: bool,
    window_mode_revision: u64,
    window_closing: bool,
    minimize_status_unavailable: bool,
    touchpad_attempted: bool,
    touchpad_controls: TouchpadControls,
    settings_path: Option<std::path::PathBuf>,
    mappings_dir: Option<std::path::PathBuf>,
    #[cfg(target_os = "linux")]
    touchpad: Option<computharp_input_linux::TouchpadInput>,
}

enum ExternalClock {
    Midi(MidirClockInput),
    #[cfg(target_os = "linux")]
    Jack(jack_transport::JackTransport),
}

struct ClockBackend {
    device: ExternalClock,
    sink: computharp_core::ClockInput,
}

impl ClockBackend {
    fn poll_error(&mut self) -> Option<String> {
        match &mut self.device {
            ExternalClock::Midi(input) => input.poll_error(),
            #[cfg(target_os = "linux")]
            ExternalClock::Jack(input) => input.poll_error(),
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    ConsoleEnterReleased,
    ClockTick,
    Gui(GuiMessage),
    PollInput,
    Focused(bool),
    #[cfg(test)]
    EscapePressed,
    #[cfg(test)]
    EscapeReleased,
    ConsoleText(EditKey),
    WindowResizeRequested(iced::window::Id),
    WindowResized(iced::Size),
    WindowReady,
    WindowPoll,
    WindowSnapshot { id: iced::window::Id, size: iced::Size, maximized: bool, minimized: Option<bool>, mode: iced::window::Mode, revision: u64, closing: bool },
    WindowCloseRequested(iced::window::Id),
    ToggleWindowDecorations(Option<iced::window::Id>),
    ToggleFullscreen(Option<iced::window::Id>),
    WindowUnavailable,
}

fn console_text_character(text: &str, location: iced::keyboard::Location, control: bool) -> Option<char> {
    if control && location == iced::keyboard::Location::Numpad && text == "*" { return None; }
    text.chars().next().filter(|character| !character.is_control())
}

impl ComputharpApp {
    fn new() -> Self {
        let clock = Instant::now();
        let result = (|| -> Result<_, String> {
            #[allow(unused_mut)]
            let mut midi = MidirPort::new().map_err(|error| format!("MIDI: {error}"))?;
            #[cfg(not(target_os = "linux"))]
            if midi.port_count() == 0 {
                return Err("No MIDI output found. Connect a MIDI output and restart Computharp.".into());
            } else if !midi.set_output_device(0) {
                return Err("Could not connect to the first MIDI output; see the terminal for details.".into());
            }
            let input = PlatformInput::new().map_err(|error| format!("Keyboard input: {error}"))?;
            Ok((Instrument::new(Box::new(OutputGuard::new(Box::new(midi)))), input))
        })();

        let mut app = match result {
            Ok((instrument, input)) => Self {
                instrument: Some(instrument),
                input: Some(input),
                error: None,
                gui: IcedAdapter::new(),
                midi_input: None,
                arp_clock: None,
                clock_output: None,
                clock_output_enabled: false,
                arp_clock_input: settings::ArpeggiatorSetting::default().clock_input,
                pfp: PfpControls::default(), pfp_mappings: [PfpConfig::default(); 4],
                clock,
                last_input_check: Duration::ZERO,
                input_since: Duration::ZERO,
                focused: false,
                escape_down: false,
                console_enter_down: false,
                console_repeat: ConsoleRepeat::default(),
                keyboard_capture: KeyboardCapture::default(),
                ui_scale: fit_scale(f64::from(INITIAL_WIDTH), f64::from(INITIAL_HEIGHT)),
                window_width: initial_window_width(),
                window: settings::WindowSettings::default(),
                window_ready: false,
                window_query_in_flight: false,
                window_mode_revision: 0,
                window_closing: false,
                minimize_status_unavailable: false,
                touchpad_attempted: false,
                touchpad_controls: TouchpadControls::default(),
                settings_path: None,
                mappings_dir: None,
                #[cfg(target_os = "linux")]
                touchpad: None,
            },
            Err(error) => {
                eprintln!("{error}");
                Self {
                    instrument: None,
                    input: None,
                    error: Some(error),
                    gui: IcedAdapter::new(),
                    midi_input: None,
                    arp_clock: None,
                    clock_output: None,
                    clock_output_enabled: false,
                    arp_clock_input: settings::ArpeggiatorSetting::default().clock_input,
                    pfp: PfpControls::default(), pfp_mappings: [PfpConfig::default(); 4],
                    clock,
                    last_input_check: Duration::ZERO,
                    input_since: Duration::ZERO,
                    focused: false,
                    escape_down: false,
                    console_enter_down: false,
                    console_repeat: ConsoleRepeat::default(),
                    keyboard_capture: KeyboardCapture::default(),
                    ui_scale: fit_scale(f64::from(INITIAL_WIDTH), f64::from(INITIAL_HEIGHT)),
                    window_width: initial_window_width(),
                    window: settings::WindowSettings::default(),
                    window_ready: false,
                    window_query_in_flight: false,
                    window_mode_revision: 0,
                    window_closing: false,
                    minimize_status_unavailable: false,
                    touchpad_attempted: false,
                    touchpad_controls: TouchpadControls::default(),
                    settings_path: None,
                    mappings_dir: None,
                    #[cfg(target_os = "linux")]
                    touchpad: None,
                }
            }
        };
        if app.instrument.is_some() {
            #[cfg(target_os = "linux")]
            match clock_output::ClockOutput::open(None) {
                Ok(output) => app.clock_output = Some(output),
                Err(error) => eprintln!("MIDI Clock output unavailable: {error}"),
            }
            app.refresh_inputs();
            #[cfg(target_os = "linux")]
            app.connect_input(MidiInputSelection::Virtual);
        }
        app.load_settings();
        if let Some(instrument) = &mut app.instrument {
            if !instrument.mapping_library_active() {
                if let Err(error) = instrument.activate_mapping_library() { app.settings_error(error); }
            }
        }
        app
    }

    fn settings_error(&mut self, error: String) {
        eprintln!("{error}");
        self.touchpad_controls.settings_error = Some(error);
    }

    fn load_settings(&mut self) {
        let path = match settings::path() {
            Ok(path) => path,
            Err(error) => {
                self.settings_error(error);
                return;
            }
        };
        self.restore_settings(path);
    }

    fn restore_settings(&mut self, path: std::path::PathBuf) {
        let loaded = settings::load(&path);
        self.mappings_dir = mappings::directory(&path);
        self.settings_path = Some(path);
        match loaded {
            Ok(Some(settings)) => {
                self.window = settings.window;
                if let Err(error) = self.apply_settings(settings) {
                    self.settings_error(error);
                }
            }
            Ok(None) => {}
            Err(error) => self.settings_error(error),
        }
    }

    /// Applies a complete settings snapshot to the instrument and the controls.
    fn apply_settings(&mut self, mut settings: settings::Settings) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        let migrated = settings.migrate_linux_outputs();
        settings::validate(&settings)?;
        let previous = if self.instrument.is_some() { Some(self.current_settings()?) } else { None };
        if let Err(error) = self.apply_settings_inner(settings) {
            if let Some(previous) = previous {
                if let Err(rollback) = self.apply_settings_inner(previous) {
                    return Err(format!("{error}; could not restore previous configuration: {rollback}"));
                }
            }
            return Err(error);
        }
        #[cfg(target_os = "linux")]
        if migrated {
            let warning = "Legacy keypad/player MIDI routes were removed; choose an independent keypad output if needed.";
            eprintln!("{warning}");
            self.touchpad_controls.settings_error = Some(warning.into());
            if let Some(instrument) = &mut self.instrument {
                instrument.set_console_message(Some(warning.into()));
            }
        }
        Ok(())
    }

    fn apply_settings_inner(&mut self, settings: settings::Settings) -> Result<(), String> {
        if self.instrument.is_some() {
            self.configure_clock(settings.arpeggiator.config()?, settings.arpeggiator.clock_input.clone())?;
            self.instrument.as_mut().expect("instrument was checked").set_clock_meter(settings.clock_meter.into())?;
        }
        if let Some(instrument) = &mut self.instrument {
            for player in 0..2 {
                instrument.set_drums_enabled(player, false)?;
                instrument.set_drum_output(player, None)?;
            }
            instrument.set_numpad_deck(Default::default())?;
            for player in 0..2 {
                instrument.set_numpad_route(player, Default::default())?;
            }
            instrument.configure_mapping_card_banks(Default::default())?;
            instrument.set_multiplayer_enabled(false)?;
            if let Some(outputs) = settings.midi_outputs.clone() {
                instrument.restore_midi_output_selections(&outputs.into())?;
            }
            instrument.set_guitar_voicing(settings.guitar_voicing);
            instrument.set_pfp_vibrato(settings.x_output);
            instrument.set_keyboard_display(settings.keyboard_display);
            instrument.set_keyboard_devices(
                settings.primary_keyboard_device.clone(),
                settings.secondary_keyboard_device.clone(),
            );
            instrument.primary_keyboard.octave = settings.keyboard_octaves[0];
            instrument.secondary_keyboard.octave = settings.keyboard_octaves[1];
            instrument.primary_keyboard.transp = settings.keyboard_transposes[0];
            instrument.secondary_keyboard.transp = settings.keyboard_transposes[1];
            instrument.set_scale_selection(settings.scale_root, settings.scale_mode);
            instrument.set_layout(settings.h_rule, settings.v_rule, settings.row_offsets)?;
            instrument.set_saved_layouts(settings.saved_layouts.clone().into_iter().map(Into::into).collect())?;
            instrument.set_saved_patterns(settings.saved_patterns.clone().into_iter().map(Into::into).collect())?;
            instrument.configure_drum_library(settings.drum_library.clone())?;
            for (player, source) in settings.arpeggiator.gate_sources()?.into_iter().enumerate() {
                instrument.set_arpeggiator_gate_source(player, source)?;
            }
            for (player, mode) in settings.arpeggiator.note_modes()?.into_iter().enumerate() {
                instrument.set_arpeggiator_note_mode(player, mode)?;
            }
            instrument.restore_arpeggiator_selections(settings.arpeggiator.selected)?;
            instrument.set_arpeggiator_shared(settings.arpeggiator.shared)?;
            instrument.configure_quantizer(settings.quantizer.config()?)?;
            instrument.configure_touchpad(settings.touchpad)?;
            instrument.set_surface_sources_swapped(settings.surface_sources_swapped);
            instrument.set_expression_rate(settings.expression_hz)?;
            for ((mode, source), mapping) in Mode::MAPPING_SLOTS.into_iter().zip(settings.output_mappings) {
                instrument.configure_source_output_mapping(mode, source, mapping)?;
            }
            for source in ControlSource::ALL {
                instrument.set_axis_inversion(source, settings.axis_inversions[source.index()]);
            }
            instrument.set_bow_mode(settings.solo_mode);
            if instrument.bow_mode != settings.solo_mode {
                return Err("Could not restore the solo play mode".into());
            }
            instrument.set_player_channels(settings.player_channels)?;
            for (index, mode) in settings.player_modes.into_iter().enumerate() {
                instrument.set_player_mode(index, mode)?;
            }
            instrument.set_multiplayer_enabled(settings.multiplayer_enabled)?;
            for player in 0..2 {
                instrument.set_drum_output(player, settings.drum_outputs[player].clone())?;
                instrument.set_drums_enabled(player, settings.drum_enabled[player])?;
            }
            for (player, enabled) in settings.multitouch_enabled.into_iter().enumerate() {
                instrument.set_multitouch_enabled(player, enabled)?;
            }
            instrument.configure_mapping_card_banks(settings.mapping_cards.clone())?;
            instrument.configure_mapping_library(settings.migrated_mapping_library())?;
            instrument.activate_mapping_library()?;
            for (player, route) in settings.numpad_routes.clone().into_iter().enumerate() {
                instrument.set_numpad_route(player, route.into())?;
            }
            instrument.set_numpad_deck(settings.deck())?;
        }
        self.touchpad_controls.sensitivity = settings.touchpad.sensitivity as f32;
        self.touchpad_controls.smoothing_ms = settings.touchpad.smoothing_ms;
        self.touchpad_controls.border_deadzone_percent = settings.touchpad.border_deadzone_percent;
        self.touchpad_controls.expression_hz = settings.expression_hz;
        self.pfp_mappings = settings.pfp_mappings;
        self.pfp.vibrato = settings.x_output;
        self.load_mode_mapping();
        match settings.midi_input {
            settings::MidiInputSetting::Keep => {}
            settings::MidiInputSetting::Disconnected => self.disconnect_input(),
            #[cfg(target_os = "linux")]
            settings::MidiInputSetting::Virtual => self.try_connect_input(MidiInputSelection::Virtual)?,
            #[cfg(not(target_os = "linux"))]
            settings::MidiInputSetting::Virtual => return Err("Virtual PMP input requires Linux".into()),
            settings::MidiInputSetting::Port(name) => self.try_connect_input(MidiInputSelection::Port(name))?,
        }
        Ok(())
    }

    fn current_settings(&self) -> Result<settings::Settings, String> {
        let instrument = self.instrument.as_ref().ok_or("No instrument")?;
        let (scale_root, scale_mode) = instrument.scale_selection();
        Ok(settings::Settings {
            window: self.window,
            guitar_voicing: instrument.guitar_voicing(),
            x_output: instrument.pfp_vibrato(),
            keyboard_display: instrument.keyboard_display(),
            scale_root,
            scale_mode,
            h_rule: instrument.h_rule,
            v_rule: instrument.v_rule,
            row_offsets: instrument.row_offsets,
            saved_layouts: instrument.saved_layouts().iter().cloned().map(Into::into).collect(),
            saved_patterns: instrument.saved_patterns().iter().cloned().map(Into::into).collect(),
            drum_library: instrument.drum_library().clone(),
            drum_enabled: instrument.drums_enabled(),
            drum_outputs: instrument.drum_outputs(),
            clock_meter: instrument.clock_meter().into(),
            arpeggiator: settings::ArpeggiatorSetting::from_config(
                instrument.arpeggiator_config(), instrument.saved_arpeggiator_selections(),
                instrument.arpeggiator_gate_sources(), instrument.arpeggiator_note_modes(), self.arp_clock_input.clone(),
                instrument.arpeggiator_shared()),
            quantizer: instrument.quantizer_config().into(),
            primary_keyboard_device: instrument.primary_keyboard.raw_device_name.clone(),
            secondary_keyboard_device: instrument.secondary_keyboard.raw_device_name.clone(),
            touchpad: instrument.touchpad_settings(),
            multitouch_enabled: instrument.multitouch_enabled(),
            surface_sources_swapped: instrument.surface_sources_swapped(),
            expression_hz: self.touchpad_controls.expression_hz,
            pfp_mappings: self.pfp_mappings,
            output_mappings: instrument.output_mappings(),
            mapping_cards: instrument.mapping_card_banks(),
            mapping_library: instrument.mapping_library().clone(),
            axis_inversions: ControlSource::ALL.map(|source| instrument.axis_inversion(source)),
            multiplayer_enabled: instrument.multiplayer_enabled(),
            player_modes: [instrument.player_mode(0).ok_or("Missing player 1")?, instrument.player_mode(1).ok_or("Missing player 2")?],
            player_channels: [instrument.player_channel(0).ok_or("Missing player 1")?, instrument.player_channel(1).ok_or("Missing player 2")?],
            numpads: instrument.numpad_configs(),
            numpad_appearance: instrument.numpad_appearance().map(|pads| pads.map(Into::into)),
            numpad_deck: Some(instrument.numpad_deck().clone()),
            numpad_routes: instrument.numpad_routes().map(Into::into),
            solo_mode: instrument.bow_mode,
            keyboard_octaves: [instrument.primary_keyboard.octave, instrument.secondary_keyboard.octave],
            keyboard_transposes: [instrument.primary_keyboard.transp, instrument.secondary_keyboard.transp],
            midi_input: match &self.pfp.selected_port {
                None => settings::MidiInputSetting::Disconnected,
                #[cfg(target_os = "linux")]
                Some(MidiInputSelection::Virtual) => settings::MidiInputSetting::Virtual,
                Some(MidiInputSelection::Port(name)) => settings::MidiInputSetting::Port(name.clone()),
            },
            midi_outputs: Some(instrument.midi_output_selections()?.into()),
        })
    }

    /// Runs one Mappings-screen action and reports the outcome in the terminal.
    fn mapping_event(&mut self, event: ConsoleEvent) {
        let Some(directory) = self.mappings_dir.clone() else {
            if let Some(instrument) = &mut self.instrument {
                instrument.set_console_message(Some("The mappings folder is unavailable".into()));
            }
            return;
        };
        let outcome: Result<(Option<String>, Option<String>), String> = match event {
            ConsoleEvent::MappingSave(name) => self.current_settings()
                .and_then(|settings| mappings::save(&directory, &name, &settings))
                .map(|()| (Some(format!("Saved '{}'", name.trim())), Some(name.trim().to_string()))),
            ConsoleEvent::MappingLoad(name) => mappings::load_for_apply(&directory, &name)
                .and_then(|(mut settings, complete)| {
                    let current = self.current_settings()?;
                    settings.saved_patterns = current.saved_patterns.clone();
                    let shared = settings.arpeggiator.shared;
                    settings.arpeggiator = current.arpeggiator.clone();
                    if complete { settings.arpeggiator.shared = shared; }
                    settings.quantizer = current.quantizer;
                    if !complete {
                        settings.drum_library = current.drum_library;
                        settings.drum_enabled = current.drum_enabled;
                        settings.drum_outputs = current.drum_outputs;
                        settings.clock_meter = current.clock_meter;
                        settings.keyboard_display = current.keyboard_display;
                        settings.scale_root = current.scale_root;
                        settings.scale_mode = current.scale_mode;
                        settings.h_rule = current.h_rule;
                        settings.v_rule = current.v_rule;
                        settings.row_offsets = current.row_offsets;
                        settings.saved_layouts = current.saved_layouts;
                        settings.primary_keyboard_device = current.primary_keyboard_device;
                        settings.secondary_keyboard_device = current.secondary_keyboard_device;
                        settings.multiplayer_enabled = current.multiplayer_enabled;
                        settings.player_modes = current.player_modes;
                        settings.player_channels = current.player_channels;
                        settings.solo_mode = current.solo_mode;
                        settings.x_output = current.x_output;
                        settings.surface_sources_swapped = current.surface_sources_swapped;
                        settings.midi_input = settings::MidiInputSetting::Keep;
                        settings.midi_outputs = None;
                        settings.keyboard_octaves = current.keyboard_octaves;
                        settings.keyboard_transposes = current.keyboard_transposes;
                    }
                    #[cfg(target_os = "linux")]
                    let migrated = settings.migrate_linux_outputs();
                    #[cfg(not(target_os = "linux"))]
                    let migrated = false;
                    self.apply_settings(settings)?;
                    self.persist_settings().map_err(|error| {
                        format!("Configuration applied but could not be saved: {error}")
                    })?;
                    Ok(migrated)
                })
                .map(|migrated| (Some(if migrated {
                    format!("Loaded '{name}'; legacy keypad/player MIDI routes removed. Choose an independent keypad output if needed.")
                } else { format!("Loaded '{name}'") }), Some(name))),
            ConsoleEvent::MappingDelete(name) => mappings::delete(&directory, &name)
                .map(|()| (Some(format!("Deleted '{name}'")), None)),
            ConsoleEvent::MappingRename { from, to } => mappings::rename(&directory, &from, &to)
                .map(|name| (Some(format!("Renamed to '{name}'")), Some(name))),
            ConsoleEvent::MappingDuplicate { from, to } => mappings::duplicate(&directory, &from, &to)
                .map(|name| (Some(format!("Created '{name}'")), Some(name))),
            ConsoleEvent::MappingImportFile(path) => mappings::import_file(&directory, std::path::Path::new(&path))
                .map(|name| (Some(format!("Imported '{name}'")), Some(name))),
            ConsoleEvent::MappingExportFile { name, path } => {
                mappings::export_file(&directory, &name, std::path::Path::new(&path))
                    .map(|()| (Some(format!("Exported '{name}' to {path}")), Some(name)))
            }
            _ => Ok((None, None)),
        };
        let (message, selected) = match outcome {
            Ok(result) => result,
            Err(error) => (Some(error), None),
        };
        let names = mappings::list(&directory);
        let Some(instrument) = &mut self.instrument else { return };
        match names {
            Ok(names) => instrument.set_console_mappings(names, selected.as_deref()),
            Err(error) => instrument.set_console_message(Some(error)),
        }
        if message.is_some() {
            instrument.set_console_message(message);
        }
    }

    fn save_settings(&mut self) {
        if let Err(error) = self.persist_settings() {
            self.settings_error(error);
        }
    }

    fn persist_settings(&mut self) -> Result<(), String> {
        let Some(path) = &self.settings_path else {
            return Err("Cannot save Computharp settings: configuration path is unavailable".into());
        };
        let settings = self.current_settings()?;
        match settings::save(path, settings) {
            Ok(()) => {
                self.touchpad_controls.settings_error = None;
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn persist_pattern_edit(&mut self, edit: &mut computharp_core::arpeggiator::PatternEdit, create: bool) -> Result<(), String> {
        let path = self.settings_path.as_ref().ok_or("Cannot save pattern: configuration path is unavailable")?;
        let mut settings = self.current_settings()?;
        let snapshot = edit.pending_save();
        let original: settings::SavedPatternSetting = edit.persisted().clone().into();
        let replacement: settings::SavedPatternSetting = snapshot.into();
        if let Some(index) = settings.saved_patterns.iter().position(|pattern| pattern.id == replacement.id) {
            if create || settings.saved_patterns[index] != original {
                return Err("Pattern was changed elsewhere; resolve the conflict before saving".into());
            }
            settings.saved_patterns[index] = replacement;
        } else {
            if !create { return Err("Pattern was deleted; create a new pattern before saving".into()); }
            settings.saved_patterns.push(replacement);
        }
        if let Some(instrument) = self.instrument.as_ref().filter(|instrument| !instrument.arpeggiator_shared()) {
            for player in 0..2 {
                if instrument.arpeggiator_pattern_id(player) == Some(edit.id()) {
                    settings.arpeggiator.selected[player] = Some(edit.id());
                }
            }
        }
        settings::validate(&settings)?;
        let patterns = settings.saved_patterns.iter().cloned().map(Into::into).collect();
        edit.persist(|_| settings::save(path, settings))?;
        self.instrument.as_mut().ok_or("No instrument")?.set_saved_patterns(patterns)?;
        self.touchpad_controls.settings_error = None;
        Ok(())
    }

    fn save_arpeggiator_editor(&mut self, resolve_transition: bool) -> bool {
        use computharp_core::arpeggiator::UnsavedDecision;
        let Some(mut editor) = self.instrument.as_mut().and_then(Instrument::take_arpeggiator_editor) else {
            return true;
        };
        if !resolve_transition && !editor.session_mut().is_dirty() {
            if let Err(error) = self.instrument.as_mut().expect("instrument remains available")
                .restore_arpeggiator_editor(editor) {
                self.settings_error(error);
                return false;
            }
            return true;
        }
        let result = if resolve_transition {
            editor.session_mut().resolve(UnsavedDecision::Save,
                |edit, create| self.persist_pattern_edit(edit, create))
        } else {
            editor.session_mut().save(|edit, create| self.persist_pattern_edit(edit, create)).map(|()| None)
        };
        if resolve_transition && result.is_err() {
            if let Err(error) = editor.session_mut().resolve(UnsavedDecision::Cancel, |_, _| unreachable!()) {
                eprintln!("Could not clear failed pattern transition: {error}");
            }
        }
        let instrument = self.instrument.as_mut().expect("instrument remains available while saving");
        if let Err(error) = instrument.restore_arpeggiator_editor(editor) {
            eprintln!("{error}");
            instrument.set_console_message(Some(error));
            return false;
        }
        match result {
            Ok(Some(transition)) => match instrument.apply_arpeggiator_transition(transition) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("{error}");
                    instrument.set_console_message(Some(error));
                    false
                }
            },
            Ok(None) => true,
            Err(error) => {
                instrument.set_console_message(Some(error.clone()));
                self.settings_error(error);
                false
            }
        }
    }

    fn input_error(&mut self, error: String) {
        eprintln!("{error}");
        self.pfp.error = Some(error);
    }

    fn touchpad_error(&mut self, error: String) {
        eprintln!("{error}");
        self.touchpad_controls.status = error;
        self.touchpad_controls.position = None;
        self.touchpad_controls.contacts.clear();
        #[cfg(target_os = "linux")]
        { self.touchpad = None; }
        if let Some(instrument) = &mut self.instrument {
            if instrument.touchpad_required() {
                instrument.reset_touchpad_touch();
            }
        }
    }

    fn sync_touchpad(&mut self) {
        let selected = self.instrument.as_ref()
            .is_some_and(|instrument| instrument.touchpad_required());
        if !selected {
            self.touchpad_controls.paused = false;
        }
        let terminal = self.instrument.as_ref().is_some_and(|instrument| instrument.console_active());
        if !selected || !self.focused || self.touchpad_controls.paused || terminal {
            #[cfg(target_os = "linux")]
            { self.touchpad = None; }
            if selected && self.touchpad_attempted {
                if let Some(instrument) = &mut self.instrument {
                    instrument.suspend_touchpad_touch();
                }
            }
            self.touchpad_attempted = false;
            self.touchpad_controls.position = None;
            self.touchpad_controls.contacts.clear();
            self.touchpad_controls.status = if !selected {
                "Inactive"
            } else if terminal {
                "Terminal - capture released"
            } else if self.touchpad_controls.paused {
                "Paused - adjust sliders, then Resume capture"
            } else {
                "Paused (window unfocused)"
            }.into();
            return;
        }
        if self.touchpad_attempted {
            return;
        }
        self.touchpad_attempted = true;
        #[cfg(target_os = "linux")]
        match computharp_input_linux::TouchpadInput::capture(self.clock) {
            Ok(input) => {
                self.touchpad_controls.status = format!("Captured {}", input.name);
                self.touchpad = Some(input);
            }
            Err(error) => self.touchpad_error(error),
        }
        #[cfg(not(target_os = "linux"))]
        self.touchpad_error("Raw touchpad modes are currently available only on Linux".into());
    }

    fn pause_touchpad(&mut self) {
        if let Some(instrument) = &mut self.instrument {
            if instrument.touchpad_required() {
                self.touchpad_controls.paused = true;
                instrument.suspend_touchpad_touch();
            }
        }
    }

    fn resume_touchpad(&mut self) {
        if self.touchpad_controls.paused {
            self.touchpad_controls.paused = false;
            self.touchpad_attempted = false;
        }
    }

    #[cfg(test)]
    fn escape_pressed(&mut self) {
        if !self.focused || self.escape_down {
            return;
        }
        self.escape_down = true;
        if let Some(instrument) = &mut self.instrument {
            if instrument.console_editing() {
                instrument.console_edit_key(EditKey::Cancel);
            } else {
                instrument.toggle_console();
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn poll_touchpad(&mut self) {
        let Some(input) = &mut self.touchpad else { return };
        match input.poll() {
            Ok(frames) => {
                for frame in frames {
                    self.touchpad_controls.position = frame.position;
                    self.touchpad_controls.contacts = frame.contacts.clone();
                    if let Some(instrument) = &mut self.instrument {
                        if let Err(error) = instrument.process_touchpad(frame) {
                            self.touchpad_error(error);
                            break;
                        }
                    }
                }
            }
            Err(error) => self.touchpad_error(error),
        }
    }

    fn disconnect_input(&mut self) {
        self.midi_input = None;
        self.pfp.selected_port = None;
        if let Some(instrument) = &mut self.instrument {
            instrument.reset_pfp_input();
        }
    }

    fn sync_clock_output(&mut self) {
        let Some(output) = &mut self.clock_output else { return };
        let result = if let Some(error) = output.poll_error() {
            Err(error)
        } else if let Some(instrument) = &self.instrument {
            let config = instrument.arpeggiator_config();
            if self.clock_output_enabled && config.clock == computharp_core::arpeggiator::ClockSource::Internal {
                instrument.arpeggiator_clock_input().internal_origin()
                    .and_then(|origin| output.configure(Some(clock_output::ClockConfig {
                        origin, bpm: config.bpm, meter: instrument.clock_meter(),
                    })))
            } else {
                output.configure(None)
            }
        } else {
            Err("Instrument is unavailable".into())
        };
        if let Err(error) = result {
            self.clock_output = None;
            self.clock_output_enabled = false;
            let message = format!("MIDI Clock output: {error}");
            eprintln!("{message}");
            if let Some(instrument) = &mut self.instrument {
                instrument.set_console_clock_output(false);
                instrument.set_console_message(Some(message));
            }
        }
    }

    fn configure_clock(
        &mut self, config: computharp_core::arpeggiator::ArpeggiatorConfig,
        input: settings::MidiInputSetting,
    ) -> Result<(), String> {
        use computharp_core::arpeggiator::ClockSource;
        config.validate().map_err(str::to_string)?;
        let instrument = self.instrument.as_ref().ok_or("Instrument is unavailable")?;
        let reusable = match (self.arp_clock.as_ref().map(|backend| &backend.device), config.clock) {
            (Some(ExternalClock::Midi(_)), ClockSource::Midi) => self.arp_clock_input == input,
            #[cfg(target_os = "linux")]
            (Some(ExternalClock::Jack(_)), ClockSource::Jack) => true,
            (None, ClockSource::Internal) => true,
            _ => false,
        };
        let backend = if reusable { None } else {
            let sink = instrument.arpeggiator_clock_input().paused();
            Some(match config.clock {
                ClockSource::Internal => None,
                ClockSource::Midi => {
                    let name = match &input {
                        #[cfg(target_os = "linux")]
                        settings::MidiInputSetting::Virtual => None,
                        settings::MidiInputSetting::Port(name) => Some(name.as_str()),
                        _ => return Err("Select a MIDI Clock input first".into()),
                    };
                    let device = ExternalClock::Midi(MidirClockInput::open(name, sink.clone())
                        .map_err(|error| format!("Could not open MIDI Clock input: {error}"))?);
                    Some(ClockBackend { device, sink })
                }
                ClockSource::Jack => {
                    #[cfg(target_os = "linux")]
                    {
                        let device = ExternalClock::Jack(jack_transport::JackTransport::open(sink.clone())?);
                        Some(ClockBackend { device, sink })
                    }
                    #[cfg(not(target_os = "linux"))]
                    { return Err("JACK transport is supported only on Linux".into()); }
                }
            })
        };
        self.instrument.as_mut().expect("checked above").configure_arpeggiator(config)?;
        if let Some(backend) = backend {
            if let Some(previous) = &self.arp_clock { previous.sink.set_enabled(false)?; }
            self.arp_clock = backend;
            if let Some(current) = &self.arp_clock { current.sink.set_enabled(true)?; }
        }
        self.arp_clock_input = input;
        Ok(())
    }

    fn refresh_inputs(&mut self) {
        match MidirInput::port_names() {
            Ok(names) => {
                let mut ports = Vec::new();
                #[cfg(target_os = "linux")]
                ports.push(MidiInputSelection::Virtual);
                ports.extend(names.into_iter().map(MidiInputSelection::Port));
                if self.pfp.selected_port.as_ref().is_some_and(|name| !ports.contains(name)) {
                    self.disconnect_input();
                    self.input_error("PMP MIDI input disappeared; reconnect it and select it again".into());
                }
                if matches!(&self.arp_clock_input, settings::MidiInputSetting::Port(name)
                    if !ports.contains(&MidiInputSelection::Port(name.clone())))
                    && self.arp_clock.as_ref().is_some_and(|backend| matches!(backend.device, ExternalClock::Midi(_)))
                {
                    if let Some(backend) = &self.arp_clock {
                        if let Err(error) = backend.sink.failure(computharp_core::arpeggiator::ClockSource::Midi,
                            "MIDI Clock input disconnected".into()) {
                            eprintln!("Could not stop disconnected MIDI Clock: {error}");
                        }
                    }
                    self.arp_clock = None;
                    if let Some(instrument) = &mut self.instrument {
                        instrument.set_console_message(Some("MIDI Clock input disconnected; reconnect and reselect it".into()));
                    }
                }
                self.pfp.ports = ports;
            }
            Err(error) => {
                self.disconnect_input();
                self.input_error(format!("Could not list MIDI inputs: {error}"));
            }
        }
    }

    fn mapping_slot(mode: Mode) -> Option<usize> {
        match mode {
            Mode::Bow => Some(0),
            Mode::Pad => Some(1),
            Mode::Guitar => Some(2),
            Mode::PadHold => Some(3),
            _ => None,
        }
    }

    fn pmp_mapping_slot(instrument: &Instrument) -> Option<usize> {
        if !instrument.mapping_library_active() {
            return Self::mapping_slot(instrument.mode_for_source(ControlSource::Pmp));
        }
        let selection = if instrument.multiplayer_enabled() { 2 } else { 0 };
        let id = instrument.mapping_library().selected[selection];
        if id == 5 { Some(0) }
        else { Self::mapping_slot(instrument.mode_for_source(ControlSource::Pmp)).or(Some(1)) }
    }

    /// Loads the PMP input mapping stored for the current play mode.
    fn load_mode_mapping(&mut self) {
        self.pfp.learning = None;
        let Some(instrument) = &mut self.instrument else { return };
        let Some(slot) = Self::pmp_mapping_slot(instrument) else { return };
        let config = self.pfp_mappings[slot];
        match instrument.configure_pfp(config) {
            Ok(()) => {
                self.pfp.channel = config.channel.to_string();
                self.pfp.x_cc = config.x_cc.to_string();
                self.pfp.y_cc = config.y_cc.to_string();
                self.input_since = self.clock.elapsed();
                self.pfp.error = None;
            }
            Err(error) => self.input_error(error),
        }
    }

    fn sync_console_ports(&mut self) {
        if !self.instrument.as_ref().is_some_and(|instrument| instrument.console_active()) {
            return;
        }
        let names = self.pfp.ports.iter().map(ToString::to_string).collect();
        let selected = self.pfp.selected_port.as_ref()
            .and_then(|port| self.pfp.ports.iter().position(|candidate| candidate == port));
        let clock_selected = self.pfp.ports.iter().position(|port| match (port, &self.arp_clock_input) {
            (MidiInputSelection::Port(a), settings::MidiInputSetting::Port(b)) => a == b,
            #[cfg(target_os = "linux")]
            (MidiInputSelection::Virtual, settings::MidiInputSetting::Virtual) => true,
            _ => false,
        });
        if let Some(instrument) = &mut self.instrument {
            instrument.set_console_ports(names, selected);
            instrument.set_console_clock_port(clock_selected);
        }
    }

    fn apply_console_events(&mut self) -> bool {
        let Some(instrument) = &mut self.instrument else { return false };
        let events = instrument.take_console_events();
        if events.is_empty() {
            return false;
        }
        let mut save = false;
        let mut reset = false;
        let mut reload_pmp = false;
        for event in events {
            match event {
                ConsoleEvent::ExpressionRateChanged(hz) => {
                    self.touchpad_controls.expression_hz = hz;
                    save = true;
                }
                ConsoleEvent::SettingsChanged => {
                    if let Some(instrument) = &self.instrument {
                        let settings = instrument.touchpad_settings();
                        self.touchpad_controls.sensitivity = settings.sensitivity as f32;
                        self.touchpad_controls.smoothing_ms = settings.smoothing_ms;
                        self.touchpad_controls.border_deadzone_percent = settings.border_deadzone_percent;
                        self.pfp.vibrato = instrument.pfp_vibrato();
                        if let Some(slot) = Self::pmp_mapping_slot(instrument) {
                            reload_pmp |= instrument.view_model().pfp_input.config != self.pfp_mappings[slot];
                        }
                    }
                    save = true;
                }
                ConsoleEvent::InputRequested(Some(index)) => {
                    if let Some(port) = self.pfp.ports.get(index).cloned() {
                        match self.try_connect_input(port) {
                            Ok(()) => save = true,
                            Err(error) => self.input_error(error),
                        }
                    }
                }
                ConsoleEvent::InputRequested(None) => {
                    self.disconnect_input();
                    save = true;
                }
                ConsoleEvent::RefreshInputs => self.refresh_inputs(),
                ConsoleEvent::ClockOutputRequested(enabled) => {
                    if enabled {
                        #[cfg(target_os = "linux")]
                        let destination = Ok(None);
                        #[cfg(not(target_os = "linux"))]
                        let destination = self.instrument.as_ref().ok_or("Instrument is unavailable".to_string())
                            .and_then(|instrument| instrument.midi_output_selections())
                            .map(|selection| selection.shared);
                        let output = if self.clock_output.is_some() { Ok(None) } else {
                            destination.and_then(clock_output::ClockOutput::open).map(Some)
                        };
                        match output {
                            Ok(output) => {
                                if let Some(output) = output { self.clock_output = Some(output); }
                                self.clock_output_enabled = true;
                                if let Some(instrument) = &mut self.instrument {
                                    instrument.set_console_clock_output(true);
                                    instrument.set_console_message(None);
                                }
                                self.sync_clock_output();
                            }
                            Err(error) => {
                                let message = format!("MIDI Clock output: {error}");
                                eprintln!("{message}");
                                if let Some(instrument) = &mut self.instrument {
                                    instrument.set_console_message(Some(message));
                                }
                            }
                        }
                    } else {
                        self.clock_output_enabled = false;
                        self.sync_clock_output();
                        #[cfg(not(target_os = "linux"))]
                        { self.clock_output = None; }
                        if let Some(instrument) = &mut self.instrument {
                            instrument.set_console_clock_output(false);
                        }
                    }
                }
                ConsoleEvent::InputConfigRequested(config) => {
                    self.pfp.channel = config.channel.to_string();
                    self.pfp.x_cc = config.x_cc.to_string();
                    self.pfp.y_cc = config.y_cc.to_string();
                    self.apply_input_config(config);
                }
                event @ (ConsoleEvent::MappingsOpened | ConsoleEvent::MappingLoad(_)
                    | ConsoleEvent::MappingSave(_) | ConsoleEvent::MappingDelete(_)
                    | ConsoleEvent::MappingRename { .. } | ConsoleEvent::MappingDuplicate { .. }
                    | ConsoleEvent::MappingImportFile(_) | ConsoleEvent::MappingExportFile { .. }) => {
                    self.mapping_event(event);
                }
                ConsoleEvent::LearnRequested(axis) => {
                    let target = match axis {
                        ConsoleLearnAxis::X => LearnTarget::X,
                        ConsoleLearnAxis::Y => LearnTarget::Y,
                        ConsoleLearnAxis::Fingers => LearnTarget::Fingers,
                        ConsoleLearnAxis::Distance => LearnTarget::Distance,
                        ConsoleLearnAxis::Area => LearnTarget::Area,
                    };
                    let allowed = self.instrument.as_ref()
                        .is_some_and(|instrument| Self::pmp_mapping_slot(instrument).is_some());
                    self.pfp.learning = (allowed && self.pfp.learning != Some(target)).then_some(target);
                }
                ConsoleEvent::SaveArpeggiator { resolve_transition } => {
                    self.save_arpeggiator_editor(resolve_transition);
                }
                ConsoleEvent::ArpeggiatorClockRequested(source) => {
                    if let Some(instrument) = &self.instrument {
                        let mut config = instrument.arpeggiator_config();
                        config.clock = source;
                        match self.configure_clock(config, self.arp_clock_input.clone()) {
                            Ok(()) => {
                                if let Some(instrument) = &mut self.instrument { instrument.set_console_message(None); }
                                save = true;
                            }
                            Err(error) => {
                                eprintln!("{error}");
                                if let Some(instrument) = &mut self.instrument { instrument.set_console_message(Some(error)); }
                            }
                        }
                    }
                }
                ConsoleEvent::ArpeggiatorClockInputRequested(index) => {
                    if let Some(instrument) = &mut self.instrument { instrument.clear_pending_clock_port(); }
                    let input = match self.pfp.ports.get(index) {
                        Some(MidiInputSelection::Port(name)) => Some(settings::MidiInputSetting::Port(name.clone())),
                        #[cfg(target_os = "linux")]
                        Some(MidiInputSelection::Virtual) => Some(settings::MidiInputSetting::Virtual),
                        None => None,
                    };
                    let result = input.ok_or_else(|| "Selected MIDI Clock input is unavailable".to_string())
                        .and_then(|input| {
                            let config = self.instrument.as_ref().ok_or("Instrument is unavailable")?.arpeggiator_config();
                            self.configure_clock(config, input)
                        });
                    match result {
                        Ok(()) => {
                            if let Some(instrument) = &mut self.instrument { instrument.set_console_message(None); }
                            save = true;
                        }
                        Err(error) => {
                            eprintln!("{error}");
                            if let Some(instrument) = &mut self.instrument { instrument.set_console_message(Some(error)); }
                        }
                    }
                }
                ConsoleEvent::ResetSettings => reset = true,
            }
        }
        if reset {
            let mut defaults = settings::Settings::default();
            if let Some(instrument) = &self.instrument {
                defaults.saved_layouts = instrument.saved_layouts().iter().cloned().map(Into::into).collect();
                defaults.saved_patterns = instrument.saved_patterns().iter().cloned().map(Into::into).collect();
            }
            if let Err(error) = self.apply_settings(defaults) {
                self.settings_error(error);
            } else {
                let pfp_error = self.instrument.as_mut()
                    .and_then(|instrument| instrument.configure_pfp(PfpConfig::default()).err());
                if let Some(error) = pfp_error {
                    self.settings_error(error);
                    return false;
                }
                if let Some(instrument) = &mut self.instrument {
                    instrument.set_bow_mode(Mode::Off);
                    instrument.set_console_message(Some("Settings reset; saved mapping presets were kept.".into()));
                    self.pfp.vibrato = instrument.pfp_vibrato();
                }
                self.load_mode_mapping();
                let config = PfpConfig::default();
                self.pfp.channel = config.channel.to_string();
                self.pfp.x_cc = config.x_cc.to_string();
                self.pfp.y_cc = config.y_cc.to_string();
                self.pfp.learning = None;
                self.pfp.error = None;
                self.touchpad_controls.paused = false;
                self.touchpad_attempted = false;
                #[cfg(target_os = "linux")]
                { self.touchpad = None; }
                save = true;
            }
        }
        if reload_pmp { self.load_mode_mapping(); }
        if save {
            self.save_settings();
        }
        self.sync_console_ports();
        save
    }

    fn reset_mapping(&mut self) {
        let Some(slot) = self.instrument.as_ref().and_then(Self::pmp_mapping_slot) else {
            return;
        };
        self.pfp_mappings[slot] = PfpConfig::default();
        self.load_mode_mapping();
        self.save_settings();
    }

    /// Returns true when the message was consumed by MIDI learn.
    fn learn_message(&mut self, message: &[u8]) -> bool {
        let Some(target) = self.pfp.learning else { return false };
        let &[status, cc, value] = message else { return false };
        if status & 0xF0 != 0xB0 || cc > 127 || value > 127 {
            return false;
        }
        let Some(slot) = self.instrument.as_ref().and_then(Self::pmp_mapping_slot) else {
            return false;
        };
        let mut config = self.pfp_mappings[slot];
        config.channel = (status & 0x0F) + 1;
        match target {
            LearnTarget::X => config.x_cc = cc,
            LearnTarget::Y => config.y_cc = cc,
            LearnTarget::Fingers => config.fingers_cc = Some(cc),
            LearnTarget::Distance => config.distance_cc = Some(cc),
            LearnTarget::Area => config.area_cc = Some(cc),
        }
        self.pfp.learning = None;
        if let Err(error) = config.validate() {
            self.input_error(error);
            return true;
        }
        self.pfp_mappings[slot] = config;
        self.load_mode_mapping();
        self.save_settings();
        true
    }

    fn apply_mapping(&mut self) {
        let config = (|| {
            let parse = |text: &str, name: &str| text.parse::<u8>()
                .map_err(|_| format!("PMP {name} must be a whole number in range"));
            let config = computharp_core::pfp::PfpConfig {
                channel: parse(&self.pfp.channel, "channel (1-16)")?,
                x_cc: parse(&self.pfp.x_cc, "X CC (0-127)")?,
                y_cc: parse(&self.pfp.y_cc, "Y CC (0-127)")?,
                ..self.instrument.as_ref()
                    .and_then(Self::pmp_mapping_slot)
                    .map_or_else(PfpConfig::default, |slot| self.pfp_mappings[slot])
            };
            config.validate()?;
            Ok::<_, String>(config)
        })();
        match config {
            Ok(config) => self.apply_input_config(config),
            Err(error) => self.input_error(error),
        }
    }

    fn apply_input_config(&mut self, config: PfpConfig) {
        if let Some(instrument) = &mut self.instrument {
            if let Err(error) = instrument.configure_pfp(config) {
                self.input_error(error);
                return;
            }
        }
        if let Some(slot) = self.instrument.as_ref().and_then(Self::pmp_mapping_slot) {
            self.pfp_mappings[slot] = config;
        }
        self.input_since = self.clock.elapsed();
        self.pfp.error = None;
        self.pfp.learning = None;
        self.save_settings();
    }

    fn connect_input(&mut self, selection: MidiInputSelection) {
        if let Err(error) = self.try_connect_input(selection) {
            self.input_error(error);
        }
    }

    fn try_connect_input(&mut self, selection: MidiInputSelection) -> Result<(), String> {
        if self.midi_input.is_some() && self.pfp.selected_port.as_ref() == Some(&selection) {
            return Ok(());
        }
        self.disconnect_input();
        let connection = match &selection {
            #[cfg(target_os = "linux")]
            MidiInputSelection::Virtual => MidirInput::create_virtual(self.clock),
            MidiInputSelection::Port(name) => MidirInput::connect(name, self.clock),
        };
        match connection {
            Ok(input) => {
                self.midi_input = Some(input);
                self.pfp.selected_port = Some(selection);
                self.input_since = self.clock.elapsed();
                self.pfp.error = None;
                if let Some(instrument) = &mut self.instrument {
                    instrument.pfp.error = None;
                }
                Ok(())
            }
            Err(error) => Err(format!("Could not connect PMP input: {error}")),
        }
    }
}

#[cfg(test)]
fn process_input(instrument: &mut Instrument, input: &mut impl KeyboardSource, repeat: &mut ConsoleRepeat, now: Duration) -> bool {
    process_input_with_capture(instrument, input, repeat, now, None)
}

fn process_input_with_capture(
    instrument: &mut Instrument, input: &mut impl KeyboardSource, repeat: &mut ConsoleRepeat,
    now: Duration, mut capture: Option<(&mut KeyboardCapture, bool)>,
) -> bool {
    let before = (
        instrument.primary_keyboard.raw_device_name.clone(),
        instrument.secondary_keyboard.raw_device_name.clone(),
        instrument.scale_selection(),
        (instrument.h_rule, instrument.v_rule, instrument.row_offsets),
        (instrument.player_mode(0), instrument.player_mode(1)),
        instrument.bow_mode,
        (instrument.primary_keyboard.octave, instrument.secondary_keyboard.octave),
        (instrument.primary_keyboard.transp, instrument.secondary_keyboard.transp),
        instrument.midi_output_selections(),
    );
    for event in input.poll_events() {
        if let Some((capture, focused)) = &mut capture {
            if !capture.accept(&event, instrument, *focused) {
                if event.key_code == 0x1B { repeat.held.clear(); }
                continue;
            }
        }
        if instrument.console_active() && matches!(event.key_code, 0x0D | computharp_core::input::NUMPAD_ENTER) {
            continue;
        }
        if !repeat.accept(&event, instrument, now) { continue; }
        instrument.process_key_event(&event.device_name, event.key_code, event.state);
    }
    repeat.tick(instrument, now);
    before != (
        instrument.primary_keyboard.raw_device_name.clone(),
        instrument.secondary_keyboard.raw_device_name.clone(),
        instrument.scale_selection(),
        (instrument.h_rule, instrument.v_rule, instrument.row_offsets),
        (instrument.player_mode(0), instrument.player_mode(1)),
        instrument.bow_mode,
        (instrument.primary_keyboard.octave, instrument.secondary_keyboard.octave),
        (instrument.primary_keyboard.transp, instrument.secondary_keyboard.transp),
        instrument.midi_output_selections(),
    )
}

fn stop_notes(instrument: &mut Instrument) {
    for note in &instrument.notes_on {
        instrument.midi_port.note_off(note.pitch_value() as u8);
    }
    for note in &instrument.drone_notes {
        if !instrument.notes_on.contains(note) {
            instrument.midi_port.note_off(note.pitch_value() as u8);
        }
    }
}

fn query_window(id: iced::window::Id, closing: bool, revision: u64) -> Task<Message> {
    iced::window::get_maximized(id).then(move |maximized| {
        iced::window::get_minimized(id).then(move |minimized| {
            iced::window::get_mode(id).then(move |mode| iced::window::get_size(id).map(move |size| Message::WindowSnapshot {
                id, size, maximized, minimized, mode, revision, closing,
            }))
        })
    })
}

impl Drop for ComputharpApp {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        { self.touchpad = None; }
        if let Some(instrument) = &mut self.instrument {
            if instrument.multiplayer_enabled() { instrument.midi_panic(); }
            else {
                instrument.reset_numpad();
                instrument.reset_pfp_touch();
                stop_notes(instrument);
            }
        }
    }
}

fn update(state: &mut ComputharpApp, message: Message) -> Task<Message> {
    match message {
        Message::ClockTick => {}
        Message::WindowReady => state.window_ready = true,
        Message::WindowPoll => {
            if state.window_ready && !state.window_query_in_flight && !state.window_closing {
                state.window_query_in_flight = true;
                let revision = state.window_mode_revision;
                return iced::window::get_latest().then(move |window| match window {
                    Some(id) => query_window(id, false, revision),
                    None => Task::done(Message::WindowUnavailable),
                });
            }
        }
        Message::WindowUnavailable => {
            state.window_query_in_flight = false;
            eprintln!("Cannot read window settings: no window is open");
        }
        Message::WindowCloseRequested(id) => {
            if state.instrument.as_ref().is_some_and(Instrument::arpeggiator_editor_open)
                && !state.save_arpeggiator_editor(false)
            {
                eprintln!("Closing with an unsaved arpeggiator pattern");
            }
            state.window_closing = true;
            if !state.window_ready { return iced::window::close(id); }
            return query_window(id, true, state.window_mode_revision);
        }
        Message::WindowSnapshot { id, size, maximized, minimized, mode, revision, closing } => {
            if !closing {
                state.window_query_in_flight = false;
                if state.window_closing || revision != state.window_mode_revision { return Task::none(); }
            }
            let previous = state.window;
            if let Some(minimized) = minimized {
                state.window.minimized = minimized;
            } else if !state.minimize_status_unavailable {
                eprintln!("Window manager does not report whether the window is minimized");
                state.minimize_status_unavailable = true;
            }
            if mode != iced::window::Mode::Hidden {
                state.window.fullscreen = mode == iced::window::Mode::Fullscreen;
            }
            if maximized && !state.window.fullscreen { state.window.maximized = true; }
            if !state.window.minimized && !state.window.fullscreen {
                state.window.maximized = maximized;
                if !maximized {
                    if size.width.is_finite() && size.height.is_finite()
                        && (1.0..=65535.0).contains(&size.width)
                        && (1.0..=65535.0).contains(&size.height)
                    {
                        state.window.width = size.width.round() as u32;
                        state.window.height = size.height.round() as u32;
                    } else {
                        eprintln!("Cannot save invalid window size: {} x {}", size.width, size.height);
                    }
                }
            }
            if state.window != previous && state.instrument.is_some() { state.save_settings(); }
            if closing { return iced::window::close(id); }
        }
        Message::ToggleWindowDecorations(window) => {
            if let Some(id) = window {
                state.window.decorations = !state.window.decorations;
                if state.instrument.is_some() { state.save_settings(); }
                return iced::window::toggle_decorations(id);
            }
            eprintln!("Cannot toggle window decorations: no window is open");
        }
        Message::ToggleFullscreen(window) => {
            if let Some(id) = window {
                state.window_mode_revision = state.window_mode_revision.wrapping_add(1);
                state.window.fullscreen = !state.window.fullscreen;
                if state.instrument.is_some() { state.save_settings(); }
                let mode = if state.window.fullscreen { iced::window::Mode::Fullscreen } else { iced::window::Mode::Windowed };
                return iced::window::change_mode(id, mode);
            }
            eprintln!("Cannot toggle fullscreen: no window is open");
        }
        Message::WindowResizeRequested(id) => {
            return iced::window::get_size(id).map(Message::WindowResized);
        }
        Message::WindowResized(size) => {
            if size.width.is_finite() && size.height.is_finite() && size.width > 0.0 && size.height > 0.0 {
                state.ui_scale = fit_scale(f64::from(size.width), f64::from(size.height));
                state.window_width = (f64::from(size.width) / state.ui_scale) as f32;
            }
        }
        Message::Gui(GuiMessage::GuitarVoicingSelected(voicing)) => {
            if let Some(instrument) = &mut state.instrument {
                instrument.set_guitar_voicing(voicing);
                state.save_settings();
            }
        }
        Message::Focused(focused) => {
            state.focused = focused;
            if focused && state.window_ready && state.window.minimized {
                state.window.minimized = false;
                if state.instrument.is_some() { state.save_settings(); }
            }
            if !focused {
                state.escape_down = false;
                state.console_enter_down = false;
                state.console_repeat.held.clear();
                if let Some(instrument) = &mut state.instrument {
                    if !state.keyboard_capture.background {
                        state.keyboard_capture.suspend();
                        instrument.release_keyboard_input();
                    }
                }
            }
        }
        #[cfg(test)]
        Message::EscapePressed => {
            state.escape_pressed();
            state.console_repeat.held.clear();
        }
        Message::ConsoleText(key) => {
            if key == EditKey::Enter {
                if state.console_enter_down { return Task::none(); }
                state.console_enter_down = true;
            }
            if let Some(instrument) = &mut state.instrument {
                let bank_enter = key == EditKey::Enter && instrument.transient_prompt_open();
                if key == EditKey::Enter && !instrument.console_editing() {
                    instrument.console_input(computharp_core::console::ConsoleKey::Enter);
                } else {
                    instrument.console_edit_key(key);
                }
                if bank_enter {
                    if !instrument.console_active() && !state.keyboard_capture.bank_enter_seen {
                        state.keyboard_capture.suppress_bank_enter = true;
                    }
                    state.keyboard_capture.bank_enter_seen = false;
                }
            }
            state.apply_console_events();
        }
        Message::ConsoleEnterReleased => state.console_enter_down = false,
        #[cfg(test)]
        Message::EscapeReleased => state.escape_down = false,
        Message::Gui(GuiMessage::PauseTouchpad) => state.pause_touchpad(),
        Message::Gui(GuiMessage::ResumeTouchpad) => state.resume_touchpad(),
        Message::Gui(GuiMessage::LayoutSelected(layout)) => {
            if let Some(instrument) = &mut state.instrument {
                if let Err(error) = instrument.set_layout_preset(layout) {
                    instrument.set_console_message(Some(error));
                } else {
                    state.save_settings();
                }
            }
        }
        Message::Gui(GuiMessage::ModeSelected(mode)) => {
            if let Some(instrument) = &mut state.instrument {
                if instrument.mapping_library_active() {
                    let id = match mode { Mode::Off => 1, Mode::Guitar => 2, Mode::Pad => 3,
                        Mode::PadHold => 4, Mode::Bow => 5 };
                    let selection = if instrument.multiplayer_enabled() { instrument.output_source().index() + 1 } else { 0 };
                    match instrument.select_mapping_bank(selection, id) {
                        Ok(()) => { state.load_mode_mapping(); state.save_settings(); }
                        Err(error) => state.settings_error(error),
                    }
                    return Task::none();
                }
            }
            if let Some(instrument) = &mut state.instrument {
                if instrument.multiplayer_enabled() {
                    if let Err(error) = instrument.set_player_mode(instrument.output_source().index(), mode) {
                        state.settings_error(error);
                    } else {
                        state.load_mode_mapping();
                        state.save_settings();
                    }
                    return Task::none();
                }
            }
            if mode.is_touch_gated() {
                #[cfg(target_os = "linux")]
                { state.touchpad = None; }
                state.touchpad_attempted = false;
                if let Some(instrument) = &mut state.instrument {
                    if instrument.bow_mode.is_touch_gated() {
                        instrument.reset_pfp_touch();
                    }
                }
            }
            if let Some(instrument) = &mut state.instrument {
                instrument.set_bow_mode(mode);
            }
            state.load_mode_mapping();
        }
        Message::Gui(GuiMessage::LearnStart(target)) => state.pfp.learning = Some(target),
        Message::Gui(GuiMessage::LearnCancel) => state.pfp.learning = None,
        Message::Gui(GuiMessage::RefreshInputs) => state.refresh_inputs(),
        Message::Gui(GuiMessage::InputSelected(name)) => {
            match state.try_connect_input(name) {
                Ok(()) => state.save_settings(),
                Err(error) => state.input_error(error),
            }
        }
        Message::Gui(GuiMessage::DisconnectInput) => {
            state.disconnect_input();
            state.save_settings();
        }
        Message::Gui(GuiMessage::ChannelChanged(value)) => state.pfp.channel = value,
        Message::Gui(GuiMessage::XccChanged(value)) => state.pfp.x_cc = value,
        Message::Gui(GuiMessage::YccChanged(value)) => state.pfp.y_cc = value,
        Message::Gui(GuiMessage::ApplyMapping) => state.apply_mapping(),
        Message::Gui(GuiMessage::ResetMapping) => state.reset_mapping(),
        Message::Gui(GuiMessage::VibratoChanged(enabled)) => {
            state.pfp.vibrato = enabled;
            if let Some(instrument) = &mut state.instrument {
                instrument.set_pfp_vibrato(enabled);
            }
            state.save_settings();
        }
        Message::Gui(GuiMessage::TouchpadSensitivityChanged(sensitivity)) => {
            if let Some(instrument) = &mut state.instrument {
                match instrument.set_touchpad_sensitivity(f64::from(sensitivity)) {
                    Ok(()) => state.touchpad_controls.sensitivity = sensitivity,
                    Err(error) => {
                        state.settings_error(error);
                        return Task::none();
                    }
                }
                state.save_settings();
            }
        }
        Message::Gui(GuiMessage::TouchpadSmoothingChanged(milliseconds)) => {
            if let Some(instrument) = &mut state.instrument {
                match instrument.set_touchpad_smoothing(milliseconds) {
                    Ok(()) => state.touchpad_controls.smoothing_ms = milliseconds,
                    Err(error) => {
                        state.settings_error(error);
                        return Task::none();
                    }
                }
                state.save_settings();
            }
        }
        Message::Gui(GuiMessage::TouchpadBorderDeadzoneChanged(percent)) => {
            if let Some(instrument) = &mut state.instrument {
                match instrument.set_touchpad_border_deadzone(percent) {
                    Ok(()) => state.touchpad_controls.border_deadzone_percent = percent,
                    Err(error) => {
                        state.settings_error(error);
                        return Task::none();
                    }
                }
                state.save_settings();
            }
        }
        Message::Gui(GuiMessage::ExpressionRateChanged(hz)) => {
            if let Some(instrument) = &mut state.instrument {
                match instrument.set_expression_rate(hz) {
                    Ok(()) => {
                        state.touchpad_controls.expression_hz = hz;
                        state.save_settings();
                    }
                    Err(error) => state.settings_error(error),
                }
            }
        }
        Message::PollInput => {
            if let Some(error) = state.arp_clock.as_mut().and_then(ClockBackend::poll_error) {
                eprintln!("Arpeggiator clock: {error}");
                if let Some(instrument) = &mut state.instrument { instrument.set_console_message(Some(error)); }
            }
            if let Some(instrument) = &mut state.instrument {
                match instrument.take_arpeggiator_error() {
                    Ok(Some(error)) | Err(error) => instrument.set_console_message(Some(error)),
                    Ok(None) => {}
                }
            }
            if let Some(input) = &mut state.midi_input {
                match input.poll_events() {
                    Ok(events) => {
                        for event in events {
                            if event.at < state.input_since {
                                continue;
                            }
                            if let Some(instrument) = &mut state.instrument {
                                instrument.process_pfp_midi(event.message(), event.at);
                            }
                            state.learn_message(event.message());
                        }
                    }
                    Err(error) => {
                        state.disconnect_input();
                        state.input_error(error);
                    }
                }
            }
            let mut persisted_state_changed = false;
            let mut console_saved_settings = false;
            if let (Some(instrument), Some(input)) = (&mut state.instrument, &mut state.input) {
                let previous_mode = instrument.bow_mode;
                let previous_touchpad_mode = instrument.mode_for_source(ControlSource::Touchpad);
                let previous_pmp_mode = instrument.mode_for_source(ControlSource::Pmp);
                if !state.focused { state.console_repeat.held.clear(); }
                persisted_state_changed = process_input_with_capture(instrument, input,
                    &mut state.console_repeat, state.clock.elapsed(), Some((&mut state.keyboard_capture, state.focused)));
                if !state.focused { state.console_repeat.held.clear(); }
                let mode_changed = previous_mode != instrument.bow_mode;
                let touchpad_mode_changed =
                    previous_touchpad_mode != instrument.mode_for_source(ControlSource::Touchpad);
                let pmp_mode_changed = previous_pmp_mode != instrument.mode_for_source(ControlSource::Pmp);
                if (mode_changed || touchpad_mode_changed)
                    && instrument.touchpad_required()
                {
                    #[cfg(target_os = "linux")]
                    { state.touchpad = None; }
                    state.touchpad_attempted = false;
                }
                if mode_changed || pmp_mode_changed {
                    state.load_mode_mapping();
                }
                console_saved_settings = state.apply_console_events();
                state.sync_console_ports();
            }
            if persisted_state_changed && !console_saved_settings {
                state.save_settings();
            }
            if std::mem::take(&mut state.keyboard_capture.refresh_keyboards) {
                if let (Some(instrument), Some(input)) = (&mut state.instrument, &mut state.input) {
                    match input.refresh() {
                        Ok(()) => {
                            instrument.release_keyboard_input();
                            state.keyboard_capture.suspend();
                            state.console_repeat.held.clear();
                            instrument.set_console_message(Some("Keyboard inputs refreshed".into()));
                        }
                        Err(error) => {
                            let message = format!("Keyboard refresh failed: {error}");
                            eprintln!("{message}");
                            instrument.set_console_message(Some(message));
                        }
                    }
                }
            }
            state.sync_touchpad();
            state.sync_clock_output();
            #[cfg(target_os = "linux")]
            state.poll_touchpad();
            if let Some(instrument) = &mut state.instrument {
                instrument.tick_pfp(state.clock.elapsed());
                instrument.midi_port.flush_expression();
            }
            let now = state.clock.elapsed();
            if now.saturating_sub(state.last_input_check) >= Duration::from_secs(1) {
                state.last_input_check = now;
                if state.midi_input.is_some() || state.arp_clock.as_ref()
                    .is_some_and(|backend| matches!(backend.device, ExternalClock::Midi(_))) {
                    state.refresh_inputs();
                }
            }
        }
    }
    state.sync_touchpad();
    if std::mem::take(&mut state.keyboard_capture.toggle_fullscreen) {
        return iced::window::get_latest().map(Message::ToggleFullscreen);
    }
    if std::mem::take(&mut state.keyboard_capture.toggle_decorations) {
        return iced::window::get_latest().map(Message::ToggleWindowDecorations);
    }
    Task::none()
}

fn view(state: &ComputharpApp) -> Element<'_, Message> {
    if let Some(instrument) = &state.instrument {
        let vm = instrument.view_model();
        let controls = PfpControls {
            error: state.pfp.error.clone().or_else(|| instrument.pfp.error.clone()),
            receiving: vm.pfp_input.is_receiving(state.clock.elapsed()),
            ..state.pfp.clone()
        };
        state.gui.render(&vm, &controls, &state.touchpad_controls, state.window_width).map(Message::Gui)
    } else {
        text(state.error.as_deref().unwrap_or("Initializing...")).into()
    }
}

fn prompt_named_key(key: iced::keyboard::key::Named) -> Option<EditKey> {
    use iced::keyboard::key::Named;
    match key {
        Named::Backspace => Some(EditKey::Backspace),
        Named::ArrowLeft => Some(EditKey::Left),
        Named::ArrowRight => Some(EditKey::Right),
        Named::Enter => Some(EditKey::Enter),
        _ => None,
    }
}

fn subscription(state: &ComputharpApp) -> Subscription<Message> {
    let poll = if state.input.is_some() {
        iced::time::every(Duration::from_millis(10)).map(|_| Message::PollInput)
    } else {
        Subscription::none()
    };
    let clock_tick = if state.instrument.is_some() {
        iced::time::every(Duration::from_millis(33)).map(|_| Message::ClockTick)
    } else {
        Subscription::none()
    };
    Subscription::batch([poll, clock_tick, iced::time::every(Duration::from_secs(1)).map(|_| Message::WindowPoll),
        iced::window::close_requests().map(Message::WindowCloseRequested),
        iced::window::resize_events()
        .map(|(id, _)| Message::WindowResizeRequested(id)),
        iced::event::listen_with(|event, _, _| match event {
        iced::Event::Window(iced::window::Event::Focused) => Some(Message::Focused(true)),
        iced::Event::Window(iced::window::Event::Unfocused) => Some(Message::Focused(false)),
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(key), text, location, modifiers, ..
        }) => prompt_named_key(key).map(Message::ConsoleText).or_else(||
            text.and_then(|text| console_text_character(&text, location, modifiers.control()))
                .map(|c| Message::ConsoleText(EditKey::Char(c)))),
        iced::Event::Keyboard(iced::keyboard::Event::KeyReleased {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter), ..
        }) => Some(Message::ConsoleEnterReleased),
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { text: Some(text), location, modifiers, .. }) =>
            console_text_character(&text, location, modifiers.control()).map(|c| Message::ConsoleText(EditKey::Char(c))),
        _ => None,
    })])
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let icon = iced::window::icon::from_file_data(
        include_bytes!("../ComputharpLogo.png"), None,
    )?;
    let app = ComputharpApp::new();
    let window = app.window;
    iced::application("Computharp", update, view)
        .style(|state: &ComputharpApp, _| iced::application::Appearance {
            background_color: if state.instrument.is_some() { iced::Color::TRANSPARENT } else { iced::Color::BLACK },
            text_color: iced::Color::WHITE,
        })
        .subscription(subscription)
        .font(computharp_gui_iced::terminal::FONT_REGULAR_BYTES)
        .font(computharp_gui_iced::terminal::FONT_BOLD_BYTES)
        .default_font(computharp_gui_iced::terminal::MONO)
        .scale_factor(|state: &ComputharpApp| state.ui_scale)
        .window(iced::window::Settings {
            size: iced::Size::new(window.width as f32, window.height as f32),
            decorations: window.decorations,
            exit_on_close_request: false,
            icon: Some(icon),
            transparent: true,
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: "computharp".into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run_with(move || {
            let startup = iced::window::get_latest().then(move |window_id| match window_id {
                Some(id) => {
                    let mut restore = Task::none();
                    if window.maximized { restore = restore.chain(iced::window::maximize(id, true)); }
                    if window.fullscreen { restore = restore.chain(iced::window::change_mode(id, iced::window::Mode::Fullscreen)); }
                    if window.minimized { restore = restore.chain(iced::window::minimize(id, true)); }
                    restore.chain(Task::done(Message::WindowReady))
                }
                None => {
                    eprintln!("Cannot restore window state: no window is open");
                    Task::done(Message::WindowReady)
                }
            });
            (app, startup)
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prompt_named_keys_map_to_single_editor_events() {
        use iced::keyboard::key::Named;
        assert_eq!(prompt_named_key(Named::ArrowLeft), Some(EditKey::Left));
        assert_eq!(prompt_named_key(Named::ArrowRight), Some(EditKey::Right));
        assert_eq!(prompt_named_key(Named::Backspace), Some(EditKey::Backspace));
        assert_eq!(prompt_named_key(Named::Enter), Some(EditKey::Enter));
        assert_eq!(prompt_named_key(Named::ArrowUp), None);
    }

    #[test]
    fn panic_key_does_not_insert_an_asterisk_into_a_text_prompt() {
        use iced::keyboard::Location;
        assert_eq!(console_text_character("*", Location::Numpad, true), None);
        assert_eq!(console_text_character("*", Location::Numpad, false), Some('*'));
        assert_eq!(console_text_character("*", Location::Standard, false), Some('*'));
        assert_eq!(console_text_character("1", Location::Numpad, false), Some('1'));
    }

    use computharp_core::input::RawKeyEvent;
    use computharp_core::keyboard::KeyPressState;
    use std::sync::{Arc, Mutex};

    struct FakeInput(Vec<RawKeyEvent>);

    impl KeyboardSource for FakeInput {
        fn poll_events(&mut self) -> Vec<RawKeyEvent> {
            std::mem::take(&mut self.0)
        }
    }

    struct FakeMidi {
        messages: Arc<Mutex<Vec<(u8, u8)>>>,
        switches: Arc<Mutex<Vec<usize>>>,
    }

    impl MidiPort for FakeMidi {
        fn note_on(&mut self, note: u8, velocity: u8) {
            self.messages.lock().unwrap().push((note, velocity));
        }
        fn note_off(&mut self, note: u8) {
            self.messages.lock().unwrap().push((note, 0));
        }
        fn set_pressure(&mut self, _: u8) {}
        fn set_modulation(&mut self, _: u8) {}
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, _: u8, _: u8, _: u8) {}
        fn set_expression(&mut self, _: u8) {}
        fn get_interfaces(&self) -> Vec<String> { vec!["first".into(), "second".into()] }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { Some("first".into()) }
        fn output_selections(&self) -> Result<computharp_core::midi::MidiOutputSelections, String> {
            Ok(computharp_core::midi::MidiOutputSelections { shared: Some("first".into()), players: None })
        }
        fn set_output_device(&mut self, index: usize) -> bool {
            self.switches.lock().unwrap().push(index);
            false
        }
    }

    struct MultiplayerMidi {
        fail_enable: Arc<std::sync::atomic::AtomicBool>,
        outputs: computharp_core::midi::MidiOutputSelections,
    }

    impl MidiPort for MultiplayerMidi {
        fn configure_numpad_output(&mut self, _: usize, destination: Option<&str>) -> Result<(), String> {
            if destination == Some("missing numpad") { Err("numpad output missing".into()) }
            else { Ok(()) }
        }
        fn set_multiplayer_outputs(&mut self, enabled: bool) -> Result<(), String> {
            if enabled && self.fail_enable.load(std::sync::atomic::Ordering::SeqCst) {
                Err("player output unavailable".into())
            } else { Ok(()) }
        }
        fn set_output_channel(&mut self, _: u8) -> Result<(), String> { Ok(()) }
        fn note_on(&mut self, _: u8, _: u8) {}
        fn note_off(&mut self, _: u8) {}
        fn set_pressure(&mut self, _: u8) {}
        fn set_modulation(&mut self, _: u8) {}
        fn set_pitch_bend(&mut self, _: i16) {}
        fn set_pitch_no_bend(&mut self) {}
        fn send_message(&mut self, _: u8, _: u8, _: u8) {}
        fn set_expression(&mut self, _: u8) {}
        fn get_interfaces(&self) -> Vec<String> { vec![] }
        fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
        fn get_current_device_name(&self) -> Option<String> { None }
        fn output_selections(&self) -> Result<computharp_core::midi::MidiOutputSelections, String> {
            Ok(self.outputs.clone())
        }
        fn restore_output_selections(&mut self, outputs: &computharp_core::midi::MidiOutputSelections) -> Result<(), String> {
            if outputs.shared.as_deref() == Some("missing") {
                return Err("MIDI output missing".into());
            }
            self.outputs = outputs.clone();
            Ok(())
        }
        fn set_output_device(&mut self, _: usize) -> bool { false }
    }

    #[test]
    fn configuration_presets_restore_multiplayer_and_roll_back_if_outputs_fail() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let directory = std::env::temp_dir().join(format!("computharp-config-multiplayer-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let failure = Arc::new(AtomicBool::new(false));
        let instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(MultiplayerMidi {
            fail_enable: failure.clone(),
            outputs: computharp_core::midi::MidiOutputSelections { shared: None, players: None },
        }))));
        let mut app = test_app(instrument);
        app.restore_settings(path.clone());
        let mut wanted = settings::Settings {
            solo_mode: Mode::Bow,
            x_output: false,
            multiplayer_enabled: true,
            multitouch_enabled: [false, true],
            player_modes: [Mode::Pad, Mode::Guitar],
            player_channels: [4, 9],
            numpad_appearance: {
                let mut pads: [[settings::PadAppearanceSetting; computharp_core::numpad::NUMPAD_KEYS]; 2] = Default::default();
                pads[1][1] = settings::PadAppearanceSetting { name: "Record".into(), color: Some([10, 50, 200]) };
                pads
            },
            numpad_routes: [
                settings::NumpadRouteSetting { channel: Some(11), destination: Some("keypad one".into()) },
                settings::NumpadRouteSetting { channel: Some(12), destination: Some("keypad two".into()) },
            ],
            row_offsets: [1, -2, 0, 3, 0],
            clock_meter: settings::ClockMeterSetting { numerator: 6, denominator: 8 },
            keyboard_octaves: [1, -2],
            keyboard_transposes: [-3, 5],
            primary_keyboard_device: Some("first".into()),
            secondary_keyboard_device: Some("second".into()),
            midi_outputs: Some(settings::MidiOutputs {
                shared: Some("main".into()), players: Some(["synth 1".into(), "synth 2".into()]),
            }),
            ..Default::default()
        };
        wanted.arpeggiator.shared = true;
        wanted.mapping_cards[0] = Some(Vec::new());
        wanted.mapping_cards[3] = Some(vec![computharp_core::surface_mapping::MappingCard::default()]);
        #[cfg(target_os = "linux")]
        {
            assert!(wanted.migrate_linux_outputs());
            for route in &mut wanted.numpad_routes {
                route.destination = Some(computharp_core::midi::NUMPAD_LINUX_OUTPUT.into());
            }
        }
        let mut deck = wanted.deck();
        let mut alternate = deck.cards[0].clone();
        alternate.id = 42;
        alternate.name = "Drums".into();
        alternate.config.keys[2] = computharp_core::numpad::NumpadBinding::Note {
            note: 65, velocity: 99, toggle: true,
        };
        deck.cards.insert(0, alternate);
        deck.selected[0] = 42;
        wanted.numpad_deck = Some(deck.clone());
        app.apply_settings(wanted.clone()).unwrap();
        assert_eq!(app.current_settings().unwrap().clock_meter, wanted.clock_meter);
        app.mapping_event(ConsoleEvent::MappingSave("duet".into()));
        let mut reset = settings::Settings {
            midi_outputs: Some(settings::MidiOutputs { shared: None, players: None }),
            ..Default::default()
        };
        reset.mapping_cards[3] = Some(Vec::new());
        app.apply_settings(reset.clone()).unwrap();
        assert_eq!(app.current_settings().unwrap().mapping_cards, reset.mapping_cards);
        app.mapping_event(ConsoleEvent::MappingLoad("duet".into()));
        let actual = app.current_settings().unwrap();
        assert_eq!(actual.clock_meter, wanted.clock_meter);
        assert!(actual.arpeggiator.shared);
        assert_eq!(actual.mapping_cards, wanted.mapping_cards);
        assert!(actual.multiplayer_enabled);
        assert_eq!(actual.player_modes, wanted.player_modes);
        assert_eq!(actual.multitouch_enabled, wanted.multitouch_enabled);
        assert_eq!(actual.player_channels, wanted.player_channels);
        assert_eq!(actual.numpad_routes, wanted.numpad_routes);
        assert_eq!(actual.numpad_appearance, wanted.numpad_appearance);
        assert_eq!(actual.numpad_deck.as_ref(), Some(&deck));
        assert_eq!(actual.row_offsets, wanted.row_offsets);
        assert_eq!(actual.solo_mode, Mode::Pad);
        assert_eq!(actual.mapping_library.selected[0], 5);
        assert_eq!(actual.x_output, wanted.x_output);
        assert_eq!(actual.keyboard_octaves, wanted.keyboard_octaves);
        assert_eq!(actual.keyboard_transposes, wanted.keyboard_transposes);
        assert_eq!(actual.primary_keyboard_device, wanted.primary_keyboard_device);
        assert_eq!(actual.secondary_keyboard_device, wanted.secondary_keyboard_device);
        assert_eq!(actual.midi_outputs, wanted.midi_outputs);
        #[cfg(not(target_os = "linux"))]
        {
            let mut missing_numpad = wanted.clone();
            missing_numpad.numpad_routes[1].destination = Some("missing numpad".into());
            assert!(app.apply_settings(missing_numpad).unwrap_err().contains("numpad output missing"));
            assert_eq!(app.current_settings().unwrap().numpad_routes, wanted.numpad_routes);
        }
        assert!(settings::load(&path).unwrap().unwrap().multiplayer_enabled);
        assert!(!settings::load(&path).unwrap().unwrap().x_output);
        assert_eq!(settings::load(&path).unwrap().unwrap().mapping_cards, wanted.mapping_cards);
        let reopened_instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(MultiplayerMidi {
            fail_enable: failure.clone(),
            outputs: computharp_core::midi::MidiOutputSelections { shared: None, players: None },
        }))));
        let mut reopened = test_app(reopened_instrument);
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.current_settings().unwrap().mapping_cards, wanted.mapping_cards);
        assert!(reopened.current_settings().unwrap().arpeggiator.shared);

        app.apply_settings(reset.clone()).unwrap();
        assert_eq!(app.current_settings().unwrap().clock_meter, reset.clock_meter);
        failure.store(true, Ordering::SeqCst);
        app.mapping_event(ConsoleEvent::MappingLoad("duet".into()));
        let after = app.current_settings().unwrap();
        assert!(!after.multiplayer_enabled);
        assert_eq!(after.solo_mode, Mode::Off);
        assert_eq!(after.keyboard_octaves, [0, 0]);
        assert_eq!(after.row_offsets, [0; 5]);
        assert_eq!(after.midi_outputs, Some(settings::MidiOutputs { shared: None, players: None }));
        assert_eq!(after.clock_meter, reset.clock_meter, "Failed preset apply restores the previous meter");
        assert_eq!(after.numpad_deck, Some(reset.deck()));
        assert_eq!(after.mapping_cards, reset.mapping_cards);
        assert!(app.instrument.as_ref().unwrap().console_view().message.unwrap().contains("player output unavailable"));
        let mut missing = wanted.clone();
        missing.midi_outputs.as_mut().unwrap().shared = Some("missing".into());
        mappings::save(app.mappings_dir.as_ref().unwrap(), "missing", &missing).unwrap();
        app.mapping_event(ConsoleEvent::MappingLoad("missing".into()));
        assert!(app.instrument.as_ref().unwrap().console_view().message.unwrap().contains("MIDI output missing"));
        assert_eq!(app.current_settings().unwrap().midi_outputs, after.midi_outputs);
        std::fs::remove_file(directory.join("mappings/duet.json")).unwrap();
        std::fs::remove_file(directory.join("mappings/missing.json")).unwrap();
        std::fs::remove_dir(directory.join("mappings")).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn legacy_mapping_presets_keep_non_mapping_configuration() {
        let directory = std::env::temp_dir().join(format!("computharp-config-legacy-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        app.mapping_event(ConsoleEvent::MappingSave("legacy".into()));
        let preset = directory.join("mappings/legacy.json");
        let mut json: serde_json::Value = serde_json::from_slice(&std::fs::read(&preset).unwrap()).unwrap();
        json["version"] = 1.into();
        json.as_object_mut().unwrap().remove("configuration");
        json.as_object_mut().unwrap().remove("mapping_cards");
        std::fs::write(&preset, serde_json::to_vec(&json).unwrap()).unwrap();
        let instrument = app.instrument.as_mut().unwrap();
        instrument.set_surface_sources_swapped(true);
        instrument.set_scale_selection(Some(computharp_core::music::AbsNotes::D),
            computharp_core::music::ScaleCodes::Dorian);
        instrument.primary_keyboard.octave = 2;
        instrument.set_layout(1, 3, [1, -2, 0, 0, 0]).unwrap();
        instrument.set_clock_meter(computharp_core::clock_view::ClockMeter { numerator: 3, denominator: 4 }).unwrap();
        instrument.set_arpeggiator_shared(true).unwrap();
        instrument.set_drums_enabled(1, true).unwrap();
        let mut drums = instrument.drum_library().clone();
        drums.layouts[0].keys[0].label = "Snare".into();
        instrument.configure_drum_library(drums.clone()).unwrap();
        instrument.set_bow_mode(Mode::Pad);
        instrument.configure_mapping_cards(Mode::Bow, ControlSource::Touchpad,
            Some(vec![computharp_core::surface_mapping::MappingCard::default()])).unwrap();
        app.mapping_event(ConsoleEvent::MappingLoad("legacy".into()));
        let current = app.current_settings().unwrap();
        assert!(current.mapping_cards.iter().all(Option::is_none));
        assert_eq!(current.solo_mode, Mode::Pad);
        assert!(current.surface_sources_swapped);
        assert_eq!(current.keyboard_octaves, [2, 0]);
        assert_eq!(current.row_offsets, [1, -2, 0, 0, 0]);
        assert_eq!(current.scale_root, Some(computharp_core::music::AbsNotes::D));
        assert_eq!(current.scale_mode, computharp_core::music::ScaleCodes::Dorian);
        assert_eq!(current.clock_meter, settings::ClockMeterSetting { numerator: 3, denominator: 4 },
            "A mapping-only preset preserves the active global meter");
        assert!(current.arpeggiator.shared);
        assert_eq!(current.drum_enabled, [false, true]);
        assert_eq!(current.drum_library, drums);
        std::fs::remove_file(preset).unwrap();
        std::fs::remove_dir(directory.join("mappings")).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn applying_card_banks_validates_effective_numpad_routing() {
        use computharp_core::numpad::NumpadBinding;
        use computharp_core::surface_mapping::{MappingCard, MappingTarget};
        use computharp_core::midi::OutputDestination;
        let mut app = test_app(sounding_touchpad(Arc::default()));
        let mut settings = settings::Settings::default();
        settings.mapping_cards = std::array::from_fn(|_| Some(Vec::new()));
        settings.numpads[0].keys[0] = NumpadBinding::Cc {
            controller: 11, on: 127, off: 0, toggle: false,
        };
        app.apply_settings(settings.clone()).unwrap();
        assert_eq!(app.current_settings().unwrap().mapping_cards, settings.mapping_cards);
        app.apply_settings(settings.clone()).unwrap();
        assert_eq!(app.current_settings().unwrap().output_mappings, settings.output_mappings);
        settings.mapping_cards[3] = Some(vec![MappingCard {
            target: MappingTarget::Midi(OutputDestination::Cc(11)), ..Default::default()
        }]);
        assert!(app.apply_settings(settings).is_err());
        assert!(app.current_settings().unwrap().mapping_cards.iter()
            .all(|bank| bank.as_ref().is_some_and(Vec::is_empty)));
    }

    fn event(device: &str, key_code: u16, state: KeyPressState) -> RawKeyEvent {
        RawKeyEvent { device_name: device.into(), key_code, state }
    }

    fn process_input(instrument: &mut Instrument, input: &mut impl KeyboardSource) -> bool {
        super::process_input(instrument, input, &mut ConsoleRepeat::default(), Duration::ZERO)
    }

    #[test]
    fn enter_opens_name_prompt_once_in_either_raw_and_gui_event_order() {
        for raw_first in [true, false] {
            for code in [0x0D, computharp_core::input::NUMPAD_ENTER] {
                let mut app = test_app(sounding_touchpad(Arc::default()));
                app.focused = true;
                let instrument = app.instrument.as_mut().unwrap();
                instrument.set_console_active(true);
                for key in [0x68, 0x69, 0x64, 0x28] {
                    instrument.process_key_event("keyboard", key, KeyPressState::Down);
                    instrument.process_key_event("keyboard", key, KeyPressState::Up);
                }

                assert!(!instrument.console_editing());
                let raw_enter = |app: &mut ComputharpApp| {
                    process_input(app.instrument.as_mut().unwrap(), &mut FakeInput(vec![
                        event("keyboard", code, KeyPressState::Down),
                        event("keyboard", code, KeyPressState::Up),
                    ]));
                };
                if raw_first { raw_enter(&mut app); }
                let _ = update(&mut app, Message::ConsoleText(EditKey::Enter));
                if !raw_first { raw_enter(&mut app); }
                assert!(app.instrument.as_ref().unwrap().console_editing());
                for ch in "Record".chars() {
                    let _ = update(&mut app, Message::ConsoleText(EditKey::Char(ch)));
                }
                let _ = update(&mut app, Message::ConsoleText(EditKey::Enter));
                assert!(app.instrument.as_ref().unwrap().console_editing(), "Holding Enter must not confirm");
                let _ = update(&mut app, Message::ConsoleEnterReleased);
                if raw_first { raw_enter(&mut app); }
                let _ = update(&mut app, Message::ConsoleText(EditKey::Enter));
                if !raw_first { raw_enter(&mut app); }
                let instrument = app.instrument.as_ref().unwrap();
                assert!(!instrument.console_editing());
                assert_eq!(instrument.numpad_appearance()[0][1].name, "Record");
                let _ = update(&mut app, Message::ConsoleEnterReleased);
                let _ = update(&mut app, Message::ConsoleText(EditKey::Enter));
                assert!(app.instrument.as_ref().unwrap().console_editing());
                let _ = update(&mut app, Message::EscapePressed);
                assert!(!app.instrument.as_ref().unwrap().console_editing());
                assert!(app.instrument.as_ref().unwrap().console_active());
            }
        }
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.instrument.as_mut().unwrap().set_console_active(true);
        let _ = update(&mut app, Message::ConsoleText(EditKey::Enter));
        assert_eq!(app.instrument.as_ref().unwrap().console_view().breadcrumb, "computharp > play mode");
    }

    #[test]
    fn confirming_midi_bank_does_not_send_keypad_enter_after_prompt_closes() {
        use computharp_core::numpad::{NumpadBinding, NUMPAD_KEYS};
        struct Recorder(Arc<Mutex<Vec<(u8, u8)>>>);
        impl MidiPort for Recorder {
            fn note_on(&mut self, _: u8, _: u8) {}
            fn note_off(&mut self, _: u8) {}
            fn set_pressure(&mut self, _: u8) {}
            fn set_modulation(&mut self, _: u8) {}
            fn set_pitch_bend(&mut self, _: i16) {}
            fn set_pitch_no_bend(&mut self) {}
            fn set_expression(&mut self, _: u8) {}
            fn send_message(&mut self, status: u8, data1: u8, data2: u8) {
                if status & 0xF0 == 0x90 { self.0.lock().unwrap().push((data1, data2)); }
            }
            fn numpad_program_change(&mut self, _: usize, _: bool, _: u8, _: u8) {}
            fn get_interfaces(&self) -> Vec<String> { Vec::new() }
            fn refresh_interfaces(&mut self) -> Result<(), String> { Ok(()) }
            fn get_current_device_name(&self) -> Option<String> { None }
            fn set_output_device(&mut self, _: usize) -> bool { false }
        }
        for (raw_first, release_first) in [(true, false), (false, false), (false, true)] {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(Recorder(messages.clone())))));
            instrument.set_primary_device("keyboard".into());
            let mut configs = instrument.numpad_configs();
            configs[0].keys[NUMPAD_KEYS - 1] = NumpadBinding::Note { note: 99, velocity: 127, toggle: false };
            instrument.set_numpad_configs(configs).unwrap();
            let mut app = test_app(instrument);
            app.focused = true;
            let raw = |app: &mut ComputharpApp, events| {
                process_input_with_capture(app.instrument.as_mut().unwrap(), &mut FakeInput(events),
                    &mut app.console_repeat, Duration::ZERO, Some((&mut app.keyboard_capture, true)));
            };
            raw(&mut app, vec![event("keyboard", 0xA3, KeyPressState::Down),
                event("keyboard", 0x42, KeyPressState::Down), event("keyboard", 0x42, KeyPressState::Up),
                event("keyboard", 0xA3, KeyPressState::Up)]);
            assert!(app.instrument.as_ref().unwrap().console_editing());
            let _ = update(&mut app, Message::ConsoleText(EditKey::Char('1')));
            let enter = || vec![event("keyboard", computharp_core::input::NUMPAD_ENTER, KeyPressState::Down),
                event("keyboard", computharp_core::input::NUMPAD_ENTER, KeyPressState::Up)];
            if raw_first { raw(&mut app, enter()); }
            let _ = update(&mut app, Message::ConsoleText(EditKey::Enter));
            if release_first { let _ = update(&mut app, Message::ConsoleEnterReleased); }
            if !raw_first { raw(&mut app, enter()); }
            let _ = update(&mut app, Message::ConsoleEnterReleased);
            assert!(!app.instrument.as_ref().unwrap().console_active());
            assert!(messages.lock().unwrap().is_empty(), "raw_first={raw_first}");
            raw(&mut app, enter());
            assert_eq!(*messages.lock().unwrap(), [(99, 127), (99, 0)]);
        }
    }

    #[test]
    fn held_menu_value_keys_repeat_after_delay_without_native_repeat_or_release_duplicates() {
        for (code, step) in [(0x25, -0.1), (0x27, 0.1), (0x6B, 0.5), (0x6D, -0.5)] {
            let mut instrument = sounding_touchpad(Arc::default());
            instrument.set_touchpad_sensitivity(1.8).unwrap();
            instrument.set_console_active(true);
            instrument.console_input(computharp_core::console::ConsoleKey::Digit(3));
            let mut repeat = ConsoleRepeat::default();
            let poll = |instrument: &mut Instrument, repeat: &mut ConsoleRepeat, events, millis| {
                super::process_input(instrument, &mut FakeInput(events), repeat, Duration::from_millis(millis));
            };
            let sensitivity = |instrument: &Instrument| instrument.touchpad_settings().sensitivity;
            poll(&mut instrument, &mut repeat, vec![event("keyboard", code, KeyPressState::Down)], 0);
            assert!((sensitivity(&instrument) - (1.8 + step)).abs() < 0.000001);
            poll(&mut instrument, &mut repeat, vec![], 399);
            assert!((sensitivity(&instrument) - (1.8 + step)).abs() < 0.000001);
            poll(&mut instrument, &mut repeat, vec![], 400);
            assert!((sensitivity(&instrument) - (1.8 + 2.0 * step)).abs() < 0.000001);
            poll(&mut instrument, &mut repeat, vec![event("keyboard", code, KeyPressState::Down)], 434);
            assert!((sensitivity(&instrument) - (1.8 + 2.0 * step)).abs() < 0.000001);
            poll(&mut instrument, &mut repeat, vec![], 435);
            assert!((sensitivity(&instrument) - (1.8 + 3.0 * step)).abs() < 0.000001);
            poll(&mut instrument, &mut repeat, vec![event("keyboard", code, KeyPressState::Up)], 470);
            poll(&mut instrument, &mut repeat, vec![], 1000);
            assert!((sensitivity(&instrument) - (1.8 + 3.0 * step)).abs() < 0.000001);
        }
    }

    #[test]
    fn menu_repeat_navigates_rows_but_excludes_notes_modifiers_actions_and_text_prompts() {
        for code in [0x26, 0x28] {
            let mut instrument = sounding_touchpad(Arc::default());
            instrument.set_console_active(true);
            instrument.console_input(computharp_core::console::ConsoleKey::Digit(3));
            let mut repeat = ConsoleRepeat::default();
            super::process_input(&mut instrument, &mut FakeInput(vec![event("keyboard", code, KeyPressState::Down)]),
                &mut repeat, Duration::ZERO);
            let first = instrument.console_view().cursor;
            super::process_input(&mut instrument, &mut FakeInput(vec![]), &mut repeat, Duration::from_millis(400));
            assert_ne!(instrument.console_view().cursor, first);
            let mut app = test_app(instrument);
            app.console_repeat = repeat;
            let _ = update(&mut app, Message::Focused(false));
            let instrument = app.instrument.as_mut().unwrap();
            let before = instrument.console_view();
            super::process_input(instrument, &mut FakeInput(vec![]), &mut app.console_repeat, Duration::from_secs(1));
            assert_eq!(instrument.console_view(), before);
        }
        for code in [0x27, 0x68, 0x5A, 0xA3, 0xA2, 0x20] {
            let mut instrument = sounding_touchpad(Arc::default());
            instrument.set_console_active(true);
            let mut repeat = ConsoleRepeat::default();
            super::process_input(&mut instrument, &mut FakeInput(vec![event("keyboard", code, KeyPressState::Down)]),
                &mut repeat, Duration::ZERO);
            let before = instrument.console_view();
            super::process_input(&mut instrument, &mut FakeInput(vec![event("keyboard", code, KeyPressState::Down)]),
                &mut repeat, Duration::from_secs(1));
            assert_eq!(instrument.console_view(), before);
            assert!(instrument.notes_on.is_empty());
        }
        let mut instrument = sounding_touchpad(Arc::default());
        instrument.set_console_active(true);
        for digit in [6, 6] {
            instrument.console_input(computharp_core::console::ConsoleKey::Digit(digit));
        }
        let mut repeat = ConsoleRepeat::default();
        super::process_input(&mut instrument, &mut FakeInput(vec![event("keyboard", 0x25, KeyPressState::Down)]),
            &mut repeat, Duration::ZERO);
        assert_eq!(instrument.console_view().breadcrumb, "computharp > music > row offsets");
        super::process_input(&mut instrument, &mut FakeInput(vec![]), &mut repeat, Duration::from_millis(400));
        assert_eq!(instrument.console_view().breadcrumb, "computharp > music > row offsets");
        let mut app = test_app(instrument);
        app.focused = true;
        app.console_repeat = repeat;
        let _ = update(&mut app, Message::EscapePressed);
        assert!(!app.instrument.as_ref().unwrap().console_active());
        assert!(app.console_repeat.held.is_empty());

        let mut instrument = sounding_touchpad(Arc::default());
        let mut repeat = ConsoleRepeat::default();
        super::process_input(&mut instrument, &mut FakeInput(vec![event("keyboard", 0x27, KeyPressState::Down)]),
            &mut repeat, Duration::ZERO);
        let transpose = instrument.primary_keyboard.transp;
        super::process_input(&mut instrument, &mut FakeInput(vec![]), &mut repeat, Duration::from_secs(1));
        assert_eq!(instrument.primary_keyboard.transp, transpose, "No repeating musical shortcuts outside menus");

        let mut instrument = sounding_touchpad(Arc::default());
        instrument.set_console_active(true);
        for key in [0x68, 0x69, 0x64, 0x65] {
            instrument.process_key_event("keyboard", key, KeyPressState::Down);
            instrument.process_key_event("keyboard", key, KeyPressState::Up);
        }
        instrument.console_edit_key(EditKey::Char('A'));
        let before = instrument.console_view();
        let mut repeat = ConsoleRepeat::default();
        super::process_input(&mut instrument, &mut FakeInput(vec![event("keyboard", 0x6B, KeyPressState::Down)]),
            &mut repeat, Duration::ZERO);
        super::process_input(&mut instrument, &mut FakeInput(vec![]), &mut repeat, Duration::from_secs(1));
        assert_eq!(instrument.console_view(), before);
        instrument.set_console_active(false);
        super::process_input(&mut instrument, &mut FakeInput(vec![]), &mut repeat, Duration::from_secs(2));
        assert!(repeat.held.is_empty());
    }

    fn test_app(instrument: Instrument) -> ComputharpApp {
        ComputharpApp {
            instrument: Some(instrument), input: None, error: None,
            gui: IcedAdapter::new(), midi_input: None, arp_clock: None, clock_output: None,
            clock_output_enabled: false,
            arp_clock_input: settings::ArpeggiatorSetting::default().clock_input,
            pfp: PfpControls::default(), pfp_mappings: [PfpConfig::default(); 4],
            clock: Instant::now(), last_input_check: Duration::ZERO, input_since: Duration::ZERO,
            focused: false, escape_down: false,
            console_enter_down: false,
            console_repeat: ConsoleRepeat::default(),
            keyboard_capture: KeyboardCapture::default(),
            ui_scale: fit_scale(f64::from(INITIAL_WIDTH), f64::from(INITIAL_HEIGHT)), window_width: initial_window_width(),
            window: settings::WindowSettings::default(), window_ready: true,
            window_query_in_flight: false, window_mode_revision: 0, window_closing: false,
            minimize_status_unavailable: false,
            touchpad_attempted: false,
            touchpad_controls: TouchpadControls::default(),
            settings_path: None,
            mappings_dir: None,
            #[cfg(target_os = "linux")]
            touchpad: None,
        }
    }

    #[test]
    fn clock_meter_app_apply_reset_preset_and_rollback_are_consistent() {
        let directory = std::path::PathBuf::from(format!("clock-meter-app-test-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let failure = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(MultiplayerMidi {
            fail_enable: failure.clone(),
            outputs: computharp_core::midi::MidiOutputSelections { shared: None, players: None },
        }))));
        let mut app = test_app(instrument);
        app.settings_path = Some(directory.join("settings.conf"));
        app.mappings_dir = Some(directory.join("mappings"));

        let mut six_eight = settings::Settings::default();
        six_eight.clock_meter = settings::ClockMeterSetting { numerator: 6, denominator: 8 };
        app.apply_settings(six_eight.clone()).unwrap();
        app.persist_settings().unwrap();
        assert_eq!(settings::load(app.settings_path.as_ref().unwrap()).unwrap().unwrap().clock_meter,
            six_eight.clock_meter);

        mappings::save(app.mappings_dir.as_ref().unwrap(), "complete", &six_eight).unwrap();
        let mut three_four = app.current_settings().unwrap();
        three_four.clock_meter = settings::ClockMeterSetting { numerator: 3, denominator: 4 };
        app.apply_settings(three_four.clone()).unwrap();
        app.mapping_event(ConsoleEvent::MappingLoad("complete".into()));
        assert_eq!(app.current_settings().unwrap().clock_meter, six_eight.clock_meter);

        let mut legacy_json: serde_json::Value = serde_json::from_slice(
            &std::fs::read(app.mappings_dir.as_ref().unwrap().join("complete.json")).unwrap(),
        ).unwrap();
        legacy_json["version"] = 1.into();
        legacy_json.as_object_mut().unwrap().remove("configuration");
        std::fs::write(app.mappings_dir.as_ref().unwrap().join("legacy.json"),
            serde_json::to_vec(&legacy_json).unwrap()).unwrap();
        three_four = app.current_settings().unwrap();
        three_four.clock_meter = settings::ClockMeterSetting { numerator: 3, denominator: 4 };
        app.apply_settings(three_four).unwrap();
        app.mapping_event(ConsoleEvent::MappingLoad("legacy".into()));
        assert_eq!(app.current_settings().unwrap().clock_meter,
            settings::ClockMeterSetting { numerator: 3, denominator: 4 });

        app.apply_settings(settings::Settings::default()).unwrap();
        assert_eq!(app.current_settings().unwrap().clock_meter, settings::ClockMeterSetting::default());
        failure.store(true, std::sync::atomic::Ordering::SeqCst);
        let mut failed = settings::Settings::default();
        failed.clock_meter = settings::ClockMeterSetting { numerator: 6, denominator: 8 };
        failed.multiplayer_enabled = true;
        assert!(app.apply_settings(failed).is_err());
        assert_eq!(app.current_settings().unwrap().clock_meter, settings::ClockMeterSetting::default());

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn quantizer_menu_changes_are_saved_and_restored() {
        use computharp_core::console::ConsoleKey;
        use std::sync::atomic::AtomicBool;
        let directory = std::path::PathBuf::from(format!("quantizer-app-test-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.conf");
        let new_app = || test_app(Instrument::new(Box::new(OutputGuard::new(Box::new(MultiplayerMidi {
            fail_enable: Arc::new(AtomicBool::new(false)),
            outputs: computharp_core::midi::MidiOutputSelections { shared: None, players: None },
        })))));
        let mut app = new_app();
        app.restore_settings(path.clone());
        let instrument = app.instrument.as_mut().unwrap();
        let release = instrument.quantizer_config().quantize_release;
        instrument.set_console_active(true);
        for key in [ConsoleKey::Digit(6), ConsoleKey::Digit(9), ConsoleKey::Digit(1),
            ConsoleKey::Digit(2), ConsoleKey::Right, ConsoleKey::Digit(3)] {
            instrument.console_input(key);
        }
        let expected = settings::QuantizerSetting::from(instrument.quantizer_config());
        assert!(expected.enabled);
        assert_ne!(expected.quantize_release, release);
        assert!(app.apply_console_events());
        assert_eq!(settings::load(&path).unwrap().unwrap().quantizer, expected);
        let mut restored = new_app();
        restored.restore_settings(path.clone());
        assert!(restored.touchpad_controls.settings_error.is_none());
        assert_eq!(settings::QuantizerSetting::from(restored.instrument.as_ref().unwrap().quantizer_config()), expected);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn playback_shortcut_saves_quantizer_state_outside_console() {
        use std::sync::atomic::AtomicBool;
        let directory = std::path::PathBuf::from(format!("playback-shortcut-test-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.conf");
        let new_app = || test_app(Instrument::new(Box::new(OutputGuard::new(Box::new(MultiplayerMidi {
            fail_enable: Arc::new(AtomicBool::new(false)),
            outputs: computharp_core::midi::MidiOutputSelections { shared: None, players: None },
        })))));
        let mut app = new_app();
        app.restore_settings(path.clone());
        app.instrument.as_mut().unwrap().set_primary_device("keyboard".into());
        for (keys, arp_enabled, quantizer_enabled) in [
            ((0x5D, 0x51), false, true),
            ((0xA3, 0xA2), true, true),
            ((0x5D, 0x51), true, false),
            ((0xA3, 0xA2), false, false),
        ] {
            let instrument = app.instrument.as_mut().unwrap();
            assert!(!instrument.console_active());
            for (code, state) in [
                (keys.0, KeyPressState::Down), (keys.1, KeyPressState::Down),
                (keys.1, KeyPressState::Up), (keys.0, KeyPressState::Up),
            ] {
                instrument.process_key_event("keyboard", code, state);
            }
            assert_eq!(instrument.arpeggiator_enabled(), arp_enabled);
            assert_eq!(instrument.quantizer_config().enabled, quantizer_enabled);
            if keys.0 == 0x5D {
                assert!(app.apply_console_events());
                assert_eq!(settings::load(&path).unwrap().unwrap().quantizer.enabled, quantizer_enabled);
                let mut restored = new_app();
                restored.restore_settings(path.clone());
                assert_eq!(restored.instrument.as_ref().unwrap().quantizer_config().enabled, quantizer_enabled);
            }
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn keyboard_capture_is_focus_only_by_default_and_requires_fresh_presses() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = sounding_touchpad_mode(messages.clone(), BowModeView::Off);
        instrument.release_keyboard_input();
        let mut configs = [computharp_core::numpad::NumpadConfig::default(); 2];
        configs[0].keys[1] = computharp_core::numpad::NumpadBinding::Note {
            note: 70, velocity: 100, toggle: false,
        };
        instrument.set_numpad_configs(configs).unwrap();
        messages.lock().unwrap().clear();
        let mut capture = KeyboardCapture::default();
        let mut repeat = ConsoleRepeat::default();
        let mut feed = |focused, events| {
            process_input_with_capture(&mut instrument, &mut FakeInput(events), &mut repeat,
                Duration::ZERO, Some((&mut capture, focused)));
        };
        feed(false, vec![event("keyboard", 0x58, KeyPressState::Down),
            event("keyboard", 0x61, KeyPressState::Down), event("keyboard", 0x61, KeyPressState::Up),
            event("keyboard", 0x2D, KeyPressState::Down)]);
        feed(true, vec![event("keyboard", 0x58, KeyPressState::Down)]);
        assert!(messages.lock().unwrap().is_empty());
        feed(true, vec![event("keyboard", 0x58, KeyPressState::Up),
            event("keyboard", 0x58, KeyPressState::Down),
            event("keyboard", 0x58, KeyPressState::Up)]);
        assert_eq!(*messages.lock().unwrap(), [(61, 127), (61, 0)]);
        assert_eq!(instrument.primary_keyboard.raw_device_name.as_deref(), Some("keyboard"));
    }

    #[test]
    fn captured_escape_toggles_menu_once_and_cancels_text_prompts() {
        let mut instrument = sounding_touchpad_mode(Arc::default(), BowModeView::Off);
        let mut capture = KeyboardCapture::default();
        let mut repeat = ConsoleRepeat::default();
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0x1B, KeyPressState::Down),
            event("keyboard", 0x1B, KeyPressState::Down),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(instrument.console_active());
        for key in [0x68, 0x69, 0x64, 0x65] {
            instrument.process_key_event("keyboard", key, KeyPressState::Down);
            instrument.process_key_event("keyboard", key, KeyPressState::Up);
        }
        assert!(instrument.console_editing());
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0x1B, KeyPressState::Up),
            event("keyboard", 0x1B, KeyPressState::Down),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(instrument.console_active());
        assert!(!instrument.console_editing());
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0x1B, KeyPressState::Up),
            event("keyboard", 0x1B, KeyPressState::Down),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(!instrument.console_active());
    }

    #[test]
    fn menu_t_toggles_and_saves_transparency() {
        let directory = std::env::temp_dir().join(format!("computharp-selector-shift-escape-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.conf");
        let mut app = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Off));
        app.restore_settings(path.clone());
        let instrument = app.instrument.as_mut().unwrap();
        let mut display = instrument.keyboard_display();
        display.background_transparency = 35;
        instrument.set_keyboard_display(display);
        let events = vec![
            event("keyboard", 0x5D, KeyPressState::Down),
            event("keyboard", 0xA0, KeyPressState::Down),
            event("keyboard", 0x54, KeyPressState::Down),
            event("keyboard", 0x54, KeyPressState::Down),
            event("keyboard", 0x5D, KeyPressState::Up),
            event("keyboard", 0xA0, KeyPressState::Up),
            event("keyboard", 0x54, KeyPressState::Up),
        ];
        process_input_with_capture(instrument, &mut FakeInput(events), &mut app.console_repeat,
            Duration::ZERO, Some((&mut app.keyboard_capture, true)));
        assert!(!instrument.console_active());
        assert!(instrument.drone_notes.is_empty());
        assert!(!app.keyboard_capture.background);
        assert!(!app.keyboard_capture.toggle_decorations);
        display.transparency_enabled = false;
        assert_eq!(instrument.keyboard_display(), display);
        app.apply_console_events();
        assert_eq!(settings::load(&path).unwrap().unwrap().keyboard_display, display);

        let instrument = app.instrument.as_mut().unwrap();
        instrument.process_key_event("keyboard", 0xA2, KeyPressState::Down);
        instrument.process_key_event("keyboard", 0xA2, KeyPressState::Up);
        assert!(!instrument.drone_notes.is_empty(), "A later ordinary Ctrl release still activates the drone");
        instrument.set_console_active(true);
        let events = vec![
            event("keyboard", 0x5D, KeyPressState::Down),
            event("keyboard", 0xA1, KeyPressState::Down),
            event("keyboard", 0x54, KeyPressState::Down),
            event("keyboard", 0x54, KeyPressState::Up),
            event("keyboard", 0xA1, KeyPressState::Up),
            event("keyboard", 0x5D, KeyPressState::Up),
        ];
        process_input_with_capture(instrument, &mut FakeInput(events), &mut app.console_repeat,
            Duration::ZERO, Some((&mut app.keyboard_capture, true)));
        assert!(instrument.console_active());
        display.transparency_enabled = true;
        assert_eq!(instrument.keyboard_display(), display);
        app.apply_console_events();
        assert_eq!(settings::load(&path).unwrap().unwrap().keyboard_display, display);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn menu_r_requests_keyboard_refresh_once_on_assigned_focused_keyboard() {
        let mut instrument = sounding_touchpad_mode(Arc::default(), BowModeView::Off);
        let mut capture = KeyboardCapture::default();
        let mut repeat = ConsoleRepeat::default();
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0x5D, KeyPressState::Down),
            event("other", 0x52, KeyPressState::Down),
            event("other", 0x52, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(!capture.refresh_keyboards);
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0x52, KeyPressState::Down),
            event("keyboard", 0x52, KeyPressState::Down),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(std::mem::take(&mut capture.refresh_keyboards));
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0x52, KeyPressState::Down),
            event("keyboard", 0x52, KeyPressState::Up),
            event("keyboard", 0x5D, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(!capture.refresh_keyboards);
    }

    #[test]
    fn menu_b_toggles_background_keyboard_capture_without_toggling_menu() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = sounding_touchpad_mode(messages.clone(), BowModeView::Off);
        instrument.release_keyboard_input();
        instrument.set_console_active(true);
        instrument.console_input(computharp_core::console::ConsoleKey::Digit(6));
        let menu = instrument.console_view();
        let mut capture = KeyboardCapture::default();
        let mut repeat = ConsoleRepeat::default();
        for key in [0x5D, 0x42, 0x42] {
            process_input_with_capture(&mut instrument, &mut FakeInput(vec![event("keyboard", key, KeyPressState::Down)]),
                &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        }
        assert!(capture.background);
        assert!(instrument.keyboard_display().transparency_enabled);
        assert!(instrument.console_active());
        assert_eq!(instrument.console_view().breadcrumb, menu.breadcrumb);
        assert_eq!(instrument.console_view().cursor, menu.cursor);
        instrument.set_console_active(false);
        messages.lock().unwrap().clear();
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0x42, KeyPressState::Up), event("keyboard", 0x5D, KeyPressState::Up),
            event("keyboard", 0x58, KeyPressState::Down), event("keyboard", 0x58, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, false)));
        assert_eq!(*messages.lock().unwrap(), [(61, 127), (61, 0)]);
        for key in [0x5D, 0x42] {
            process_input_with_capture(&mut instrument, &mut FakeInput(vec![event("keyboard", key, KeyPressState::Down)]),
                &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        }
        assert!(!capture.background);
        assert!(!instrument.console_active());
        assert!(instrument.keyboard_display().transparency_enabled);
    }

    #[test]
    fn left_control_and_other_keyboards_do_not_trigger_menu_b() {
        let mut instrument = sounding_touchpad_mode(Arc::default(), BowModeView::Off);
        let mut capture = KeyboardCapture::default();
        let mut repeat = ConsoleRepeat::default();
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0xA2, KeyPressState::Down),
            event("keyboard", 0x1B, KeyPressState::Down),
            event("keyboard", 0x1B, KeyPressState::Up),
            event("keyboard", 0xA2, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(instrument.console_active());
        assert!(instrument.keyboard_display().transparency_enabled);
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0xA3, KeyPressState::Down),
            event("other", 0x1B, KeyPressState::Down),
            event("other", 0x1B, KeyPressState::Up),
            event("keyboard", 0xA3, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(!instrument.console_active());
        assert!(instrument.keyboard_display().transparency_enabled);
        assert!(!capture.background);
    }

    #[test]
    fn menu_w_toggles_decorations_once_per_press_only_when_focused() {
        let mut instrument = sounding_touchpad_mode(Arc::default(), BowModeView::Off);
        instrument.set_console_active(true);
        let menu = instrument.console_view();
        let mut capture = KeyboardCapture::default();
        let mut repeat = ConsoleRepeat::default();
        let events = vec![
            event("keyboard", 0x5D, KeyPressState::Down),
            event("other", 0x57, KeyPressState::Down),
            event("other", 0x57, KeyPressState::Up),
            event("keyboard", 0x57, KeyPressState::Down),
            event("keyboard", 0x57, KeyPressState::Down),
            event("keyboard", 0x5D, KeyPressState::Up),
            event("keyboard", 0x57, KeyPressState::Up),
        ];
        process_input_with_capture(&mut instrument, &mut FakeInput(events), &mut repeat,
            Duration::ZERO, Some((&mut capture, true)));
        assert!(std::mem::take(&mut capture.toggle_decorations));
        assert!(capture.blocked.is_empty());
        assert_eq!(instrument.console_view().breadcrumb, menu.breadcrumb);
        assert_eq!(instrument.console_view().cursor, menu.cursor);
        capture.background = true;
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0x5D, KeyPressState::Down),
            event("keyboard", 0x57, KeyPressState::Down),
            event("keyboard", 0x57, KeyPressState::Up),
            event("keyboard", 0x5D, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, false)));
        assert!(!capture.toggle_decorations);
    }

    #[test]
    fn selector_shift_menu_requires_modifiers_from_the_same_keyboard_and_focus() {
        let mut instrument = sounding_touchpad_mode(Arc::default(), BowModeView::Off);
        let mut capture = KeyboardCapture::default();
        let mut repeat = ConsoleRepeat::default();
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0xA2, KeyPressState::Down),
            event("keyboard", 0xA0, KeyPressState::Down),
            event("keyboard", 0x5D, KeyPressState::Down),
            event("keyboard", 0x5D, KeyPressState::Up),
            event("keyboard", 0xA0, KeyPressState::Up),
            event("keyboard", 0xA2, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(!capture.toggle_fullscreen);
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0xA3, KeyPressState::Down),
            event("other", 0xA0, KeyPressState::Down),
            event("keyboard", 0x5D, KeyPressState::Down),
            event("keyboard", 0x5D, KeyPressState::Up),
            event("other", 0xA0, KeyPressState::Up),
            event("keyboard", 0xA3, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
        assert!(!capture.toggle_decorations);
        assert!(instrument.keyboard_display().transparency_enabled);
        capture.background = true;
        process_input_with_capture(&mut instrument, &mut FakeInput(vec![
            event("keyboard", 0xA3, KeyPressState::Down),
            event("keyboard", 0xA0, KeyPressState::Down),
            event("keyboard", 0x5D, KeyPressState::Down),
            event("keyboard", 0x5D, KeyPressState::Up),
            event("keyboard", 0xA0, KeyPressState::Up),
            event("keyboard", 0xA3, KeyPressState::Up),
        ]), &mut repeat, Duration::ZERO, Some((&mut capture, false)));
        assert!(instrument.keyboard_display().transparency_enabled);
        assert!(!capture.toggle_decorations);
        assert!(!capture.toggle_fullscreen);
    }

    #[test]
    fn menu_f_toggles_fullscreen_once_without_changing_other_shortcuts() {
        let mut instrument = sounding_touchpad_mode(Arc::default(), BowModeView::Off);
        let mut capture = KeyboardCapture::default();
        let mut repeat = ConsoleRepeat::default();
        for shift in [0xA0, 0xA1] {
            process_input_with_capture(&mut instrument, &mut FakeInput(vec![
                event("keyboard", 0x5D, KeyPressState::Down),
                event("keyboard", shift, KeyPressState::Down),
                event("keyboard", 0x46, KeyPressState::Down),
                event("keyboard", 0x46, KeyPressState::Down),
                event("keyboard", 0x46, KeyPressState::Up),
                event("keyboard", shift, KeyPressState::Up),
                event("keyboard", 0x5D, KeyPressState::Up),
            ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
            assert!(std::mem::take(&mut capture.toggle_fullscreen));
            assert!(!capture.toggle_decorations && !capture.background);
            assert!(instrument.keyboard_display().transparency_enabled);
            assert!(capture.blocked.is_empty());
        }
    }

    #[test]
    fn menu_window_shortcuts_follow_originating_keyboard_and_french_legends() {
        for keyboard in ["keyboard", "remote"] {
            let mut instrument = sounding_touchpad_mode(Arc::default(), BowModeView::Off);
            instrument.release_keyboard_input();
            instrument.set_secondary_device("remote".into());
            let mut display = instrument.keyboard_display();
            display.legends = computharp_core::view_model::KeyboardLegends::French;
            instrument.set_keyboard_display(display);
            let mut capture = KeyboardCapture::default();
            let mut repeat = ConsoleRepeat::default();
            for code in [0x5A, 0x46, 0x54, 0x42] {
                process_input_with_capture(&mut instrument, &mut FakeInput(vec![
                    event(keyboard, 0x5D, KeyPressState::Down),
                    event(keyboard, code, KeyPressState::Down),
                    event(keyboard, code, KeyPressState::Down),
                    event(keyboard, 0x5D, KeyPressState::Up),
                    event(keyboard, code, KeyPressState::Up),
                ]), &mut repeat, Duration::ZERO, Some((&mut capture, true)));
                assert!(capture.blocked.is_empty());
                assert!(instrument.notes_on.is_empty());
                assert!(instrument.drone_notes.is_empty());
            }
            assert!(capture.toggle_decorations && capture.toggle_fullscreen && capture.background);
            assert!(!instrument.keyboard_display().transparency_enabled);
        }
    }

    #[test]
    fn losing_focus_stops_keyboard_notes_and_clears_modifiers_unless_capture_is_enabled() {
        for background in [false, true] {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let mut app = test_app(sounding_touchpad_mode(messages.clone(), BowModeView::Off));
            app.focused = true;
            app.keyboard_capture.background = background;
            messages.lock().unwrap().clear();
            let _ = update(&mut app, Message::Focused(false));
            let instrument = app.instrument.as_ref().unwrap();
            assert_eq!(instrument.notes_on.is_empty(), !background);
            assert_eq!(instrument.primary_keyboard.note_keys.iter().flatten()
                .find(|key| key.key_code == 0x5A).unwrap().key_press_state,
                if background { KeyPressState::Down } else { KeyPressState::Up });
            assert_eq!(*messages.lock().unwrap(), if background { vec![] } else { vec![(60, 0)] });
        }
    }

    #[test]
    fn window_resize_scales_the_entire_interface_without_compounding() {
        let mut app = test_app(sounding_touchpad(Arc::default()));
        for (width, height) in [(1500.0, 1100.0), (750.0, 550.0), (1800.0, 800.0), (1500.0, 1100.0)] {
            let size = iced::Size::new(width as f32, height as f32);
            let _ = update(&mut app, Message::WindowResized(size));
            assert!((app.ui_scale - fit_scale(width, height)).abs() < 0.000001);
            let _ = update(&mut app, Message::WindowResized(size));
            assert!((app.ui_scale - fit_scale(width, height)).abs() < 0.000001);
        }
        let previous = app.ui_scale;
        let _ = update(&mut app, Message::WindowResized(iced::Size::new(0.0, 0.0)));
        assert_eq!(app.ui_scale, previous);
    }

    #[test]
    fn window_state_survives_restart_without_overwriting_normal_size() {
        let directory = std::env::temp_dir().join(format!("computharp-window-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("settings.conf");
        let mut app = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Off));
        app.restore_settings(path.clone());
        let id = iced::window::Id::unique();
        let snapshot = |app: &mut ComputharpApp, size, maximized, minimized| {
            let revision = app.window_mode_revision;
            let _ = update(app, Message::WindowSnapshot {
                id, size, maximized, minimized, mode: iced::window::Mode::Windowed, revision, closing: false,
            });
        };
        snapshot(&mut app, iced::Size::new(1000.0, 600.0), false, Some(false));
        assert_eq!((app.window.width, app.window.height), (1000, 600));
        snapshot(&mut app, iced::Size::new(1920.0, 1080.0), true, Some(false));
        assert!(app.window.maximized);
        assert_eq!((app.window.width, app.window.height), (1000, 600));
        let _ = update(&mut app, Message::ToggleFullscreen(Some(id)));
        assert!(app.window.fullscreen);
        let _ = update(&mut app, Message::WindowSnapshot {
            id, size: iced::Size::new(1920.0, 1080.0), maximized: false, minimized: Some(false),
            mode: iced::window::Mode::Windowed, revision: 0, closing: false,
        });
        assert!(app.window.fullscreen);
        let revision = app.window_mode_revision;
        let _ = update(&mut app, Message::WindowSnapshot {
            id, size: iced::Size::new(1920.0, 1080.0), maximized: false, minimized: Some(false),
            mode: iced::window::Mode::Fullscreen, revision, closing: false,
        });
        assert!(app.window.maximized && app.window.fullscreen);
        assert_eq!((app.window.width, app.window.height), (1000, 600));
        assert!(settings::load(&path).unwrap().unwrap().window.fullscreen);
        {
            let mut reopened = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Off));
            reopened.restore_settings(path.clone());
            assert!(reopened.window.fullscreen && reopened.window.maximized);
            assert_eq!((reopened.window.width, reopened.window.height), (1000, 600));
        }
        let _ = update(&mut app, Message::ToggleFullscreen(Some(id)));
        assert!(!app.window.fullscreen);
        snapshot(&mut app, iced::Size::new(1920.0, 1080.0), true, Some(false));
        assert!(app.window.maximized);
        assert_eq!((app.window.width, app.window.height), (1000, 600));
        snapshot(&mut app, iced::Size::new(0.0, 0.0), false, Some(true));
        assert!(app.window.minimized && app.window.maximized);
        let _ = update(&mut app, Message::ToggleWindowDecorations(Some(id)));
        assert!(!app.window.decorations);
        let saved = settings::load(&path).unwrap().unwrap().window;
        assert_eq!(saved, app.window);
        let mut reopened = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Off));
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.window, saved);
        reopened.window_ready = false;
        let _ = update(&mut reopened, Message::Focused(true));
        assert!(reopened.window.minimized, "Startup focus must not undo the restored minimized state");
        reopened.window_ready = true;
        let _ = update(&mut reopened, Message::Focused(true));
        assert!(!reopened.window.minimized);
        snapshot(&mut reopened, iced::Size::new(900.0, 500.0), false, None);
        assert_eq!((reopened.window.width, reopened.window.height), (900, 500));
        assert!(!reopened.window.maximized);
        assert_eq!(settings::load(&path).unwrap().unwrap().window, reopened.window);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn releasing_touchpad_for_terminal_preserves_multitouch_levels() {
        let mut app = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Pad));
        app.focused = true;
        app.touchpad_attempted = true;
        let instrument = app.instrument.as_mut().unwrap();
        instrument.set_multitouch_guard(0).unwrap();
        for (contacts, at) in [
            (vec![(0.0, 0.0), (0.3, 0.4)], 0),
            (vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)], 1),
        ] {
            instrument.process_touchpad(computharp_core::input::TouchpadFrame {
                position: Some((0.0, 0.0)), contacts, contact_ids: Vec::new(), at: Duration::from_millis(at),
            }).unwrap();
        }
        instrument.process_touchpad(computharp_core::input::TouchpadFrame {
            position: None, contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::from_millis(2),
        }).unwrap();
        instrument.set_console_active(true);
        app.sync_touchpad();
        let instrument = app.instrument.as_ref().unwrap();
        assert_eq!((instrument.multitouch_distance(), instrument.multitouch_area()), (Some(64), Some(64)));
    }

    fn sounding_touchpad(messages: Arc<Mutex<Vec<(u8, u8)>>>) -> Instrument {
        sounding_touchpad_mode(messages, BowModeView::Bow)
    }

    fn sounding_touchpad_mode(messages: Arc<Mutex<Vec<(u8, u8)>>>, mode: BowModeView) -> Instrument {
        let mut instrument = Instrument::new(Box::new(OutputGuard::new(Box::new(FakeMidi {
            messages, switches: Arc::default(),
        }))));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(mode);
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        instrument.process_touchpad(computharp_core::input::TouchpadFrame {
            position: Some((0.2, 0.5)), contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::ZERO,
        }).unwrap();
        instrument
    }

    #[test]
    fn smoothing_control_updates_live_without_stopping_touch() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut app = test_app(sounding_touchpad(messages.clone()));
        app.focused = true;
        app.touchpad_attempted = true;
        let _ = update(&mut app, Message::Gui(GuiMessage::TouchpadSmoothingChanged(500)));
        assert_eq!(app.touchpad_controls.smoothing_ms, 500);
        assert_eq!(*messages.lock().unwrap(), vec![(60, 64)]);
        let instrument = app.instrument.as_mut().unwrap();
        instrument.process_touchpad(computharp_core::input::TouchpadFrame {
            position: Some((0.201, 0.5)), contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::from_millis(20),
        }).unwrap();
        instrument.process_touchpad(computharp_core::input::TouchpadFrame {
            position: Some((0.211, 0.5)), contacts: Vec::new(), contact_ids: Vec::new(), at: Duration::from_millis(40),
        }).unwrap();
        instrument.tick_pfp(Duration::from_millis(40));
        assert!((8..=10).contains(&instrument.pressure));
    }

    #[test]
    fn slider_changes_persist_and_restore_to_controls_and_instrument() {
        let directory = std::env::temp_dir().join(format!("computharp-app-settings-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let make_app = || test_app(sounding_touchpad(Arc::default()));
        let mut app = make_app();
        app.restore_settings(path.clone());
        app.pause_touchpad();
        let _ = update(&mut app, Message::Gui(GuiMessage::TouchpadSensitivityChanged(2.5)));
        let _ = update(&mut app, Message::Gui(GuiMessage::TouchpadSmoothingChanged(300)));
        let _ = update(&mut app, Message::Gui(GuiMessage::TouchpadBorderDeadzoneChanged(10)));
        let _ = update(&mut app, Message::Gui(GuiMessage::ExpressionRateChanged(20)));
        assert!(app.touchpad_controls.settings_error.is_none());
        drop(app);
        let mut reopened = make_app();
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.touchpad_controls.sensitivity, 2.5);
        assert_eq!(reopened.touchpad_controls.smoothing_ms, 300);
        assert_eq!(reopened.touchpad_controls.border_deadzone_percent, 10);
        assert_eq!(reopened.touchpad_controls.expression_hz, 20);
        assert_eq!(reopened.instrument.as_ref().unwrap().touchpad_settings(),
            computharp_core::pfp::TouchpadSettings { sensitivity: 2.5, smoothing_ms: 300, border_deadzone_percent: 10, ..Default::default() });
        let saved = std::fs::read(&path).unwrap();
        let _ = update(&mut reopened, Message::Gui(GuiMessage::TouchpadBorderDeadzoneChanged(26)));
        assert!(reopened.touchpad_controls.settings_error.is_some());
        assert_eq!(reopened.touchpad_controls.border_deadzone_percent, 10);
        assert_eq!(reopened.instrument.as_ref().unwrap().touchpad_settings().border_deadzone_percent, 10);
        assert_eq!(std::fs::read(&path).unwrap(), saved, "Invalid amounts must not overwrite settings");
        let _ = update(&mut reopened, Message::Gui(GuiMessage::ModeSelected(BowModeView::Pad)));
        let saved = std::fs::read(&path).unwrap();
        for message in [GuiMessage::TouchpadSensitivityChanged(f32::NAN), GuiMessage::TouchpadSmoothingChanged(0)] {
            let _ = update(&mut reopened, Message::Gui(message));
            assert!(reopened.touchpad_controls.settings_error.as_deref().unwrap().contains("Surface"));
            assert_eq!(std::fs::read(&path).unwrap(), saved);
        }
        let _ = update(&mut reopened, Message::Gui(GuiMessage::TouchpadSensitivityChanged(1.5)));
        let _ = update(&mut reopened, Message::Gui(GuiMessage::TouchpadSmoothingChanged(200)));
        let mut touchpad = make_app();
        touchpad.restore_settings(path.clone());
        assert_eq!(touchpad.instrument.as_ref().unwrap().touchpad_settings(),
            computharp_core::pfp::TouchpadSettings { sensitivity: 1.5, smoothing_ms: 200, border_deadzone_percent: 10, ..Default::default() });
        reopened.settings_path = Some(directory.clone());
        reopened.save_settings();
        assert!(reopened.touchpad_controls.settings_error.is_some(), "Save failures must be visible");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn legacy_guitar_voicing_is_migrated_to_row_monophony() {
        use computharp_core::view_model::GuitarVoicing;

        let directory = std::env::temp_dir().join(format!("computharp-guitar-voicing-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let make_app = || test_app(sounding_touchpad(Arc::default()));
        for voicing in [GuitarVoicing::FullPolyphony, GuitarVoicing::RowMonophony] {
            let mut app = make_app();
            app.restore_settings(path.clone());
            let _ = update(&mut app, Message::Gui(GuiMessage::GuitarVoicingSelected(voicing)));
            assert!(app.touchpad_controls.settings_error.is_none());
            assert_eq!(settings::load(&path).unwrap().unwrap().guitar_voicing, GuitarVoicing::RowMonophony);
            drop(app);

            let mut reopened = make_app();
            reopened.restore_settings(path.clone());
            for mode in [Mode::Guitar] {
                let _ = update(&mut reopened, Message::Gui(GuiMessage::ModeSelected(mode)));
                assert_eq!(reopened.instrument.as_ref().unwrap().view_model().guitar_voicing, GuitarVoicing::RowMonophony);
            }
        }
        let mut app = make_app();
        app.settings_path = Some(directory.clone());
        let _ = update(&mut app, Message::Gui(GuiMessage::GuitarVoicingSelected(GuitarVoicing::FullPolyphony)));
        assert!(app.touchpad_controls.settings_error.is_some(), "Save failures must be visible");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn applied_and_learned_mappings_survive_restart_and_reset_only_the_current_mode() {
        let directory = std::env::temp_dir().join(format!("computharp-mappings-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let messages = Arc::new(Mutex::new(Vec::new()));
        let make_app = || test_app(Instrument::new(Box::new(OutputGuard::new(Box::new(FakeMidi {
            messages: messages.clone(), switches: Arc::default(),
        })))));
        let mut app = make_app();
        app.restore_settings(path.clone());
        for (mode, channel, x, y) in [
            (Mode::Bow, "2", "20", "21"),
            (Mode::Guitar, "4", "70", "71"),
        ] {
            let _ = update(&mut app, Message::Gui(GuiMessage::ModeSelected(mode)));
            app.pfp.channel = channel.into();
            app.pfp.x_cc = x.into();
            app.pfp.y_cc = y.into();
            let _ = update(&mut app, Message::Gui(GuiMessage::ApplyMapping));
        }
        let _ = update(&mut app, Message::Gui(GuiMessage::ModeSelected(Mode::Pad)));
        for (target, cc) in [(LearnTarget::X, 30), (LearnTarget::Y, 31)] {
            let _ = update(&mut app, Message::Gui(GuiMessage::LearnStart(target)));
            assert!(app.learn_message(&[0xB2, cc, 96]));
        }
        assert!(app.touchpad_controls.settings_error.is_none());
        drop(app);

        let mut reopened = make_app();
        reopened.restore_settings(path.clone());
        for (mode, expected) in [
            (Mode::Bow, (2, 20, 21)),
            (Mode::Guitar, (4, 70, 71)),
            (Mode::Pad, (3, 30, 31)),
        ] {
            let _ = update(&mut reopened, Message::Gui(GuiMessage::ModeSelected(mode)));
            let config = reopened.instrument.as_ref().unwrap().view_model().pfp_input.config;
            assert_eq!((config.channel, config.x_cc, config.y_cc), expected);
            assert_eq!((reopened.pfp.channel.clone(), reopened.pfp.x_cc.clone(), reopened.pfp.y_cc.clone()),
                (expected.0.to_string(), expected.1.to_string(), expected.2.to_string()));
        }
        let saved = std::fs::read(&path).unwrap();
        reopened.pfp.x_cc = "31".into();
        let _ = update(&mut reopened, Message::Gui(GuiMessage::ApplyMapping));
        assert!(reopened.pfp.error.is_some());
        let _ = update(&mut reopened, Message::Gui(GuiMessage::LearnStart(LearnTarget::X)));
        assert!(!reopened.learn_message(&[0xB2, 128, 96]));
        assert!(reopened.learn_message(&[0xB2, 31, 96]));
        assert!(reopened.pfp.error.is_some());
        assert_eq!(std::fs::read(&path).unwrap(), saved, "Rejected mappings must not be saved");

        let instrument = reopened.instrument.as_mut().unwrap();
        instrument.set_primary_device("keyboard".into());
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        instrument.process_pfp_midi(&[0x92, 36, 100], Duration::ZERO);
        instrument.process_pfp_midi(&[0xB2, 31, 80], Duration::from_millis(1));
        assert!(!instrument.notes_on.is_empty());
        reopened.pfp.channel = "invalid".into();
        let _ = update(&mut reopened, Message::Gui(GuiMessage::LearnStart(LearnTarget::Y)));
        let _ = update(&mut reopened, Message::Gui(GuiMessage::ResetMapping));
        assert!(reopened.pfp.learning.is_none());
        assert!(reopened.pfp.error.is_none());
        assert_eq!((reopened.pfp.channel.as_str(), reopened.pfp.x_cc.as_str(), reopened.pfp.y_cc.as_str()),
            ("1", "40", "41"));
        assert!(reopened.instrument.as_ref().unwrap().notes_on.is_empty());
        assert_eq!(*messages.lock().unwrap(), [(60, 80), (60, 0)]);
        drop(reopened);

        let mut reopened = make_app();
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.pfp_mappings.map(|c| (c.channel, c.x_cc, c.y_cc)),
            [(2, 20, 21), (1, 40, 41), (4, 70, 71), (1, 40, 41)]);
        let _ = update(&mut reopened, Message::Gui(GuiMessage::ModeSelected(Mode::Pad)));
        let config = reopened.instrument.as_ref().unwrap().view_model().pfp_input.config;
        assert_eq!((config.channel, config.x_cc, config.y_cc), (1, 40, 41));
        reopened.settings_path = Some(directory.clone());
        let _ = update(&mut reopened, Message::Gui(GuiMessage::ResetMapping));
        assert!(reopened.touchpad_controls.settings_error.is_some(), "Reset save failures must be visible");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn legacy_output_destinations_are_restored_per_mode() {
        use computharp_core::midi::{OutputDestination as Destination, OutputMapping};

        let directory = std::env::temp_dir().join(format!("computharp-output-mappings-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let make_app = || test_app(Instrument::new(Box::new(OutputGuard::new(Box::new(FakeMidi {
            messages: Arc::default(), switches: Arc::default(),
        })))));
        let mut app = make_app();
        app.restore_settings(path.clone());
        let expected = [
            OutputMapping { expression: Destination::PitchBend, modulation: Destination::ChannelPressure, ..Default::default() },
            OutputMapping { expression: Destination::Cc(74), modulation: Destination::Disabled, ..Default::default() },
            OutputMapping { expression: Destination::ChannelPressure, modulation: Destination::PitchBend, ..Default::default() },
            OutputMapping { expression: Destination::PitchBend, modulation: Destination::Disabled,
                multitouch_distance: Destination::Cc(74), multitouch_area: Destination::Cc(7), ..Default::default() },
            OutputMapping { expression: Destination::Disabled, modulation: Destination::ChannelPressure,
                multitouch_distance: Destination::PitchBend, multitouch_area: Destination::Cc(74), ..Default::default() },
            OutputMapping::default(),
            OutputMapping::default(), OutputMapping::default(),
        ];
        for ((mode, source), mapping) in Mode::MAPPING_SLOTS.into_iter().zip(expected) {
            let _ = update(&mut app, Message::Gui(GuiMessage::ModeSelected(mode)));
            app.instrument.as_mut().unwrap().set_output_source(source);
            app.instrument.as_mut().unwrap().configure_output_mapping(mode, mapping).unwrap();
        }
        app.save_settings();
        let _ = update(&mut app, Message::Gui(GuiMessage::ExpressionRateChanged(20)));
        drop(app);

        let mut reopened = make_app();
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.instrument.as_ref().unwrap().output_mappings(), expected);
        for ((mode, source), mapping) in Mode::MAPPING_SLOTS.into_iter().zip(expected) {
            let _ = update(&mut reopened, Message::Gui(GuiMessage::ModeSelected(mode)));
            reopened.instrument.as_mut().unwrap().set_output_source(source);
            assert_eq!(reopened.instrument.as_ref().unwrap().source_output_mapping(mode, source), mapping);
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn losing_focus_cancels_touch_and_unfocused_polling_does_not_capture() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut app = test_app(sounding_touchpad(messages.clone()));
        app.focused = true;
        // Model an already attempted capture without accessing physical devices.
        app.touchpad_attempted = true;
        app.touchpad_controls.position = Some((0.2, 0.5));
        app.touchpad_controls.contacts = vec![(0.2, 0.5), (0.7, 0.8)];
        let _ = update(&mut app, Message::Focused(false));
        assert_eq!(*messages.lock().unwrap(), vec![(60, 64), (60, 0)]);
        assert!(!app.touchpad_attempted);
        assert!(app.touchpad_controls.position.is_none());
        assert!(app.touchpad_controls.contacts.is_empty());
        assert!(app.instrument.as_ref().unwrap().notes_on.is_empty());
        let _ = update(&mut app, Message::PollInput);
        assert!(!app.touchpad_attempted);
        assert!(app.touchpad_controls.status.contains("unfocused"));
        #[cfg(target_os = "linux")]
        assert!(app.touchpad.is_none());
    }

    #[test]
    fn escape_toggles_the_terminal_once_per_press_and_releases_touchpad_capture() {
        for (mode, raw) in BowModeView::ALL.into_iter().filter(|mode| mode.is_touch_gated())
            .flat_map(|mode| [(mode, false), (mode, true)])
        {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let instrument = sounding_touchpad_mode(messages.clone(), mode);
            let mut app = test_app(instrument);
            app.focused = true;
            app.touchpad_attempted = true;
            if raw {
                let mut input = FakeInput(vec![event("unassigned", 0x1B, KeyPressState::Down)]);
                process_input(app.instrument.as_mut().unwrap(), &mut input);
                assert!(!app.instrument.as_ref().unwrap().console_active(), "Raw Esc must not toggle");
            }
            let _ = update(&mut app, Message::EscapePressed);
            let instrument = app.instrument.as_ref().unwrap();
            assert!(instrument.console_active());
            assert_eq!(instrument.bow_mode, mode);
            assert!(instrument.notes_on.is_empty());
            assert_eq!(*messages.lock().unwrap(),
                vec![(60, if mode == BowModeView::PadHold { 127 } else { 64 }), (60, 0)]);
            assert!(!app.touchpad_attempted, "Terminal mode must release the capture");
            assert!(!app.touchpad_controls.paused, "Terminal is not a manual pause");
            assert!(app.touchpad_controls.status.contains("Terminal"));
            for _ in 0..3 {
                let _ = update(&mut app, Message::EscapePressed);
                assert!(app.instrument.as_ref().unwrap().console_active(), "Auto-repeat must not toggle");
            }
            let _ = update(&mut app, Message::PollInput);
            let _ = update(&mut app, Message::Focused(false));
            let _ = update(&mut app, Message::Focused(true));
            assert!(app.instrument.as_ref().unwrap().console_active());
            assert!(!app.touchpad_attempted);
            let _ = update(&mut app, Message::EscapeReleased);
            // Toggle off without syncing, so the test does not grab a physical touchpad.
            app.escape_pressed();
            assert!(!app.instrument.as_ref().unwrap().console_active());
            let mut input = FakeInput(vec![event("unassigned", 0x1B, KeyPressState::Down)]);
            process_input(app.instrument.as_mut().unwrap(), &mut input);
            assert!(!app.instrument.as_ref().unwrap().console_active(), "Raw duplicate must not re-open it");
        }
    }

    #[test]
    fn escape_requires_focus_and_toggles_in_every_play_mode_keeping_manual_pause() {
        let mut app = test_app(sounding_touchpad(Arc::default()));
        let _ = update(&mut app, Message::EscapePressed);
        assert!(!app.instrument.as_ref().unwrap().console_active(), "Unfocused Esc is ignored");
        assert!(!app.escape_down);
        app.escape_down = true;
        let _ = update(&mut app, Message::Focused(false));
        assert!(!app.escape_down, "Focus loss must clear a missed key release");
        app.pause_touchpad();
        let _ = update(&mut app, Message::Gui(GuiMessage::ModeSelected(Mode::Guitar)));
        let _ = update(&mut app, Message::Focused(true));
        let _ = update(&mut app, Message::EscapePressed);
        let instrument = app.instrument.as_ref().unwrap();
        assert_eq!(instrument.bow_mode, Mode::Guitar);
        assert!(instrument.console_active(), "Esc opens the terminal outside touchpad modes too");
        assert!(!app.touchpad_attempted);
    }

    #[test]
    fn selecting_a_touchpad_mode_in_the_terminal_does_not_capture_until_it_closes() {
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.focused = true;
        app.instrument.as_mut().unwrap().set_bow_mode(BowModeView::Off);
        app.instrument.as_mut().unwrap().set_console_active(true);
        app.instrument.as_mut().unwrap().set_bow_mode(BowModeView::Bow);
        let _ = update(&mut app, Message::PollInput);
        assert!(!app.touchpad_attempted);
        assert!(app.touchpad_controls.status.contains("Terminal"));
        #[cfg(target_os = "linux")]
        assert!(app.touchpad.is_none());
    }

    #[test]
    fn terminal_midi_out_guard_rate_is_adjustable_and_persisted() {
        let directory = std::env::temp_dir().join(format!("computharp-terminal-out-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Pad));
        app.restore_settings(path.clone());
        let press = |app: &mut ComputharpApp, code: u16| {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
            instrument.process_key_event("keyboard", code, KeyPressState::Up);
        };
        let (right, minus, up_digit, plus) = (0x27, 0x6D, 0x60, 0x6B);
        let digit = |n: u16| up_digit + n;
        let view = |app: &ComputharpApp| app.instrument.as_ref().unwrap().view_model().console;

        app.instrument.as_mut().unwrap().set_console_active(true);
        press(&mut app, digit(4));
        assert_eq!(view(&app).breadcrumb, "computharp > midi out");
        assert_eq!(view(&app).entries[0].label, "Guard");
        assert_eq!(view(&app).entries[1].label, "Surface mapping cards");

        // Guard steps by 5, jumps by 10, clamps and only reports real changes.
        press(&mut app, right);
        press(&mut app, plus);
        press(&mut app, minus);
        assert_eq!(app.instrument.as_ref().unwrap().expression_rate(), 35);
        app.apply_console_events();
        assert_eq!(app.touchpad_controls.expression_hz, 35);
        assert_eq!(settings::load(&path).unwrap().unwrap().expression_hz, 35);
        for _ in 0..10 {
            press(&mut app, plus);
        }
        assert_eq!(app.instrument.as_ref().unwrap().expression_rate(), 100);
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("100 msg/s"));
        app.instrument.as_mut().unwrap().take_console_events();
        press(&mut app, plus);
        assert!(app.instrument.as_mut().unwrap().take_console_events().is_empty());

        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn terminal_surface_and_sound_menus_edit_clamp_mirror_controls_and_persist() {
        use computharp_core::view_model::GuitarVoicing;

        let directory = std::env::temp_dir().join(format!("computharp-terminal-surface-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Guitar));
        app.restore_settings(path.clone());
        let press = |app: &mut ComputharpApp, code: u16| {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
            instrument.process_key_event("keyboard", code, KeyPressState::Up);
        };
        let (right, plus, minus, enter) = (0x27, 0x6B, 0x6D, computharp_core::input::NUMPAD_ENTER);
        let (down, back) = (0x28, 0x08);
        let view = |app: &ComputharpApp| app.instrument.as_ref().unwrap().view_model().console;

        app.instrument.as_mut().unwrap().set_console_active(true);
        press(&mut app, 0x63);
        assert_eq!(view(&app).breadcrumb, "computharp > surface");
        press(&mut app, right);
        press(&mut app, plus);
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("1.6x"));
        press(&mut app, down);
        press(&mut app, right);
        press(&mut app, minus);
        assert_eq!(view(&app).entries[1].value.as_deref(), Some("40 ms"));
        press(&mut app, down);
        press(&mut app, minus);
        assert_eq!(view(&app).entries[2].value.as_deref(), Some("0% per edge"));
        press(&mut app, minus);
        let _ = app.instrument.as_mut().unwrap().take_console_events();
        press(&mut app, minus);
        assert!(app.instrument.as_mut().unwrap().take_console_events().is_empty(), "No change, no event");
        for _ in 0..8 {
            press(&mut app, plus);
        }
        assert_eq!(view(&app).entries[2].value.as_deref(), Some("25% per edge"));
        press(&mut app, 0x65);
        press(&mut app, 0x64);
        press(&mut app, 0x66);
        press(&mut app, 0x67);
        press(&mut app, plus);
        assert_eq!(view(&app).entries[6].value.as_deref(), Some("200 ms"));
        press(&mut app, 0x60);
        assert_eq!(view(&app).entries[9].value.as_deref(), Some("on"));
        app.apply_console_events();
        assert_eq!(app.touchpad_controls.sensitivity, 1.6);
        assert_eq!(app.touchpad_controls.smoothing_ms, 40);
        assert_eq!(app.touchpad_controls.border_deadzone_percent, 25);
        press(&mut app, back);
        assert_eq!(view(&app).breadcrumb, "computharp");

        press(&mut app, 0x62);
        assert_eq!(view(&app).breadcrumb, "computharp > sound");
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("on"));
        press(&mut app, enter);
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("off"));
        app.apply_console_events();
        assert!(!app.pfp.vibrato);

        let saved = settings::load(&path).unwrap().unwrap();
        assert!(saved.surface_sources_swapped);
        assert_eq!(saved.guitar_voicing, GuitarVoicing::RowMonophony);
        assert_eq!(saved.axis_inversions, [
            computharp_core::pfp::AxisInversion { invert_x: true, invert_y: false },
            computharp_core::pfp::AxisInversion { invert_x: false, invert_y: true },
        ]);
        assert_eq!(saved.touchpad, computharp_core::pfp::TouchpadSettings {
            sensitivity: 1.6, smoothing_ms: 40, border_deadzone_percent: 25,
            multitouch_guard_ms: 200,
        });
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn terminal_midi_in_selects_ports_edits_validates_applies_and_toggles_learn() {
        use computharp_core::console::ConsoleEvent;
        use computharp_core::pfp::PfpConfig;

        let directory = std::env::temp_dir().join(format!("computharp-terminal-in-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Pad));
        app.restore_settings(path.clone());
        app.pfp.ports = vec![MidiInputSelection::Port("Alpha".into()), MidiInputSelection::Port("Beta".into())];
        app.instrument.as_mut().unwrap().set_console_active(true);
        app.sync_console_ports();
        let press = |app: &mut ComputharpApp, code: u16| {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
            instrument.process_key_event("keyboard", code, KeyPressState::Up);
        };
        let (minus, right, enter) = (0x6D, 0x27, computharp_core::input::NUMPAD_ENTER);
        let digit = |n: u16| 0x60 + n;
        let view = |app: &ComputharpApp| app.instrument.as_ref().unwrap().view_model().console;

        press(&mut app, digit(5));
        assert_eq!(view(&app).breadcrumb, "computharp > pmp input");
        assert_eq!(view(&app).entries.len(), 9);
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("Disconnected"));
        press(&mut app, right);
        press(&mut app, right);
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("Beta *"));
        press(&mut app, enter);
        assert_eq!(app.instrument.as_mut().unwrap().take_console_events(), [ConsoleEvent::InputRequested(Some(1))]);
        press(&mut app, minus);
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("Beta *"), "Minus wraps to the last port");

        // X and Y must differ; edits stay pending until a valid apply.
        for _ in 0..3 {
            press(&mut app, 0x28);
        }
        press(&mut app, right);
        press(&mut app, right);
        press(&mut app, right);
        press(&mut app, 0x28);
        press(&mut app, right);
        assert_eq!(view(&app).entries[1 + 2].value.as_deref(), Some("4 *"));
        assert_eq!(view(&app).entries[4].value.as_deref(), Some("41 *"));
        press(&mut app, enter);
        assert!(view(&app).message.is_some_and(|message| message.contains("distinct")));
        assert!(app.instrument.as_mut().unwrap().take_console_events().is_empty());
        press(&mut app, 0x28);
        press(&mut app, right);
        assert_eq!(view(&app).entries[5].value.as_deref(), Some("42 *"));
        press(&mut app, digit(7));
        app.apply_console_events();
        assert_eq!(app.pfp_mappings[1], PfpConfig { channel: 4, x_cc: 41, y_cc: 42, ..PfpConfig::default() });
        assert_eq!(app.instrument.as_ref().unwrap().view_model().pfp_input.config, app.pfp_mappings[1]);
        assert_eq!(view(&app).entries[3].value.as_deref(), Some("4"));
        assert_eq!(settings::load(&path).unwrap().unwrap().pfp_mappings[1], app.pfp_mappings[1]);

        // Reset affects only the current mode; Learn toggles on repeat.
        press(&mut app, digit(8));
        app.apply_console_events();
        assert_eq!(app.pfp_mappings[1], PfpConfig::default());
        press(&mut app, digit(9));
        assert_eq!(view(&app).breadcrumb, "computharp > pmp input > multitouch");
        press(&mut app, digit(4));
        app.apply_console_events();
        assert_eq!(app.pfp.learning, Some(LearnTarget::X));
        press(&mut app, enter);
        app.apply_console_events();
        assert_eq!(app.pfp.learning, None);
        press(&mut app, 0x28);
        press(&mut app, enter);
        app.apply_console_events();
        assert_eq!(app.pfp.learning, Some(LearnTarget::Y));
        press(&mut app, enter);
        app.apply_console_events();
        press(&mut app, digit(1));
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("0 *"));
        press(&mut app, digit(9));
        app.apply_console_events();
        assert_eq!(app.pfp_mappings[1].fingers_cc, Some(0));
        press(&mut app, digit(7));
        app.apply_console_events();
        assert_eq!(app.pfp.learning, Some(LearnTarget::Distance));
        assert!(app.learn_message(&[0xB0, 51, 10]));
        assert_eq!(app.pfp_mappings[1].distance_cc, Some(51));
        assert_eq!(settings::load(&path).unwrap().unwrap().pfp_mappings[1], app.pfp_mappings[1]);

        // Non-PMP modes only offer port management and say why.
        app.instrument.as_mut().unwrap().set_bow_mode(BowModeView::Off);
        press(&mut app, 0x08);
        press(&mut app, 0x08);
        press(&mut app, digit(5));
        assert_eq!(view(&app).entries.len(), 3);
        assert!(view(&app).message.is_some_and(|message| message.contains("PMP")));
        press(&mut app, 0x28);
        press(&mut app, enter);
        assert_eq!(app.instrument.as_mut().unwrap().take_console_events(), [ConsoleEvent::RefreshInputs]);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn numpad_name_prompt_blocks_raw_menu_shortcuts_but_accepts_text_editing() {
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.focused = true;
        app.instrument.as_mut().unwrap().set_console_active(true);
        let press = |app: &mut ComputharpApp, code| {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
            instrument.process_key_event("keyboard", code, KeyPressState::Up);
        };
        for code in [0x68, 0x69, 0x64, 0x65] {
            press(&mut app, code);
        }
        for ch in "Record".chars() {
            let _ = update(&mut app, Message::ConsoleText(EditKey::Char(ch)));
        }
        let instrument = app.instrument.as_ref().unwrap();
        let before = instrument.view_model().console;
        let appearance = instrument.numpad_appearance();
        let keyboard = (instrument.primary_keyboard.transp, instrument.primary_keyboard.octave);
        assert_eq!(before.edit.as_ref().unwrap().1, "Record");
        for code in [0x08, 0x25, 0x26, 0x27, 0x28, 0x61, 0x6B, 0x6D] {
            press(&mut app, code);
            let instrument = app.instrument.as_ref().unwrap();
            assert_eq!(instrument.view_model().console, before, "raw key {code:#x} changed the menu");
            assert_eq!(instrument.numpad_appearance(), appearance);
            assert_eq!((instrument.primary_keyboard.transp, instrument.primary_keyboard.octave), keyboard);
        }
        let _ = update(&mut app, Message::ConsoleText(EditKey::Backspace));
        assert_eq!(app.instrument.as_ref().unwrap().view_model().console.edit.unwrap().1, "Recor");
        press(&mut app, 0x25);
        let _ = update(&mut app, Message::ConsoleText(EditKey::Left));
        assert_eq!(app.instrument.as_ref().unwrap().view_model().console.edit_cursor, Some(4));
        let _ = update(&mut app, Message::ConsoleText(EditKey::Char('X')));
        press(&mut app, 0x27);
        let _ = update(&mut app, Message::ConsoleText(EditKey::Right));
        assert_eq!(app.instrument.as_ref().unwrap().view_model().console.edit.unwrap().1, "RecoXr");
        let _ = update(&mut app, Message::ConsoleText(EditKey::Backspace));
        let _ = update(&mut app, Message::ConsoleText(EditKey::Enter));
        assert_eq!(app.instrument.as_ref().unwrap().numpad_appearance()[0][1].name, "RecoX");

        press(&mut app, 0x65);
        assert!(app.instrument.as_ref().unwrap().console_editing());
        app.escape_pressed();
        assert!(!app.instrument.as_ref().unwrap().console_editing());
        assert!(app.instrument.as_ref().unwrap().console_active());
        let before = app.instrument.as_ref().unwrap().view_model().console;
        press(&mut app, 0x28);
        assert_ne!(app.instrument.as_ref().unwrap().view_model().console.cursor, before.cursor);
    }

    #[test]
    fn terminal_mappings_save_load_duplicate_rename_and_delete_with_text_prompts() {
        let directory = std::env::temp_dir().join(format!("computharp-terminal-maps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut app = test_app(sounding_touchpad_mode(messages.clone(), BowModeView::Pad));
        app.restore_settings(path.clone());
        app.focused = true;
        app.touchpad_attempted = true;
        let press = |app: &mut ComputharpApp, code: u16| {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
            instrument.process_key_event("keyboard", code, KeyPressState::Up);
            app.apply_console_events();
        };
        let type_text = |app: &mut ComputharpApp, text: &str| {
            for c in text.chars() {
                app.instrument.as_mut().unwrap().console_edit_key(EditKey::Char(c));
            }
        };
        let (right, minus, down, enter) = (0x27, 0x6D, 0x28, computharp_core::input::NUMPAD_ENTER);
        let digit = |n: u16| 0x60 + n;
        let view = |app: &ComputharpApp| app.instrument.as_ref().unwrap().view_model().console;
        let saved = |name: &str| directory.join("mappings").join(format!("{name}.json"));

        app.instrument.as_mut().unwrap().set_console_active(true);
        press(&mut app, digit(7));
        assert_eq!(view(&app).breadcrumb, "computharp > configurations/presets");
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("(none saved)"));
        press(&mut app, digit(2));
        assert!(view(&app).message.is_some_and(|message| message.contains("No saved")));

        // Typing a name: raw keys are swallowed, only allowed characters are accepted.
        press(&mut app, digit(3));
        assert!(app.instrument.as_ref().unwrap().console_editing());
        assert_eq!(view(&app).edit, Some(("save as".into(), String::new())));
        type_text(&mut app, "Live/set!");
        press(&mut app, 0x5A);
        assert!(app.instrument.as_ref().unwrap().notes_on.is_empty(), "Raw keys must not play while typing");
        app.instrument.as_mut().unwrap().console_edit_key(EditKey::Backspace);
        assert_eq!(view(&app).edit.unwrap().1, "Livese");
        app.escape_pressed();
        assert!(app.instrument.as_ref().unwrap().console_active(), "Esc only cancels the prompt");
        assert!(!app.instrument.as_ref().unwrap().console_editing());
        assert!(!saved("Livese").exists());
        app.escape_down = false;
        press(&mut app, enter);
        app.instrument.as_mut().unwrap().console_edit_key(EditKey::Enter);
        assert!(view(&app).message.is_some_and(|message| message.contains("Type a name")));
        type_text(&mut app, "Live set");
        app.instrument.as_mut().unwrap().console_edit_key(EditKey::Enter);
        app.apply_console_events();
        assert!(saved("Live set").exists());
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("Live set"));
        assert_eq!(view(&app).message.as_deref(), Some("Saved 'Live set'"));

        // Change the setup, save a second preset, then load the first one back.
        app.instrument.as_mut().unwrap().set_touchpad_sensitivity(3.0).unwrap();
        app.touchpad_controls.sensitivity = 3.0;
        press(&mut app, digit(3));
        assert_eq!(view(&app).edit.unwrap().1, "Live set", "Save as starts from the selected name");
        for _ in 0.."Live set".len() {
            app.instrument.as_mut().unwrap().console_edit_key(EditKey::Backspace);
        }
        type_text(&mut app, "Wide");
        app.instrument.as_mut().unwrap().console_edit_key(EditKey::Enter);
        app.apply_console_events();
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("Wide"));
        press(&mut app, digit(1));
        press(&mut app, minus);
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("Live set"));
        press(&mut app, right);
        press(&mut app, right);
        assert_eq!(view(&app).entries[0].value.as_deref(), Some("Live set"), "Selection wraps");
        press(&mut app, digit(2));
        assert_eq!(view(&app).message.as_deref(), Some("Loaded 'Live set'"));
        assert_eq!(app.instrument.as_ref().unwrap().touchpad_settings().sensitivity, 1.0);
        assert_eq!(app.touchpad_controls.sensitivity, 1.0);
        assert_eq!(settings::load(&path).unwrap().unwrap().touchpad.sensitivity, 1.0, "Loading also updates the working file");

        // Duplicate and rename prompt with a starting value; clashes are reported.
        press(&mut app, digit(4));
        assert_eq!(view(&app).edit, Some(("duplicate as".into(), "Live set copy".into())));
        app.instrument.as_mut().unwrap().console_edit_key(EditKey::Enter);
        app.apply_console_events();
        assert_eq!(view(&app).message.as_deref(), Some("Created 'Live set copy'"));
        press(&mut app, digit(5));
        assert_eq!(view(&app).edit, Some(("rename to".into(), "Live set copy".into())));
        for _ in 0.."Live set copy".len() {
            app.instrument.as_mut().unwrap().console_edit_key(EditKey::Backspace);
        }
        type_text(&mut app, "Wide");
        app.instrument.as_mut().unwrap().console_edit_key(EditKey::Enter);
        app.apply_console_events();
        assert!(view(&app).message.is_some_and(|message| message.contains("already exists")));
        assert!(saved("Live set copy").exists());

        // Delete needs a second Enter, and any other key cancels the confirmation.
        press(&mut app, digit(6));
        assert!(view(&app).message.is_some_and(|message| message.contains("again")));
        press(&mut app, down);
        assert!(view(&app).message.is_none());
        press(&mut app, digit(6));
        press(&mut app, enter);
        assert_eq!(view(&app).message.as_deref(), Some("Deleted 'Live set copy'"));
        assert!(!saved("Live set copy").exists());

        // Import/export prompts accept full paths with separators and spaces.
        let external = directory.join("external files");
        std::fs::create_dir(&external).unwrap();
        let export_path = external.join("Live set backup.json");
        press(&mut app, digit(8));
        assert_eq!(view(&app).edit.as_ref().unwrap().0, "export path");
        type_text(&mut app, export_path.to_str().unwrap());
        app.instrument.as_mut().unwrap().console_edit_key(EditKey::Enter);
        app.apply_console_events();
        assert!(export_path.exists());
        assert_eq!(view(&app).message.as_deref(), Some(
            format!("Exported 'Live set' to {}", export_path.display()).as_str()
        ));

        let import_path = external.join("Imported mapping.json");
        let mut imported_settings = settings::load(&path).unwrap().unwrap();
        imported_settings.touchpad.sensitivity = 2.5;
        mappings::save(&external, "Imported", &imported_settings).unwrap();
        std::fs::rename(external.join("Imported.json"), &import_path).unwrap();
        press(&mut app, digit(7));
        press(&mut app, enter);
        assert_eq!(view(&app).edit.as_ref().unwrap().0, "import path");
        type_text(&mut app, import_path.to_str().unwrap());
        app.instrument.as_mut().unwrap().console_edit_key(EditKey::Enter);
        app.apply_console_events();
        assert!(saved("Imported").exists());
        assert_eq!(view(&app).message.as_deref(), Some("Imported 'Imported'"));
        assert_eq!(mappings::load(&directory.join("mappings"), "Imported").unwrap()
            .touchpad.sensitivity, 2.5);
        assert_eq!(app.instrument.as_ref().unwrap().touchpad_settings().sensitivity, 1.0,
            "Importing adds a preset without applying it");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn terminal_midi_out_without_a_touch_mode_offers_guard_and_cards() {
        let mut app = test_app(sounding_touchpad_mode(Arc::default(), BowModeView::Off));
        let instrument = app.instrument.as_mut().unwrap();
        instrument.set_console_active(true);
        for code in [0x64, computharp_core::input::NUMPAD_ENTER] {
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
        }
        let view = instrument.view_model().console;
        assert_eq!(view.entries.len(), 2);
        assert_eq!(view.entries[0].label, "Guard");
        assert_eq!(view.entries[1].label, "Surface mapping cards");
        assert!(view.message.is_some_and(|message| message.contains("Select")));
        instrument.process_key_event("keyboard", computharp_core::input::NUMPAD_ENTER, KeyPressState::Down);
        assert!(instrument.take_console_events().is_empty());
    }

    #[test]
    fn pause_button_keeps_mode_and_leaving_mode_clears_pause() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut app = test_app(sounding_touchpad(messages.clone()));
        let _ = update(&mut app, Message::Gui(GuiMessage::PauseTouchpad));
        assert!(app.touchpad_controls.paused);
        assert_eq!(app.instrument.as_ref().unwrap().bow_mode, BowModeView::Bow);
        assert_eq!(*messages.lock().unwrap(), vec![(60, 64), (60, 0)]);
        let _ = update(&mut app, Message::Gui(GuiMessage::ModeSelected(BowModeView::Off)));
        assert!(!app.touchpad_controls.paused);
        let _ = update(&mut app, Message::Gui(GuiMessage::ModeSelected(BowModeView::Bow)));
        assert!(!app.touchpad_controls.paused);
        assert!(app.instrument.as_ref().unwrap().notes_on.is_empty());
    }

    #[test]
    fn touchpad_failure_stops_notes_and_does_not_loop_capture_attempts() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut app = test_app(sounding_touchpad(messages.clone()));
        app.focused = true;
        app.touchpad_attempted = true;
        app.touchpad_error("Device disconnected".into());
        app.sync_touchpad();
        assert_eq!(app.touchpad_controls.status, "Device disconnected");
        assert!(app.touchpad_attempted);
        assert!(app.instrument.as_ref().unwrap().notes_on.is_empty());
        assert_eq!(*messages.lock().unwrap(), vec![(60, 64), (60, 0)]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires an ALSA sequencer"]
    fn virtual_input_is_exposed_and_mapping_changes_preserve_its_route() {
        use computharp_core::view_model::BowModeView;

        let known_ports = MidirPort::new().unwrap().get_interfaces();
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: messages.clone(),
            switches: Arc::default(),
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.set_bow_mode(BowModeView::Pad);
        instrument.process_key_event("keyboard", 0x5A, KeyPressState::Down);
        let mut app = test_app(instrument);
        app.connect_input(MidiInputSelection::Virtual);
        assert!(app.pfp.error.is_none(), "{:?}", app.pfp.error);
        let mut source = MidirPort::new().unwrap();
        let destination = source.get_interfaces().into_iter()
            .find(|name| name.contains("Computharp:PMP input") && !known_ports.contains(name))
            .expect("Computharp must expose a connectable MIDI destination");
        assert!(source.set_output_device_by_name(&destination));
        source.send_message(0x90, 36, 100);
        source.send_message(0xB0, 41, 80);
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.instrument.as_ref().unwrap().notes_on.is_empty() {
            assert!(Instant::now() < deadline, "Virtual MIDI onset was not delivered");
            let _ = update(&mut app, Message::PollInput);
            std::thread::sleep(Duration::from_millis(1));
        }
        app.refresh_inputs();
        app.connect_input(MidiInputSelection::Virtual);
        assert_eq!(app.pfp.selected_port, Some(MidiInputSelection::Virtual));
        assert_eq!(*messages.lock().unwrap(), [(60, 80)]);

        app.pfp.channel = "2".into();
        app.pfp.x_cc = "30".into();
        app.pfp.y_cc = "31".into();
        app.apply_mapping();
        assert!(app.pfp.error.is_none(), "{:?}", app.pfp.error);
        assert!(app.instrument.as_ref().unwrap().notes_on.is_empty());
        // The sender remains connected: applying a mapping must not recreate the port.
        source.send_message(0x91, 36, 100);
        source.send_message(0xB1, 31, 95);
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.instrument.as_ref().unwrap().notes_on.is_empty() {
            assert!(Instant::now() < deadline, "Mapping change broke the virtual MIDI route");
            let _ = update(&mut app, Message::PollInput);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(*messages.lock().unwrap(), [(60, 80), (60, 0), (60, 95)]);
        assert_eq!(app.instrument.as_ref().unwrap().view_model().pfp_input.y, Some(95));
        app.disconnect_input();
        source.refresh_interfaces().unwrap();
        assert!(!source.get_interfaces().contains(&destination));
    }

    #[test]
    fn forwards_assigned_keyboard_events_to_midi_and_view() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: messages.clone(),
            switches: Arc::default(),
        }));
        let mut input = FakeInput(vec![
            event("/dev/input/event1", 0x5A, KeyPressState::Down),
            event("/dev/input/event1", 0x2D, KeyPressState::Down),
            event("/dev/input/event2", 0x2E, KeyPressState::Down),
            event("/dev/input/event1", 0x5A, KeyPressState::Down),
            event("/dev/input/event2", 0x58, KeyPressState::Down),
        ]);
        process_input(&mut instrument, &mut input);

        assert_eq!(*messages.lock().unwrap(), vec![(60, 127), (61, 127)]);
        assert_eq!(instrument.view_model().primary_keyboard.rows[0][0].state, KeyPressState::Down);
        assert_eq!(instrument.view_model().secondary_keyboard.rows[0][1].state, KeyPressState::Down);

        input.0 = vec![
            event("/dev/input/event1", 0x5A, KeyPressState::Up),
            event("/dev/input/event2", 0x58, KeyPressState::Up),
        ];
        process_input(&mut instrument, &mut input);
        assert_eq!(*messages.lock().unwrap(), vec![(60, 127), (61, 127), (60, 0), (61, 0)]);
        assert_eq!(instrument.view_model().primary_keyboard.rows[0][0].state, KeyPressState::Up);
    }

    #[test]
    fn keyboard_assignment_toggles_moves_and_replaces_without_stuck_notes() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: messages.clone(), switches: Arc::default(),
        }));
        let press = |instrument: &mut Instrument, device, code| {
            instrument.process_key_event(device, code, KeyPressState::Down);
            instrument.process_key_event(device, code, KeyPressState::Up);
        };
        press(&mut instrument, "a", 0x2D);
        instrument.process_key_event("a", 0x5A, KeyPressState::Down);
        instrument.process_key_event("a", 0x2D, KeyPressState::Down);
        instrument.process_key_event("a", 0x2D, KeyPressState::Down);
        assert_eq!(instrument.view_model().primary_keyboard.device_name, None);
        assert_eq!(*messages.lock().unwrap(), [(60, 127), (60, 0)]);
        instrument.process_key_event("a", 0x2D, KeyPressState::Up);
        press(&mut instrument, "a", 0x2D);
        press(&mut instrument, "a", 0x2E);
        assert_eq!(instrument.view_model().primary_keyboard.device_name, None);
        assert_eq!(instrument.view_model().secondary_keyboard.device_name.as_deref(), Some("a"));
        press(&mut instrument, "b", 0x2E);
        assert_eq!(instrument.view_model().secondary_keyboard.device_name.as_deref(), Some("b"));
        press(&mut instrument, "b", 0x2E);
        assert_eq!(instrument.view_model().secondary_keyboard.device_name, None);
    }

    #[test]
    fn raw_keyboard_assignment_and_scale_changes_are_reported_for_persistence() {
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: Arc::default(),
            switches: Arc::default(),
        }));
        let mut input = FakeInput(vec![event("keyboard", 0x2D, KeyPressState::Down)]);
        assert!(process_input(&mut instrument, &mut input));
        assert_eq!(instrument.primary_keyboard.raw_device_name.as_deref(), Some("keyboard"));

        let mut input = FakeInput(vec![
            event("keyboard", 0xA3, KeyPressState::Down),
            event("keyboard", 0x5A, KeyPressState::Down),
        ]);
        assert!(process_input(&mut instrument, &mut input));
        assert_eq!(instrument.scale_selection(), (
            Some(computharp_core::music::AbsNotes::C),
            computharp_core::music::ScaleCodes::Maj,
        ));
        instrument.set_primary_device("a".into());
        instrument.set_secondary_device("a".into());
        assert_eq!(instrument.view_model().primary_keyboard.device_name, None);
        assert_eq!(instrument.view_model().secondary_keyboard.device_name.as_deref(), Some("a"));
    }

    #[test]
    fn unassigning_releases_its_modifier_and_keeps_other_keyboard_playable() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: messages.clone(), switches: Arc::default(),
        }));
        instrument.set_primary_device("a".into());
        instrument.set_secondary_device("b".into());
        instrument.process_key_event("a", 0x20, KeyPressState::Down);
        instrument.process_key_event("b", 0x5A, KeyPressState::Down);
        instrument.process_key_event("a", 0x2D, KeyPressState::Down);
        assert!(!instrument.octave_pedal);
        assert_eq!(*messages.lock().unwrap(), [(48, 127), (48, 0), (60, 127)]);
        instrument.process_key_event("b", 0x5A, KeyPressState::Up);
        assert_eq!(messages.lock().unwrap().last(), Some(&(60, 0)));
        instrument.process_key_event("b", 0x0D, KeyPressState::Down);
        instrument.process_key_event("b", 0x2E, KeyPressState::Down);
        assert!(!instrument.alt_selector);
    }

    #[test]
    fn scale_root_follows_only_primary_keyboard_transposition() {
        use computharp_core::music::{AbsNotes, ScaleCodes};
        for multiplayer in [false, true] {
            let mut instrument = Instrument::new(Box::new(MultiplayerMidi {
                fail_enable: Arc::default(),
                outputs: computharp_core::midi::MidiOutputSelections { shared: None, players: None },
            }));
            instrument.set_primary_device("a".into());
            instrument.set_secondary_device("b".into());
            instrument.set_multiplayer_enabled(multiplayer).unwrap();
            instrument.set_scale_selection(Some(AbsNotes::B), ScaleCodes::Min);
            let view = instrument.view_model();
            let tonic_key = view.primary_keyboard.rows.iter().flatten()
                .find(|key| key.scale_degree == Some("1")).unwrap();
            let tonic_code = tonic_key.key_code;
            let tonic_pitch = tonic_key.effective_note.unwrap().pitch_value();
            let press = |instrument: &mut Instrument, device: &str, code| {
                instrument.process_key_event(device, code, KeyPressState::Down);
                instrument.process_key_event(device, code, KeyPressState::Up);
            };
            press(&mut instrument, "a", 0x27);
            assert_eq!(instrument.scale_selection(), (Some(AbsNotes::C), ScaleCodes::Min));
            assert_eq!(instrument.primary_keyboard.transp, 1);
            assert_eq!(instrument.view_model().scale.unwrap().root, AbsNotes::C);
            let view = instrument.view_model();
            let tonic_key = view.primary_keyboard.rows.iter().flatten()
                .find(|key| key.key_code == tonic_code).unwrap();
            assert_eq!(tonic_key.scale_degree, Some("1"));
            assert_eq!(tonic_key.effective_note.unwrap().pitch_value(), tonic_pitch + 1);
            press(&mut instrument, "b", 0x25);
            assert_eq!(instrument.secondary_keyboard.transp, -1);
            assert_eq!(instrument.scale_selection(), (Some(AbsNotes::C), ScaleCodes::Min));
            press(&mut instrument, "a", 0x25);
            assert_eq!(instrument.scale_selection(), (Some(AbsNotes::B), ScaleCodes::Min));
            assert_eq!(instrument.primary_keyboard.transp, 0);
            press(&mut instrument, "a", 0x26);
            assert_eq!(instrument.scale_selection(), (Some(AbsNotes::B), ScaleCodes::Min));
            instrument.set_scale_selection(None, ScaleCodes::Min);
            press(&mut instrument, "a", 0x27);
            assert_eq!(instrument.scale_selection(), (None, ScaleCodes::Min));
            assert_eq!(instrument.primary_keyboard.transp, 1);
        }
    }

    #[test]
    fn keyboard_note_views_track_each_layout_transpose_and_pedal() {
        use computharp_core::layout::LayoutPreset;
        use computharp_core::music::MidiNotes;
        let mut instrument = Instrument::new(Box::new(FakeMidi { messages: Arc::default(), switches: Arc::default() }));
        instrument.set_primary_device("a".into());
        instrument.set_secondary_device("b".into());
        instrument.secondary_keyboard.transp = 2;
        instrument.secondary_keyboard.octave = 1;
        let notes = |instrument: &Instrument| {
            let view = instrument.view_model();
            (view.primary_keyboard.rows[0][0].effective_note, view.secondary_keyboard.rows[0][0].effective_note)
        };
        assert_eq!(notes(&instrument), (MidiNotes::from_pitch_value(60), MidiNotes::from_pitch_value(74)));
        instrument.process_key_event("a", 0x20, KeyPressState::Down);
        assert_eq!(notes(&instrument), (MidiNotes::from_pitch_value(48), MidiNotes::from_pitch_value(62)));
        instrument.process_key_event("a", 0x20, KeyPressState::Up);
        instrument.set_layout_preset(LayoutPreset::AccordionC).unwrap();
        assert_eq!(notes(&instrument), (MidiNotes::from_pitch_value(60), MidiNotes::from_pitch_value(74)));
        instrument.secondary_keyboard.octave = 10;
        assert_eq!(notes(&instrument).1, None);
    }

    #[test]
    fn saved_hv_layouts_survive_reopening_shortcuts_and_general_reset() {
        use computharp_core::console::{ConsoleKey, EditKey};
        let directory = std::env::temp_dir().join(format!("computharp-saved-layouts-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        let instrument = app.instrument.as_mut().unwrap();
        instrument.set_rules(2, 3).unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(6));
        instrument.console_input(ConsoleKey::Digit(7));
        for c in "My thirds".chars() { instrument.console_edit_key(EditKey::Char(c)); }
        instrument.console_edit_key(EditKey::Enter);
        app.apply_console_events();
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_layouts[0].name, "My thirds");

        let mut reopened = test_app(sounding_touchpad(Arc::default()));
        reopened.restore_settings(path.clone());
        let instrument = reopened.instrument.as_mut().unwrap();
        assert_eq!(instrument.layout_name(), "My thirds");
        instrument.set_rules(4, -1).unwrap();
        for code in [0xA2, 0xA0, 0x6B] {
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
        }
        for code in [0x6B, 0xA0, 0xA2] {
            instrument.process_key_event("keyboard", code, KeyPressState::Up);
        }
        reopened.apply_console_events();
        let saved = settings::load(&path).unwrap().unwrap();
        assert_eq!((saved.h_rule, saved.v_rule), (2, 3));
        assert_eq!(saved.saved_layouts.len(), 1);
        let instrument = reopened.instrument.as_mut().unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(9));
        instrument.console_input(ConsoleKey::Digit(2));
        reopened.apply_console_events();
        let saved = settings::load(&path).unwrap().unwrap();
        assert_eq!((saved.h_rule, saved.v_rule), (1, 3));
        assert_eq!(saved.saved_layouts[0].name, "My thirds");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn saved_patterns_survive_reopening_preset_load_and_general_reset() {
        use computharp_core::arpeggiator::{Pattern, SavedPattern};
        use computharp_core::console::ConsoleKey;
        let directory = std::env::temp_dir().join(format!("computharp-pattern-library-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        app.mapping_event(ConsoleEvent::MappingSave("before".into()));
        let pattern = SavedPattern { id: 8, name: "Arp".into(), pattern: Pattern::from_rows([1, 0, 0, 0, 1 << 63]) };
        app.instrument.as_mut().unwrap().set_saved_patterns(vec![pattern.clone()]).unwrap();
        app.persist_settings().unwrap();

        let mut reopened = test_app(sounding_touchpad(Arc::default()));
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.instrument.as_ref().unwrap().saved_patterns(), &[pattern.clone()]);
        reopened.mapping_event(ConsoleEvent::MappingLoad("before".into()));
        assert_eq!(reopened.instrument.as_ref().unwrap().saved_patterns(), &[pattern.clone()]);
        let instrument = reopened.instrument.as_mut().unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(9));
        instrument.console_input(ConsoleKey::Digit(2));
        reopened.apply_console_events();
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns,
            vec![settings::SavedPatternSetting::from(pattern)]);
        std::fs::remove_file(path).unwrap();
        let mappings = reopened.mappings_dir.as_ref().unwrap();
        std::fs::remove_file(mappings.join("before.json")).unwrap();
        std::fs::remove_dir(mappings).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn arpeggiator_note_modes_persist_separately_for_each_player() {
        use computharp_core::arpeggiator::NoteMode;
        use computharp_core::console::ConsoleKey;
        let directory = std::env::temp_dir().join(format!("computharp-arp-modes-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        let instrument = app.instrument.as_mut().unwrap();
        instrument.set_console_active(true);
        for digit in [6, 8, 9, 1, 3] { instrument.console_input(ConsoleKey::Digit(digit)); }
        assert_eq!(instrument.arpeggiator_note_modes(), [NoteMode::Literal, NoteMode::Cyclic]);
        app.apply_console_events();
        let mut reopened = test_app(sounding_touchpad(Arc::default()));
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.instrument.as_ref().unwrap().arpeggiator_note_modes(),
            [NoteMode::Literal, NoteMode::Cyclic]);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn pattern_edits_persist_only_after_success_and_reject_stale_writes() {
        use computharp_core::arpeggiator::{Pattern, PatternEdit, SavedPattern};
        let directory = std::env::temp_dir().join(format!("computharp-pattern-save-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        let mut edit = PatternEdit::new(SavedPattern { id: 1, name: "Arp".into(), pattern: Pattern::default() }).unwrap();
        edit.toggle(0, 0).unwrap();
        app.settings_path = Some(directory.clone());
        assert!(app.persist_pattern_edit(&mut edit, true).is_err());
        assert!(edit.is_dirty());
        assert!(app.instrument.as_ref().unwrap().saved_patterns().is_empty());
        assert!(!path.exists());
        app.settings_path = Some(path.clone());
        app.persist_pattern_edit(&mut edit, true).unwrap();
        assert!(!edit.is_dirty());
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[0].rows[0], 1);

        let mut concurrent = PatternEdit::new(edit.persisted().clone()).unwrap();
        edit.toggle(1, 0).unwrap();
        app.persist_pattern_edit(&mut edit, false).unwrap();
        concurrent.toggle(2, 0).unwrap();
        assert!(app.persist_pattern_edit(&mut concurrent, false).unwrap_err().contains("changed elsewhere"));
        assert!(concurrent.is_dirty());
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[0].rows[1], 1);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn editor_autosaves_new_and_changed_patterns_and_retains_failed_edits() {
        let directory = std::env::temp_dir().join(format!("computharp-pattern-enter-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.process_key_event("keyboard", 0x5D, KeyPressState::Down);
            instrument.process_key_event("keyboard", 0x41, KeyPressState::Down);
            instrument.process_key_event("keyboard", 0x41, KeyPressState::Up);
            instrument.process_key_event("keyboard", 0x5D, KeyPressState::Up);
            assert!(instrument.arpeggiator_editor_open());
        }
        app.apply_console_events();
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[0].rows[0], 0);
        app.settings_path = Some(directory.clone());
        let instrument = app.instrument.as_mut().unwrap();
        instrument.process_key_event("keyboard", 0x58, KeyPressState::Down);
        instrument.process_key_event("keyboard", 0x58, KeyPressState::Up);
        app.apply_console_events();
        assert_eq!(app.instrument.as_ref().unwrap().arpeggiator_pattern(0).unwrap().get(0, 1), Some(true));
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[0].rows[0], 0);
        {
            let instrument = app.instrument.as_mut().unwrap();
            for (key, state) in [(0x5D, KeyPressState::Down), (0x4D, KeyPressState::Down),
                (0x4D, KeyPressState::Up), (0x5D, KeyPressState::Up)] {
                instrument.process_key_event("keyboard", key, state);
            }
        }
        app.apply_console_events();
        assert!(app.instrument.as_ref().unwrap().arpeggiator_editor_open());
        assert!(!app.instrument.as_ref().unwrap().mapping_editor_open());
        app.settings_path = Some(path.clone());
        {
            let instrument = app.instrument.as_mut().unwrap();
            for (key, state) in [(0x5D, KeyPressState::Down), (0x4D, KeyPressState::Down),
                (0x4D, KeyPressState::Up), (0x5D, KeyPressState::Up)] {
                instrument.process_key_event("keyboard", key, state);
            }
        }
        app.apply_console_events();
        assert!(app.instrument.as_ref().unwrap().mapping_editor_open());
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[0].rows[0], 2);
        {
            let instrument = app.instrument.as_mut().unwrap();
            for (key, state) in [(0x5D, KeyPressState::Down), (0x41, KeyPressState::Down),
                (0x41, KeyPressState::Up), (0x5D, KeyPressState::Up)] {
                instrument.process_key_event("keyboard", key, state);
            }
            assert!(instrument.arpeggiator_editor_open());
        }
        let instrument = app.instrument.as_mut().unwrap();
        instrument.process_key_event("keyboard", 0x43, KeyPressState::Down);
        instrument.process_key_event("keyboard", 0x43, KeyPressState::Up);
        instrument.process_key_event("keyboard", 0xA3, KeyPressState::Down);
        instrument.process_key_event("keyboard", 0x56, KeyPressState::Down);
        instrument.process_key_event("keyboard", 0x56, KeyPressState::Up);
        instrument.process_key_event("keyboard", 0xA3, KeyPressState::Up);
        app.apply_console_events();
        let saved = settings::load(&path).unwrap().unwrap();
        assert_eq!(saved.saved_patterns[0].rows[0], 6);
        assert_eq!(saved.saved_patterns[0].muted_rows[0], 8);
        assert_eq!(saved.arpeggiator.selected, [Some(saved.saved_patterns[0].id), None]);
        let mut reopened = test_app(sounding_touchpad(Arc::default()));
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.instrument.as_ref().unwrap().arpeggiator_pattern(0).unwrap().get(0, 1), Some(true));
        assert_eq!(reopened.instrument.as_ref().unwrap().arpeggiator_pattern(0).unwrap().muted(0, 3), Some(true));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn creating_pattern_inside_editor_saves_current_and_keeps_editor_open() {
        use computharp_core::console::{ConsoleKey, EditKey};
        let directory = std::env::temp_dir().join(format!("computharp-pattern-create-in-editor-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        let instrument = app.instrument.as_mut().unwrap();
        instrument.create_arpeggiator_pattern(0, "First".into()).unwrap();
        app.apply_console_events();
        let instrument = app.instrument.as_mut().unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, true).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, false).unwrap();
        instrument.set_console_active(true);
        instrument.console_input(ConsoleKey::Digit(8));
        assert!(instrument.console_editing());
        for ch in "Second".chars() { instrument.console_edit_key(EditKey::Char(ch)); }
        instrument.console_edit_key(EditKey::Enter);
        app.apply_console_events();
        app.apply_console_events();
        let instrument = app.instrument.as_ref().unwrap();
        assert_eq!(instrument.arpeggiator_editor_view().unwrap().name, "Second");
        let saved = settings::load(&path).unwrap().unwrap().saved_patterns;
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].rows[0], 2);
        assert_eq!(saved[1].name, "Second");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn autosave_serializes_pattern_switches_and_close_never_blocks_on_failure() {
        use computharp_core::arpeggiator::{EditorTransition, Pattern, SavedPattern};
        let directory = std::env::temp_dir().join(format!("computharp-pattern-switch-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        let instrument = app.instrument.as_mut().unwrap();
        instrument.set_saved_patterns(vec![
            SavedPattern { id: 1, name: "First".into(), pattern: Pattern::default() },
            SavedPattern { id: 2, name: "Second".into(), pattern: Pattern::default() },
        ]).unwrap();
        instrument.select_arpeggiator_pattern(0, 1).unwrap();
        instrument.open_arpeggiator_editor(0).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, true).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, false).unwrap();
        assert!(!instrument.select_arpeggiator_pattern(0, 2).unwrap());
        app.apply_console_events();
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[0].rows[0], 2);
        assert_eq!(app.instrument.as_ref().unwrap().arpeggiator_pattern_id(0), Some(2));
        assert_eq!(app.instrument.as_ref().unwrap().arpeggiator_pattern(0).unwrap(), Pattern::default());
        app.instrument.as_mut().unwrap().rename_arpeggiator_pattern(0, "Renamed".into()).unwrap();
        app.apply_console_events();
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[1].name, "Renamed");
        assert_eq!(app.instrument.as_ref().unwrap().arpeggiator_editor_view().unwrap().name, "Renamed");

        app.settings_path = Some(directory.clone());
        let instrument = app.instrument.as_mut().unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, true).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, false).unwrap();
        assert!(!instrument.request_arpeggiator_transition(EditorTransition::Close).unwrap());
        app.apply_console_events();
        let instrument = app.instrument.as_ref().unwrap();
        assert!(instrument.arpeggiator_editor_open());
        assert!(instrument.arpeggiator_editor_pending().is_none());
        assert_eq!(instrument.arpeggiator_pattern(0).unwrap().get(0, 1), Some(true));
        assert!(!app.instrument.as_mut().unwrap().request_arpeggiator_transition(EditorTransition::Close).unwrap());
        assert!(app.instrument.as_ref().unwrap().arpeggiator_editor_pending().is_some());
        let _task = update(&mut app, Message::WindowCloseRequested(iced::window::Id::unique()));
        assert!(app.window_closing);
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[1].rows[0], 0);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn window_close_flushes_unprocessed_pattern_edits() {
        let directory = std::env::temp_dir().join(format!("computharp-pattern-close-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.restore_settings(path.clone());
        let instrument = app.instrument.as_mut().unwrap();
        instrument.create_arpeggiator_pattern(0, "New".into()).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, true).unwrap();
        instrument.arpeggiator_editor_key(0, 0x58, false).unwrap();
        let _task = update(&mut app, Message::WindowCloseRequested(iced::window::Id::unique()));
        assert!(app.window_closing);
        assert_eq!(settings::load(&path).unwrap().unwrap().saved_patterns[0].rows[0], 2);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn terminal_keyboard_preferences_persist_in_configuration_presets() {
        use computharp_core::music::{AbsNotes, ScaleCodes};
        use computharp_core::view_model::KeyboardDisplay;
        let directory = std::env::temp_dir().join(format!("computharp-keyboard-display-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.instrument.as_mut().unwrap().set_secondary_device("keyboard2".into());
        app.restore_settings(path.clone());
        app.instrument.as_mut().unwrap().set_console_active(true);
        let press = |app: &mut ComputharpApp, code| {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
            instrument.process_key_event("keyboard", code, KeyPressState::Up);
            app.apply_console_events();
        };
        press(&mut app, 0x68);
        assert_eq!(app.instrument.as_ref().unwrap().console_view().breadcrumb, "computharp > keyboard");
        press(&mut app, 0x27);
        press(&mut app, 0x62);
        press(&mut app, 0x63);
        press(&mut app, 0x64);
        press(&mut app, 0x65);
        press(&mut app, 0x66);
        let mut display = KeyboardDisplay {
            labels: computharp_core::view_model::KeyLabels::Notes,
            centered: true,
            color_saturation: 75,
            color_scheme: computharp_core::view_model::KeyColorScheme::Neutral,
            profile: computharp_core::view_model::KeyboardProfile::FullSizeAnsi,
            legends: computharp_core::view_model::KeyboardLegends::Us,
            ..Default::default()
        };
        assert_eq!(settings::load(&path).unwrap().unwrap().keyboard_display, display);
        press(&mut app, 0x08);
        press(&mut app, 0x60);
        for (index, key) in [0x61, 0x62, 0x63, 0x64].into_iter().enumerate() {
            press(&mut app, key);
            press(&mut app, 0x27);
            match index {
                0 => display.background_transparency = 5,
                1 => display.screen_transparency = 5,
                2 => display.key_transparency = 5,
                _ => display.colored_key_transparency = 5,
            }
        }
        press(&mut app, 0x65);
        display.transparency_enabled = false;
        press(&mut app, 0x66);
        display.wood_border = true;
        assert_eq!(settings::load(&path).unwrap().unwrap().keyboard_display, display);
        press(&mut app, 0x08);
        press(&mut app, 0x66);
        press(&mut app, 0x27);
        press(&mut app, 0x28);
        press(&mut app, 0x27);
        press(&mut app, 0x63);
        press(&mut app, 0x63);
        let saved = settings::load(&path).unwrap().unwrap();
        assert_eq!(saved.scale_root, Some(AbsNotes::C));
        assert_eq!(saved.scale_mode, ScaleCodes::Dorian);
        assert_eq!((saved.h_rule, saved.v_rule), (3, -1));
        assert_eq!(saved.primary_keyboard_device.as_deref(), Some("keyboard"));
        assert_eq!(saved.secondary_keyboard_device.as_deref(), Some("keyboard2"));
        app.mapping_event(ConsoleEvent::MappingSave("test".into()));
        let mut reopened = test_app(sounding_touchpad(Arc::default()));
        reopened.restore_settings(path.clone());
        assert_eq!(reopened.instrument.as_ref().unwrap().keyboard_display(), display);
        assert_eq!(reopened.instrument.as_ref().unwrap().scale_selection(),
            (Some(AbsNotes::C), ScaleCodes::Dorian));
        assert_eq!(reopened.instrument.as_ref().unwrap().layout_preset(),
            computharp_core::layout::LayoutPreset::AccordionB);
        assert_eq!(reopened.instrument.as_ref().unwrap().secondary_keyboard.raw_device_name.as_deref(),
            Some("keyboard2"));
        reopened.instrument.as_mut().unwrap().set_keyboard_display(KeyboardDisplay::default());
        reopened.instrument.as_mut().unwrap().set_rules(-1, 7).unwrap();
        reopened.mapping_event(ConsoleEvent::MappingLoad("test".into()));
        assert_eq!(reopened.instrument.as_ref().unwrap().keyboard_display(), display);
        assert_eq!(reopened.instrument.as_ref().unwrap().scale_selection(),
            (Some(AbsNotes::C), ScaleCodes::Dorian));
        assert_eq!(reopened.instrument.as_ref().unwrap().secondary_keyboard.raw_device_name.as_deref(),
            Some("keyboard2"));
        assert_eq!(settings::load(&path).unwrap().unwrap().keyboard_display, display);
        let saved = settings::load(&path).unwrap().unwrap();
        assert_eq!((saved.h_rule, saved.v_rule), (3, -1));
        std::fs::remove_file(directory.join("mappings/test.json")).unwrap();
        std::fs::remove_dir(directory.join("mappings")).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn general_reset_restores_active_defaults_but_keeps_saved_mapping_presets() {
        use computharp_core::music::{AbsNotes, ScaleCodes};
        use computharp_core::view_model::{KeyboardDisplay, KeyboardLegends, KeyboardProfile};

        let directory = std::env::temp_dir().join(format!("computharp-general-reset-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("touchpad.conf");
        let mut app = test_app(sounding_touchpad(Arc::default()));
        app.mappings_dir = mappings::directory(&path);
        app.restore_settings(path.clone());
        {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.set_secondary_device("keyboard2".into());
            instrument.set_keyboard_display(KeyboardDisplay {
                labels: computharp_core::view_model::KeyLabels::Notes,
                centered: true,
                color_saturation: 35,
                color_scheme: computharp_core::view_model::KeyColorScheme::Neutral,
                profile: KeyboardProfile::FullSizeAnsi,
                legends: KeyboardLegends::German,
                ..Default::default()
            });
            instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::Phrygian);
            instrument.set_rules(-2, -7).unwrap();
            instrument.configure_mapping_cards(Mode::Bow, ControlSource::Touchpad,
                Some(Vec::new())).unwrap();
        }
        app.save_settings();
        let settings = app.current_settings().unwrap();
        mappings::save(app.mappings_dir.as_ref().unwrap(), "keep me", &settings).unwrap();

        app.instrument.as_mut().unwrap().set_console_active(true);
        let press = |app: &mut ComputharpApp, code| {
            let instrument = app.instrument.as_mut().unwrap();
            instrument.process_key_event("keyboard", code, KeyPressState::Down);
            instrument.process_key_event("keyboard", code, KeyPressState::Up);
        };
        press(&mut app, 0x69);
        assert!(app.instrument.as_ref().unwrap().console_view().message
            .is_some_and(|message| message.contains("presets will be kept")));
        assert!(app.instrument.as_mut().unwrap().take_console_events().is_empty());
        press(&mut app, 0x28);
        press(&mut app, computharp_core::input::NUMPAD_ENTER);
        app.apply_console_events();

        let instrument = app.instrument.as_ref().unwrap();
        assert_eq!(instrument.bow_mode, BowModeView::Off);
        assert!(instrument.mapping_card_banks().iter().all(Option::is_none));
        assert_eq!(instrument.keyboard_display(), KeyboardDisplay::default());
        assert_eq!(instrument.scale_selection(), (None, ScaleCodes::Maj));
        assert_eq!(instrument.layout_preset(), computharp_core::layout::LayoutPreset::Computharp);
        assert_eq!(instrument.primary_keyboard.raw_device_name, None);
        assert_eq!(instrument.secondary_keyboard.raw_device_name, None);
        let saved = settings::load(&path).unwrap().unwrap();
        assert_eq!(saved.keyboard_display, KeyboardDisplay::default());
        assert_eq!(saved.scale_root, None);
        assert_eq!((saved.h_rule, saved.v_rule), (1, 3));
        assert_eq!(saved.primary_keyboard_device, None);
        assert_eq!(mappings::list(app.mappings_dir.as_ref().unwrap()).unwrap(), ["keep me"]);

        std::fs::remove_file(directory.join("mappings/keep me.json")).unwrap();
        std::fs::remove_dir(directory.join("mappings")).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn failed_port_switch_keeps_current_port_and_shutdown_stops_notes() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let switches = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: messages.clone(),
            switches: switches.clone(),
        }));
        let mut input = FakeInput(vec![
            event("keyboard", 0x2D, KeyPressState::Down),
            event("keyboard", 0xA3, KeyPressState::Down),
            event("keyboard", 0x21, KeyPressState::Down),
            event("keyboard", 0xA3, KeyPressState::Up),
            event("keyboard", 0x5A, KeyPressState::Down),
        ]);
        process_input(&mut instrument, &mut input);
        assert_eq!(instrument.current_port_index, 0);
        assert_eq!(*switches.lock().unwrap(), vec![1]);
        input.0 = vec![event("keyboard", 0x21, KeyPressState::Down)];
        process_input(&mut instrument, &mut input);
        assert_eq!(*switches.lock().unwrap(), vec![1]);
        stop_notes(&mut instrument);
        assert_eq!(*messages.lock().unwrap(), vec![(60, 127), (60, 0)]);
    }

    #[test]
    fn original_oem_keys_have_distinct_positions() {
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: Arc::default(),
            switches: Arc::default(),
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.process_key_event("keyboard", 0xDB, KeyPressState::Down);
        let vm = instrument.view_model();
        assert_eq!(vm.primary_keyboard.rows[3][10].state, KeyPressState::Down);
        assert_eq!(vm.primary_keyboard.rows[2][10].state, KeyPressState::Up);
        assert_eq!(vm.primary_keyboard.rows[1][9].state, KeyPressState::Up);
        instrument.process_key_event("keyboard", 0xBA, KeyPressState::Down);
        instrument.process_key_event("keyboard", 0xC0, KeyPressState::Down);
        let vm = instrument.view_model();
        assert_eq!(vm.primary_keyboard.rows[2][10].state, KeyPressState::Down);
        assert_eq!(vm.primary_keyboard.rows[1][9].state, KeyPressState::Down);
    }

    #[test]
    fn return_and_note_changes_only_scale_root_without_sounding_note() {
        use computharp_core::layout::LayoutPreset;
        use computharp_core::music::{AbsNotes, ScaleCodes};

        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: messages.clone(),
            switches: Arc::default(),
        }));
        let mut input = FakeInput(vec![
            event("keyboard", 0x2D, KeyPressState::Down),
            event("keyboard", 0xA3, KeyPressState::Down),
            event("keyboard", 0x5A, KeyPressState::Down),
            event("keyboard", 0x5A, KeyPressState::Down),
        ]);
        process_input(&mut instrument, &mut input);
        assert_eq!(instrument.scale.unwrap().root, AbsNotes::C);
        assert_eq!(instrument.scale.unwrap().code, ScaleCodes::Maj);
        assert!(messages.lock().unwrap().is_empty());

        input.0 = vec![
            event("keyboard", 0x5A, KeyPressState::Up),
            event("keyboard", 0x5A, KeyPressState::Down),
        ];
        process_input(&mut instrument, &mut input);
        assert_eq!(instrument.scale.unwrap().code, ScaleCodes::Maj);
        instrument.set_scale_selection(Some(AbsNotes::C), ScaleCodes::Dorian);
        input.0 = vec![
            event("keyboard", 0x58, KeyPressState::Down),
            event("keyboard", 0x58, KeyPressState::Up),
        ];
        assert!(process_input(&mut instrument, &mut input));
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::SC), ScaleCodes::Dorian));
        assert!(messages.lock().unwrap().is_empty());
        instrument.set_layout_preset(LayoutPreset::AccordionC).unwrap();
        assert_eq!(instrument.view_model().scale.unwrap().code, ScaleCodes::Dorian);
        assert_eq!(instrument.view_model().primary_keyboard.rows[0][0].midi_note.unwrap().pitch_value(), 60);
    }

    #[test]
    fn numpad_cycles_scale_types_without_changing_root() {
        use computharp_core::music::{AbsNotes, ScaleCodes};

        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: messages.clone(), switches: Arc::default(),
        }));
        instrument.set_primary_device("keyboard".into());
        let press = |instrument: &mut Instrument, code| {
            let mut input = FakeInput(vec![
                event("keyboard", code, KeyPressState::Down),
                event("keyboard", code, KeyPressState::Up),
            ]);
            process_input(instrument, &mut input)
        };
        instrument.set_scale_selection(Some(AbsNotes::C), ScaleCodes::HarmonicMinor);
        assert!(!press(&mut instrument, 0x61));
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::C), ScaleCodes::HarmonicMinor));

        instrument.set_scale_selection(Some(AbsNotes::D), ScaleCodes::Maj);
        instrument.process_key_event("keyboard", 0xA3, KeyPressState::Down);
        for code in ScaleCodes::ALL.into_iter().skip(1).chain([ScaleCodes::Maj]) {
            assert!(press(&mut instrument, 0x6B));
            assert_eq!(instrument.scale_selection(), (Some(AbsNotes::D), code));
        }
        assert!(press(&mut instrument, 0x6D));
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::D), ScaleCodes::Chrom));
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::D), ScaleCodes::Chrom));
        instrument.set_scale_selection(None, ScaleCodes::Chrom);
        assert!(press(&mut instrument, 0x6B));
        assert_eq!(instrument.scale_selection(), (None, ScaleCodes::Maj));
        assert!(press(&mut instrument, 0x6D));
        assert_eq!(instrument.scale_selection(), (None, ScaleCodes::Chrom));
        assert!(!press(&mut instrument, 0x60));
        assert_eq!(instrument.scale_selection(), (None, ScaleCodes::Chrom));
        assert!(messages.lock().unwrap().is_empty());
        instrument.process_key_event("keyboard", 0xA3, KeyPressState::Up);
        assert!(!press(&mut instrument, 0x6A));
    }

    #[test]
    fn return_and_number_does_not_change_intervals_or_report_unchanged_root() {
        use computharp_core::music::{AbsNotes, ScaleCodes};
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: Arc::default(), switches: Arc::default(),
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.set_scale_selection(Some(AbsNotes::SA), ScaleCodes::Dorian);
        let mut input = FakeInput(vec![
            event("keyboard", 0xA3, KeyPressState::Down),
            event("keyboard", 0x32, KeyPressState::Down),
            event("keyboard", 0x32, KeyPressState::Up),
            event("keyboard", 0xA3, KeyPressState::Up),
        ]);
        assert!(!process_input(&mut instrument, &mut input));
        assert_eq!(instrument.scale_selection(), (Some(AbsNotes::SA), ScaleCodes::Dorian));
        assert_eq!((instrument.h_rule, instrument.v_rule), (1, 3));
    }

    #[test]
    fn return_and_number_selects_root_without_updating_layouts() {
        use computharp_core::music::AbsNotes;
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: Arc::default(),
            switches: Arc::default(),
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.process_key_event("keyboard", 0xA3, KeyPressState::Down);
        instrument.process_key_event("keyboard", 0x32, KeyPressState::Down);
        assert_eq!((instrument.h_rule, instrument.v_rule), (1, 3));
        assert_eq!(instrument.scale.unwrap().root, AbsNotes::SA);
        let vm = instrument.view_model();
        assert_eq!(vm.primary_keyboard.rows[1][0].midi_note.unwrap().pitch_value(), 63);
        assert_eq!(vm.secondary_keyboard.rows[1][0].midi_note.unwrap().pitch_value(), 63);
        instrument.process_key_event("keyboard", 0xA3, KeyPressState::Up);
        instrument.process_key_event("keyboard", 0x14, KeyPressState::Down);
        assert!(instrument.scale.is_some());
    }

    #[test]
    fn releasing_selector_key_does_not_stop_a_note_from_the_other_keyboard() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: messages.clone(),
            switches: Arc::default(),
        }));
        instrument.set_primary_device("primary".into());
        instrument.set_secondary_device("secondary".into());
        instrument.process_key_event("primary", 0x5A, KeyPressState::Down);
        instrument.process_key_event("secondary", 0xA3, KeyPressState::Down);
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Down);
        instrument.process_key_event("secondary", 0xA3, KeyPressState::Up);
        instrument.process_key_event("secondary", 0x5A, KeyPressState::Up);
        assert_eq!(*messages.lock().unwrap(), vec![(60, 127)]);
        instrument.process_key_event("primary", 0x5A, KeyPressState::Up);
        assert_eq!(*messages.lock().unwrap(), vec![(60, 127), (60, 0)]);
    }

    #[test]
    fn main_and_numpad_enter_have_independent_highlights_and_selector_state() {
        use computharp_core::input::NUMPAD_ENTER;
        let mut instrument = Instrument::new(Box::new(FakeMidi {
            messages: Arc::default(),
            switches: Arc::default(),
        }));
        instrument.set_primary_device("keyboard".into());
        instrument.process_key_event("keyboard", 0x0D, KeyPressState::Down);
        instrument.process_key_event("keyboard", NUMPAD_ENTER, KeyPressState::Down);
        instrument.process_key_event("keyboard", 0x0D, KeyPressState::Up);
        let vm = instrument.view_model();
        let state = |code| vm.primary_keyboard.fun_keys.iter()
            .find(|key| key.key_code == code).unwrap().state;
        assert_eq!(state(0x0D), KeyPressState::Up);
        assert_eq!(state(NUMPAD_ENTER), KeyPressState::Down);
        assert!(!instrument.alt_selector);
        instrument.process_key_event("keyboard", NUMPAD_ENTER, KeyPressState::Up);
        assert!(!instrument.alt_selector);
    }
}
