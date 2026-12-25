# Computharp: development guide

## Scope and references

This directory is the Rust workspace. NITH projects and the legacy Computharp
application are read-only references, not build dependencies or commit targets.
Do not edit, stage, commit or reset their local changes. The parent repository
ignores `NITH*/`, `Computharp/` and `OLD_Computharp/`; reference gitlinks have been
removed from its index without deleting local directories.

The Rust application's `computharp/` directory is tracked normally. Its local
legacy C# files are ignored, while Cargo.toml, src, the required logo/icon/wood
assets and their original license are included. Do not recreate a nested Git
repository or stage the ignored reference files.

## Architecture

- `computharp-core`: headless instrument, music, keyboard assignment, terminal
  model, normalized touch processing and MIDI output guard.
- `computharp-input-linux`: evdev keyboards and type-B touchpad frames.
- `computharp-input-windows`: keyboard Raw Input; touchpad support is planned.
- `computharp-midi-midir`: MIDI output and Windows input; Linux input uses ALSA
  directly to avoid the legacy midir worker's timestamp panic.
- `computharp-gui-iced`: presentation only, embedded unpatched Hack 3.003.
- `computharp`: app lifecycle, focus/capture, settings and mapping files.
- `computharp-udp`: legacy transport code, not connected to the app.

## Behavior to preserve

- KB1/KB2 assignments toggle, replace and move exclusively between slots.
  Linux prefers stable by-id/by-path aliases; fallback event paths may change.
  Menu + R refreshes keyboard discovery while retaining assignments and releases
  held keyboard notes; Windows Raw Input discovers new keyboards automatically.
- Keyboard mode is direct fixed-velocity polyphony. The internal `Off` variant
  retains its historical name; its visible name is Keyboard.
- Shared mapping banks own note modes and cards; solo, KB1 and KB2 select
  banks independently. Defaults are Piano, Guitar, Pad, Pad Hold and Bow.
  Bow uses Pad note behavior with onset Y velocity and swipe-speed pressure.
  PMP/touchpad share normalized processing with independent gesture states.
  Cards use explicit physical sources; KB2 interprets Touchpad sources as PMP.
  Both can be active; shared MIDI destinations follow the latest actual contact
  onset, restoring the other active source's cached value on release.
  Axis inversions are independent per source and persistent.
  No extra per-contact notes or automatic primary-contact handoff.
- The saved Touchpad/PMP swap exchanges mapping roles only in singleplayer;
  physical parsers, axis inversions, input plots and MIDI port selections stay
  physical. Multiplayer ignores the preference without clearing it.
- Menu (Apps) + I/M/A/C selects Instrument/Mapping/Arpeggiator/Clock;
  Menu + S opens MIDI Bank Select for the originating keyboard.
  Menu + Q toggles the live quantizer and Menu + D toggles Drums per keyboard.
  Menu + F/W/X/T/B controls fullscreen/frame/multitouch/transparency/background
  capture. Modifiers belong to the originating keyboard. Do not revive AltGr
  view shortcuts, F11/F12 aliases or the former SEL window/capture bindings.
  Mapping bank shortcuts display Map > / Map <, not MIDI Bank labels.
- Optional multiplayer routes KB1/touchpad and KB2/PMP to distinct MIDI
  outputs and channels and independent play modes, modifiers, drones and note state.
  Scale and H/V remain shared.
- Drums uses a shared library of per-key MIDI layouts with independent KB1/KB2
  selections and outputs. Preserve the active play mode's gate and velocity,
  bypass the arpeggiator, and quantize drum events when enabled. Global arp
  combines melodic keys and routes through the activating keyboard; individual
  arp and live quantization can run concurrently.
- Linux multiplayer exposes two named virtual ALSA MIDI outputs; Windows uses
  two existing destinations. Route delayed controller messages by their
  originating player, and silence old outputs before changing routing.
- Optional MIDI Clock output sends only the shared internal clock, at 24 PPQN
  on its own timing thread; preserve its phase with the shared clock origin and
  report missed pulses instead of silently drifting.
- Two touchpad contacts drive clipped normalized distance; three or more drive
  convex-hull area instead. Mapping cards route these sources through the output
  guard; default banks have no distance/area cards. Card release behavior independently
  holds each value or sends its saved 0-127 default on last-finger lift.
  Focus suspension preserves area/distance rather than invoking controller panic.
  PMP can supply distance/area through optional CCs and a finger-count CC;
  old settings/presets default those input CCs to Disabled.
