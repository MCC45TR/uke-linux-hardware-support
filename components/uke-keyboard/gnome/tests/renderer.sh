#!/usr/bin/bash
set -euo pipefail
runtime=$(mktemp -d)
export XDG_RUNTIME_DIR=$runtime
export GDK_BACKEND=broadway BROADWAY_DISPLAY=:45 GSETTINGS_BACKEND=memory GTK_A11Y=none GSK_RENDERER=cairo
gtk4-broadwayd :45 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true; rm -rf -- "$runtime"' EXIT
for i in {1..100}; do
    [[ ! -S $runtime/broadway46.socket ]] || break
    sleep .05
done
timeout 30 dbus-run-session -- gjs -m "$1" --check-panel-renderer
timeout 15 dbus-run-session -- gjs -m "$(dirname "$0")/media.js"
