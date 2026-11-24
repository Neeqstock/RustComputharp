# Computharp — Rust Rebuild

## Project identity
Computharp is a software MIDI controller that turns PC keyboards into a musical instrument. It distinguishes between **multiple physical keyboards** and assigns controls to them independently (e.g. left hand on one keyboard, right hand on another). The layout is isomorphic: each key row is a "string" tuned by a configurable interval (default 3 semitones). Touchpad/mouse or phone touch acts as a violin bow for pressure control.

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

### Milestones
1. ✅ Headless core crate (music theory, keyboard, layout, view model, filters, MIDI trait, function keys) — BUILT
2. ✅ Raw input + two-keyboard discrimination (Windows) — BUILT (background thread with hidden message window)
3. ✅ MIDI output via midir — BUILT
4. ✅ GUI with key visualization, layout switching, scale selection (egui) — BUILT (key colors by note, repaint on state change)
5. ✅ Bow modes (mouse/phone), pedals, drone, octave — BUILT (octave pedal retunes held notes, drone pedal clears previous drones, fuzzy scale selection)
6. ✅ UDP phone touch input — BUILT (computharp-udp crate, port 20103)
7. 🟡 Linux evdev adapter — BUILT (computharp-input-linux, in workspace, emits Windows VK codes; needs `input` group; not yet wired in main.rs). macOS still missing.

### All milestones complete on Windows
The app builds and runs. Keys light up with note colors, two keyboards can be assigned (Insert=Primary, Delete=Secondary), MIDI notes are sent, bow modes work, pedals work, scale selection toggles major/minor.

### Known remaining issues
- macOS input adapter not implemented; Linux adapter not yet wired into `computharp/src/main.rs` (main currently only uses Windows input/UDP types)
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