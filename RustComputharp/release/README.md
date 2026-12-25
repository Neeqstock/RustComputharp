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

On Linux, KB1 and KB2 have separate MIDI source ports in both solo and
multiplayer modes. Mapped surface controls follow each keyboard's output port,
independently of the configured MIDI channel. Windows uses a shared output in
solo mode and separate outputs in multiplayer mode.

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
Use **Key labels** to choose physical legends, effective note names or scale degrees, and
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

While **SEL** is held, that keyboard's note keys show the scale roots they
select, including transpose, octave and octave pedal; keys without a playable
pitch show `-` and cannot select a root. In Drums they show `Edit` instead.
Shortcut keys show their alternate actions (scale, MIDI output and
panic). The other keyboard keeps its own labels; normal labels return on release.

Scale degrees use the selected tonic and major-scale intervals: for example,
in C, C is `1`, E-flat is `♭3`, F-sharp is `♯4` and B-flat is `♭7`.
Degree labels use system font fallback for accidental symbols missing from Hack.
They follow each keyboard's effective pitch, including transpose and the
octave pedal, regardless of the selected scale/mode. Without a tonic or a
playable pitch, the label is `-`. This display choice is saved in configurations.

The terminal uses numpad **1-9, 0** to select and immediately open/apply an entry:
the tenth entry is shown as **0**, at the end of the list. **Up/Down** navigate,
**Left/Right** edit values, numpad **+/-** changes values, **Enter** opens or
confirms, and **Backspace** goes back. **Esc** returns to play without hiding
the terminal: its contents turn grey, and the submenu, selected row and unapplied
edits are retained. Press **Esc** again to focus the same menu. Inside a text
prompt, **Esc** still cancels the prompt; Left/Right move the text cursor and
Backspace deletes before it. **9 General reset**
restores active settings after a confirmation; it keeps saved presets.
Hold arrows or numpad **+/-** for rapid scrolling after a short delay. Left/Right
repeat only on editable values, not menu actions. Notes, modifiers, numbered
shortcuts and Enter do not repeat menu actions. Repetition stops on release,
text entry, terminal exit or focus loss.
Keyboard assignments and the current musical scale/root are restored on the
next launch and are included in configuration presets.
Keyboard input is ignored while the window is unfocused by default; focus loss
stops notes and clears held keyboard state. While focused, **Menu + B** toggles
background keyboard capture without changing terminal focus. The terminal
reports whether it is on or off. It starts off on every launch and does not
override touchpad focus restrictions. Keys held while capture is disabled must
be released and pressed again.

**Menu + F** toggles borderless fullscreen on the current monitor.
**Menu + W** shows or hides the window frame.
**Menu + T** toggles transparency without changing the configured levels.
**Menu + R** refreshes keyboard inputs after connecting a device. Existing
assignments are retained; held keyboard notes are released and keys must be
released and pressed again. Windows Raw Input detects new keyboards automatically.
These combinations use Menu (the application/context-menu key) and the letter
on the same assigned keyboard. Holding Menu shows the available actions on the
displayed keyboard. Command labels use Titlecase; physical letters, notes and
technical identifiers such as MIDI, PMP and CC11 retain their standard spelling.

While playing, **Right Ctrl (SEL) + note key** makes the key's effective pitch
the scale root, preserving the chosen scale type even when the same root is
pressed again. In Drums, the combination edits the drum key instead.
**SEL + numpad + / -** cycles mapping banks in either direction,
including in the mapping and arpeggiator editors. In multiplayer it changes
the originating player's bank. Their key labels are **Map >** and **Map <**,
to distinguish mapping banks from MIDI Bank Select actions on keypad pads.
**SEL + numpad \*** is MIDI panic/reset and leaves the scale unchanged. The menu's
Scale root can still be set to Off; the scale type is selected in Music.
Left/right arrows transpose that keyboard's notes. On KB1 they also shift
the current scale's tonic by the same semitone; KB2 never shifts the shared
tonic. The scale type is preserved, and an Off scale remains Off.
Degree labels and scale colors use the sounding, transposed note: a tonic
key remains degree 1 with the tonic color when KB1 and the scale move together.
**Menu + numpad + / -** cycles scale types while preserving the root; the
context panel briefly shows the scale selector, including in editor views.
Inside the terminal, numpad **+/-** without SEL retain their menu-editing
function. Text prompts and pending arpeggiator decisions keep their own keys.

While the terminal is open, the lower-right screen previews the active menu or
choice list. Long lists scroll to keep the current item visible, including
scale/mode choices, MIDI destinations and saved mappings. It returns to the
Play mode list when the terminal closes.

## Drums

**Menu + D** toggles the Drums layout for the keyboard issuing the shortcut;
**Menu + X** toggles Multitouch. Drums replaces that keyboard's melodic notes,
but retains its current play mode's touch gate and velocity. Guitar remains
polyphonic for drums. The normal note colors and labels remain visible, with
drum labels below; `1:` and `2:` distinguish different keyboard assignments.

