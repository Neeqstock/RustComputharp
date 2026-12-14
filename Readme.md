<p align="center">
  <img src="RustComputharp/computharp/ComputharpLogo.png" alt="Computharp logo" width="160">
</p>

# RustComputharp

Computharp, rewritten in Rust. Original project: [https://github.com/Neeqstock/Computharp](https://github.com/Neeqstock/Computharp)

A computer is already a musical instrument: it just needs the right software.
What should "playing the computer" feel like? This is my answer and
interpretation.

I've worked on Computharp on and off since 2018, putting the project aside
and returning to it from time to time.

There are still many input devices that aren't supported yet, but that I plan
to add in the future: webcams, wind controllers, and more.

Inspirations: Eigenharp, AXiS 64, Linnstrument, and all the Accessible Digital
Musical Instruments I developed during my research at the Laboratorio di
Informatica Musicale at the University of Milan.

[Watch an older Computharp demo](https://youtu.be/N1C0BRsdLoM?si=eZikazb9DQ1D49c1)
(the video shows an earlier version).

![Computharp interface](docs/computharp-screenshot.png)

## Installation

Computharp sends MIDI; it does not synthesize audio itself. Connect a MIDI
destination or route its Linux virtual output to an instrument.

Portable x86_64 packages need no Rust installation. Extract the Linux `.tar.gz`
or Windows `.zip` and use the included launcher. Optional installers create a
desktop launcher pointing to that extracted folder; reinstall the shortcut if
you move it. See the [release guide](RustComputharp/release/README.md).
Packages are available from GitHub Releases after pushing a `v*` tag, or from
the **Build and publish release** Actions workflow using **Run workflow**.
Manual runs build both platforms without publishing a release.

**Linux:** run the application in a desktop session with ALSA installed. Your
user needs access to the selected input devices under `/dev/input/event*`.
Grant access through your distribution's recommended device-permission policy:
membership in the `input` group exposes other devices' keystrokes too.
Touchpad capture is released while the terminal is open or the window loses focus.

**Windows:** physical keyboards use Raw Input; MIDI uses the system's available
ports. Raw touchpad support is not implemented yet. PMP MIDI input is separate
from that limitation. Windows hardware validation remains necessary.

## Features

Computharp turns one or two computer keyboards into an isomorphic MIDI
instrument, with touchpad and **PMP ([Poor Man's Pedal](https://github.com/Neeqstock/PoorMansPedal/))** support.

- Five play modes: **Keyboard**, **Bow**, **Pad**, **Guitar** and **Pad Hold**.
  Pad Hold plays notes without touch and retains controller values and Y-based note velocity on lift.
- Adjustable multitouch guard filters brief two/three-finger transitions so area
  gestures do not accidentally change held distance. Short two-finger gestures
  retain their distance on release; brief area gestures are filtered. Set the guard in
  **Surface > Multitouch guard**.
- SEL + AltGr toggles multitouch per player; the same controls are available as
  **Surface > Multitouch KB1 / KB2**. When off, additional fingers
  retrigger held notes in Bow, Pad and Guitar; Pad Hold keeps its note behavior.
- Multiplayer with independent modes, MIDI outputs and channels; shared scale
  and H/V rules.
- Per-play-mode controller mappings and saved configuration presets.
- Editable keypad cards (0–9 and .) and eight fixed pads per keyboard, with momentary or toggle notes and CCs.
- 24 scales/modes, interval presets, keyboard profiles and customizable display.
- Adjustable background, screen, black-key and colored-key transparency.
- Key labels: physical key names, effective note names, or chromatic scale degrees.
- Touchpad distance and area controls retain their last values after release in all touchpad-enabled
  play modes; explicit resets, mode changes and disabling multitouch clear them.
- Window size, decorations, fullscreen, maximization and transparency are restored on restart.
  Minimized state is restored when the window manager reports it.
- Live levels and contextual menu previews.
- Independent keyboard assignments, octave and transpose; one device cannot
  occupy both KB1 and KB2.
- Keyboard mode uses fixed velocity 127 and full Volume/Expression on entry.
  Guitar holds one note per physical row without implicit sustain.
- Touchpad and PMP have separate per-mode mappings; shared MIDI destinations
  follow the last touch. X/Y plots show the current touch geometry.
- Presets support import/export, duplication and renaming. Display preferences,
  keyboard assignments, scale and H/V are autosaved; general reset preserves
  saved presets.

## Getting started

Press **Insert** on a keyboard to assign KB1 or **Delete/Canc** to assign KB2.
Repeat the assignment key to unassign; use another keyboard to replace the slot.

| Key | While playing |
| --- | --- |
| Esc | Toggle terminal focus / playing |
| SEL + Esc | Toggle keyboard background capture (off by default) |
| SEL + AltGr | Toggle multitouch for this player |
| SEL + Menu | Toggle window decorations (borderless) |
| SEL + Shift + Menu | Toggle borderless fullscreen |
| SEL + Shift + Esc | Toggle transparency without changing its levels |
| Left / Right | Transpose the originating keyboard |
| Up / Down | Change its octave |
| Right Ctrl (SEL) + note | Select the scale root, retaining its type |
| Numpad 0–9, ., /, *, -, +, Home, End, Num Lock, Enter | Send configured MIDI notes or CCs |
| SEL + numpad + / - | Next / previous scale type, with contextual scale list |
| SEL + numpad * | MIDI panic/reset, including inside the terminal |
| SEL + PMODE | Cycle Keyboard, Bow, Pad, Guitar and Pad Hold |
| Space | Octave pedal |
| Backspace / TOUCH | Hold a virtual touch in Bow, Pad or Guitar; Note On/Off only, velocity 127 |
| Release Left Ctrl (DRONE) | Replace the drone with the other currently sounding notes |
| Page Up / Down | Previous / next card for that keyboard |
| SEL + Page Up / Down | Cycle MIDI destinations when no notes are active |

While SEL is held, keyboard labels show scale roots and the active alternate
shortcuts for that keyboard; the other keyboard keeps its own labels.
The main panel is centered when the window is larger than the interface.

In the terminal, **numpad 1..9 and 0 select and activate** numbered entries;
the tenth entry is displayed as **0**, at the end. Up/Down move; Left/Right edit
values. Enter opens or confirms, and Backspace goes back. Numpad +/- changes
values, with larger steps where supported.
Hold arrows or numpad +/- for rapid scrolling; notes, modifiers and Enter do not
repeat menu actions. Left/Right repeat only when editing a value. Repetition stops
on release, text entry, terminal exit or focus loss. Esc returns to playing or
cancels a text prompt. In text prompts, Left/Right move the cursor and Backspace
deletes before it. While playing, the terminal stays visible in grey and
retains its submenu, selected row and unapplied edits. Esc focuses it again.
Keyboard input stops on window focus loss by default, releasing notes and
modifiers. While focused, **SEL + Esc** enables/disables background keyboard
capture without changing terminal focus. This opt-in lasts only for the current
session; touchpad capture still requires window focus.
Panic stops notes/drone, clears sustain and resets controllers without changing
the scale or mappings. Release held note keys and controller contacts to rearm.

### Musical presets

In **Music > Layout preset**, choose:

| Preset | H | V |
| --- | ---: | ---: |
| Computharp | 1 | 3 |
| Accordion C | 3 | 1 |
| Accordion B | 3 | -1 |
| Guitar/Bass | 1 | 5 |
| Wicki-Hayden | 2 | 5 |
| Violin/Mandolin | 1 | 7 |
| GRUB | 4 | -1 |

H moves right by semitones; V moves up one keyboard row. Other combinations
show **Customized**. H supports -7..7 and V -12..12, never zero.
These are interval adaptations, not replicas of staggered accordion or
hexagonal button geometry. Guitar/Bass uses regular fourths.

In **Music > Row offsets**, adjust the Z, A, Q, 1 and F1 rows independently
from -12 to +12 semitones. Both keyboards share these settings. A key's pitch
is `base + column × H + row × V + row offset`; offsets change notes, not
physical key positions, and irregular offsets may break strict isomorphism.
Nonzero offsets show the layout as **Customized**. Selecting a built-in layout
resets offsets to zero; editing H or V preserves them.

### Configuration

In **Transparency** (terminal shortcut **0**), adjust the background, little
screens, black keys and non-black keys independently from 0% (opaque) to 100%
(transparent). The key's unpressed color determines which setting applies,
including for each half of a custom-colored keypad key.
Use **Transparency on/off** in the same menu to disable or restore all four
levels without changing them. **Wood border** independently shows or hides the
outline around the wood; its opacity follows the background transparency.
The settings are autosaved and included in complete presets. To see a window or
visualizer behind a screen or key, also make the background transparent: the
wood texture sits beneath the controls. Text, borders and menu highlights remain
visible; key fills, including pressed-key colors, become transparent. These
settings do not make black pixels in images or text transparent. Contrast can
depend on what is behind the window.
Transparency requires a desktop compositor and does not make the window
click-through. Place the visualizer behind Computharp using the desktop.

Linux settings: `$XDG_CONFIG_HOME/computharp/touchpad.conf`, or
`~/.config/computharp/touchpad.conf`. Windows: `%APPDATA%\computharp\touchpad.conf`.
Named configurations live in the adjacent `mappings` directory. They include
play modes, multiplayer channels, mappings, MIDI device selections, keyboard
assignments and display, scale, intervals, octave and transpose. External
patchbay wiring is not stored. Devices must be available when restoring a
preset. Older mapping-only presets remain compatible.

In **MIDI out > Controller mapping**, select Touchpad or PMP to edit its bank.
In **Surface**, the same controller choice selects independent **Invert X/Y**
options. Both inversions are saved, including in mapping presets. Existing
settings and presets retain their original six source/mode output banks.

In **Keyboard > Multiplayer**, enable the two-player routing and choose
different output channels and a mode for each player. In **Keyboard > Keypad cards**
(navigate to the last row with arrows), create, duplicate, rename, delete,
reorder, transfer and activate cards. Each keyboard must retain at least one.
The editable active names appear in the MUSIC status panel, between layout and
H / V, separately for KB1 and KB2. Use **Rename card** to edit a name. Page Up/Down cycles that
keyboard's cards; the bottom-right context lists that keyboard's card names and
highlights the active card. This also works inside menus except while typing;
the keypad editor follows the keyboard and card selected. The cards menu shows the full ordered list and
tracks selection, reordering and transfers. Switching releases the old card's
controls without stopping the fixed pads. In **Keyboard > Numpad MIDI**, select KB1 or KB2 and configure each pad's
action, number, velocity or CC values, and momentary/toggle behavior. Numpad
settings, multiplayer channels and modes are saved in configuration presets.
The **Editor** row switches between active card keys and the separately stored
fixed /, *, -, +, Home, End, Num Lock and keypad Enter keys.
In **Keyboard > Key labels**, choose physical key names, effective note names
or scale degrees. Degrees use the selected tonic and major-scale intervals
(`1`, `♭3`, `♯4`, etc.), regardless of mode, and follow transpose and octave.
Without a tonic or playable pitch, the degree is `-`. This choice is saved in configurations.
For a CC pad, open **CC behavior** to enable or disable its press and release
messages independently. To trigger a loopstation once per press, use
**Momentary**, enable **Send on press** and disable **Send on release**.
Choose **Bank** or **Program** as a keypad action to select Previous, Next or
a specific value. Bank changes send CC0 followed by the current Program Change.
In **Keyboard > Numpad routing & look**, choose a MIDI channel and output for
each keypad. Pads may share a CC: their messages are independent and the last
message sent sets its value. Conflicts with controller output mappings are rejected.

In the same menu, set **Editor** to **Fixed keys** to edit a fixed key's name
and palette or custom RGB color. Keypad Enter confirms menus instead of sending
MIDI while the menu is open; Num Lock may also change the system's Num Lock state. Fixed keys remain
the same when cards change. To move a card binding, choose **Active card keys**,
select the source key, then use **Swap card keys** and confirm the target.
Bindings, settings, names and colors swap together. KB1 and KB2 have independent
labels and colors, saved with each configuration.

Each pad can use a fixed value or an X/Y axis for note velocity or CC on/off
values. KB1 uses the touchpad and KB2 uses PMP, including in single-player.
See the user guide for touch and release behavior.

On Linux a single Computharp ALSA output client always exposes KB1 and KB2,
including outside multiplayer. Connect them in a patchbay; actual grouping
depends on the patchbay and any ALSA/PipeWire bridge. In **Keyboard > Numpad
routing & look**, select KB1 or KB2 and change **MIDI output** from **Follow
KB1/KB2** to **Independent keypad output**. An additional **KB1 keypad** or
**KB2 keypad** source then appears in the same client. Each choice is saved
with configurations and can be changed independently. Switching back removes
the keypad source and its patchbay connections; wiring is not saved by Computharp.
Older unsupported keypad and player routes are removed with a warning while
keypad channels are preserved. A selected direct destination receives the keyboard streams
in addition to patchbay subscriptions, so routing the same synth both ways
can duplicate messages. Independent keypad sources only send to their own
patchbay subscriptions. On Windows, select existing MIDI destinations.

For routing, PMP input semantics and capture details, see the
[complete user guide](RustComputharp/release/README.md).

## Building and testing

The Rust workspace lives in [RustComputharp](RustComputharp).
Use stable Rust with edition 2024 support. Linux builds need `pkg-config` and
ALSA development headers; Windows builds use the Windows toolchain.

```sh
cargo build --manifest-path RustComputharp/Cargo.toml --locked -p computharp
cargo test --manifest-path RustComputharp/Cargo.toml --locked --workspace
```

Hardware tests are ignored by default. Do not enable them on a shared machine:
some open MIDI endpoints or exclusively capture a touchpad.

The application crate is a normal tracked directory, not a nested Git
repository. Local legacy C# files are ignored; the Rust sources and required
logo, icon, light-wood texture and original asset license are tracked.
NITH reference projects and the legacy application are not Rust build dependencies.

## License and next work

The repository's application license is [AGPL v3](LICENSE); original referenced
projects retain their own licenses. The UI embeds original **Hack 3.003**, not
Nerd Fonts, under its [MIT/Bitstream Vera notices](RustComputharp/computharp-gui-iced/assets/fonts/Hack-LICENSE.md).
Redistributed packages must retain these notices and provide corresponding
source as required by the application license.

- [License audit and release checks](TODOs/Font%20License%20Audit.md)
- [Windows touchpad plan](TODOs/Windows%20Touchpad%20Plan.md)
- [Future ideas](TODOs/Future%20Ideas.md)
- [Interface roadmap](TODOs/Interface%20and%20System%20Overhaul.md)
