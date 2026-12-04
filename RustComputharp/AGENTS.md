# Computharp — Rust Rebuild

## Project identity
Computharp is a software MIDI controller that turns PC keyboards into a musical instrument. It distinguishes between **multiple physical keyboards** and assigns controls to them independently (e.g. left hand on one keyboard, right hand on another). The layout is isomorphic: each key row is a "string" tuned by a configurable interval (default 3 semitones). Touchpad/mouse or phone touch acts as a violin bow for pressure control.

## Rust workspace status
- The Rust workspace is in this directory; run `cargo check --workspace --locked` and `cargo test -p computharp --locked` here.
- The iced binary opens the first MIDI output, then starts the platform keyboard adapter. It displays startup errors if either fails. On each 10 ms tick it processes queued keyboard events; this is not a sub-millisecond input path.
- The iced interface shows one shared Italian ISO keyboard, including a separate navigation cluster and numpad. Primary presses are white, secondary presses gray, and simultaneous presses are split. Main Return and numpad Enter have separate highlights but both act as selectors. Original wood textures are embedded from `computharp/Backgrounds`; scale colors use the primary layout.
- Scale highlighting is off initially, as in the original. Hold Return and press a note to select its major scale; select the same root again to toggle major/minor. Return+1 through Return+6 also set the vertical interval (and horizontal interval to 1). The numpad selects scale roots; numpad multiply clears the scale.
- On Linux the evdev adapter requires read access to `/dev/input/event*`; the `input` group provides broad access to input devices, including keystrokes. Devices are identified by event path for the current run. Assign keyboards with Insert (primary) and Delete (secondary). Hot-plugging requires a restart.
- The MIDI output must already exist when the application starts; Page Up/Down refresh and cycle outputs when no notes are active. MIDI send failures are reported in the terminal. The Linux backend is ALSA MIDI; PipeWire's MIDI bridge can expose it to JACK, but native JACK and plugin formats are not implemented.
- UDP phone touch is not connected to the binary. Play modes are Off, PFP bow/pad/guitar and Touchpad bow/pad/guitar; the legacy Mouse and Phone modes have been removed. Use touchpad modes for raw Linux touchpad input. Windows input and real MIDI hardware have not been verified by the Linux build/test.
- PFP bow/pad/guitar use a separately selected `midir` input, with editable channel/X-Y CC mapping and a vibrato toggle in iced. The pure-core `pfp` module handles touch gating, onset Y (20 ms deadline), bow speed/pressure and guitar priority. Input loss is checked every second; mode/input/mapping changes clear the touch. Defaults CC 40/41 are unverified. See `release/README.md` for setup and semantics. Linux virtual MIDI can be checked with `cargo test -p computharp-midi-midir --locked -- --ignored`; this does not verify the actual phone app or Windows loopback drivers.
- Linux automatically exposes/selects the ALSA destination `Computharp:PFP input`. External source selection remains available; Windows requires an external loopback driver. Mapping changes retain the connection and discard older queued events by timestamp, rather than recreating the port and breaking patchbay routes. `cargo test -p computharp --locked -- --ignored` verifies the exposed input and mapping-change route stability without opening physical keyboards.
- A pinned MIDI IN panel at the bottom of the window, in a white rectangular frame below the scrollable keyboard, shows unfiltered receive count, last-message preview and a 250 ms activity flash, plus the mapped PFP X/Y/touch/velocity levels. The adapter forwards previews of all incoming packet types (at most three bytes, no payload allocation); PFP mapping still only interprets Note On/Off and its configured CCs.
- Linux MIDI input uses the `alsa` crate directly with local monotonic receive times. `midir` 0.9.1 panics inside its ALSA worker on events without a real-time timestamp; do not route Linux input back through that worker. MIDI output and Windows input still use `midir`. The ignored MIDI tests cover direct/tick-stamped input with no real-time timestamp, for both exposed destinations and source subscriptions.
- `computharp/` is a nested Git repository in this checkout; its Rust `Cargo.toml` and `src/` may be untracked there. Check both repositories' status before committing.
- Linux **Touchpad bow** reads normalized type-B evdev touch frames (monotonic hardware timestamps, single primary contact, no cursor warping) and shares PFP bow's note gating, onset Y velocity and speed-pressure mapping. Sensitivity and smoothing are adjustable in iced. Only one readable touchpad is supported. Capture is exclusive only while selected, focused and not manually paused; focus loss, mode exit, errors and shutdown release it. Esc toggles capture only while the window is focused; Pause/Resume capture buttons remain available. Pausing stops notes without leaving the mode, keeping sliders visible; manual pause survives focus changes until explicitly resumed. Esc uses only window key events, with release tracking to suppress auto-repeat and avoid double toggles from raw input. Resting contacts require a lift before onset, extra fingers do not take over, and reported palms are excluded. Core/adapter/app tests cover gating, motion, contact handoff and focus/release policy. The ignored `computharp-input-linux` test briefly captures/releases the real touchpad twice; it does not validate musical response or desktop focus delivery.

