# Computharp

Release packages contain the application executable and this guide. The Linux package is a `.tar.gz`; the Windows package is a `.zip`. Both target x86_64.

## Linux

1. Extract the archive.
2. Ensure the system has ALSA runtime libraries and a desktop session.
3. Make sure your user can read the keyboard devices under `/dev/input/event*`. Access through the `input` group grants broad access to keystrokes; use the device-permission method recommended by your distribution.
4. Connect or start a MIDI output before launching the application.
5. Run `./computharp` from a terminal.

For KDE Plasma desktop launchers, name the launcher `computharp.desktop` and
set `StartupWMClass=computharp`, with `Icon` pointing to the Computharp logo.
The app embeds that logo as its window icon and uses `computharp` as its X11
window class and Wayland application ID, so Plasma can associate the running
window with the launcher. Restart the app after updating it.

## Windows

1. Extract the archive.
2. Connect or start a MIDI output before launching the application.
3. Run `computharp.exe`.

The Windows package is compiled on a GitHub-hosted Windows runner. Availability of a build does not imply testing with every keyboard, MIDI device, or driver. UDP phone-touch input is not currently connected to the application.

## MIDI output mapping

The pinned **MIDI OUT** controls map outgoing messages independently of the
**MIDI IN** channel/X-Y mapping. Each PFP and touchpad play mode saves its own
output mapping:

- **Expression** (labelled **Y** in touchpad modes) takes bow speed or pad/guitar Y.
- **X/mod** takes pad/guitar X when **Enable pad/guitar X output** is checked;
  it is inactive in bow modes.
- Each source has a dropdown with **Disabled**, **Pitch bend**,
  **Channel pressure (Aftertouch)** and every **CC0-CC127** in numeric order.
  CC meanings appear in parentheses, such as **CC1 (Modulation wheel)**,
  **CC7 (Channel volume)** and **CC74 (Brightness)**. Undefined entries and
  fine-resolution LSB controllers are identified too. Two enabled sources
  cannot share the same destination.
- **Apply** saves and activates both selections. **Reset** restores only the
  current mode's output to Expression -> CC11 and X/mod -> CC1, and saves it.
  Applying/resetting stops current touch notes; lift and retouch afterward.
- Pitch bend is bipolar: control value 0 sends full bend down (-8192), 64
  sends neutral (0), and 127 sends full bend up (+8191). The synthesizer sets
  the actual bend range in semitones. Lift, pause, disconnect, mode changes
  and disabling X output return mapped bend to neutral immediately.
- Notes, note velocity and their output channel are unchanged. Mapped controls
  still share the output **Guard** rate limit. Neutral resets bypass it.

Output mappings share the existing settings file with input mappings, touchpad
settings and the rate limit. Older files retain CC11/CC1 defaults. The level bar
shows the applied expression destination; unapplied edits do not change it.

