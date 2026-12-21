# manifest.zsh — every path scuttler owns, and how (docs/ARCHITECTURE.md).
#
#   <mode>\t<path>\t<source-or-hash>\t<layer>
#
# One line per path; adding a path that is already listed replaces its line.
# Modes: symlink (→ base), generated (rendered; hash recorded), adopted (the
# original was moved to state/adopted/), touched (a marker-bounded stanza we
# appended to a file that stays the user's; the stanza's hash is recorded and
# remove strips it), root (a root-owned file written through sudo — only the
# sudoers rule, lib/sudoers.zsh; its hash is recorded and remove sudo-deletes it). This file is the whole basis for
# `doctor` and `remove` — a write that isn't here didn't happen, as far as
# scuttler is concerned.

sc_manifest_path() { print -r -- "$SCUTTLER_STATE/manifest"; }

# sc_manifest_add <mode> <path> <source> <layer>
sc_manifest_add() {
  emulate -L zsh
  local mode="$1" target="$2" source="$3" layer="$4" file
  local -a lines
  file="$(sc_manifest_path)"
  sc_state_init
  _sc_manifest_lines_except "$target" || return 1
  print -rl -- "${(@)lines}" "${mode}	${target}	${source}	${layer}" | sc_write_atomic "$file"
}

# _sc_manifest_lines_except <path> sets the caller's `lines` to every manifest
# line not for <path>. An unreadable manifest is an error (status 1), never an
# empty one: rewriting from a failed read would truncate it, and with it every
# adopted original remove would put back.
_sc_manifest_lines_except() {
  local file content line
  file="$(sc_manifest_path)"
  lines=()
  [[ -e "$file" ]] || return 0
  if ! content="$(cat -- "$file" 2>/dev/null)"; then
    sc_err "$(sc_tilde "$file"): unreadable, not rewriting it"
    return 1
  fi
  for line in "${(@f)content}"; do
    [[ -n "$line" ]] || continue
    [[ "${${(s:	:)line}[2]}" == "$1" ]] || lines+=("$line")
  done
  return 0
}

# sc_manifest_get <path> → the line, or status 1.
sc_manifest_get() {
  emulate -L zsh
  local file line
  file="$(sc_manifest_path)"
  [[ -f "$file" ]] || return 1
  while IFS= read -r line; do
    if [[ "${${(s:	:)line}[2]}" == "$1" ]]; then
      print -r -- "$line"
      return 0
    fi
  done < "$file"
  return 1
}

# sc_manifest_mode <path> → symlink | generated | adopted | touched, or status 1.
sc_manifest_mode() {
  local line
  line="$(sc_manifest_get "$1")" || return 1
  print -r -- "${${(s:	:)line}[1]}"
}

# sc_manifest_remove <path>
sc_manifest_remove() {
  emulate -L zsh
  local file
  local -a lines
  file="$(sc_manifest_path)"
  [[ -e "$file" ]] || return 0
  _sc_manifest_lines_except "$1" || return 1
  if (( ${#lines} )); then
    print -rl -- "${(@)lines}" | sc_write_atomic "$file"
  else
    sc_write_atomic "$file" < /dev/null
  fi
}

# sc_manifest_list → every line (may be empty).
sc_manifest_list() {
  local file
  file="$(sc_manifest_path)"
  [[ -f "$file" ]] && cat "$file"
  return 0
}
