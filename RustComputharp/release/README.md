# Computharp

Release packages contain the application executable, portable launchers, optional
desktop-shortcut installers, icons, license notices and this guide. The Linux
package is a `.tar.gz`; the Windows package is a `.zip`. Both target x86_64.
Neither requires Rust, Cargo or the source tree. They are portable native
packages, not static bundles of every operating-system library.

## Linux

1. Extract the archive.
2. Ensure the system has ALSA runtime libraries and a desktop session.
3. Make sure your user can read the keyboard devices under `/dev/input/event*`. Access through the `input` group grants broad access to keystrokes; use the device-permission method recommended by your distribution.
4. Connect or start a MIDI destination, or route Computharp's virtual output
   to an instrument after launching.
5. Run `./launch-computharp.sh` from the extracted folder. It also works when
   called by an absolute path from another directory.

Optionally run `./install-desktop.sh` to add Computharp to your application menu.
It writes `computharp.desktop` under `$XDG_DATA_HOME/applications` (or
`~/.local/share/applications`), using your package's location and logo.
This needs no administrator privileges and does not change device permissions.
If you move the extracted folder, run the installer again.
The installer sets `StartupWMClass=computharp` for KDE Plasma.
The app embeds that logo as its window icon and uses `computharp` as its X11
window class and Wayland application ID, so Plasma can associate the running
window with the launcher. Restart the app after updating it.

## Windows

1. Extract the archive.
2. Connect or start a MIDI output before launching the application.
3. Double-click `Launch-Computharp.cmd`, or run `computharp.exe` directly.
4. Optionally double-click `Install-Desktop-Shortcut.cmd` to create a desktop
   shortcut with the Computharp icon. If you move the extracted folder, reinstall
   the shortcut.

The launcher uses its own folder, not your current working directory. If the
application fails, it keeps the console open so you can read the error.

The Windows package is compiled on a GitHub-hosted Windows runner. Availability
of a build does not imply testing with every keyboard, MIDI device, or driver.
The release build links the Microsoft C runtime statically, avoiding a separate
Visual C++ runtime installation. Normal Windows graphics and MIDI drivers are
still required.
Windows touchpad support is not implemented yet; keyboard and PMP MIDI input
remain available. UDP phone-touch input is not currently connected to the application.

## Obtaining both packages

After committing and pushing the source and release workflow, open GitHub
**Actions > Build and publish release > Run workflow**. Download the
`computharp-linux-x86_64` and `computharp-windows-x86_64` artifacts from the
completed run; each contains its platform archive. Manual runs do not publish.
Pushing a tag whose name starts with `v` builds both platforms and attaches the
archives to a GitHub Release.

The repository's `computharp-linux-x86_64.tar.gz` is a locally prepared Linux
package. A Windows `.zip` is only available after a successful Windows build;
the launchers alone are not a replacement for `computharp.exe`.

## Keyboards and legends

Press **Insert** on a physical keyboard to assign KB1, or **Delete** to assign
KB2. Press the same key again on the assigned keyboard to unassign it; pressing
it on another keyboard replaces that slot. Assigning a keyboard to the other
slot moves it rather than assigning it twice. The startup panel reminds you:
**Press INS / CANC to map keyboards**.

Open the terminal with **Esc**, then press numpad **8 Keyboard**.
Use **Key labels** to choose physical legends or effective note names, and
**Alignment** for top-left or centered text. **Color intensity** adjusts
colored keycaps from black at 0% to the original soft, partially desaturated palette at 100%
(default 70%; arrows change 5%, numpad +/- 10%);
**Color scheme** chooses the soft colored palette or **Neutral** (dark-gray
scale notes and black non-scale notes, with light legends). Intensity also
applies to Neutral; pressed-key and assignment highlights remain unchanged.
Legends stay white on dark keycaps and switch to black only when their actual
luminance gives black better contrast. The intensity at which this happens
depends on the palette color; pressed and assignment highlights remain unchanged.