Open **Keyboard > Drum layouts** (scroll past the numbered entries) to choose
a keyboard and select, create, duplicate, rename or delete a layout. Layouts
are shared, but each keyboard has its own selection. While Drums is active,
**SEL + note key** edits its MIDI note (0–127, or empty to disable) and optional
label instead of selecting a scale root. A new blank layout has no assigned notes. Layouts and selections are
saved and included in configuration presets.

On Linux, connect the separate **Drums KB1** and **Drums KB2** ALSA sources to
your instruments. On Windows, select a destination for each in the Drums
menu; an unselected output is disconnected. Drums use the corresponding
keyboard's MIDI channel in multiplayer and channel 1 in solo mode.

The default General MIDI layout uses physical positions (punctuation labels
vary with keyboard legends):

| Physical keys | MIDI note | Instrument |
|---|---:|---|
| F1/1, F2/2, F3/3 | 42, 44, 46 | Closed, pedal, open hi-hat |
| F4/4, F5/5, F6/6 | 49, 51, 52 | Crash 1, ride 1, Chinese cymbal |
| F7/7, F8/8, F9/9 | 53, 55, 57 | Ride bell, splash, crash 2 |
| F10/0, F11/key after 0, F12/next key | 59, 54, 56 | Ride 2, tambourine, cowbell |
| Q/A, W/S, E/D, R/F, T/G, Y/H | 41, 43, 45, 47, 48, 50 | Low floor, high floor, low, low-mid, high-mid, high tom |
| U/J, I/K, O/L, P/next, next/next, next/next | 37, 39, 60, 61, 62, 63 | Side stick, clap, high/low bongo, mute/open high conga |
| Z/X, C/V, B/N, M/comma, period/minus | 38, 40, 35, 75, 36 | Acoustic/electric snare, acoustic bass drum, claves, bass drum 1 |

Drums bypass the arpeggiator but follow the live quantizer when it is enabled.

## Multiplayer and numpad MIDI

Open **Keyboard > Multiplayer** to enable two independent players: KB1 uses
the touchpad and KB2 uses PMP. Choose Keyboard, Bow, Pad, Guitar or Pad Hold and a MIDI
channel for each; the channels may be the same. Space, TOUCH, Drone and
SEL + PMODE affect their own player. Scale and H/V remain shared. With
multiplayer off, both keyboards and controllers retain their shared behavior.
Each keyboard's status panel shows its MIDI output channel while multiplayer is on.

On Linux, one Computharp ALSA output client always exposes **KB1** and **KB2**
as distinct virtual sources, including in single-player. Connect each to its
instrument in an ALSA MIDI patchbay; PipeWire must bridge ALSA MIDI when used.
The visual grouping depends on the patchbay and bridge. PMP's virtual input is
separate. Selecting a direct destination sends both streams there in addition
to patchbay subscriptions; routing the same synth both ways can duplicate MIDI.
Optional independent keypad sources send only to their own subscriptions.

On Windows, the MIDI backend cannot create virtual outputs. Create two distinct
loopback destinations before enabling multiplayer. The first is the current
output and the second is another available destination. Each keyboard's
SEL + Page Up/Down cycles its own destination while all notes and controller contacts
are released; selecting the other player's destination swaps the two. The MIDI
panel shows both output names. The original shared output is restored when
multiplayer is off.

In **Keyboard > Keypad cards** (the last Keyboard row, reachable with arrows),
select a card and activate, create, duplicate, rename, delete, reorder or transfer
it. Each keyboard must retain at least one card. Active names are pinned in the
MUSIC status panel between layout and H / V, separately for KB1/KB2; use
**Rename card** to edit them. Page Up/Down cycles the originating keyboard's cards,
including while navigating menus, except during text input; the editor follows
the selected keyboard and card.
The bottom-right context lists its card names and highlights the active card.
Inside **Keypad cards**, it shows the complete ordered list with KB assignments,
following the selected card while picking, reordering, renaming or transferring.
Switching releases the old card's controls without stopping the fixed keys.

In **Keyboard > Numpad MIDI**, select KB1 or KB2, then
select a pad. **Editor** switches between the active card (0-9 and .) and the
fixed keys (/, *, -, +, Home, End, Num Lock and keypad Enter). Keypad Enter
confirms menus without sending MIDI while the menu is open. Num Lock may also
change the system's Num Lock state. Set its action to Disabled, Note or CC, adjust the note/CC
number and velocity or on/off values, and choose Momentary or Toggle. For CC
pads, open **CC behavior** (row 7) to set the behavior and independently turn
**Send on press** and **Send on release** on or off. For a loopstation that
triggers on every CC message, choose **Momentary**, enable press, disable
release, and use a Fixed on source. New CC bindings default to press on and
release off. Older settings and presets retain their saved behavior.

