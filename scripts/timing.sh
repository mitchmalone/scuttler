#!/usr/bin/env bash
# Summon timing — what the user feels, end to end (AGENTS.md performance budgets,
# DECISIONS 2026-11-30). The app records only when launched with SCUTTLER_TIMING=1;
# samples land in ~/Library/Logs/scuttler-timing.log as `<epoch s>\t<metric>\t<ms>`.
#
#   scripts/timing.sh --record   quit scuttler, set the log aside, relaunch it from
#                                /Applications with SCUTTLER_TIMING=1 (the env lives
#                                only in that process: the next normal launch is off)
#   scripts/timing.sh            p50 / p95 / max per metric over the whole log
#   scripts/timing.sh --since N  only samples from the last N minutes
#   scripts/timing.sh --off      relaunch scuttler without timing
#
# Metrics, each against its budget:
#   summon     hotkey received (Rust) -> first frame painted in the panel   < 100 ms
#   keystroke  input -> the results it produced painted                     < 16 ms
#   enter      Enter keydown -> panel hidden (Rust's hide returned)         < 50 ms
#   show       the native half of summon (hotkey -> show_and_make_key)      context
#
# Summon is also split by how long the panel sat hidden first: warm (< 10 s) and
# cold (>= 60 s). Cold well above warm is WebKit suspending the hidden page.
#
# Cross-process numbers (summon, enter) compare the webview's Date.now() with Rust's
# wall clock: 1 ms resolution. Percentiles are nearest-rank.
set -euo pipefail

LOG=$HOME/Library/Logs/scuttler-timing.log
APP=/Applications/scuttler.app

relaunch() {
  if pgrep -x scuttler >/dev/null; then
    osascript -e 'quit app "scuttler"' >/dev/null 2>&1 || pkill -x scuttler || true
    for _ in $(seq 1 50); do pgrep -x scuttler >/dev/null || break; sleep 0.1; done
  fi
  open -a "$APP" "$@"
}

record() {
  if [[ -s "$LOG" ]]; then
    mv "$LOG" "$LOG.$(date +%Y%m%d-%H%M%S)"
  fi
  relaunch --env SCUTTLER_TIMING=1
  echo "recording to $LOG"
  echo "summon and dismiss ~30 times with a few seconds idle between (include some"
  echo "after a minute or more hidden), type a few queries, Enter a few launches;"
  echo "then: scripts/timing.sh   (and scripts/timing.sh --off when done)"
}

report() {
  local since=${1:-0}
  if [[ ! -s "$LOG" ]]; then
    echo "no samples in $LOG — run scripts/timing.sh --record first"
    return 1
  fi
  printf '%-12s %5s %8s %8s %8s  %s\n' metric n p50 p95 max budget
  row summon summon "$since" all '< 100 ms'
  row '  warm' summon "$since" warm 'hidden < 10 s before the summon'
  row '  cold' summon "$since" cold 'hidden >= 60 s: WebKit suspension shows here'
  row keystroke keystroke "$since" all '< 16 ms'
  row enter enter "$since" all '< 50 ms'
  row show show "$since" all 'native half of summon'
}

# One line of the report: label, metric, since (epoch s), hidden filter, note.
row() {
  local label=$1 metric=$2 since=$3 hidden=$4 note=$5
  awk -F'\t' -v m="$metric" -v since="$since" -v h="$hidden" '
      $2 != m || $1 < since { next }
      h == "warm" && !($4 != "-" && $4 < 10000) { next }
      h == "cold" && !($4 != "-" && $4 >= 60000) { next }
      { print $3 }' "$LOG" \
    | sort -n \
    | awk -v label="$label" -v note="$note" '
        function rank(p,  r) { r = int(NR * p); if (r < NR * p) r++; return r < 1 ? 1 : r }
        { v[NR] = $1 }
        END {
          if (NR == 0) { printf "%-12s %5d %8s %8s %8s  %s\n", label, 0, "-", "-", "-", note; exit }
          printf "%-12s %5d %8.1f %8.1f %8.1f  %s\n", label, NR, v[rank(0.50)], v[rank(0.95)], v[NR], note
        }'
}

case "${1:-}" in
  --record) record ;;
  --off)
    relaunch
    echo "scuttler relaunched without timing"
    ;;
  --since)
    [[ "${2:-}" =~ ^[0-9]+$ ]] || { echo "usage: scripts/timing.sh --since MINUTES" >&2; exit 2; }
    report $(($(date +%s) - $2 * 60))
    ;;
  "") report ;;
  *) echo "usage: scripts/timing.sh [--record | --since MINUTES | --off]" >&2; exit 2 ;;
esac
