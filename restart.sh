#!/bin/bash
# Restart the whole s2m app and check it came back:
#   1. rebuild s2m if its source or Cargo files are newer than the binary
#   2. restart s2m: arrays -> tracks/cues, and the dashboard it serves (map,
#      triage, camera, outputs, sim; [dashboard] in s2m.toml)
#   3. wait for its API (:8767) and the dashboard (:8766)
#   4. print what is running: service, arrays connected, outputs
# The old Python dashboard service (s2m-dashboard) is stopped if it is still
# running: s2m serves the dashboard now. A running sim is stopped by the restart.
# Usage: ./restart.sh            (needs sudo for systemctl)
#        ./restart.sh --no-build
set -u
cd "$(dirname "$0")"
ok=1
say() { printf '%s %s\n' "$(date +%T)" "$*"; }
wait_http() {  # url, seconds
    local end=$((SECONDS + $2))
    while [ $SECONDS -lt $end ]; do
        curl -s -m 2 -o /dev/null -w '%{http_code}' "$1" 2>/dev/null | grep -q '^200$' && return 0
        sleep 1
    done
    return 1
}

if [ "${1:-}" != "--no-build" ]; then
    bin=target/release/s2m
    if [ ! -x "$bin" ] || [ -n "$(find src Cargo.toml Cargo.lock -newer "$bin" -print -quit 2>/dev/null)" ]; then
        say "s2m source changed: building..."
        if ! cargo build --release > logs/build.log 2>&1; then tail -20 logs/build.log; say "BUILD FAILED: not restarting"; exit 1; fi
    else
        say "s2m binary up to date"
    fi
fi

if systemctl is-active --quiet s2m-dashboard; then
    say "stopping the old Python dashboard (s2m serves the dashboard now)"
    sudo systemctl disable --now s2m-dashboard || ok=0
fi

say "restarting s2m"
sudo systemctl restart s2m || ok=0
if wait_http http://127.0.0.1:8767/api/nodes 30; then say "s2m up"; else say "s2m API not answering"; ok=0; fi
if wait_http http://127.0.0.1:8766/api/status 30; then say "dashboard up"; else say "dashboard not answering"; ok=0; fi

echo "---"
for s in s2m; do
    printf '%-14s %-8s since %s\n' "$s" "$(systemctl is-active $s)" "$(systemctl show -p ActiveEnterTimestamp --value $s)"
done
curl -s -m 3 http://127.0.0.1:8767/api/nodes | python3 -c "
import json, sys
n = json.load(sys.stdin); up = [x['name'] for x in n if x['status']['connected']]
print(f'arrays connected: {len(up)} of {len(n)}' + (' (down: ' + ', '.join(x['name'] for x in n if not x['status']['connected']) + ')' if len(up) < len(n) else ''))
" 2>/dev/null || echo "arrays: s2m API not readable"
curl -s -m 3 http://127.0.0.1:8766/api/arm | python3 -c "
import json, sys
print('ARMED' if json.load(sys.stdin)['armed'] else 'DISARMED: arrays not connected, nothing sent out (CoT in stays open). ARM it from the dashboard.')
" 2>/dev/null || echo "arm state: dashboard API not readable"
curl -s -m 3 http://127.0.0.1:8766/api/storage | python3 -c "
import json, sys
for k, s in json.load(sys.stdin).items():
    print(f\"storage: {k:10s} {s['dir']}  \" + (f\"on {s['mount']}, {s['free'] / 1e9:.0f} GB free\" if s['ok'] else 'MISSING: nothing can be saved (is the SSD mounted?)'))
" 2>/dev/null || echo "storage: dashboard API not readable"
curl -s -m 3 http://127.0.0.1:8766/api/outputs | python3 -c "
import json, sys
for o in json.load(sys.stdin)['outputs']:
    print(f\"output: {o['name']:24s} {o['content']:10s} {o['dest']:36s} {'on' if o['enabled'] else 'off'}\")
" 2>/dev/null || echo "outputs: dashboard API not readable"
echo "---"
if [ $ok = 1 ]; then say "all up"; else say "SOMETHING FAILED (see above; journalctl -u s2m / -u s2m-dashboard)"; exit 1; fi