For bank and program shortcuts, choose **Bank** or **Program** under **Action**
and set its selection to **Previous**, **Next**, or a specific number. Each key
acts once on press, including fixed keys; holding it does not repeat. Values run
from 0 to 127 and wrap. Bank sends CC0 (bank MSB) followed by the current
Program Change; Program sends a two-byte Program Change. Both follow the
keypad's output and channel. Computharp tracks each keypad/channel locally,
starting at bank 0 and program 0; external changes are not detected. Selecting
another keypad destination resets its tracked values. Mapping settings and
presets save the actions, not the current bank/program.
**Menu + S** opens a numeric MIDI bank prompt for the originating keyboard's
keypad route and channel. Enter a bank from 0 to 127 and press Enter; Escape
cancels. Like a Bank key, it sends CC0 followed by the current Program Change.
While the terminal is active, unavailable keys are dark gray; keys used for
menu navigation or the current text prompt remain available.
The MIDI panel shows the locally tracked KB1/KB2 bank and program numbers
below `master`, using the current keypad routes and MIDI numbering (0-127).
These values do not confirm that a receiver received or accepted the messages.
On Linux, if the keypad uses its independent output, connect `KB1 keypad` or
`KB2 keypad` to the synthesizer; otherwise select the keyboard route.

An **Arpeggiator pattern** action recalls a saved pattern for the keypad's
keyboard. Save a pattern first, then choose its name in the pad's **Pattern**
row. The assignment follows the pattern's ID, not its name. If the editor has
unsaved changes, recalling a pattern asks whether to save, discard or cancel.

In Toggle mode, the options are **Send on activate** and **Send on deactivate**:
successive presses change the state, while physical releases send nothing.
Safety resets send a CC off value only when both events are enabled; disabling
the release/deactivate message also suppresses it on resets and route changes.
Note pads always send the note-off needed to prevent stuck notes.
Note-on velocity is 1-127; CC values and note numbers are 0-127. Multiple pads
may share a CC; each sends independently and the last message sent sets the
value. Conflicts with controller output mappings are rejected. The menu warns
about channel mode CC120-127.
Unmapped pads do nothing. SEL + numpad +/- changes mapping bank and SEL + * is
global PANIC; without SEL those keys use their fixed mappings. The terminal retains its
normal navigation regardless of these assignments.

Mappings, multiplayer modes and channels are autosaved
and included in configuration presets. Safety resets release active numpad controls; held keys must be released
before they can trigger again.
Older ten- and twelve-pad settings and presets migrate their bindings, colors,
names and CC behavior; / becomes fixed and newly added fixed keys are disabled.
Full presets save card order, stable IDs, assignments, selections and fixed keys.
Legacy mapping-only presets remain supported.

In **Keyboard > Numpad routing & look** (Esc, numpad 8, then 9), select KB1 or KB2
and choose its MIDI channel (1-16) and output. **Keyboard** on
either row follows that keyboard's channel or output; this is the default for
older settings and presets. In single-player its channel is 1. Routes are
autosaved and included in complete configuration presets. Changing a route
releases that numpad's active controls; release held keys before playing again.
CC conflicts are rejected only when the output and channel are shared.

In the same menu, choose **Editor > Fixed keys** and select a key to edit its
name, palette or custom RGB color. These keys and their settings are independent
of cards. To move a card key, choose **Active card keys**, select the source,
open **Swap card keys**, choose the destination and confirm. The entire binding,
its settings, name and color are swapped; Backspace cancels.

On Linux, choose **Independent keypad output** to expose **KB1 keypad** or
**KB2 keypad** as an additional source in the Computharp ALSA client. Each
keypad can be selected independently; the default is **Follow KB1/KB2**.
The independent source sends only to its own patchbay connections, not to the
direct keyboard destination. Returning to **Follow** removes that source and
its patchbay connections. Computharp saves the choice, not patchbay wiring;
loading a configuration can recreate sources and require reconnecting them.
Unsupported legacy keypad/player routes are removed with a warning; keypad
channels are preserved. On Windows, choose an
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

Name and Custom RGB text prompts appear in the bottom-right screen, including
validation messages and Enter/Esc hints. Selecting **Key color** shows the palette
there with the current color highlighted; long palettes scroll around the selection.
Card and configuration name prompts use the same screen, so long terminal menus
do not hide the editor.

For each note pad, **Velocity source** selects Fixed, X or Y; for CC pads,
**On source** and **Off source** can be selected independently. Fixed uses the
configured values. X/Y use the inverted and normalized touchpad axes for KB1
and PMP axes for KB2, even in single-player. Changing a pad's action resets its
sources to Fixed.

In Bow, Pad, Guitar and Pad Hold, touch the relevant surface before pressing an
axis-driven pad. In Pad Hold the last position remains available after lift.
A press without the selected axis does nothing; release and press again after
touching. Note velocity is sampled on press (minimum 1).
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

In Keyboard and Pad Hold modes, drone notes keep sounding. In Bow, Pad and Guitar,
expression and contact gating still apply: lift silences the notes but remembers the drone;
a fresh gesture plays it again. Mode changes, input/focus/capture resets and
terminal entry clear a touch-mode drone. Drone notes are not saved across restarts.

With the arpeggiator enabled, DRONE latches the held notes as part of the
arpeggio, not as a separate sustained sound. They keep following the pattern's
rows, rests, gate and transport after the note keys are released. Live notes
can be added alongside them. Touch lift still silences touch-gated modes;
touch return resumes through the sequencer, without an extra unquantized note.
Another Ctrl tap replaces the drone with the other held notes, or clears it
when there are none. Panic clears the latched arpeggio too.