PFP and touchpad each offer bow, pad and guitar, defaulting to CC11 Expression
instead of channel pressure. Bow maps speed to expression; pad/guitar map Y
to expression/new-note velocity and optional X to CC1. Both guitar modes share
a saved Guitar voices selector: full polyphony or last-held-key monophony per
physical keyboard row (default). Rows on the two keyboards are independent;
full polyphony sustains all played notes until lift. Row monophony falls back
within the same row while keys remain, and sustains the row's last selection
when empty. The selector updates live without resetting touch. Identical pitches
are deduplicated across held/sustained selections. Lift, mode changes and touch
resets clear the sustained selections. This replaces global monophony.
All touchpad
modes share capture/pause; sensitivity/smoothing apply to bow only. Selecting
Off restores CC11 to 127. The pinned level bar labels the applied expression destination.
Both input sources feed the same normalized surface-response processing.
PFP preserves its incoming musical-Y direction, accepts fresh coordinates
within 20 ms before/after Note On, and ignores repeated Note On for the same
active touch. Release/reset clears the coordinate cache.
The surface panel has shared saved sensitivity/smoothing and a 0-25% per-edge
border deadzone (default 0), visible in all six PFP/touchpad modes.
Bands saturate at X/Y endpoints, with the central area rescaled; touches are
not ignored. It applies to all PFP/touchpad modes. Changing it clears
motion samples to avoid artificial bow speed without retriggering held notes.
The optional `border_deadzone_percent` setting defaults to 0 in older files.

The pinned MIDI OUT editor saves separate expression and X/modulation destinations
for each PFP/touchpad mode: arbitrary CC, channel pressure, bipolar pitch bend or
Disabled. Defaults remain CC11/CC1. Apply/Reset stop touch notes; mapped bend
returns to neutral on lift, pause, disconnect and mode changes. Input mappings
remain separate. Output mappings share `touchpad.conf`; missing fields use defaults.
The ignored `mapped_pressure_and_bipolar_bend_are_delivered_as_real_midi_messages`
test verifies outgoing pressure/bend bytes through a local ALSA destination.
The output dropdowns list all CC0-127 with MIDI Association names, including
modulation, LSB and undefined entries. Channel-mode CC120-127 show a warning;
entries still send single raw CCs, not multi-message RPN/NRPN or bank presets.

The Rust binary wraps MIDI output in the core `OutputGuard`: pressure and mapped controls
share a saved 10-100 messages/sec budget (default 30), adjustable in the pinned
output bar. Latest values are coalesced, unchanged values suppressed, and
pending streams alternate fairly. Notes and zero resets bypass the guard.
The app flushes pending expression on its 10 ms poll. Port changes discard
pending values. The saved `expression_hz` field is optional for older settings.

## Current codebase (C# / WPF, .NET 9)