**Keyboard profile** selects the visual geometry: Full ISO (105), Full ANSI
(104), Full JIS (109), TKL, 96%/1800, laptop with a numpad and navigation keys
above it, or compact 75%. **Key legends** selects Italian, US, UK, German,
French, Spanish, Nordic or Japanese legends independently of the profile.
**Laptop ISO integrated numpad** covers laptops with a continuous F1-F12 row,
Print/Insert/Delete at its end, Home/End/PgUp/PgDn above the numpad, and arrow
keys alongside a single-width numpad zero. Its function row is compressed;
the note rows retain ISO offsets, with a shorter right Shift and Up directly
above Down. Left/Down are in the main block and Right is beside numpad zero.
Its Fn key is visual only.
These settings describe the displayed keyboard; they do not change the
operating system's keyboard layout or the instrument's note mapping. Display
preferences are included in configuration presets. Note names follow each
keyboard's note layout, octave, transpose and octave pedal, but show only the
note name (for example `C` or `D#`), without the octave number. If both assigned
keyboards have different note names, KB1 is the upper note and KB2 the lower; `-` means no playable
note. Function-key legends remain unchanged.

The terminal uses numpad **1-9** to select and immediately open/apply an entry, arrow keys to navigate or
edit, numpad **+/-** for larger steps, **Enter** to confirm, numpad **0** or
**Backspace** to go back, and **Esc** to return to play. **9 General reset**
restores active settings after a confirmation; it keeps saved presets.
Keyboard assignments and the current musical scale/root are restored on the
next launch and are included in configuration presets.

While playing, **Enter + note key** changes only
the scale root, preserving the chosen scale type even when the same root is
pressed again. Numpad **+** selects the next scale type and **-** the previous,
wrapping through the Music menu's scale list without changing the root.
Numpad **\*** is MIDI panic/reset and leaves the scale unchanged. The menu's
Scale root can still be set to Off; **+/-** can choose its remembered type while
it is off. Inside the terminal, numpad **+/-** keep their
menu-editing function.
While playing, these scale-type shortcuts also show the scale list in the
lower-right context, highlighting and scrolling to the selected type, even
when the scale is off. Changing play mode or opening/closing the terminal
returns the context to the corresponding menu or play-mode list.

While the terminal is open, the lower-right screen previews the active menu or
choice list. Long lists scroll to keep the current item visible, including
scale/mode choices, MIDI destinations and saved mappings. It returns to the
Play mode list when the terminal closes.

## Multiplayer and numpad MIDI

Open **Keyboard > Multiplayer** to enable two independent players: KB1 uses
the touchpad and KB2 uses PMP. Choose Keyboard, Bow, Pad or Guitar and a MIDI
channel for each; channels must be different. Space, TOUCH, Drone and
Enter + BOW affect their own player. Scale and H/V remain shared. With
multiplayer off, both keyboards and controllers retain their shared behavior.
Each keyboard's status panel shows its MIDI output channel while multiplayer is on.

On Linux, enabling multiplayer creates **Computharp KB1: KB1 output** and
**Computharp KB2: KB2 output** as separate virtual ALSA MIDI sources. Connect
each to its instrument using an ALSA MIDI patchbay; PipeWire must bridge ALSA
MIDI if routing through PipeWire. The sources remain visible until the app
closes, but only carry player messages while multiplayer is enabled. If no
destination exists at startup, Linux creates a shared virtual MIDI output for
single-player use.

On Windows, the MIDI backend cannot create virtual outputs. Create two distinct
loopback destinations before enabling multiplayer. The first is the current
output and the second is another available destination. Each keyboard's
Page Up/Down cycles its own destination while all notes and controller contacts
are released; selecting the other player's destination swaps the two. The MIDI
panel shows both output names. The original shared output is restored when
multiplayer is off.

In **Keyboard > Numpad MIDI**, select KB1 or KB2, then
select a pad (0-9, . or /). Set its action to Disabled, Note or CC, adjust the note/CC
number and velocity or on/off values, and choose Momentary or Toggle. For CC
pads, open **CC behavior** (row 7) to set the behavior and independently turn
**Send on press** and **Send on release** on or off. For a loopstation that
triggers on every CC message, choose **Momentary**, enable press, disable
release, and use a Fixed on source. New CC bindings default to press on and
release off. Older settings and presets retain their saved behavior.