## Arpeggiator

Open **Music > Arpeggiator** (Esc, numpad 6, then 8). Turn it on,
choose the shared clock/tempo, subdivision (1/4, 1/8, 1/16, 1/32 or
1/64), gate from 1–100%, and the player to edit. Choose **New named
pattern** or select a saved pattern and open its editor. **Menu + A** opens
the arpeggiator editor, **Menu + M** opens the surface mapping editor, and
**Menu + I** returns to the instrument view. The mapping editor requires a
touch play mode. The former AltGr shortcuts and F11/F12 editor aliases are no
longer used.
You can create a new named pattern while the editor is open; pending changes
to the current pattern are saved before switching. If saving fails, the current
edit remains open and the error is displayed.
Hold Menu to see the shortcuts on the keyboard. **SEL + left Ctrl**
toggles the arpeggiator for that keyboard; **Menu + Q** independently toggles
the live quantizer. In **Gate and notes > Arpeggiator scope**, select individual
or global. Global combines both keyboards' melodic notes with the activating
keyboard's pattern, gate and MIDI output. Changing scope stops playback; the
individual pattern selections remain available. Arpeggiated notes bypass the
live quantizer, while other live notes and Drums can still be quantized.
The MUSIC panel's **Quantize** line shows **ARP [pattern name]** for the selected
player (or the open editor), **NO** for normal play, or the live quantizer's
step size, such as **1/16**.

The editor uses the first ten keys of each of the five note rows as an
orthogonal 5-by-10 grid, a 10-column window into 64 steps. Its continuous accent
outline surrounds only the sequencer; the other keys and the selected profile's
numpad remain visible. Leaving the editor restores the normal keyboard layout.
Press cells to toggle them; white means on, dark gray means muted and black
means off. SEL + cell creates a muted note or toggles an existing note's mute.
Press a muted cell without SEL to remove it. Muted notes are silent but count
toward the loop length, allowing trailing rests. The outline marks the current
step. Keys show the
physical letters and symbols for the selected keyboard legends, including
unavailable note keys. Left/Right
scroll one step; Ctrl+Left/Right changes subdivision. Both assigned
keyboards edit the same window. Patterns are saved automatically as they are
created or changed. If saving fails, the error is displayed and the live edit
remains in memory; closing the application is still possible, but unsaved
changes will be lost. Entering the editor releases held notes; return to
playing mode to enter notes again.

The right menu stays in the Arpeggiator section while the editor is open.
Esc switches focus between editing cells and adjusting the menu; the Gate and
note mode submenu remains available. Navigation to other sections is blocked
with a warning, including **Menu + Q**. **Menu + I**
returns directly to the instrument, and **Menu + M** switches to mapping;
both first save any pending arpeggio edits. Changing pattern or player inside
the editor does not replace the saved context.

**Menu + F1–F12** selects the first twelve saved patterns for the keyboard
used. In the editor it also switches the pattern being edited, saving pending
edits first. Use **Arpeggiator > Rename pattern** (numpad 0) to rename the
selected pattern. The editor's output screen shows its name, length and
whether occupied steps are outside the visible window. Arrows mark hidden
steps; lines are labelled bar.beat using the current subdivision and clock
meter. Bar lines are red, following note color saturation; other beat lines are
white.

Rows follow the currently held or latched drone notes in ascending pitch order:
the bottom row is the lowest pitch. In Literal mode, only the five lowest notes
have rows. The order updates on the next step when notes change or are retuned.
Under **Gate and note mode** (row 9),
select the player in row 1 and its **Note mode** in row 3. **Literal** leaves
rows without a corresponding held note silent (the default). **Cyclic** repeats
the ordered notes across the five rows: with two notes A and B (A lower than B)
the rows are A, B, A, B, A. Duplicate pitches in the same step sound only once. The mode is
saved separately for KB1 and KB2 and changes on the next step.
Multiple cells in one column form a chord;
empty or entirely muted columns are rests. The loop ends at the last occupied
column, including muted notes, and an empty pattern is silent. Each keyboard has its own pattern and notes with a
shared transport. A saved pattern can also be assigned to a numpad pad; it
switches at the next step, or immediately while transport is stopped.

For each player, row 2 of **Gate and note mode** selects **Fixed**, **X**, **Y**,
**X inverted** or **Y inverted** gate. The inverted variants affect only the gate mapping. The selected
controller axis maps linearly from 1% to 100%; without an available touch
sample the fixed gate applies. Pad Hold retains the last sample. Gate changes
note duration, not step spacing. Changing clock, tempo or subdivision while
playing releases active notes for safety: release and press the keys again.
Timing is scheduled independently of the graphical refresh but is not
guaranteed real-time.

## Clock

