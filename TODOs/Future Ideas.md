# Computharp: future ideas

These are proposals, not implemented features or a committed release schedule.
The current single-contact musical behavior must remain available.

## Independent player scales and layouts

- Explore separate scale, root and H/V layout settings for each musician in
  multiplayer, while retaining a shared setting as an option.

## Bow redesign: a clean-sheet proposal

Treat Bow as a **virtual bowed string**, rather than directly translating noisy
position differences into MIDI expression.

1. Separate input acquisition, movement estimation and musical articulation.
   Use monotonic timestamps and actual elapsed time, never frame counts.
2. Choose a bowing axis (initial proposal: horizontal). Motion across that axis
   drives speed; vertical position can optionally represent pressure. Do not
   interpret every vertical adjustment as a faster bow stroke.
3. Reject timestamp jumps, stale samples and palm/noise spikes. Use a small
   movement threshold with hysteresis and a short robust speed estimator.
   Resting a finger should not produce accidental sound.
4. Map speed through a calibrated response curve with a clear useful range,
   instead of a steep linear gain that immediately saturates.
5. Use an expression envelope with separate attack/release times. Initial
   experiments: 5-15 ms attack and 50-150 ms release, to be measured and tuned,
   not hard-coded as final musical behavior.
6. Model contact, moving, reversing and resting explicitly. Reversing a stroke
   should stay legato by default; optional re-articulation could create a new
   attack. Lifting, disconnecting or losing focus must always stop/reset safely.
7. Keep key selection and bow expression independent. Consider a movement-gated
   attack so that placing a finger alone does not trigger a transient. Note On
   velocity must remain nonzero; continuous dynamics belong to expression.
8. Feed the existing MIDI guard. Never emit a pitch-bend/CC stream on every
   sensor sample. Provide recorded-input fixtures and numerical response plots,
   then validate the feel with a player.

Prototype this behind a selectable Bow behavior; keep the existing mode until
the replacement is musically validated. Share processing between touchpad and PMP,
with device-specific calibration rather than device-specific musical logic.

## Musical multitouch

- A separate **Touchpad Poly** mode: one contact per scale note.
- Existing modes already use extra fingers for distance/area control. Keep
  per-contact notes confined to a separate future Poly mode.
- Initially share expression; genuinely independent per-note dynamics would
  require MPE or channel allocation and compatible synthesizers.
- Define stable contact ownership, release behavior and primary-contact handoff
  before implementing sound generation.

## Simulated modulation through pitch bend

- A vibrato substitute for synths that do not support modulation CC.
- Investigate unipolar/bipolar motion, depth in fractions of a semitone and a
  configurable maximum frequency; X/mod could control depth or rate.
- Respect the synth's configured pitch-bend range and MIDI bandwidth.
- Center bend on lift/reset/mode changes. Do not implement until the rate budget,
  musical behavior and compatibility have been evaluated.

## Webcam and other NITH controllers

- Integrate **NITHwebcamWrapper** as an external input producer, without editing
  or bundling its original project. Prefer a documented MIDI/UDP transport.
- Verify its actual protocol, field units, timestamps, update rate and licensing
  before designing the adapter; do not assume the legacy decoder covers it.
- Map usable tracking signals to the same normalized control inputs used by PMP
  and the touchpad. Add a calibration/diagnostic view and configurable mappings.
- Support other NITH controllers through explicit capabilities and transport
  adapters, not special cases inside the instrument core.
- Show camera/tracking state clearly. Require explicit camera activation; no
  recording by default. Lost tracking, stale packets or disconnects must release
  notes and reset mapped controls.
- Preserve each upstream project's license and its independent repository.

## Interface experiments

- A brief, skippable BIOS/POST-style startup.
- A blinking cursor and `computharp>` prompt.
- A tmux-like live status line.
- Optional text commands such as `mode dorian` or `map load live`.
- A fading XY trail.
- Optional amber/green terminal themes.

## Platform work

Windows touchpad support is active planned work, not a speculative musical idea:
see the [dedicated plan](Windows%20Touchpad%20Plan.md).