CC names follow the [MIDI Association's controller assignments](https://midi.org/midi-1-0-control-change-messages);
the receiving synthesizer may assign different meanings. Selecting an entry
still sends a single raw 7-bit CC: LSB, bank-select, RPN/NRPN and velocity-prefix
entries do not automatically generate the additional messages those protocols
need. CC120-127 are channel-mode commands, not continuous sound parameters;
they can stop notes or reset/change the synthesizer's mode, so selecting one
shows a warning. Use these special-purpose CCs only when the receiver expects them.
Saved mapping formats and MIDI output behavior are unchanged.

## PedalForPoors (PFP)

Start the PFP desktop receiver. On Linux, Computharp automatically exposes and
selects the ALSA MIDI destination **Computharp:PFP input** while running. Route
PFP's MIDI output to that destination in your MIDI patchbay. PipeWire must
bridge ALSA MIDI for the port to appear in its graph; `aconnect -i` lists ALSA
destinations directly. Computharp does not create a native JACK port.
Linux input uses local monotonic receive timestamps and accepts ALSA events
without real-time timestamps, including directly routed and tick-stamped events.

Alternatively, Computharp can subscribe to an existing MIDI source. On Windows,
`midir` cannot create a virtual MIDI input: use a loopback driver and select its
receiving port in Computharp. Keep the PFP input separate from Computharp's
synthesizer output to avoid MIDI feedback.

1. Assign the primary/secondary keyboards using Insert/Delete.
2. On Linux, leave **Computharp:PFP input (virtual)** selected and connect PFP to
   it. To subscribe to an existing source instead, click **Refresh** next to
   **PFP input**, then select the receiver/loopback. Only one input is active.
3. Select **PFP bow**, **PFP pad** or **PFP guitar** under **Play mode**. The BOW
   keyboard key cycles Off, PFP bow/pad/guitar and Touchpad bow/pad/guitar.
4. In the pinned **MIDI IN** panel, enter the receiver's MIDI channel (1-16),
   X CC and Y CC (0-127), then click **Apply**. Alternatively, click **Learn X**
   or **Learn Y** and move that controller control: the next valid CC message
   sets its CC and the channel. X and Y must use distinct CCs.

Each PFP mode has its own mapping, saved automatically after **Apply** or a
successful Learn and restored on launch. Switching modes (including with the
BOW key) loads that mode's mapping. **Reset** restores only the current mode
to channel 1, X CC40 and Y CC41, cancels Learn and unapplied edits, and saves
the reset. These defaults are not a verified PFP preset. Applying, learning
or resetting clears PFP touch and stops its sounding notes without reconnecting
the MIDI input.

Mappings share the existing settings file: `$XDG_CONFIG_HOME/computharp/touchpad.conf`
(or `~/.config/computharp/touchpad.conf`) on Linux and
`%APPDATA%/computharp/touchpad.conf` on Windows. Older files without mappings
use the defaults. Read/write errors appear in the pinned output bar and terminal.

The **MIDI IN** panel is pinned to the bottom of the window in a white rectangular
frame and remains visible when you scroll. It flashes **RECEIVING** for 250 ms on incoming MIDI, counts received
messages (including repeated values), and shows the latest message. This
activity display is before channel/CC filtering: for example, `ch 5 CC74 = 96`
proves reception even if the PFP mapping expects channel 1, CC40/41. Other message
types are shown as hexadecimal bytes; SysEx shows only a three-byte prefix.
It works independently of play mode, held keys and touch.

The panel also shows X/Y level bars (0-127), touch On/Off with the incoming note
number, and the last incoming Note On velocity. These controls follow the
applied channel/CC mapping, not unapplied edits. X/Y and velocity retain their
last values after lifting; `-` means no matching value has arrived yet.
Disconnecting or applying a mapping clears the indicators. Touch reflects
received Note On/Off, so it remains On if the musical onset times out waiting
for Y.

The input is single-touch, with 7-bit X/Y values. A positive-velocity Note On is
touch onset; matching Note Off or Note On with velocity zero is release. The
incoming note number identifies the touch, not the output pitch. X/Y should
arrive around Note On: Computharp accepts Y received up to 20 ms before onset,
or waits up to 20 ms afterward for a fresh Y before sounding notes.
Missing Y displays an error and cancels that touch; lift and touch again after
checking the mapping. Older coordinates are not reused, and lift clears the
coordinate cache. Repeated Note On for the same active touch does not restart
notes or interrupt guitar sustain.

### Matching PFP pad to Touchpad pad

There are two separate mappings; do not put synth destinations into the input
mapping:

1. Select **PFP pad** and the input receiving the smartphone's MIDI.
2. In **MIDI IN**, use **Learn X** while moving horizontally and **Learn Y**
   while moving vertically. Verify the learned CCs are distinct and match the
   phone's profile. Learning also selects the received channel; CC40/41 are
   only defaults, not a verified PedalForPoors preset.
3. In **MIDI OUT**, copy the destinations used by **Touchpad pad**. Defaults
   are **Expression/Y -> CC11 (Expression)** and **X/mod -> CC1 (Modulation)**.
   Enable **pad/guitar X output**, then **Apply**.
4. Lift and retouch the phone after learning or applying, and hold note keys.
   The phone must send Note On on contact and matching Note Off on lift; X/Y
   CCs alone do not start notes. **Disconnect** stops a stuck touch.

Both sources now use the same surface-response processing and saved
sensitivity, smoothing and border-deadzone settings. The controls are visible
in every PFP and touchpad mode. Input and output mappings remain per-mode.
PFP retains its incoming Y convention: higher Y CC values mean higher musical
Y. Its physical direction depends on the phone profile; Computharp does not
automatically detect or invert the phone's axes.

| Mode | Notes | Velocity | Expression (CC11 by default) |
| --- | --- | --- | --- |
| PFP bow | Held keys sound while touching; key release stops that note | Initial touch Y, latched until lifting | Smoothed dragging speed across both axes |
| PFP pad | Same touch/key gating as bow | Current Y when each note starts | Current Y |
| PFP guitar | All held notes or one per keyboard row (Guitar voices selector) | Current Y when each note starts | Current Y |

Both **PFP guitar** and **Touchpad guitar** show a **Guitar voices** selector
in the pinned output panel:

- **Full polyphony**: all held note keys can sound together, including multiple
  keys in the same row. Every played note sustains after key release until
  the touch lifts.
- **One note per row** (default): each physical keyboard's note rows act as
  independent strings. The last-pressed held key in each row wins; releasing
  it falls back to the last remaining held key in that row. Repeated key-down
  events do not change priority.

In row-monophony, a row with no held keys sustains its last selected note.
A new key in that row replaces it, without stopping other strings.
Lifting touch stops every sounding note and clears the sustained selections.
Identical MIDI pitches from multiple rows/keyboards share one output note
until no held or sustained selection needs that pitch.
The selector updates the current chord immediately without resetting touch.
Its choice is shared by both guitar modes and saved in the existing settings
file. Older files default to **One note per row**; this replaces the previous
global monophony.
In every PFP mode, touching with no keys held is silent, but pressing a key
while touching starts a note.

Y is positively correlated with velocity/pressure. Velocity zero is promoted to
1 because MIDI Note On velocity zero means Note Off; pressure can reach zero.
Bow pressure measures screen-distance per second (one full 0-127 axis traversal
per second targets pressure 127 at sensitivity 1x), uses the shared adjustable
smoothing (default 80 ms), seeds the first measured movement immediately, and reaches
zero within 100 ms of no movement. It drives the mapped expression destination (CC11 by default) and the
pinned expression indicator.

By default, pad/guitar X maps to modulation CC1, 0-127 after border rescaling; the synthesizer determines
the actual vibrato sound. The **Enable pad/guitar X output** checkbox disables this source.
Lifting or disabling the X source resets its mapped destination (CC1 to zero
by default, pitch bend to neutral). Bow does not use this X source.
The existing MOD and DRONE keyboard functions are inactive in PFP modes so they
cannot override touch expression or leave notes sounding after release.

Changing modes, applying a mapping, disconnecting, or losing the selected input
stops PFP notes and clears touch state. Applying a mapping preserves the virtual
port and its patchbay connections. Selecting another input or **Disconnect**
closes the virtual port; select it again to recreate it, then reconnect PFP.
External input disappearance is checked once per second; reconnect and reselect
the port afterward. A lost release message while
the MIDI port remains connected cannot be detected automatically; **Disconnect**
stops the current touch. Existing keyboard polling is approximately 10 ms.
This MIDI path is independent of the legacy UDP phone receiver.

## Linux Touchpad bow, pad and guitar

Select **Touchpad bow**, **Touchpad pad** or **Touchpad guitar** under **Play mode** (also included in the BOW key's mode
cycle). No MIDI input or PedalForPoors receiver is needed. One readable Linux
type-B multitouch touchpad is required; touchscreens and ordinary mice are not
selected. Multiple touchpads currently produce an explicit error rather than
silently choosing one. This mode is not implemented on Windows.

- Assign keyboards with Insert/Delete. Hold note keys to select pitches.
- All three modes default to CC11 Expression, like their PFP counterparts:

  | Touchpad mode | Notes | Velocity | Expression (CC11 by default) |
  | --- | --- | --- | --- |
  | Bow | Held keys sound while touching | Initial Y, latched until lifting | Two-axis movement speed |
  | Pad | Held keys sound while touching | Current Y when each note starts | Current Y |
  | Guitar | All held notes or one per keyboard row (Guitar voices selector) | Current Y when each note starts | Current Y |

  By default, pad/guitar X maps linearly to CC1; **Enable pad/guitar X output** disables
  it for both touchpad and PFP. Guitar uses the shared **Guitar voices** selector
  described above; releasing the last key in a row sustains its note until lift.
  All modes share capture/pause, touch status and the output guard.
  The shared sensitivity/smoothing controls affect bow speed only, for both sources.
- Touch the pad to start held notes; lift to stop them. Pressing/releasing keys
  during bow/pad adds/removes notes, as in PFP bow/pad.
- Touchpad Y is inverted: top = 127, bottom = 0 for pad/guitar CC11 Expression.
  Note velocity has a minimum of 1. This applies to all three touchpad modes;
  PFP's incoming Y direction is preserved.
- The pinned surface-response panel has a **Border deadzone** slider from 0-25% per
  edge (default 0%, disabled). The border bands saturate coordinates at their
  endpoints: left/right give X=0/127, top/bottom give Y=127/0. Touches in the
  bands still play normally; they are not ignored. The inner area is rescaled
  linearly to the full range, so a 10% setting uses the central 80% of each axis.
  This applies to all six PFP/touchpad modes. Bow motion within a
  saturated band does not change that axis's value. Changing the slider
  re-seeds motion tracking without retriggering held notes.
- In bow, initial Y sets note velocity (top = 127, bottom = 1), latched until lifting.
- In bow, two-axis movement speed controls the mapped **Expression** destination
  (MIDI CC11 by default). The pinned expression
  indicator shows its level. At sensitivity 1x, one full axis traversal per second
  targets 127. Adjust **Bow sensitivity** from 0.1x to 5x.
  **Bow smoothing** adjusts the time-based exponential pressure filter live
  from 10 to 500 ms (default 80 ms). Higher values
  soften jitter and brief spikes more, with a slower response.
  The first measured movement of each touch seeds expression immediately from
  its speed; subsequent movement is smoothed. Contact without movement stays
  at zero, and pressure from the previous touch is never reused.
  Expression still reaches zero within 100 ms of
  stopping, and immediately on lifting. Direction changes do not retrigger.
- The output level bar and its numeric value are pinned above the
  touchpad controls, outside the scrolling keyboard/settings area, in every mode.
- Touch position/contact and capture status are displayed in the touchpad
  controls. MOD and DRONE are disabled in this mode.

Sensitivity, smoothing and border deadzone are shared by PFP and touchpad,
saved automatically when adjusted and restored
on launch. On Linux the file is `$XDG_CONFIG_HOME/computharp/touchpad.conf`,
or `~/.config/computharp/touchpad.conf` when that variable is unset.
Windows uses `%APPDATA%/computharp/touchpad.conf`.
Older settings files without a border deadzone keep the default 0%.
Read/write errors are shown in the pinned output bar and terminal; invalid settings
are reported rather than silently accepted. Mode and capture state are not saved.

The pinned output bar also has a **Guard** slider, available in every mode.
It limits outgoing channel pressure, modulation CC1 and expression CC11 to a shared budget of
10-100 messages/second (default 30). Lower values reduce MIDI traffic; actual
updates may be slower because input/output polling is approximately 10 ms.
Only the latest pending value of each type is retained, with alternating
priority when both need sending. Unchanged values are suppressed.
Note On/Off and pressure/modulation/expression zero resets are immediate and outside this
budget. The guard does not limit other MIDI messages. Its rate is saved with the
touchpad settings; older settings files use the default rate.
All PFP and touchpad modes use CC11, not channel pressure. Selecting Off restores
CC11 to 127 so normal keyboard playing is not left muted.

Raw input bypasses pointer acceleration and desktop disable-while-typing.
There is no cursor recentering. While this mode is selected **and the window is
focused**, the touchpad is captured exclusively: its desktop pointer, gestures
and clicks are suppressed. A separate mouse remains usable. Focus loss, mode
exit, device error or application exit releases capture and stops touchpad
notes. While the window is focused, **Esc** toggles touchpad capture.
The first press (or **Pause capture**) releases capture and stops notes without
leaving the selected touchpad mode, so you can use the pointer to adjust the sliders.
Press **Esc** again while focused, or click **Resume capture**, to recapture.
Holding Esc does not repeatedly toggle capture. Manual pause persists through
focus changes until explicitly resumed. Esc outside the focused window does
not change capture state.
Lift any resting finger and touch again after resuming or focus returns.

The first tracked finger controls the bow; extra fingers do not take over.
If the primary finger lifts while another remains, lift all fingers before
starting again. Reported palms are excluded, but hardware palm classification
is not guaranteed. Input overflow/disconnection stops notes, releases capture
and displays an error; reselect Touchpad bow to retry. Access uses the same
`/dev/input` permissions as keyboard input, with no privileged helper.