Open **Music > Clock** (Esc, numpad 6, then 0), or **Menu + C** on either
assigned keyboard. Arpeggiator row 2 also opens this shared menu.
**MIDI Clock output** (row 7) enables or disables clock transmission; it starts
disabled on each launch. On Linux, connect the independent **Computharp Clock:
MIDI Clock** output in your MIDI patchbay. On Windows, it connects separately to
the currently selected shared MIDI output; disable and re-enable it after changing
that destination. External MIDI or JACK clocks are not retransmitted.
With Internal selected, output sends MIDI Start and 24 clock pulses per quarter
note, beginning at the next bar boundary; it sends Stop when disabled, switched
to an external clock, reconfigured or closed. The port remains available while
disabled on Linux. Timing errors are reported and stop transmission instead of
silently sending an out-of-sync clock.
Select **Internal**, **MIDI Clock** or, on Linux, **JACK Transport**.
The internal tempo is adjustable from 20-300 BPM; external tempo is read-only.
**Beats per bar** and **Beat unit** set the internal/MIDI time signature
(for example, 3/4 or 6/8); JACK follows the timebase master's BBT meter.
The local meter is saved in working settings and full configuration presets.
Select a separate MIDI Clock input in row 5 and press Enter to apply it;
row 6 refreshes inputs. On Linux the virtual
input is named **Computharp clock: MIDI Clock input** and must be connected in
the ALSA patchbay; it is separate from the PMP input. Windows requires an
existing MIDI input. MIDI transport follows Start, Continue, Stop and Song
Position; with no clock preroll the first step sounds at the first pulse and
its gate is calculated once the next pulse establishes tempo. JACK requires a
running server and valid BBT from a timebase master. If BBT remains stuck while
frames advance, Computharp warns and estimates timing from JACK frames and BPM;
bar alignment is approximate, particularly after seeks or tempo changes.
Hydrogen 1.2.6 can publish frozen BBT in Pattern mode; use Song mode for BBT
synchronization. Backward BBT loops realign the arpeggiator without disabling it.
Invalid BBT, transport
loss or disconnect silences the arpeggiator and reports an error; there is no
automatic fallback to the internal clock. JACK and ALSA ports are separate
clients, not automatically the same patchbay endpoint.

The accent-colored sector in MUSIC fills clockwise once per bar, independently
of pattern length or note subdivision. Its source, meter and state are shown
alongside it: Running, Stopped, Waiting, Lost, Estimated or Error.
It continues to display the clock with arpeggiator and quantizer disabled,
without generating notes. External signal loss stops extrapolation.

## Live quantizer

Open **Music > Live quantizer** (Esc, numpad 6, then 9). Enable it and
choose an independent grid of 1/4, 1/8, 1/16, 1/32 or 1/64 notes.
Optionally enable **Quantize release**. These settings are saved; the
quantizer is off by default. Its status appears in the terminal while enabled.

The quantizer delays live note events to the grid, adding up to one grid
interval of latency. A short tap released before its delayed note-on is
cancelled. With release quantization off, note-offs are immediate; with it on,
they are also aligned to the grid. It uses the shared **Music > Clock** source
and tempo, but not its subdivision. When an external transport is stopped or
unavailable, quantization is bypassed and live notes play immediately.
Arpeggiator output, drone notes and numpad actions are not quantized.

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
Right and numpad +/- skip zero. A combination outside the named presets displays
**Customized**; a named preset is shown when its H/V match and all offsets are
zero. H/V and offsets are saved across restarts and included in configuration
presets.

To save a custom H/V pair, edit **Music > 4 H rule / 5 V rule**, then choose
**7 Save H/V layout**, type a name and press Enter. Duplicate names or H/V pairs
are rejected rather than overwritten. Saved layouts join the built-ins in
**3 Layout preset**, persist across restarts, are included in configuration
presets and survive General reset.

While playing, **Ctrl + Shift + numpad +/-** cycles the built-in layouts followed
by saved layouts, wrapping at either end. Either Ctrl/Shift key is supported,
with both modifiers on the same assigned keyboard. This shortcut changes shared
H/V only: it preserves row offsets, does not change the scale, ignores key-repeat
and does not latch a drone when Left Ctrl is released.

In **Music > Row offsets**, adjust the Z, A, Q, 1 and F1 rows independently
from -12 to +12 semitones, or reset all offsets to zero. Settings are shared by
both keyboards, including in multiplayer. Selecting a layout in the menu resets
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
maps outgoing messages independently of the **PMP input** channel/X-Y mapping.
The shared mapping library starts with Piano, Guitar, Pad, Pad Hold and Bow
banks. Each bank owns its note mode and cards. Solo, KB1 and KB2 select banks
independently; changes to a shared bank affect everyone using it. In **Mapping
banks**, select, create or rename a bank and change its note mode. **Enter +
BOW** cycles the selected player's banks.
Both inputs remain available simultaneously. **Guard** adjusts the shared output
rate limit. **Backspace** goes back; numpad keys do not change scales while the
terminal is open.

