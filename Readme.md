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

- Four play modes: **Keyboard**, **Bow**, **Pad** and **Guitar**.
- Multiplayer with independent modes, MIDI outputs and channels; shared scale
  and H/V rules.
- Per-play-mode controller mappings and saved configuration presets.
- Twelve MIDI numpad pads per keyboard, with momentary or toggle notes and CCs.
- 24 scales/modes, interval presets, keyboard profiles and customizable display.
- Touchpad distance and area controls, live levels and contextual menu previews.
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
| Esc | Open/close the terminal |
| Left / Right | Transpose the originating keyboard |
| Up / Down | Change its octave |
| Enter + note | Select the scale root, retaining its type |
| Numpad 0–9, . and / | Send configured MIDI notes or CCs |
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
MIDI**, select KB1 or KB2 and configure each pad's
action, number, velocity or CC values, and momentary/toggle behavior. Numpad
settings, multiplayer channels and modes are saved in configuration presets.
For a CC pad, open **CC behavior** to enable or disable its press and release
messages independently. To trigger a loopstation once per press, use
**Momentary**, enable **Send on press** and disable **Send on release**.
In **Keyboard > Numpad routing & look**, choose a MIDI channel and output independently
for each keyboard's numpad; **Keyboard** follows that keyboard's routing, as
in older configurations. Conflicting CC assignments on the same output and
channel are rejected.

In the same menu, select a keyboard and key to give it a name and a palette or
custom RGB color. KB1 and KB2 have independent labels and colors, saved with
each configuration.

Each pad can use a fixed value or an X/Y axis for note velocity or CC on/off
values. KB1 uses the touchpad and KB2 uses PMP, including in single-player.
See the user guide for touch and release behavior.

On Linux, multiplayer creates two virtual outputs for KB1 and KB2; connect
them to instruments in your MIDI patchbay. On Windows, select two existing
destinations (for example loopback ports), then use each keyboard's Page
Up/Down to change its destination while all notes and controllers are released.
For independent numpad outputs, Linux creates a dedicated virtual source per
keyboard for connection in a MIDI patchbay. On Windows, select existing MIDI
outputs; an independent numpad output cannot also be used by a keyboard or the
other numpad. Select **Keyboard** to share that keyboard's output instead.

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
