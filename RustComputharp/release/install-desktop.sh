#!/bin/sh
set -eu

APP_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if [ ! -x "$APP_DIR/computharp" ] || [ ! -x "$APP_DIR/launch-computharp.sh" ] || [ ! -f "$APP_DIR/ComputharpLogo.png" ]; then
    printf '%s\n' "Extract the complete Computharp package before installing its desktop launcher." >&2
    exit 1
fi
case "$APP_DIR" in
    *[[:cntrl:]]*)
        printf '%s\n' "The package directory must not contain control characters." >&2
        exit 1
        ;;
esac
APPLICATIONS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$APPLICATIONS_DIR"
ICON=$(printf '%s' "$APP_DIR/ComputharpLogo.png" | sed 's/\\/\\\\/g')
LAUNCHER=$(printf '%s' "$APP_DIR/launch-computharp.sh" |
    sed 's/\\/\\\\\\\\/g; s/"/\\\\"/g; s/`/\\\\`/g; s/\$/\\\\$/g; s/%/%%/g')
cat > "$APPLICATIONS_DIR/computharp.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Computharp
Comment=Play MIDI instruments with computer keyboards
Exec=/bin/sh "$LAUNCHER"
Icon=$ICON
StartupWMClass=computharp
Terminal=false
Categories=AudioVideo;Audio;Midi;
EOF
printf 'Installed launcher: %s/computharp.desktop\n' "$APPLICATIONS_DIR"