- Guitar uses last-held-key priority/fallback per physical keyboard row.
  Empty rows stop immediately; only explicitly latched Drone notes sustain.
- Backspace/TOUCH is a virtual note gate in Bow/Pad/Guitar: velocity 127,
  no control messages, and it coexists with physical sources/KB1+KB2 touch keys.
  Keyboard stays direct. Terminal Backspace still navigates/edits.
- Numpad * is global MIDI panic, even while typing a menu field. Stop notes/drone,
  send sustain/all-sound/all-notes/controller resets, restore volume/expression,
  preserve scale/mapping preferences, and block old keys/contacts until release.
- Each keyboard's numpad digits, decimal and divide send momentary/toggle notes or CCs.
  Preserve note ownership per channel, reject same-channel CC conflicts, and
  reset active mappings safely on menu, focus, routing and assignment changes.
  Axis-driven pads use KB1 touchpad or KB2 PMP, require real touch in touch
  modes, and cancel queued live CC values before release or safety resets.
- Entering Keyboard sends Reset All Controllers and full CC7/CC11, centers
  bend, resets modulation/pressure, and cancels pending surface values before
  velocity-127 notes. Controller-specific errors must not stop the other source.
- Drone latches/replaces sounding pitches on Left Ctrl release. Borders match
  exact effective pitches, not pitch classes. Normal touch lift silences but
  remembers a drone; safety resets and mode changes clear it.
- Touch lift/reset, mode change, input loss, focus loss and terminal entry must
  not leave stuck notes or stale control messages.
- Capture only while selected, focused and outside the terminal. Esc toggles
  play/terminal; it is not a global capture shortcut.
- Terminal numpad digits select and activate. Arrows select/edit; Enter
  confirms; 0/Backspace goes back; Esc cancels a text prompt or closes.
  Keep numbered menus within the ten numpad shortcuts (1-9 and 0); use submenus
  for additional controls. Surface mapping cards own their release settings.
- Scale-root shortcuts retain scale type. SEL + numpad +/- cycles the originating
  player's mapping banks in instrument and editor views. Musical
  H/V and five row pitch offsets are shared by both keyboards; H/V exclude zero.
  Offsets are -12..12 and default to zero; named presets reset them to zero.
  Ctrl+Shift+numpad +/- cycles built-in and saved H/V layouts without changing
  scale or row offsets, repeating while held, or latching a drone on Ctrl release.
  Music > 7 saves named H/V pairs; preserve the saved library on General reset.
- Enter + BOW cycles mapping banks; Enter + number selects the note's scale root
  without altering H/V. Space is a momentary octave pedal (per player in multiplayer) and must
  reconcile held notes on transitions, including overlapping pitches.
- MUSIC retains the last effective note key pressed, ignoring menu/selectors.
- White press/assignment highlights override colored/neutral note palettes.
  Idle legends choose white/black using actual sRGB luminance contrast.
  Only the main frame has a light outline. Bars/XY are borderless; multitouch
  geometry is a white line or lightly filled convex polygon.

## Persistence and errors

Working preferences are in the user configuration's `computharp/touchpad.conf`.
Configuration JSON v2 includes working settings, solo and multiplayer modes and
channels, mappings, keyboard display and assignments, scale, H/V, octave and
transpose and MIDI input/output selections. External patchbay routes are not
stored.
Mapping JSON v1 remains mapping-only and preserves unrelated settings on load.
General reset restores active defaults after confirmation and preserves presets.
Unknown/duplicate/invalid settings and invalid mappings must be reported.
Preserve atomic writes, no-overwrite import/export and explicit UI error messages.

On Linux a virtual output is created if no MIDI destination exists at startup.
Output cycling refreshes destinations only
when notes are inactive. The shared output guard is 10-100 messages/sec; note
events and reset values bypass it. Pitch bend returns to center on reset.
PMP's internal `pfp` module/config keys remain for backward compatibility;
user-facing labels and the virtual port are named PMP.

## Validation

Run from this workspace:

```sh
cargo check --workspace --locked
cargo test --workspace --locked
cargo build -p computharp --locked
```

Tests requiring hardware are ignored by default. Do not enable them or acquire
input devices on a shared system without permission. A successful Linux build
does not certify Windows input or musical feel. Manual testing belongs to the user.

Keep font notices in release packages. See the
[license audit](../TODOs/Font%20License%20Audit.md),
[Windows plan](../TODOs/Windows%20Touchpad%20Plan.md) and
[future ideas](../TODOs/Future%20Ideas.md).
