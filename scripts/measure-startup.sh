#!/usr/bin/env bash
# Cold start (NFR-01): launches the release build several times in smoke-test
# mode, which exits as soon as the UI reports ready, and prints each run and the
# median in milliseconds. The app's own number (process start to UI ready) is
# logged as `startup_ms` in its log file; this wall-clock time also includes
# loading the binary and exiting, so it is a little higher.
#
# Usage: scripts/measure-startup.sh [path-to-grimoire-binary] [runs]
# Set GRIMOIRE_DATA_DIR to measure against a different data folder.
set -euo pipefail

default_bin="target/release/bundle/macos/Grimoire.app/Contents/MacOS/grimoire"
[ -x "$default_bin" ] || default_bin="target/release/grimoire"
bin="${1:-$default_bin}"
runs="${2:-5}"

if [ ! -x "$bin" ]; then
  echo "No release build at $bin; build one with: npx tauri build" >&2
  exit 1
fi

now_ms() { python3 -I -c 'import time; print(int(time.time() * 1000))'; }

times=()
for i in $(seq 1 "$runs"); do
  start=$(now_ms)
  GRIMOIRE_SMOKE_TEST=1 "$bin" >/dev/null 2>&1
  end=$(now_ms)
  times+=($((end - start)))
  echo "run $i: $((end - start)) ms"
done

median=$(printf '%s\n' "${times[@]}" | sort -n | awk '{a[NR]=$1} END {print a[int((NR+1)/2)]}')
echo "median: ${median} ms (budget 2000 ms)"