In Toggle mode, the options are **Send on activate** and **Send on deactivate**:
successive presses change the state, while physical releases send nothing.
Safety resets send a CC off value only when both events are enabled; disabling
the release/deactivate message also suppresses it on resets and route changes.
Note pads always send the note-off needed to prevent stuck notes.
Note-on velocity is 1-127; CC values and note numbers are 0-127. The menu
rejects conflicting CC mappings on the same channel and warns about channel
mode CC120-127. When changing a CC number, arrows skip conflicting assignments.
Unmapped pads do nothing; numpad +/- still
change scale type and * is always global PANIC. The terminal retains its
normal navigation regardless of these assignments.

Mappings, multiplayer modes and channels are autosaved
and included in configuration presets. Safety resets release active numpad controls; held keys must be released
before they can trigger again.
Older ten-pad Scale/MIDI settings and presets are imported with their bindings
intact and . and / disabled. Newly saved twelve-pad configurations require
this version or later.

In **Keyboard > Numpad routing & look** (Esc, numpad 8, then 9), select KB1 or KB2
and choose its MIDI channel (1-16) and output independently. **Keyboard** on
either row follows that keyboard's channel or output; this is the default for
older settings and presets. In single-player its channel is 1. Routes are
autosaved and included in complete configuration presets. Changing a route
releases that numpad's active controls; release held keys before playing again.
CC conflicts are rejected only when the output and channel are shared.

On Linux, choose **Dedicated virtual output** to create
**Computharp Keypad KB1: Keypad output** or **Computharp Keypad KB2: Keypad
output** and connect it to a synth in the MIDI patchbay. On Windows, choose an
existing MIDI output (for example a loopback port); independent numpad outputs
must not be used by either keyboard or the other numpad. To share the
corresponding keyboard's output, choose **Keyboard** instead. Port selections
are restored by name and must be available when settings or presets are loaded.

In the same menu, select the keyboard and key, then edit **Key name**, choose
a **Key color** from the palette, or enter six hexadecimal digits (RRGGBB) in
**Custom RGB**. An empty name restores the automatic MIDI legend; an empty RGB
value or the Default palette color restores the standard appearance. Names
are limited to 12 characters. KB1 appears above KB2; their custom colors fill
the corresponding halves of each key. Names and colors are autosaved and
included in configuration presets.

For each note pad, **Velocity source** selects Fixed, X or Y; for CC pads,
**On source** and **Off source** can be selected independently. Fixed uses the
configured values. X/Y use the inverted and normalized touchpad axes for KB1
and PMP axes for KB2, even in single-player. Changing a pad's action resets its
sources to Fixed.

In Bow, Pad and Guitar, touch the relevant surface before pressing an
axis-driven pad. A press without the selected axis does nothing; release and
press again after touching. Note velocity is sampled on press (minimum 1).
When the CC on message is enabled, its value follows the axis while the pad is active, including in Toggle
mode, and holds its last value when touch lifts. The off value is sampled on
release or toggle-off; if its axis is unavailable, it sends 0. Live updates
share the configured MIDI output rate limit; release and safety resets are
immediate. In Keyboard mode, axis-driven note velocity and CC on are 127, and
CC off is 0. Fixed values remain unchanged. Axis selections are saved in
settings and configuration presets; older mappings default to Fixed.
When the on message is disabled, no on-axis or live CC messages are sent and
the on axis is not required for a release-only CC.

## Drone

Hold the notes you want, then press and **release Left Ctrl (DRONE)**.
They remain selected after releasing their note keys. Another Ctrl tap stops
the previous drone and replaces it with the other currently sounding notes;
with no other notes sounding, it clears the drone.

Drone keys have a 2-pixel white border only when their **effective MIDI pitch**
matches a latched note, including octave, transpose and octave pedal. Other
octaves of the same note name are not outlined. Both assigned keyboards are
shown using their own effective pitches.

In Keyboard mode, drone notes keep sounding. In touch-controlled modes, expression
and contact gating still apply: lift silences the notes but remembers the drone;
a fresh gesture plays it again. Mode changes, input/focus/capture resets and
terminal entry clear a touch-mode drone. Drone notes are not saved across restarts.

## Musical layout presets

In **Music > Layout preset** (Esc, numpad 6, then row 3), choose:

