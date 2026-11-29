#!/bin/zsh
source "${0:A:h}/harness.zsh"

assert_eq "" "$(sc_manifest_list)" "empty manifest lists nothing"
assert_fails "get on empty" sc_manifest_get /x

sc_manifest_add generated "$HOME/.zshrc" abc123 shell
sc_manifest_add symlink "$HOME/.config/tmux/tmux.conf" "$SCUTTLER_BASE/shell/tmux.conf" terminal
assert_eq "generated	$HOME/.zshrc	abc123	shell" "$(sc_manifest_get "$HOME/.zshrc")" "get returns the line"
assert_eq generated "$(sc_manifest_mode "$HOME/.zshrc")" "mode"
assert_eq symlink "$(sc_manifest_mode "$HOME/.config/tmux/tmux.conf")" "second entry"
assert_eq 2 "$(sc_manifest_list | wc -l | tr -d ' ')" "two lines"

# Re-adding a path replaces, never duplicates.
sc_manifest_add generated "$HOME/.zshrc" def456 shell
assert_eq 2 "$(sc_manifest_list | wc -l | tr -d ' ')" "still two lines"
assert_eq "generated	$HOME/.zshrc	def456	shell" "$(sc_manifest_get "$HOME/.zshrc")" "replaced"

sc_manifest_remove "$HOME/.zshrc"
assert_fails "removed" sc_manifest_get "$HOME/.zshrc"
assert_eq 1 "$(sc_manifest_list | wc -l | tr -d ' ')" "one left"
sc_manifest_remove /never/there   # no-op, no error

# An unreadable manifest is an error, never a truncation: add and remove fail
# and leave every line (each adopted original remove would restore) in place.
sc_manifest_add adopted "$HOME/.p10k.zsh" "$SCUTTLER_STATE/adopted/.p10k.zsh" shell
before="$(cat "$(sc_manifest_path)")"
chmod 000 "$(sc_manifest_path)"
assert_fails "add refuses an unreadable manifest" sc_manifest_add generated "$HOME/.new" abc shell 2>/dev/null
assert_fails "remove refuses an unreadable manifest" sc_manifest_remove "$HOME/.p10k.zsh" 2>/dev/null
chmod 644 "$(sc_manifest_path)"
assert_eq "$before" "$(cat "$(sc_manifest_path)")" "unreadable manifest left exactly as it was"
assert_eq "" "$(print -l "$SCUTTLER_STATE"/.sc.*(N))" "no temp file left behind"

t_done
