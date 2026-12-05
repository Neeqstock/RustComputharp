#!/bin/sh
set -eu

APP_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if [ ! -x "$APP_DIR/computharp" ]; then
    printf '%s\n' "Computharp executable missing or not executable: $APP_DIR/computharp" >&2
    exit 127
fi
cd "$APP_DIR"
exec "$APP_DIR/computharp" "$@"
