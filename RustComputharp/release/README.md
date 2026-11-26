# Computharp

Release packages contain the application executable and this guide. The Linux package is a `.tar.gz`; the Windows package is a `.zip`. Both target x86_64.

## Linux

1. Extract the archive.
2. Ensure the system has ALSA runtime libraries and a desktop session.
3. Make sure your user can read the keyboard devices under `/dev/input/event*`. Access through the `input` group grants broad access to keystrokes; use the device-permission method recommended by your distribution.
4. Connect or start a MIDI output before launching the application.
5. Run `./computharp` from a terminal.

## Windows

1. Extract the archive.
2. Connect or start a MIDI output before launching the application.
3. Run `computharp.exe`.

The Windows package is compiled on a GitHub-hosted Windows runner. Availability of a build does not imply testing with every keyboard, MIDI device, or driver. UDP phone-touch input is not currently connected to the application.
