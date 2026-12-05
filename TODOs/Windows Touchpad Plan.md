# Windows touchpad support

Status: planned; no Windows touchpad backend is implemented or hardware-certified.
Target Windows 10/11 Precision Touchpads first. Legacy mouse-only touchpads may
not expose absolute contacts; report unsupported hardware explicitly.

## 1. Feasibility spike: the release gate

Build a small diagnostic in the Windows input adapter, not in the musical core.
Enumerate available digitizer/touchpad devices and investigate Raw Input
registration for HID usage page **0x0D**, usage **0x05**.

Verify on actual I2C and USB hardware:

- Whether Windows exposes usable raw touchpad reports to this application.
- Availability of contact ID, X/Y, tip switch, confidence, contact count and
  scan time, and whether reports continue while typing.
- Which foreground/focus restrictions apply.
- Whether desktop pointer/gesture behavior can be suppressed and safely restored
  for the selected device without administrator privileges or driver changes.

**Do not equate raw observation with exclusive capture.** `WM_INPUT` can deliver
background input, but that does not itself stop the operating system's gestures.
Do not use pointer deltas as a success-shaped replacement for absolute contacts.
If supported APIs cannot provide safe capture, expose a clearly labeled
monitor-only capability and obtain a design decision before offering musical
capture. Do not change global touchpad settings, calibration or feature reports
behind the user's back.

## 2. Normalize input through the existing seam

- Parse the device's HID report descriptor; do not hard-code report offsets.
- Respect report IDs, logical ranges and multipart frames/contact counts.
- Normalize X/Y to 0..1 with the same orientation as Linux.
- Track contacts by stable ID; ignore confidence-failed/palm contacts.
- Keep the primary contact stable until lift; remaining contacts do not take over
  in existing single-contact musical modes.
- Extend the input seam only as needed so both platforms produce the core's
  `TouchpadFrame` (position, visual contacts and monotonic time).
- Share sensitivity, smoothing, border deadzone and music processing in the core.

## 3. App lifecycle and errors

- Select one device explicitly when multiple candidates exist.
- Capture only in a touchpad play mode, while focused and outside the terminal.
- Focus loss, terminal entry, mode exit, unplug, malformed input and shutdown
  release capture and stop notes/reset expression and modulation.
- Require lift/re-touch after rearming; no ghost onset from a resting finger.
- Report failure in the existing UI. Avoid automatic reconnect/capture loops.
- Keep keyboard Raw Input routing, MIDI and PMP usable independently.

## 4. Verification before enabling it by default

1. Parser fixtures: multiple descriptors/report IDs, range endpoints, several
   contacts, palms, lift, truncated reports, missing frames and timestamps.
2. Feed equivalent recorded Linux/Windows frames into the core and compare notes,
   expression, deadzone behavior and reset messages.
3. Test both I2C and USB Precision Touchpads on Windows 10/11, with typing,
   system palm rejection, sleep/resume, focus changes and disconnects.
4. Verify desktop gestures are restored after normal exit and error paths.
   Record any process-crash limitation before claiming exclusive capture.
5. Windows CI: compilation and synthetic tests without touching real hardware.
6. User-led musical validation of latency and Bow/Pad/Guitar response.

## Sources

- [Windows Precision Touchpad collection](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/touchpad-windows-precision-touchpad-collection)
- [WM_INPUT and foreground/background behavior](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-input)

The Precision Touchpad specification documents device reports, not a guarantee
that every desktop application can read or exclusively capture every touchpad.