| Preset | H | V |
| --- | ---: | ---: |
| Computharp | 1 | 3 |
| Accordion C | 3 | 1 |
| Accordion B | 3 | -1 |
| Guitar/Bass | 1 | 5 |
| Wicki-Hayden | 2 | 5 |
| Violin/Mandolin | 1 | 7 |
| GRUB | 4 | -1 |

H is the semitone step to the next key on the right; V is the step to the same
column in the next row upwards (Z, A, Q, numbers, F keys). Both keyboards use
`base pitch + row * V + column * H + row offset`, with their own transpose and octave.
**H rule** supports -7 to 7 and **V rule** -12 to 12, excluding zero.
Left/Right skip zero. A combination outside the named presets displays
**Customized**; a named preset is shown when its H/V match and all offsets are
zero. H/V and offsets are saved across restarts and included in configuration
presets.

In **Music > Row offsets**, adjust the Z, A, Q, 1 and F1 rows independently
from -12 to +12 semitones, or reset all offsets to zero. Settings are shared by
both keyboards, including in multiplayer. Selecting a built-in layout resets
offsets to zero; editing H or V preserves them. Existing settings and full
presets without offsets default to zero. Older application versions may not
accept settings containing the new field. Mapping-only presets retain the
current layout. These offsets change pitches, not physical key geometry;
irregular offsets may break strict isomorphism.