**Surface mapping cards** or **Menu + M** opens a keyboard mapping editor for the selected
bank. Each mapping occupies a key; additional pages provide more slots.
Press a key to enable or disable its mapping, or hold **SEL** and press it to
edit. While **SEL** is held, editable keys show **Edit** in their upper-right
corner. Pressing an empty key creates a mapping and opens its settings. Use
**Page Up/Page Down** to change pages and **Left/Right** to select the KB1
(touchpad) or KB2 (PMP) bank. **Backspace** returns from card settings to the
keyboard; **Esc** returns to the previous menu. Each key shows its physical legend alongside the card name;
**Menu + I** returns to the instrument and **Menu + A** opens the arpeggiator.
Automatic key labels place the source above the destination, for example
`Touch Y` / `CC11` or `PMP Spd` / `Press`, without status prefixes or arrows.
`On` means onset Y, `Spd` swipe speed, `Dist` distance, `Bend` pitch bend,
`Press` channel pressure, `Vel` velocity, and `Gate` arpeggiator gate.
Custom names use up to two lines without adding a destination. Empty slots have
no placeholder, only their physical key legend.
Enabled cards use the note palette's green and disabled cards its red, with
the configured color intensity and automatic black/white text contrast.
These status colors remain colored even when the note scheme is Neutral;
at zero intensity both backgrounds are black. The outline marks selection.

Bank selection, rather than an individual card assignment, determines which
player uses a card. A blank name is automatic; otherwise the custom name is
displayed. Edit each card's independent physical Touchpad or PMP source,
target, inversion and release behavior. Sources include X, Y, onset Y, swipe
speed, distance and area. In multiplayer, Touchpad sources in KB2's bank read
PMP; explicit PMP sources read PMP for either player.
A source may drive several targets at the same time.
Targets include velocity, arpeggiator gate, disabled, pitch bend, channel
pressure and CC0–127. PMP distance and area require the optional input CCs
and finger count described below. Edits save
immediately. A red conflict warning names competing cards sharing a target.
Equivalent Touchpad/PMP pairs are intentional fallbacks and do not produce a
warning; if both are available, the first card wins. Held/default release values apply only when no live card
drives that target. Touch sends the current position; velocity is sampled at
note onset. Existing settings and presets without a mapping library use the
new default banks, while unrelated settings remain intact.

Across controllers, shared destinations follow the last contact onset;
releasing it restores the other still-held controller's latest value. Mapped
controls share the **Guard** rate limit; neutral resets bypass it.
Pitch bend is bipolar: 0 is full bend down (-8192), 64 neutral and 127 full
bend up (+8191). The synthesizer sets the bend range.

Output banks share the existing settings file with input mappings, touchpad
settings and the rate limit.

**Surface response > 0 Swap Touchpad / PMP** exchanges the two mapping-source
roles in singleplayer, without editing the saved banks or selecting different
MIDI ports/channels. For example, PMP can drive cards assigned to Touchpad while
playing from the secondary keyboard. X/Y, onset Y, swipe speed, distance and
area follow the exchanged roles, as do axis-driven keypad controls.
PMP still receives its configured MIDI messages; touchpad capture and each
device's axis inversion remain physical. Input plots and Output columns identify
the real device, and the MIDI panel shows `sources Touchpad <-> PMP` while active.
Changing this option stops notes and clears held controller values; release old
keys/contacts before resuming. The preference is saved until disabled, included
in full configuration presets, and reset by General reset. Multiplayer ignores
it without forgetting it; its usual KB1/Touchpad and KB2/PMP associations remain.