Location: `D:\github_c87\RustComputharp\Computharp\`
- Solution references 3 sibling projects: `NITHlibrary`, `NITHemulation`, `NITHdmis`
- Main app is WPF (`UseWPF=true`, `net9.0-windows7.0`)

### Key source files
- `Computharp/Modules/ComputharpDmiBox.cs` — 1649-line "god object": instrument state, two keyboards, note on/off, layout switching, scales, bow modes, pedals, octave
- `Computharp/Modules/Keyboard.cs` — keyboard: Octave, Transp, RawDevice, NoteKeys, FunKeys
- `Computharp/Modules/KKey.cs` — individual key: physical Key → MidiNote, KKeyType (Note/Functional)
- `Computharp/Modules/Keyboards.cs` — enum: Primary, Secondary, NaK
- `Computharp/Modules/MidiPortManager.cs` — named MIDI port selection/cycling
- `Computharp/Behaviors/KBlistenKeystrokes.cs` — forwards raw input to DMIBox
- `Computharp/MainWindow.xaml.cs` — WPF window, 150ms dispatcher tick for pressure UI
- `Computharp/App.xaml.cs` — app-level exception handling

### How keyboard discrimination works (top priority to preserve)
Uses Windows Raw Input via `RawInputProcessor`. Each `RawKeyboardDevice` has a `Name`. In `ProcessKeyStateChange`, `rawEvent.Device.Name` is compared against `PrimaryKeyboard.RawDevice.Name` and `SecondaryKeyboard.RawDevice.Name` to tag each keystroke as Primary / Secondary / NaK. This lets two physical keyboards control independent note sets/transpositions.

### Music theory (NITHdmis.Music)
- `MidiNotes` enum: C0(12) … G9(127), plus NaN=0
- `AbsNotes` enum: C, sC(C#), D, sD, E, F, sF, G, sG, A, sA, B, NaN
- `Scale`, `ScaleCodes` (min/maj/chrom), `ScalesFactory`

### MIDI (NITHdmis.Modules.MIDI)
- `IMidiModule` interface: NoteOn/NoteOff, OutDevice, MidiChannel, SetPressure, SetModulation, SetPitchBend, GetMidiInterfaces, etc.
- `MidiModuleNAudio` — NAudio-based implementation

### Input (NITHemulation)
- `KeyboardModuleWPF` — wraps `RawInputProcessor.RawPresentationInput`, dispatches `RawInputEventArgs` to `IKeyboardBehavior` listeners
- `MouseReceiverModule` — mouse polling for bow control
- `PhoneTouchModule` — UDP on port 20103, parses `dev=...&phone_ip=...&touch_count=N&touch0_x=X&...`

### Network
- UDP receiver port 20100 (Nith module / webcam)
- UDP receiver port 20103 (phone touch)

## Rust rebuild plan (proposed)

### Cross-platform strategy
- **Core crate:** 100% portable Rust — no OS or GUI dependencies
- **Raw keyboard input:** abstracted behind a `KeyboardSource` trait with OS-specific adapters behind feature flags:
  - Windows: `windows-rs` Raw Input API (`RegisterRawInputDevices` + `WM_INPUT`)
  - Linux: `evdev` (`/dev/input/event*`)
  - macOS: `IOKit` HID / Quartz Event Services
- **MIDI:** `midir` (cross-platform)
- **UDP phone touch:** `std::net::UdpSocket` / `tokio` (cross-platform)
- **GUI:** egui (cross-platform)
- **Start:** Windows-first, but the `KeyboardSource` seam lets Linux/macOS adapters be added later without touching instrument logic

### Minimalism strategy
- **Core is headless:** pure library, zero GUI dependencies, runnable with no window
- **GUI is strictly an adapter:** depends on core, never vice versa
- **Dependency budget:** keep core deps minimal; no `tokio` in core unless UDP lives there
- **No over-engineering:** one `ViewModel` struct, one `render` function per GUI adapter; no event buses or actor models

### Performance strategy
- **Hot path:** key press → MIDI Note On, target sub-millisecond latency
- **No allocations in hot path:** pre-allocate key state arrays; avoid `Vec::push`/`format!` per key event
- **Single-threaded input→MIDI pipeline:** avoid mutex contention on the hot path
- **GUI:** egui immediate mode; only redraw on state change

### Crate layout (current)
```
computharp-core/          (pure Rust, no OS/GUI deps) — BUILT
├── src/
│   ├── lib.rs            # Instrument struct, process_event(), view_model()
│   ├── color.rs          # RgbaColor — GUI-agnostic color type
│   ├── filter.rs         # DoubleFilterMAexpDecaying, SegmentMapper (from NITHlibrary)
│   ├── input.rs          # RawKeyEvent, KeyboardSource trait
│   ├── keyboard.rs       # Keyboard, KKey, KeyboardId, KKeyType, KeyPressState
│   ├── layout.rs         # LayoutType, AccordionLayout, AccordionLayoutFactory
│   ├── music.rs          # AbsNotes, MidiNotes, Scale, ScaleCodes, ScalesFactory
│   └── view_model.rs     # ViewModel — the GUI seam
│
computharp-input-windows/ (windows-rs Raw Input, implements KeyboardSource) — BUILT
computharp-midi-midir/    (midir adapter, implements MidiPort) — stub
computharp-gui-egui/      (egui adapter, depends on core) — stub
```

**Main binary** wires them together:
```rust
let input = WindowsRawInput::new(hwnd)?;
let midi = MidirPort::new("Microsoft GS Wavetable")?;
let mut instrument = Instrument::new();
let view_model = instrument.view_model();
egui_adapter.render(&mut ui, &view_model);
```

### Dependency choices
| Concern | C# | Rust choice |
|---------|----|-------------|
| GUI | WPF | egui |
| Raw keyboard input | RawInputProcessor | windows-rs Raw Input API |
| MIDI output | NAudio | midir |
| UDP | System.Net.Sockets | std::net / tokio |
| Music theory | NITHdmis.Music | custom enums (computharp-core/music.rs) |
| Filters/mappers | NITHlibrary | custom (computharp-core/filter.rs) |

### Historical milestones (implementation claims, not end-to-end verification)
1. ✅ Headless core crate (music theory, keyboard, layout, view model, filters, MIDI trait, function keys) — BUILT
2. ✅ Raw input + two-keyboard discrimination (Windows) — BUILT (background thread with hidden message window)
3. ✅ MIDI output via midir — BUILT
4. ✅ GUI with key visualization, layout switching, scale selection (egui) — BUILT (key colors by note, repaint on state change)
5. ✅ Bow modes (mouse/phone), pedals, drone, octave — BUILT (octave pedal retunes held notes, drone pedal clears previous drones, fuzzy scale selection)
6. ✅ UDP phone touch input — BUILT (computharp-udp crate, port 20103)
7. 🟡 Linux evdev adapter — wired into the binary, emits Windows VK codes; requires device permissions. macOS still missing.

### Integration status
The binary now connects keyboard events to the core and the first MIDI output. The previous Windows-complete claim is unverified; several features, including phone touch, are not connected end-to-end.

### Known remaining issues
- macOS input adapter not implemented; UDP phone touch is not wired into the binary
- GUI renders keyboard rows reversed (F-row on top, Z-row at bottom) per TODOs/Issues.md

### Decisions
- **GUI:** egui (immediate-mode, desktop-native)
- **NITH libraries:** Do NOT convert wholesale. Port only the pieces Computharp actually needs, directly into the Rust crate structure, milestone by milestone. Replace NAudio with `midir`, `RawInputProcessor` with `windows-rs` Raw Input API.

### Running from VS Code
Open the workspace folder `D:\github_c87\RustComputharp` in VS Code. The `.vscode/` folder contains:

- **launch.json** — two debug configurations:
  - "Run Computharp (debug)" — launches `target/debug/computharp.exe` (F5)
  - "Run Computharp (release)" — launches `target/release/computharp.exe`
- **tasks.json** — cargo tasks:
  - `cargo build`, `cargo build release`, `cargo run`, `cargo check`
- **settings.json** — rust-analyzer configuration

**To run:** Press `F5` (debug) or select the release config from the Run panel. The preLaunchTask builds the project first.

**To run from terminal:**
```powershell
$env:PATH += ";$env:USERPROFILE\.cargo\bin"
cargo run
```

### Open questions
- Whether to keep Windows-only for milestone 1-5 or add Linux/macOS earlier