These are **interval adaptations**, not replicas of the original button geometry.
Real [chromatic button accordions](https://en.wikipedia.org/wiki/Chromatic_button_accordion)
have staggered button rows and duplicate rows in five-row systems.
[Wicki-Hayden](https://en.wikipedia.org/wiki/Wicki%E2%80%93Hayden_note_layout)
uses whole-tone rows with fourth/fifth diagonals on a staggered grid.
Guitar/Bass uses [regular fourths](https://en.wikipedia.org/wiki/Regular_tuning),
not standard guitar tuning's G-B major-third exception; Violin/Mandolin uses fifths.
The old fixed-pitch Accordion mapping has been replaced by these presets.

## MIDI output mapping

The terminal's **MIDI out** menu (press **Esc**, then numpad **4**)
maps outgoing messages independently of the **MIDI IN** channel/X-Y mapping.
Bow, Pad and Guitar each save separate Touchpad and PMP output banks. Choose
**Controller mapping** in this menu to edit either bank; this does not select
an exclusive input controller. Both remain available simultaneously. In the menu,
**Left/Right** step the selected destination one entry at a time, numpad **+/-**
jump by ten, edits not yet applied are marked `*`, and **Enter** (or the
**Apply** row) validates and saves. **0** goes back; numpad keys do not change
scales while the terminal is open:

- **Y** takes bow speed or pad/guitar Y.
- **X/mod** takes pad/guitar X when **Enable pad/guitar X output** is checked;
  it is inactive in bow modes.
- Each source cycles through **Disabled**, **Pitch bend**,
  **Channel pressure (Aftertouch)** and every **CC0-CC127** in numeric order.
  CC meanings appear in parentheses, such as **CC1 (Modulation wheel)**,
  **CC7 (Channel volume)** and **CC74 (Brightness)**. Undefined entries and
  fine-resolution LSB controllers are identified too. Enabled sources
  cannot share the same destination within a bank. Across controllers,
  shared destinations follow the last contact onset; releasing it restores
  the other still-held controller's latest value. Different destinations
  continue independently, including when one of the sources fails.
- **Apply** saves and activates all selections. **Reset** restores only the
  current mode/controller's output to Expression -> CC11, X/mod -> CC1, and both multitouch
  bindings -> Disabled, and saves it.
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
Mapping JSON v1 now includes optional `multitouch_distance` and `multitouch_area`
output fields. Older presets/settings retain their original routes and default
both new bindings to Disabled.

### Touchpad multitouch distance and area

With **Controller mapping = Touchpad**, **MIDI out > 6 Multitouch distance** and
**7 Multitouch area** use the same destination picker as X/Y:
Disabled, Pitch bend, Channel pressure and CC0-CC127. Bindings are independent
for Bow/Pad/Guitar, saved in settings and mapping presets, and initially Disabled.
Enabled sources must use distinct destinations.

- **Exactly two fingers:** distance between normalized X/Y positions, scaled
  to 0-127. Distance 1 reaches 127; greater distances are clipped. The XY graph
  draws a white line between the dot centers.
- **Three or more fingers:** only area is active. A convex polygon encloses
  the contacts, excluding interior/duplicate points and avoiding crossing edges.
  Its area runs from 0 to 127 for the full normalized pad. Collinear contacts
  have area zero. The XY graph shows a white outline and light fill.
- Switching contact counts, losing the contacts, changing mode or resetting
  capture neutralizes inactive controls immediately: CC/pressure -> 0,
  pitch bend -> center. A real value zero still means full bend down.
- Values use raw normalized contact coordinates, independently of Bow
  sensitivity, smoothing and deadzone. All mapped outputs share the Guard budget.
- Extra fingers do not add notes or take over the primary musical contact.
  Geometry controls can continue from remaining contacts after that contact
  lifts, while its notes are silenced unless PMP is still touched.
  PMP is single-contact and has no such bindings.

## Poor Man's Pedal (PMP)

Start the PMP desktop receiver. On Linux, Computharp automatically exposes and
selects the ALSA MIDI destination **Computharp:PMP input** while running. Route
PMP's MIDI output to that destination in your MIDI patchbay. PipeWire must
bridge ALSA MIDI for the port to appear in its graph; `aconnect -i` lists ALSA
destinations directly. Computharp does not create a native JACK port.
Linux input uses local monotonic receive timestamps and accepts ALSA events
without real-time timestamps, including directly routed and tick-stamped events.

Alternatively, Computharp can subscribe to an existing MIDI source. On Windows,
`midir` cannot create a virtual MIDI input: use a loopback driver and select its
receiving port in Computharp. Keep the PMP input separate from Computharp's
synthesizer output to avoid MIDI feedback.

1. Assign the primary/secondary keyboards using Insert/Delete.
2. On Linux, leave **Computharp:PMP input (virtual)** selected and connect PMP to
   it. To subscribe to an existing source instead, click **Refresh** next to
   **PMP input**, then select the receiver/loopback. Only one input is active.
3. Select **Bow**, **Pad** or **Guitar** under **Play mode**. Hold **Enter**
   and press the BOW key to cycle Keyboard, Bow, Pad and Guitar.
4. In **MIDI in**, set the receiver's MIDI channel (1-16),
   X CC and Y CC (0-127), then select **Apply**. Alternatively, select **Learn X**
   or **Learn Y** and move that controller control: the next valid CC message
   sets its CC and the channel. X and Y must use distinct CCs.

Each of Bow, Pad and Guitar has its own PMP input mapping, saved after **Apply** or a
successful Learn and restored on launch. Switching modes (including with
Enter + BOW) loads that mode's mapping. **Reset** restores only the current mode
to channel 1, X CC40 and Y CC41, cancels Learn and unapplied edits, and saves
the reset. These defaults are not a verified PMP preset. Applying, learning
or resetting clears PMP touch and stops its sounding notes without reconnecting
the MIDI input.

Mappings share the existing settings file: `$XDG_CONFIG_HOME/computharp/touchpad.conf`
(or `~/.config/computharp/touchpad.conf`) on Linux and
`%APPDATA%/computharp/touchpad.conf` on Windows. Older files without mappings
use the defaults. Read/write errors appear in the pinned output bar and terminal.

The **MIDI in** menu counts received messages (including repeated values)
and shows the latest message. This
activity display is before channel/CC filtering: for example, `ch 5 CC74 = 96`
proves reception even if the PMP mapping expects channel 1, CC40/41. Other message
types are shown as hexadecimal bytes; SysEx shows only a three-byte prefix.
It works independently of play mode, held keys and touch.

The menu also shows raw X/Y values (0-127), touch On/Off with the incoming note
number, and the last incoming Note On velocity. PMP input values are not shown
in the progress bars; its white XY dot remains visible. These values follow the
applied channel/CC mapping, not unapplied edits. X/Y and velocity retain their
last values after lifting; `-` means no matching value has arrived yet.
Disconnecting or applying a mapping clears the indicators. Touch reflects
received Note On/Off, so it remains On if the musical onset times out waiting
for Y.

Linux touchpad XY display shows every live non-palm finger as a separate dot.
The main XY dot is white for both touchpad and PMP; additional fingers keep distinct colors.
Only the first eligible contact owns notes; additional fingers do not take over
or add notes, but drive the distance/area bindings above. PMP input still reports
one contact and therefore shows one dot. Per-contact polyphony is not implemented.

The PMP input is single-contact, with 7-bit X/Y values. A positive-velocity Note On is
touch onset; matching Note Off or Note On with velocity zero is release. The
incoming note number identifies the touch, not the output pitch. X/Y should
arrive around Note On: Computharp accepts Y received up to 20 ms before onset,
or waits up to 20 ms afterward for a fresh Y before sounding notes.
Missing Y displays an error and cancels that touch; lift and touch again after
checking the mapping. Older coordinates are not reused, and lift clears the
coordinate cache. Repeated Note On for the same active touch does not restart
notes.

### Editing the two controller banks

There are two separate mappings; do not put synth destinations into the input
mapping:

1. Select **Pad** and the input receiving the smartphone's MIDI.
2. In **MIDI IN**, use **Learn X** while moving horizontally and **Learn Y**
   while moving vertically. Verify the learned CCs are distinct and match the
   phone's profile. Learning also selects the received channel; CC40/41 are
   only defaults, not a verified Poor Man's Pedal preset.
3. In the terminal's **MIDI out** menu, use **Controller mapping** to edit
   **Touchpad** or **PMP**. Defaults are **Expression/Y -> CC11 (Expression)** and
   **X/mod -> CC1 (Modulation)**. Enable **pad/guitar X output**, then **Apply**.
4. Lift and retouch the phone after learning or applying, and hold note keys.
   The phone must send Note On on contact and matching Note Off on lift; X/Y
   CCs alone do not start notes. **Disconnect** stops a stuck touch.

Both sources now use the same surface-response processing and saved
sensitivity, smoothing and border-deadzone settings. The controls are visible
in Bow, Pad and Guitar. Output mappings remain per-mode and per-source.
PMP retains its incoming Y convention: higher Y CC values mean higher musical
Y. Its physical direction depends on the phone profile; Computharp does not
automatically detect the phone's axes. In **Surface**, choose the controller
and toggle **Invert X** and/or **Invert Y**. The two controllers' inversions
are independent, apply to note velocity and output control directions, and
are saved in settings and mapping presets. Lift and retouch after changing them.

| Mode | Notes | Velocity | Expression (CC11 by default) |
| --- | --- | --- | --- |
| Keyboard | Polyphonic held keys, or explicit Drone notes | 127 | Full volume/expression on entry |
| Bow | Held keys while either controller is touched | Initial touch Y, latched until lifting | Smoothed two-axis dragging speed |
| Pad | Held keys while either controller is touched | Current Y when each note starts | Current Y |
| Guitar | One held note per row of each keyboard while touched | Current Y when each note starts | Current Y |

Guitar uses the last-pressed held key in each row. Releasing it falls back to
the last remaining held key; an empty row stops immediately, even while
touching. There is no implicit sustain or Guitar voices selector. Only
explicit Drone selections persist. Identical pitches from multiple rows or
keyboards share one MIDI note until no selection needs it.

When both controllers are touched, notes are gated by their union and use
the latest active contact's velocity. Lifting either one does not interrupt
the other or retrigger notes. Each controller computes and routes its own
expression/X values; conflicts are resolved per MIDI destination, not per
controller as a whole.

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
### TOUCH key and MIDI panic

Backspace is labelled **TOUCH**. In Bow, Pad and Guitar, hold it to simulate
touch contact: selected notes start at velocity 127; releasing it stops them
only if no other controller or keyboard TOUCH key remains held. Guitar keeps
its per-row monophony. The virtual key sends only Note On/Off: no expression,
modulation or other CC changes. If the synthesizer's volume/expression is at
zero, velocity 127 alone will not make those notes audible. Keyboard mode
remains direct; TOUCH does not affect it. Inside the terminal, Backspace still
goes back or edits text.

Numpad **\***, labelled **PANIC**, works while playing, navigating the terminal,
or typing a preset name/path. It stops notes and Drone, sends sustain off
(CC64), All Sound Off (CC120), All Notes Off (CC123), Reset All Controllers
(CC121), full Volume/Expression and neutral modulation/pressure/bend.
Mode, scale and saved mappings are preserved. Held note keys, TOUCH keys and
existing controller contacts must be released before they can restart sound.
Pending touch controls are discarded.

Changing modes, applying a mapping, disconnecting, or losing the selected input
clears that input's touch state. If the other controller is still touched,
its notes remain sounding. Applying a mapping preserves the virtual
port and its patchbay connections. Selecting another input or **Disconnect**
closes the virtual port; select it again to recreate it, then reconnect PMP.
External input disappearance is checked once per second; reconnect and reselect
the port afterward. A lost release message while
the MIDI port remains connected cannot be detected automatically; **Disconnect**
stops the current touch. Existing keyboard polling is approximately 10 ms.
This MIDI path is independent of the legacy UDP phone receiver.

## Linux touchpad in Bow, Pad and Guitar

Select **Bow**, **Pad** or **Guitar** under **Play mode** (also included in the Enter + BOW mode
cycle). No MIDI input or PMP receiver is needed. One readable Linux
type-B multitouch touchpad is required; touchscreens and ordinary mice are not
selected. Multiple touchpads currently produce an explicit error rather than
silently choosing one. This mode is not implemented on Windows.

- Assign keyboards with Insert/Delete. Hold note keys to select pitches.
- All three modes default to CC11 Expression, like their PMP counterparts:

  | Touchpad mode | Notes | Velocity | Expression (CC11 by default) |
  | --- | --- | --- | --- |
  | Bow | Held keys sound while touching | Initial Y, latched until lifting | Two-axis movement speed |
  | Pad | Held keys sound while touching | Current Y when each note starts | Current Y |
  | Guitar | One held note per physical keyboard row | Current Y when each note starts | Current Y |

  By default, pad/guitar X maps linearly to CC1; **Enable pad/guitar X output** disables
  it for both touchpad and PMP. Guitar stops an empty row immediately.
  All modes share capture/pause, touch status and the output guard.
  The shared sensitivity/smoothing controls affect bow speed only, for both sources.
- Touch the pad to start held notes; lift to stop them. Pressing/releasing keys
  during bow/pad adds/removes notes, as in PMP bow/pad.
- Touchpad Y is inverted: top = 127, bottom = 0 for pad/guitar CC11 Expression.
  Note velocity has a minimum of 1. This applies to all three touchpad modes;
  PMP's incoming Y direction is preserved.
- The pinned surface-response panel has a **Border deadzone** slider from 0-25% per
  edge (default 0%, disabled). The border bands saturate coordinates at their
  endpoints: left/right give X=0/127, top/bottom give Y=127/0. Touches in the
  bands still play normally; they are not ignored. The inner area is rescaled
  linearly to the full range, so a 10% setting uses the central 80% of each axis.
  This applies to both controllers in all three modes. Bow motion within a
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
- The output level bar and its numeric value are above the touchpad controls
  in every mode.
- Touch position/contact and capture status are displayed in the touchpad
  controls. The Backspace TOUCH key supplies a virtual contact; DRONE follows the behavior
  described above.

Sensitivity, smoothing and border deadzone are shared by PMP and touchpad,
saved automatically when adjusted and restored
on launch. On Linux the file is `$XDG_CONFIG_HOME/computharp/touchpad.conf`,
or `~/.config/computharp/touchpad.conf` when that variable is unset.
Windows uses `%APPDATA%/computharp/touchpad.conf`.
Older settings files without a border deadzone keep the default 0%.
Read/write errors are shown in the pinned output bar and terminal; invalid settings
are reported rather than silently accepted. Mode and capture state are not saved.

The terminal's **MIDI out** menu also has a **Guard** row, available in every
mode (Left/Right change it by 5, numpad +/- by 10; changes apply and save at once).
It limits outgoing channel pressure, modulation CC1 and expression CC11 to a shared budget of
10-100 messages/second (default 30). Lower values reduce MIDI traffic; actual
updates may be slower because input/output polling is approximately 10 ms.
Only the latest pending value of each type is retained, with alternating
priority when both need sending. Unchanged values are suppressed.
Note On/Off and pressure/modulation/expression zero resets are immediate and outside this
budget. The guard does not limit other MIDI messages. Its rate is saved with the
touchpad settings; older settings files use the default rate.
CC11 is the default expression destination for both controllers. Keyboard
starts at velocity 127. At startup, when returning from a touch mode, and
when changing Keyboard's output port, it sends Reset All Controllers (CC121),
CC7 Volume and CC11 Expression at 127, modulation/pressure at zero and pitch
bend at center. These restorations bypass the guard, before the next Note On,
and discard pending touch values. Receiver-specific custom CC behavior still
depends on the synthesizer.

Raw input bypasses pointer acceleration and desktop disable-while-typing.
There is no cursor recentering. While this mode is selected **and the window is
focused**, the touchpad is captured exclusively: its desktop pointer, gestures
and clicks are suppressed. A separate mouse remains usable. Focus loss, mode
exit, device error or application exit releases capture and stops touchpad
notes. While the window is focused, **Esc** toggles the terminal (see below):
opening it releases capture and stops notes without leaving the selected
touchpad mode, and closing it recaptures. There is no separate pause button.
Holding Esc does not repeatedly toggle the terminal, and Esc outside the
focused window does nothing.
Lift any resting finger and touch again after closing the terminal or when focus returns.

The first tracked finger controls the bow; extra fingers do not take over.
If the primary finger lifts while another remains, lift all fingers before
starting again. Reported palms are excluded, but hardware palm classification
is not guaranteed. Input overflow/disconnection stops notes, releases capture
and displays an error; reopen/close the terminal or reselect the mode to retry. Access uses the same
`/dev/input` permissions as keyboard input, with no privileged helper.

## Font and licenses

The interface embeds **Hack 3.003**, Regular and Bold, from the original
Source Foundry release, without Nerd Fonts patches. Hack carries MIT and
Bitstream Vera terms, with DejaVu contributions in the public domain.
Release packages include `licenses/Hack-LICENSE.md`; retain it when redistributing.
The application license is included as `LICENSE`.

The window uses Hack throughout and scales its contents together
as it is resized. Assigned Insert/Delete keys are highlighted with a white
background; note-key colors and pressed-key highlights still work.
Only the main light-wood panel has a light border: one logical pixel thick,
with one clear pixel before its inner panel. The outer background is black;
the small screens, progress bars and XY plots have no outer border.
The MUSIC screen also shows the last note key pressed, including its octave
and the originating keyboard's transpose/octave and octave pedal. It remains
visible after release; scale selectors and menu keys do not replace it.

## Configuration presets

The terminal's **Configurations/Presets** menu (**Esc**, then numpad **7**) saves
the current configuration: solo and multiplayer modes and channels, surface
response, sound controls, mappings, MIDI input and output selections, numpad settings, scale and H/V, keyboard
display and assignments, octave and transpose. Presets
are plain JSON files in `computharp/mappings/` inside your configuration folder
(`~/.config` on Linux, `%APPDATA%` on Windows), so you can copy or share them.

- **Configuration/Preset** (Left/Right) picks a saved preset; **Load** applies it.
- **Save as...** asks for a name (letters, digits, space, `-`, `_`; up to 40
  characters) and replaces a preset of the same name.
- **Duplicate...** and **Rename...** ask for a new name and refuse existing ones.
- **Delete** needs Enter twice; moving elsewhere cancels it.
- Esc cancels a name prompt without closing the terminal.
- **Import file...** reads a JSON preset from a path and adds it using the name
  stored in that file. Existing preset names are never replaced.
- **Export file...** writes the selected preset to a path; an existing file is
  never overwritten. The destination folder must already exist.
- File paths may be absolute or relative to the directory Computharp was
  launched from. `~` is not expanded, so use the full home-directory path when
  needed. Paths may contain spaces.

Loading a preset also becomes the working setup that is restored at the next
launch. Invalid or hand-edited files are rejected with a message naming the file.
Older version 1 mapping-only files remain supported and preserve settings they
do not contain. A saved keyboard assignment identifies a specific device and
may need reassignment on another computer. Saved MIDI ports must be available
when loading; Windows multiplayer presets include both destinations.
Linux multiplayer uses fixed virtual sources: external ALSA/PipeWire patchbay
connections are not stored and may need reconnecting. Loading stops active
notes before changing routing. If restoration fails, the previous configuration
is restored where possible and any rollback failure is reported.