CC names follow the [MIDI Association's controller assignments](https://midi.org/midi-1-0-control-change-messages);
the receiving synthesizer may assign different meanings. Selecting an entry
still sends a single raw 7-bit CC: LSB, bank-select, RPN/NRPN and velocity-prefix
entries do not automatically generate the additional messages those protocols
need. CC120-127 are channel-mode commands, not continuous sound parameters;
they can stop notes or reset/change the synthesizer's mode, so selecting one
shows a warning. Use these special-purpose CCs only when the receiver expects them.
### Touchpad multitouch distance and area

In **Surface mapping cards**, assign **Touchpad distance** or **Touchpad area**
as a card source. Cards belong to their bank and are saved in settings and
mapping presets; the default banks have no distance or area bindings.

- **Menu + X** toggles multitouch for the originating player, with a temporary ON/OFF
  preview. The selection is saved per player and defaults to ON. In single-player
  the shared touchpad uses KB1's setting; PMP geometry is configured separately.
- With multitouch OFF, new fingers retrigger the held keyboard notes in Bow,
  Pad and Guitar using the new finger's Y for velocity, and notes continue
  until the last finger lifts. Notes shared with a drone or pad on the same
  output and channel are protected from retrigger. Pad Hold keeps its existing
  note behavior. Distance and area are disabled while multitouch is OFF.
- **Surface > 7 Multitouch guard** requires a stable two-finger or three-plus-finger
  gesture before updating distance or area while fingers remain down. A short
  two-finger gesture also commits its final distance on release, unless it is a
  guarded transition from an area gesture. Short area gestures are filtered.
  The default is **150 ms**, adjustable
  from **0 to 500 ms**; 0 disables it. Left/Right changes it by 10 ms, numpad +/-
  by 50 ms. Switching gesture types restarts the timer, filtering brief intermediate
  contacts when placing or lifting fingers. Once recognized, geometry updates
  normally; X/Y and notes are not delayed. The setting is autosaved and included
  in presets; older settings/presets use 150 ms. Changing the delay discards any
  pending recognition and requires a fresh touchpad frame.
- **Exactly two fingers:** distance between normalized X/Y positions, scaled
  to 0-127. Distance 1 reaches 127; greater distances are clipped. The XY graph
  draws a white line between the dot centers.
- **Three or more fingers:** only area is active. A convex polygon encloses
  the contacts, excluding interior/duplicate points and avoiding crossing edges.
  Its area runs from 0 to 127 for the full normalized pad. Collinear contacts
  have area zero. The XY graph shows a white outline and light fill.
- In each mapping card, **On release** selects **Hold last value** or
  **Send default** when the last finger lifts; **Saved default** sets the
  value from 0 to 127. These settings are saved with the card. For pitch bend,
  64 is center and 0 is full bend down.
  Focus loss, paused capture and terminal entry preserve area/distance outputs;
  they do not trigger the release action. When an area/distance stream is
  cleared, **Send default** uses its saved CC or pressure value; **Hold last
  value** resets CC/pressure to 0. Pitch bend resets to center for safety.
  Safety resets and entering Keyboard
  also send MIDI Reset All Controllers and restore standard keyboard controls,
  which can override controller values depending on the receiving synth. A real
  pitch-bend value zero still means full bend down.
- Values use raw normalized contact coordinates, independently of Bow
  sensitivity, smoothing and deadzone. All mapped outputs share the Guard budget.
- With multitouch ON, extra fingers do not add notes or take over the primary musical contact.
  Geometry controls can continue from remaining contacts after that contact
  lifts, while its notes are silenced unless PMP is still touched.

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
3. Select **Bow**, **Pad**, **Guitar** or **Pad Hold** under **Play mode**. Hold
   **SEL** and press PMODE to cycle the modes.
4. In **PMP input**, set the receiver's MIDI channel (1-16),
   X CC and Y CC (0-127), then select **Apply**. Alternatively, open
   **PMP multitouch** and select **Learn X**
   or **Learn Y** and move that controller control: the next valid CC message
   sets its CC and the channel. All enabled input CCs must be distinct.
5. In **PMP multitouch**, optionally configure or learn the **Fingers**,
   **Distance**, and **Area** CCs, then select **Apply**. They default to off.
   Fingers is the direct count from 0 to 127. Distance is available with exactly
   two fingers and area with three or more; each requires a fresh value at that
   count. Zero is a valid distance or area.

Each of Bow, Pad, Guitar and Pad Hold has its own PMP input mapping, saved after **Apply** or a
successful Learn and restored on launch. Switching modes (including with
SEL + PMODE) loads that mode's mapping. **Reset** restores only the current mode
to channel 1, X CC40 and Y CC41, cancels Learn and unapplied edits, and saves
the reset. These defaults are not a verified PMP preset. Applying, learning
or resetting clears PMP touch and stops its sounding notes without reconnecting
the MIDI input.

Mappings share the existing settings file: `$XDG_CONFIG_HOME/computharp/touchpad.conf`
(or `~/.config/computharp/touchpad.conf`) on Linux and
`%APPDATA%/computharp/touchpad.conf` on Windows. Older files without mappings
use the defaults. Read/write errors appear in the pinned output bar and terminal.

The **PMP input** menu counts received messages (including repeated values)
and shows the latest message. This
activity display is before channel/CC filtering: for example, `ch 5 CC74 = 96`
proves reception even if the PMP mapping expects channel 1, CC40/41. Other message
types are shown as hexadecimal bytes; SysEx shows only a three-byte prefix.
It works independently of play mode, held keys and touch.

The menu also shows raw X/Y values (0-127), the last incoming Note On velocity,
and either the incoming touch note in single-player or the finger count and
available distance/area in multiplayer. PMP input values are not shown
in the progress bars; its white XY dot remains visible. These values follow the
applied channel/CC mapping, not unapplied edits. X/Y and velocity retain their
last values after lifting; `-` means no matching value has arrived yet.
Disconnecting or applying a mapping clears the indicators. These are raw input
indicators and can remain active if musical onset times out waiting for Y.

Linux touchpad XY display shows every live non-palm finger as a separate dot.
The main XY dot is white for both touchpad and PMP; additional fingers keep distinct colors.
Only the first eligible contact owns notes; additional fingers do not take over
or add notes, but drive the distance/area bindings above. PMP input still reports
one contact and therefore shows one dot. Per-contact polyphony is not implemented.

PMP uses 7-bit X/Y values. In single-player, a positive-velocity Note On is
touch onset; matching Note Off or Note On with velocity zero is release. In
multiplayer KB2 requires a configured Fingers CC: zero to positive starts a
touch, positive to zero releases it, and further count changes do not retrigger.
The Fingers CC is an input and is not forwarded as such. The selected play mode
generates the outgoing notes. The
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
2. In **PMP input > PMP multitouch**, use **Learn X** while moving horizontally and **Learn Y**
   while moving vertically. Verify the learned CCs are distinct and match the
   phone's profile. Learning also selects the received channel; CC40/41 are
   only defaults, not a verified Poor Man's Pedal preset.
3. In **Mapping banks**, select Pad and use **Surface mapping cards** to edit
   its physical sources and MIDI targets. Its defaults include Y to CC11 and
   X to CC1. Enable X output if desired.
4. Lift and retouch the phone after learning or applying, and hold note keys.
   In single-player the phone must send Note On on contact and matching Note Off
   on lift. In multiplayer it must send the configured Fingers CC instead; X/Y
   CCs alone do not start notes. **Disconnect** stops a stuck touch.

Both sources now use the same surface-response processing and saved
sensitivity, smoothing and border-deadzone settings. The controls are visible
for surface input. Output mappings belong to the selected bank.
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
| Pad Hold | Polyphonic held keys, independent of touch | Current Y, retained on lift | Current Y, retained on lift |

Pad Hold plays notes whether or not a controller is touched, using the current or
last retained Y for velocity (127 before the first touch). It retains the last
mapped controller values, including X/Y and multitouch controls.
Panic, mode changes
and input/capture resets still reset controls. The **Output Touchpad** and
**Output PMP** columns show enabled mapping cards by physical input, including
velocity and arpeggiator gate. Each bar shows that card's latest value after
inversion and its configured release behavior; `-` means no value is available.
When cards share a destination, these are individual card values, not necessarily
the value selected by destination arbitration or a MIDI message sent on the wire.
In multiplayer, KB1/KB2 identify the bank; KB2's Touchpad sources use PMP.
If a column runs out of space, `...N more` counts its hidden cards. The touchpad plot
also keeps the last position as a half-transparent dot until the next touch
or reset.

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
Lifting resets its mapped destination (CC1 to zero by default, pitch bend to
neutral), except in Pad Hold. Disabling the X source still resets it.
Bow does not use this X source.
### TOUCH key and MIDI panic

Backspace is labelled **TOUCH**. In Bow, Pad and Guitar, hold it to simulate
touch contact: selected notes start at velocity 127; releasing it stops them
only if no other controller or keyboard TOUCH key remains held. Guitar keeps
its per-row monophony. The virtual key sends only Note On/Off: no expression,
modulation or other CC changes. If the synthesizer's volume/expression is at
zero, velocity 127 alone will not make those notes audible. Keyboard mode
and Pad Hold modes remain direct; TOUCH does not affect them. Inside the terminal, Backspace still
goes back or edits text.

**SEL + numpad \*** works while playing, navigating the terminal,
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

## Linux touchpad in touch-controlled modes

Select **Bow**, **Pad**, **Guitar** or **Pad Hold** under **Play mode** (also included in the SEL + PMODE mode
cycle). No MIDI input or PMP receiver is needed. One readable Linux
type-B multitouch touchpad is required; touchscreens and ordinary mice are not
selected. Multiple touchpads currently produce an explicit error rather than
silently choosing one. This mode is not implemented on Windows.

- Assign keyboards with Insert/Delete. Hold note keys to select pitches.
- All four modes default to CC11 Expression, like their PMP counterparts:

  | Touchpad mode | Notes | Velocity | Expression (CC11 by default) |
  | --- | --- | --- | --- |
  | Bow | Held keys sound while touching | Initial Y, latched until lifting | Two-axis movement speed |
  | Pad | Held keys sound while touching | Current Y when each note starts | Current Y |
  | Guitar | One held note per physical keyboard row | Current Y when each note starts | Current Y |
  | Pad Hold | Held keys sound independently of touch | Current Y, retained on lift | Current Y, retained on lift |

  By default, pad/guitar X maps linearly to CC1; **Enable pad/guitar X output** disables
  it for both touchpad and PMP. Guitar stops an empty row immediately.
  All modes share capture/pause, touch status and the output guard.
  The shared sensitivity/smoothing controls affect bow speed only, for both sources.
- In Bow, Pad and Guitar, touch the pad to start held notes and lift to stop them.
  Pad Hold notes play independently of touch.
- Touchpad Y is inverted: top = 127, bottom = 0 for pad/guitar CC11 Expression.
  Note velocity has a minimum of 1. This applies to all four touchpad modes;
  PMP's incoming Y direction is preserved.
- The pinned surface-response panel has a **Border deadzone** slider from 0-25% per
  edge (default 0%, disabled). The border bands saturate coordinates at their
  endpoints: left/right give X=0/127, top/bottom give Y=127/0. Touches in the
  bands still play normally; they are not ignored. The inner area is rescaled
  linearly to the full range, so a 10% setting uses the central 80% of each axis.
  This applies to both controllers in all four touch-controlled modes. Bow motion within a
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
mode (Right increases it by 5, numpad +/- changes it by 10; changes apply and save at once).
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
as it is resized. Window size, decorations, fullscreen, maximization and transparency are
saved and restored on restart; minimized state is restored when the window
manager reports it. Assigned Insert/Delete keys are highlighted with a white
background; note-key colors and pressed-key highlights still work.
The main light-wood panel can have a light border, controlled by **Wood border**
in **Transparency**. Its opacity follows the background transparency. The
border is one logical pixel thick, with one clear pixel before its inner panel.
**Wooden plank** independently selects On or Off, even with transparency on;
**Follow background** preserves the original background-linked opacity.
The outer background is black;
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

- **Configuration/Preset** (Right or numpad +/-) picks a saved preset; **Load** applies it.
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
