#!/bin/zsh
source "${0:A:h}/harness.zsh"

target="$HOME/Library/KeyBindings/DefaultKeyBinding.dict"
content=$'{\n  "~ " = ("insertText:", " ");\n}\n'

# plan: absent → create, nothing written
SC_MODE=plan; sc_files_reset
print -rn -- "$content" | sc_file_generated "$target" keyboard 2>/dev/null
assert_eq 1 "$SC_FILES_CHANGED" "plan: would create"
assert_no_file "$target" "plan wrote nothing"

# apply: create + manifest
SC_MODE=apply; sc_files_reset
print -rn -- "$content" | sc_file_generated "$target" keyboard 2>/dev/null
assert_file "$target" "created"
assert_eq "${content}x" "$(cat "$target"; print -n x)" "content exact incl. trailing newline"
assert_eq generated "$(sc_manifest_mode "$target")" "manifest: generated"
assert_eq "$(sc_hash "$target")" "${${(s:	:)$(sc_manifest_get "$target")}[3]}" "manifest hash"

# apply again: unchanged
sc_files_reset
print -rn -- "$content" | sc_file_generated "$target" keyboard 2>/dev/null
assert_eq 0 "$SC_FILES_CHANGED" "idempotent"

# check: edited by hand → drift
print "tampered" >> "$target"
SC_MODE=check; sc_files_reset
print -rn -- "$content" | sc_file_generated "$target" keyboard 2>/dev/null
assert_eq 1 "$SC_FILES_CHANGED" "check sees the edit"

# adopt: a foreign file is moved aside, never overwritten
other="$HOME/.config/foo/config"
mkdir -p "${other:h}"; print "theirs" > "$other"
SC_MODE=apply; sc_files_reset
print "ours" | sc_file_generated "$other" foo 2>/dev/null
assert_eq "ours" "$(cat "$other")" "ours in place"
assert_eq "theirs" "$(cat "$SCUTTLER_STATE/adopted/.config/foo/config")" "theirs parked under adopted/"
assert_eq generated "$(sc_manifest_mode "$other")" "final mode is generated"

# ---- touched revert: a file that existed before is never deleted ----
# It held only whitespace before the stanza went in; stripping the stanza
# leaves whitespace, and the pre-touch copy proves the file was theirs.
ws="$HOME/.config/ws/config"
mkdir -p "${ws:h}"; print -n $'\n\n' > "$ws"
SC_MODE=apply; print "[include]" | sc_file_touched "$ws" ws 2>/dev/null
assert_file "$(sc_touched_copy_path "$ws")" "pre-touch copy kept"
assert_ok "revert" sc_touched_revert "$ws" 2>/dev/null
assert_file "$ws" "their whitespace-only file kept"
assert_eq $'\n\nx' "$(cat "$ws"; print -n x)" "their content back as it was"
assert_no_file "$(sc_touched_copy_path "$ws")" "copy dropped after revert"
# a file we created from nothing (no copy) still goes when only whitespace is left
made="$HOME/.config/made/config"
print "[include]" | sc_file_touched "$made" made 2>/dev/null
assert_no_file "$(sc_touched_copy_path "$made")" "no copy for a file we created"
assert_ok "revert ours" sc_touched_revert "$made" 2>/dev/null
assert_no_file "$made" "file we created is deleted"

# ---- sc_write_atomic writes through symlinks, never replaces or drops into them ----
real="$T/dotfiles/vcs"
mkdir -p "$real" "$HOME/.config"
ln -s "$real" "$HOME/.config/vcs"                 # a symlinked directory
print "one" | sc_write_atomic "$HOME/.config/vcs/config"
assert_ok "dir link still a link" test -L "$HOME/.config/vcs"
assert_eq "one" "$(cat "$real/config")" "written into the real directory"
ln -s "$real/config" "$HOME/.vcsconfig"           # a symlinked file
print "two" | sc_write_atomic "$HOME/.vcsconfig"
assert_ok "file link still a link" test -L "$HOME/.vcsconfig"
assert_eq "two" "$(cat "$real/config")" "written through to the link's target"
ln -s "$real" "$HOME/vcsdir"                      # a link to a directory as the target
assert_fails "refuses a directory target" eval 'print three | sc_write_atomic "$HOME/vcsdir" 2>/dev/null'
assert_eq "" "$(print -l "$real"/.sc.*(N) "$HOME"/.sc.*(N))" "nothing dropped inside the directory"
assert_eq "two" "$(cat "$real/config")" "real file untouched by the refusal"
# sc_symlink_atomic over a link to a directory replaces the link, not drops into it
ln -s "$real" "$HOME/linkdir"
sc_symlink_atomic "$SCUTTLER_BASE/bin/scuttler" "$HOME/linkdir"
assert_eq "$SCUTTLER_BASE/bin/scuttler" "$(readlink "$HOME/linkdir")" "link replaced"
assert_eq "" "$(print -l "$real"/.sc.*(N))" "no link dropped inside the directory"

t_done
