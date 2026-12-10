#!/usr/bin/env bash
set -euo pipefail

if (( $# > 1 )) || [[ $# -eq 1 && $1 != --no-open ]]; then
    printf 'Usage: ./start.sh [--no-open]\n' >&2
    exit 1
fi

cd "$(dirname "$0")"
if [[ ! -x target/release/s2m || ! -d dashboard/.venv || ! -x dashboard/.venv/bin/python || ! -f s2m.toml ]]; then
    printf 'Error: run ./install.sh first\n' >&2
    exit 1
fi
mkdir -p logs

s2m_pid=
dashboard_pid=
cleanup() {
    local pid
    for pid in "$s2m_pid" "$dashboard_pid"; do
        if [[ -n $pid ]]; then
            kill "$pid" 2>/dev/null || true
        fi
    done
    for pid in "$s2m_pid" "$dashboard_pid"; do
        if [[ -n $pid ]]; then
            wait "$pid" 2>/dev/null || true
        fi
    done
}

check_children() {
    if ! kill -0 "$s2m_pid" 2>/dev/null; then
        printf 'Error: s2m stopped. See logs/s2m.log.\n' >&2
        exit 1
    fi
    if ! kill -0 "$dashboard_pid" 2>/dev/null; then
        printf 'Error: Dashboard stopped. See logs/dashboard.log.\n' >&2
        exit 1
    fi
}

wait_http() {
    local url=$1 end=$((SECONDS + 30)) code
    while (( SECONDS < end )); do
        check_children
        if code=$(curl --noproxy '*' -s --max-time 1 -o /dev/null -w '%{http_code}' "$url") && [[ $code == 200 ]]; then
            return 0
        fi
        if (( SECONDS < end )); then
            sleep 1
        fi
    done
    check_children
    printf 'Error: %s did not return HTTP 200 within 30 seconds. See %s.\n' "$url" "$2" >&2
    exit 1
}

trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

printf 'Starting s2m and dashboard. Logs are in logs/.\n'
target/release/s2m --config s2m.toml >logs/s2m.log 2>&1 &
s2m_pid=$!
dashboard/.venv/bin/python -u dashboard/monitor.py >logs/dashboard.log 2>&1 &
dashboard_pid=$!

wait_http http://127.0.0.1:8767/api/nodes logs/s2m.log
printf 's2m is ready on port 8767.\n'
wait_http http://127.0.0.1:8766/api/status logs/dashboard.log
check_children
printf 'Dashboard is ready at http://localhost:8766. Press Ctrl-C to stop both services.\n'
if [[ ${1:-} != --no-open ]]; then
    open http://localhost:8766 || printf 'Warning: Could not open the dashboard in your browser.\n' >&2
fi

while true; do
    check_children
    sleep 1
done
