#!/usr/bin/env bash
# Runs only on a disposable hosted Mac. Both archives were hashed by the workflow.
set -euo pipefail
[[ "${RUNNER_ENVIRONMENT:-}" == github-hosted && "${RUNNER_OS:-}" == macOS ]]
root=$(mktemp -d "$RUNNER_TEMP/scuttler.XXXXXX")
ditto -x -k candidate.zip "$root/new"
ditto -x -k previous.zip "$root/install"
app="$root/install/scuttler.app"
new="$root/new/scuttler.app"
old=$(jq -r .version apps/www/src/lib/release.json)
test "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$old"
team=$(codesign -dv "$app" 2>&1 | sed -n 's/^TeamIdentifier=//p')
[[ "$team" =~ ^[A-Z0-9]+$ ]]
verify() {
  codesign --verify --deep --strict -R "=identifier \"com.mitchmalone.scuttlarr\" and anchor apple generic and certificate leaf[subject.OU] = \"$team\"" "$1"
  test "$(plutil -extract CFBundleShortVersionString raw "$1/Contents/Info.plist")" = "$VERSION"
}
verify "$new"
xcrun stapler validate "$new"

# macOS Bash 3.2 can continue past failed commands in a subshell function.
# Exit explicitly on each failed startup check, including the budget boundary.
boot() (
  export HOME="$root/$2"
  export XDG_CONFIG_HOME="$HOME/.config" XDG_CACHE_HOME="$HOME/.cache"
  export XDG_STATE_HOME="$HOME/.local/state" XDG_DATA_HOME="$HOME/.local/share"
  mkdir -p "$HOME/Library/Logs" "$HOME/Library/Preferences"
  log="$HOME/stderr.log"
  "$1/Contents/MacOS/scuttler" >"$log" 2>&1 &
  pid=$!
  trap 'kill -TERM "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
  for _ in {1..200}; do
    grep -q 'cold start' "$log" && break
    kill -0 "$pid" || break
    sleep 0.1
  done
  sleep 2
  cat "$log"
  kill -0 "$pid" || exit 1
  if grep -Ei 'hotkey registration failed|panicked' "$log"; then exit 1; fi
  cold=$(sed -n 's/.*cold start \([0-9]*\)ms.*/\1/p' "$log")
  [[ "$cold" =~ ^[0-9]+$ ]] || exit 1
  if [[ "$2" == fresh ]]; then
    if ((cold >= 1000)); then
      echo "fresh profile cold start took ${cold}ms, expected under 1000ms" >&2
      exit 1
    fi
    jq -e '.setupPending == true' "$HOME/.config/scuttler/config.json" || exit 1
  fi
  grep -q 'plugin(s):' "$HOME/Library/Logs/scuttler.log" || exit 1
)
boot "$new" fresh
boot "$app" upgrade
config="$root/upgrade/.config/scuttler"
db="$root/upgrade/Library/Application Support/com.mitchmalone.scuttlarr/scuttler.db"
test -s "$db"
size=$(stat -f %z "$db")
mkdir -p "$config/scratchpad"
echo 'Keep this pad' > "$config/scratchpad/release.md"
snapshot() {
  (cd "$config" && find . -type f ! -path './.build/*' ! -name '*.tmp' -print0 | sort -z | xargs -0 shasum -a 256)
}
snapshot > "$root/before"
ditto "$new" "$app"
verify "$app"
boot "$app" upgrade
snapshot > "$root/after"
diff -u "$root/before" "$root/after"
test "$(stat -f %z "$db")" -ge "$size"
test "$(sqlite3 "$db" 'pragma integrity_check')" = ok
