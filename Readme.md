# Computharp

Computharp turns one or two physical computer keyboards into an isomorphic
MIDI instrument. Play notes directly, or shape them with a touchpad or a PMP
MIDI controller. A keyboard-driven terminal keeps settings out of the way.

## Features

- Independent keyboard assignments, octave and transpose; one device cannot
  occupy both KB1 and KB2.
- Four play modes: **Keyboard**, **Bow**, **Pad**, **Guitar**.
- Optional multiplayer: KB1/touchpad and KB2/PMP have independent play modes,
  MIDI outputs and channels; scale and H/V remain shared.
- Keyboard: fixed velocity 127 and full Volume/Expression on entry.
- Touchpad and **PMP (Poor Man's Pedal)** work simultaneously with separate
  per-mode mappings. Shared MIDI destinations follow the last touch.
- Guitar: one held note per physical keyboard row, without implicit sustain.
- Touchpad distance (two fingers) and convex area (three or more), with
  independent MIDI output bindings and white XY geometry.
- 24 musical scales/modes, independent root selection and interval presets.
- Per-play-mode MIDI output mapping to CC, channel pressure or pitch bend.
- Saved configuration presets with import/export, duplication and renaming.
- Separate per-keyboard numpad mappings for momentary or toggle MIDI notes
  and CCs, with scale selection retained as the default.
- Physical keyboard profiles and national legends, optional note names,
  adjustable color intensity and a neutral gray/black scheme.
- Live levels, XY plots, contextual menu previews and the last note pressed.
- Autosaved display preferences, keyboard assignments, scale and H/V rules;
  a confirmed general reset keeps saved configuration presets.

## Getting started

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

Press **Insert** on a keyboard to assign KB1 or **Delete/Canc** to assign KB2.
Repeat the assignment key to unassign; use another keyboard to replace the slot.

| Key | While playing |
| --- | --- |
| Esc | Open/close the terminal |
| Left / Right | Transpose the originating keyboard |
| Up / Down | Change its octave |
| Enter + note | Select the scale root, retaining its type |
| Numpad note selectors | Select the scale root, or send configured MIDI |
| Numpad + / - | Next / previous scale type, with contextual scale list |
| Numpad * | MIDI panic/reset, including inside the terminal |
| Enter + BOW | Cycle Keyboard, Bow, Pad and Guitar |
| Space | Octave pedal |
| Backspace / TOUCH | Hold a virtual touch in Bow/Pad/Guitar; Note On/Off only, velocity 127 |
| Release Left Ctrl (DRONE) | Replace the drone with the other currently sounding notes |
| Page Up / Down | Cycle MIDI destinations when no notes are active |

In the terminal, **numpad 1..9 selects and activates** a numbered entry.
Arrows move/edit; Enter activates/confirms; numpad +/- gives larger steps where
supported. Numpad 0 or Backspace goes back; Esc closes or cancels a text prompt.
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

H moves right by semitones; V moves up one keyboard row. Other combinations
show **Customized**. H supports -7..7 and V -12..12, never zero.
These are interval adaptations, not replicas of staggered accordion or
hexagonal button geometry. Guitar/Bass uses regular fourths.

### Configuration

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
different output channels and a mode for each player. In **Keyboard > Numpad
MIDI**, select KB1 or KB2, switch Scale/MIDI, and configure each digit's
action, number, velocity or CC values, and momentary/toggle behavior. Numpad
settings, multiplayer channels and modes are saved in configuration presets.
Conflicting CC assignments on a shared channel are rejected.

On Linux, multiplayer creates two virtual outputs for KB1 and KB2; connect
them to instruments in your MIDI patchbay. On Windows, select two existing
destinations (for example loopback ports), then use each keyboard's Page
Up/Down to change its destination while all notes and controllers are released.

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
