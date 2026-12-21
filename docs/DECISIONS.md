# DECISIONS

> Append-only log of decisions with reasoning so choices aren't relitigated. Dated entries,
> **newest at the top.** Lightweight ADR format. The standing stack lives in `CLAUDE.md`.

---

### 2026-12-21 · Background releases

The local rehearsal takes over the launcher and opens Finder. For a working
Mac, `scripts/release.sh --background` builds a plain signed disk image with
hdiutil and tests the draft zip on a disposable GitHub Mac. The expected
digest comes from the local signing machine. The previous zip is pinned by
the published release facts. No signing credentials or user data leave the
Mac. The default local path remains available for testing a real profile.

### 2026-12-21 · 0.9.1 release hardening

- **Scratchpad.** An oversized untitled.md disappeared from the list and the next
  blank pad could replace it. The existing list command returns reserved names
  alongside readable pads. The existing write, delete and rename commands compare
  the last read text before changing a file. New names use an exclusive rename,
  edits use atomic replacement with the original creation time. A single writer
  serializes changes across panel mounts and keeps failed edits available for
  retry or Save As. External editors do not share this queue. Comparison and
  replacement cannot make a cross-process transaction.
- **App Store.** The 3 December display-name heuristic recommended removing one
  of two unrelated apps in a fixture. Only the known Pages, Numbers and Keynote
  ID pairs qualify. Ask Apple for missing successor IDs only. Verify both apps
  again before removal and keep destructive commands out of the copy action.
  Publish lookup results together with the scan that requested them. A child
  inheriting output pipes must not hold the entire refresh open past its deadline.
- **Off means off.** Start update checks only for an enabled updates plugin.
  Invalidate results on disable. A disabled user plugin stays in the inventory
  but gets no UI build. Disabling agent monitoring drops the listener, clears
  live sessions and stops herdr reads. Enabling it loads saved sessions.
- **Clipboard.** The previous summon fetched up to 200 copies of 100,000 bytes
  each. Load history only when requested. The existing get_clips command accepts
  currentOnly for explicit clipboard links, using the same concealed and transient
  checks. An unavailable copy cancels the link. clipboardHistory defaults to true
  for compatibility. Pausing stops the watcher and preserves existing history.
- **Jobs.** A failed account could look healthy and two simultaneous accounts
  overwrote each other's cache. Use one request limit across accounts, commit one
  merged cache and distinguish stale or unavailable runs from successful ones.
- **Installation.** A failed cask upgrade previously reported success when an
  old bundle existed. Verify the installed version. Self-update keeps a recovery
  copy until the intended path and version launch. If relaunch cannot be scheduled,
  attempt restoration and report its outcome. Cross-volume installations require
  manual upgrade to avoid a partial copy into a live application.

---

### 2026-12-18 · Ten themes after Polymet's palette cards; the card's five colours are the brief, the rest is ours

- **Context.** Polymet posted "10 palettes to theme your next app"
  (x.com/polymetai/status/2133610446536011896): five dark (Ember, Moss, Dusk, Cherry,
  Abyss) and five light (Tide, Clay, Fern, Saffron, Bloom), each a card of five roles:
  Background, Surface, Primary, Accent, Text. Mitch wants them in 0.9.1. A scuttler theme
  needs more than five colours: eight ANSI hues, six brights, selection, muted and the
  foreground steps, because the same file renders the terminal, the prompt, delta and
  the editors.
- **Decision (what ships).** Ten built-ins, named as the cards are, lowercase. Ember
  keeps its name beside `amber`: amber is a monochrome phosphor, Ember a full-colour
  theme. No default changes; the release notes suggest the light/dark pairs.
- **Decision (the mapping).** Background is `background`, Surface `lighter_background`,
  Text `foreground`, Primary `accent` and the ANSI slot of its hue, the card's Accent
  `[launcher] sigil` and the ANSI slot of its hue. Everything else is designed here to
  sit in the card's temperature, and written out in the file, not left to derivation,
  so it can be reviewed.
- **Decision (legibility wins over the card).** Anything drawn as text or a glyph is at
  least 3:1 on the theme's own background, and the ANSI hues 4.5:1 (yellow and orange
  3.2:1 on the light grounds, where 4.5 turns them brown). `themes.test.ts` holds the
  ten to that floor. Four card colours fail it and are used as fills only, as printed,
  in the selection: Saffron's Primary (gold, 2.0:1), so its roles swap and the indigo is
  the accent; and the Accents of Tide (2.0), Bloom (1.9) and Fern (1.3). Their sigils
  are the same hue deepened (Tide, Bloom, Saffron) or the primary (Fern).
- **Decision (the licence).** The post states none. A hex value is not a work, the names
  are common words, the card images are not shipped, and most of each file is designed
  here, so they ship as "after Polymet", credited in each file's header and in the
  release notes. This is not a port of someone's theme files, which THEMES.md's "never
  redistribute what we don't have the licence for" is about.
- **Not done.** Neovim and Helix get their `default` scheme, as `amber` does:
  `editors.ts` names upstream schemes and these have none.

### 2026-12-15 · Scratchpad: a wide, pinned tenant of the launcher window; pads are markdown files

- **Context.** Short notes get written and pasted between apps all day; clipboard
  history holds what was copied, not what is being drafted. Mitch chose the shape from
  three mock-ups: one pane, numbered pad tabs, a switch between the markdown text and
  its preview, 860 x 600.
- **Decision (where it lives).** A tenant of the launcher window (`scratchpad ⏎`), not a
  second window. A second webview would be resident for a feature most summons never
  touch; the tenant costs nothing until it is opened (invariant 12, the weight budget).
  The price: the launcher and the scratchpad are never on screen together. The summon
  hotkey, pressed while the scratchpad shows, swaps it for a fresh prompt.
- **Decision (wide and pinned, no new command for it).** `resize_panel` gains two
  optional fields, `width` and `pinned` (invariant 3: a field, not a command). The panel
  widens and narrows about its centre. `pinned` makes losing key status not hide the
  panel, so it stays while text is pasted into another app; Esc, its own hotkey and the
  summon hotkey still close it. Every hide and every later `resize_panel` clears it, so
  it cannot outlast its tenant. Only the scratchpad asks for either.
- **Decision (files, four commands, 89).** A pad is
  `~/.config/scuttler/scratchpad/<name>.md`: plain files the user can grep, edit or sync.
  `scratchpad_list`, `scratchpad_write`, `scratchpad_rename`, `scratchpad_delete`, granted
  to the panel window only. Rust checks every name (one path component, no leading dot,
  48 characters) and caps a pad at 1 MB. Tabs are ordered by file creation time, so no
  order file exists; rename is its own command because write-then-delete would move the
  tab. Nothing is read until the panel opens, nothing is watched, and opening it writes
  nothing: a new pad becomes a file with its first character.
- **Decision (names follow the first heading).** A pad whose name the user has not typed
  is renamed for its first heading when it is saved (`# Services` is `Services.md`). No
  flag is stored beside the file: a name is still scuttler's while it is a default
  (`untitled 2`) or exactly what the heading gives, and a typed name is neither. Within a
  sitting a manual rename is remembered outright. The one case this cannot tell apart is a
  name typed to match the heading, which follows the heading again after a reopen; a
  sidecar file to close that was not worth a second owner in the folder.
- **Decision (the hotkey).** `scratchpad.hotkey`, optional, no default, recorded in
  Settings → Launcher. Until one is recorded nothing is registered. One equal to the
  summon hotkey is ignored.
- **Decision (markdown).** `parseMarkdownLite` gains task items and quotes and
  `AskMarkdown` renders them; a preview task box is a button that flips its source line
  (`toggleTask`). The editor is a textarea over a line-tinted copy of the same text
  (`lineKinds`): no editor dependency.
- **Not chosen.** A split view (too wide, half redundant for short notes); a bar drawer
  with in-place rendering (a real editor and a new window type); SQLite rows (locks the
  notes in); moving a deleted pad to the Trash (delete asks for the key twice instead).
- **Not yet verified.** Everything native: pinning, widening about the centre, the two
  hotkeys' interplay, and copy and paste keys in the textarea. The live checklist is in
  the backlog item.

---

### 2026-12-09 · Jobs: GitHub watches every repo with a workflow, asked by ETag; Hide replaces Pinned repos

- **Context.** The GitHub service read the 10 most recently pushed repos plus a pinned
  list. A scheduled run is not a push, so a cron job failing in a quiet repo was never
  asked about unless the repo was pinned: the pin was a patch for how repos were found,
  not something a user wants. There was also no way to leave a repo out (a recently
  pushed one could not be removed), and every tick repeated both the repo list and each
  repo's workflow list.
- **Decision.** Two cadences, one cache file (`~/Library/Caches/scuttler/widgets/jobs.json`,
  0600, per service id).
  - _Discovery, every 15 minutes._ List every repo the credentials reach, drop archived
    and hidden ones, and read each repo's workflow list. A repo with no workflow file can
    only gain one by a push, so it is read again only when its last push moves; a repo
    that has workflows is asked each time by ETag, since a workflow can be switched off
    without a push. A failed discovery keeps the known repos and is retried next tick.
  - _Polling, every tick (now 60 s, was 120)._ One runs request per repo with an active
    workflow, sent with the ETag of its last answer. A 304 keeps the remembered runs and
    does not count against the rate limit (checked 2026-12-09: a repeat request left
    `x-ratelimit-used` where it was). On Mitch's account: 212 repos, 35 watched; the
    first tick used 253 requests and took 15 s at 12 in flight (now 24), the next used
    none and took 1.3 s.
  - _Hide._ `GITHUB_HIDE` takes `repo`, `owner/repo` or `owner/*`, as Dagu's Hide does
    for DAGs. `GITHUB_REPOS` is gone; a value left in the config is ignored, and the
    0.9.0 migration that carries it is left as shipped.
  - _Only a 401 is "sign in again"._ A 403 can be one repo (an organisation that has not
    authorised the token), so it is that repo's grey row, not the service's error.
- **Rejected.** Skipping a workflow until its next scheduled time: a request covers a
  whole repo, not a workflow; a scheduled workflow can also be run by hand, re-run or
  pushed; and it needs every workflow file fetched and its cron parsed. The ETag gives
  the same saving and cannot skip a run that happened.
- **Consequence.** The card shows more: every repo with a workflow, including old
  failures in repos nobody has pushed to for months. Hide is the answer to those.

### 2026-12-09 · Plugin runtime: the cached path is checked on every use, mise is a known home, and the shell is asked last

- **Context.** On 2026-12-08 10:36 every `.ts` widget and plugin on Mitch's Mac began
  failing with `spawn failed: No such file or directory (os error 2)` and kept failing
  for a day. `runtime.rs` located Bun once per process (`OnceLock`) and the app, up
  since 12-03, held `/opt/homebrew/bin/bun`; Homebrew's bun was then removed (bun had
  moved to mise on 11-26). The app has launchd's bare PATH, and mise was not in the
  list of homes, so the bun in daily use was one scuttler could not see.
- **Decision.** Three changes in `runtime.rs`, one in the message.
  - _Checked on use._ The cached runtime is returned only while its file is still
    executable (one `stat` per spawn); otherwise it is looked for again. Finding nothing
    is remembered for 60 seconds, so a Mac with no runtime does not search on every tick.
  - _mise._ `~/.local/share/mise/installs/{bun,node}/<version>/bin`, newest first,
    beside Volta, fnm and nvm.
  - _The shell, last._ When no known home has it: `$SHELL -lic 'command -v bun'`
    (`/bin/zsh` without `$SHELL`), five-second timeout, the last output line that is an
    executable file. `-lic` because version managers are set up in rc files, the same
    flags the terminal hand-off uses. Order stays Bun before Node: known homes for bun,
    the shell for bun, then the same for node.
  - _The message._ `spawn failed: <program>: <error>`, so a missing runtime reads as one.
- **Why.** A list of version managers is always one behind; the user's shell is the
  one place that already knows. It stays last because it costs ~200 ms and runs the
  user's rc files; the known homes answer with a few `stat`s. Nothing new is resident:
  no watcher, no timer, one child at most per lookup.
- **Alternatives.** Re-resolve only after an ENOENT spawn (every caller would need the
  retry, and the first tick still fails). Ask the shell first (slower on every cold
  start, for the common case the list already covers). Use mise's shims (a shim adds
  mise's own startup to every tick). Bundle Bun (weight, and the user's own is the point).
  ||||||| e20d808

### 2026-12-03 · Updates: a superseded App Store app gets a row of its own; the root rule widens to install, get and uninstall one id

- **Context.** Apple replaced Pages, Numbers and Keynote 14.5 with new apps under new
  App Store ids (16.0). `mas outdated` compares an id with itself, so the old apps never
  show an update and sit there for good: on Mitch's Mac Pages 409201541 (14.5) beside
  361309726 (16.0), the same for Numbers, Keynote 14.5 with no 16.0 installed, and
  Xcode-beta 27.0 beside the App Store's Xcode 27.2. macOS says "can be deleted" and
  leaves it there.
- **Decision.** Update and "upgrade everything" do not change. A superseded app is a row
  of its own after the App Store group ("Pages 16.0 replaces 14.5"), with one labelled
  `↵`; it is not in `items`, the count, the bar cell or any upgrade (`superseded.rs`,
  carried on the App Store row as `superseded`).
  - _Found three ways._ Two installed ids with one name in `mas list --json`: the lower
    version is superseded (`remove`). An installed app whose seller lists another Mac
    app with the same name, or the same last bundle-id part, at a higher version
    (`switch`): one App Store lookup (`itunes.apple.com/lookup`) for the installed ids,
    then one per seller, a dozen sellers a pass, cached a day in the state dir, on its
    own thread after the check, a failure shown as a line under the rows and retried
    after thirty minutes. It sends App Store ids and nothing else: no name, no country,
    no account. An `Xcode…beta….app` in /Applications with Xcode's bundle id and a
    lower version than the App Store's Xcode (`trash`).
  - _The switch._ One runner job, in this order and no other: `mas install <new>` (then
    `mas get <new>` if that fails, for a free app never acquired; a paid one is never
    got), then `mas list` is read until the new id is there (twelve looks, five seconds
    apart, whatever the install's exit status said), and only then `mas uninstall
<old>`. If the new id never appears the job exits 1 with "left in place" and the old
    app is untouched. With the new app already installed the install step is skipped and
    the rest is the same. Only numbers go into the command.
  - _A running old app._ Looked up when the row is pressed, not as of the last check
    (`app_bundles.rs`, `NSRunningApplication`). If it is running the row says "quit it,
    then ↵ again" and nothing runs. scuttler never quits or kills it, and there is no
    alert (invariant 13).
  - _Root._ The same door as upgrades: the LocalAuthentication sheet, then `sudo -n` on
    the root-owned mas copy. The sudoers rule gains a third alias, `SCUTTLER_REPLACE`:
    `install`, `get` and `uninstall`, each with exactly one App Store id spelled as nine
    or ten `[0-9]`. Invariant 1 says so. `sudoers.rs` and `sudoers.zsh` write the same
    bytes (the existing test holds them equal).
  - _Existing users._ A rule from before today still names `upgrade`, so App Store
    updates run as they did. `replace_admin` on the row reads `needsRule`, the superseded
    row's button reads "allow", and `↵` sends the existing `{"sudoers":"on"}` with
    `"then":{"supersede":key}`: the same admin dialog, one password, then the switch.
    `scuttler sudoers status` and Settings → Machine report the old rule as "differs"
    and offer "allow admin" again.
  - _Xcode-beta._ Nothing to install. `↵` reads the bundle again and moves it to the
    Trash with `NSFileManager.trashItem`: no root, no sheet, and it can be put back.
  - No Tauri command: `{"supersede":"<key>"}` on the updates plugin, and one more shape
    of `then`.
- **Why.** Mitch: tell the user and offer a one-click switch, without touching what
  Update means. Removal is the risky half, so the new app must be seen installed before
  the old one goes, and a failed or cancelled install leaves the Mac as it was. The row
  says that preferences may not carry over (the bundle ids differ, `com.apple.iWork.Pages`
  and `com.apple.Pages`) and that documents are unaffected.
- **Not chosen.** `uninstall *` in the rule: sudo's `*` runs across arguments, so it
  would grant `uninstall --all` and `install --force` to anything running as the user.
  A regular expression for the id (`^[0-9]+$`): sudo 1.9.10 and later only, and an older
  sudo reads it as a glob that never matches. Finding replacements by name search:
  another seller's app with the same name would be offered for install, and it is one
  request per installed app. Sending the storefront country: it says where the user is.
  Uninstalling first, or in parallel. Quitting the old app for the user. Folding the
  switch into "upgrade everything", or counting it in the bar. `rm -rf` on a bundle.
- **Residual.** As with upgrades, the sheet is a UX gate, not a boundary: with the rule
  in place anything running as the user can install or get any App Store app by id, or
  uninstall one by id, as root with no sheet. It cannot pass an option or a second id.
  The lookup reads the US storefront (no country is sent); an old app Apple has delisted
  has no record and so no replacement is found for it. The two lookup fixtures the
  parser is tested against are written by hand in the API's shape, not captured: no
  request was made during development, so the first live check is the first real
  answer. Moving another developer's app to the Trash may meet macOS's App Management
  protection on some systems; if it refuses, the row carries the system's words and `c`
  copies `open -R <path>` to do it in Finder.
- **Deferred.** Dismissing a superseded row (keep both on purpose): add it when someone
  wants the old app kept. A row for a replacement the Mac's macOS is too old to run:
  the install fails and says so; filter on `minimumOsVersion` if it turns up.

### 2026-11-30 · tauri-nspanel is pinned by rev, and a refused style mask is logged, not fatal

- **Context.** `tauri-nspanel` was a git dependency on the `v2.1` branch with only the
  lockfile holding it still (readiness review 2026-11-08). The bump to `3ffa93e` (2.1.1)
  makes `set_style_mask` return a `Result`: an AppKit exception is caught instead of
  aborting. The same call now also sets the WindowServer activation-prevention tag
  through the private `_setPreventsActivation:` when the window responds to it, and
  panel conversion adds a `windowLevel` method to the webview's class for input-method
  windows. Both touch the focus path (invariant 6) and neither can be tested in-process.
- **Decision.** `Cargo.toml` names the full `rev`; moving it is a deliberate change with
  the upstream diff read and the focus checklist run. One helper,
  `panel::set_nonactivating`, serves the launcher, the bars and the loupe: replace the
  mask as before; if AppKit refuses, add the flag to the existing mask; if that fails
  too, log `[scuttler <who>] ...` and carry on with the window as Tauri built it.
- **Rejected.** Failing `init` on the error: a launcher that activates on click is a
  regression the log names, no launcher is no app. Switching to upstream's preferred
  `add_style_mask` outright: it keeps Tauri's structural flags, a different window than
  the one the focus discipline was proven on. Ignoring the `Result`: the one failure
  that breaks invariant 6 would be silent.

### 2026-11-30 · Self-update: GitHub hosts only, the zip is judged before it is expanded, Developer ID is required

- **Context.** The open-source readiness review (2026-11-08, section 4) found the
  updater sound at its end and loose before it: asset URLs were requested verbatim,
  redirects followed to any host, `ditto` expanded an unjudged zip into a
  default-mode directory, and the signature check accepted any Apple certificate for
  the team. Checking the requirement against the 0.8.8 and 0.9.0 bundles also showed
  `codesign -R` was handed bare text, which it reads as a file path: run by hand on
  macOS 27.2 the old argument fails closed ("invalid requirement specification"), so
  the in-app install was rejecting good releases at its last step.
- **Decision.** Every request, first hop or redirect, must be `https`, default port,
  no userinfo, on `api.github.com`, `github.com`, `objects.githubusercontent.com` or
  `release-assets.githubusercontent.com`; ureq follows nothing itself and each
  `Location` is checked before the next request. The zip's central directory is read
  in-process (std only, no new crate) and refused when an entry is absolute, has a
  `..` component, sits behind a symlink, or is a symlink pointing outside the root;
  zip64, multi-disk, a trailing comment or a local header naming a different entry
  are refused too, none of which `ditto -c -k --keepParent` writes. `ditto` then
  expands into a directory created fresh with mode `0700`, and the tree is walked
  for the same symlink rule. The requirement is the designated requirement
  `release.sh`'s Developer ID signing produces: the bundle id, Apple's anchor, the
  Developer ID CA extension on the intermediate (`…100.6.2.6`), the Developer ID
  Application extension on the leaf (`…100.6.1.13`) and the running app's team,
  passed as `=text`.
- **Open.** Provenance is undecided and Mitch's call: `SHA256SUMS` comes from the
  same release as the zip, so it proves integrity and nothing about origin. Two
  options: `gh attestation` (GitHub-signed build provenance, verified against the
  repo, needs the build or an attest step to run in Actions, where today's build is
  local), or minisign over `SHA256SUMS` with the public key in the binary (works
  with the local build, adds key custody and a verifier to the app).
- **Rejected.** Extracting in-process with a zip crate: a new dependency, and the
  bundle's modes, symlinks and AppleDouble entries are `ditto`'s own format to
  undo. Pinning the team id as a constant: the running app's own signature is
  already the root, and a constant would break forks that sign their own builds.

### 2026-11-30 · Agents: context is a percentage only against a known window, else raw tokens

- **Context.** The session card's context bar (2026-11-27) divided the transcript's last
  input + cache tokens by a guessed window: 200k until the count passed it, then 1M, so
  a 1M session read up to five times too high below 200k. Looked for a real source on
  this machine (Claude Code 2.1.x): no transcript line, session file
  (`sessions/<pid>.json`) or settings field names the window. Assistant lines carry
  `requestedModel` and `message.model`, but as a bare id (`claude-opus-5-5`,
  `claude-fable-5-2`) in sessions that ran to 300k-809k tokens, and the settings model
  was the alias `fable`. The `[1m]` suffix appears only when the user writes it into a
  model setting, and its absence does not mean 200k. A model-to-window table would be a
  second guess that goes stale with every model and plan.
- **Decision.** The window is known only when the last named model id
  (`requestedModel`, else `message.model`; `<synthetic>` ignored; a later `/model`
  replaces it) ends in `[1m]`: then 1M (`claude_sessions::window_of`). The snapshot gains
  `contextTokens` (always, when the transcript has usage) beside `contextPct` (only with
  a known window; no new command). The tile shows the bar and percentage when it has
  one, else `ctx 412k tokens` with no bar and no tone (`contextReading`, packages/tui).
  Never a percentage of a guessed window. Today that means most sessions show raw
  tokens; when Claude Code records the window or a `[1m]` id, the bar returns with no
  change here.

### 2026-11-30 · A poisoned Mutex panics; `lock().unwrap()` is the one sanctioned unwrap

- **Context.** About 170 of the Rust `unwrap`s outside tests are `Mutex::lock()`
  (`updates.rs`, `plugins.rs`, `agents.rs`, `power.rs`, `widgets.rs`, …), against the
  "no `unwrap()` outside tests" rule, with no recorded reason (readiness review
  2026-11-08, section 4). A lock is poisoned only when a thread panicked while holding
  it, so the data behind it may be half-updated.
- **Decision.** Record the policy rather than add a `lock_or_recover` helper. A poisoned
  lock panics the thread that finds it: a panic is a bug, and a runner, registry or
  report that a panicking writer left half-updated is worse to keep serving than to stop
  on. On the main thread (sync Tauri commands, AppKit callbacks) that ends the app; on a
  worker it ends that worker, and the next caller of the same lock panics in turn, so
  the failure stays loud rather than drifting. Nothing behind these locks is the only
  copy of anything the user made: config is on disk, and caches, reports and registries
  are rebuilt at launch. `lock().unwrap()` (and `RwLock` `read`/`write`) is therefore the
  one sanctioned `unwrap` outside tests besides the proven-infallible case. Recovery with
  `unwrap_or_else(|e| e.into_inner())` is for a lock whose data has no invariant to
  break, with a comment saying so; today that is `appearance.rs` (a channel `Sender`)
  and `screenshots.rs` (a `()` gate).
- **Rejected.** A `lock_or_recover` helper at every site: it would keep serving whatever
  state the panic left, silently, and touch some 170 lines across files under active
  work for no change in what a user sees on a healthy run. Turning on
  `clippy::unwrap_used`: it would need an `#[allow]` per lock site or a wrapper, the
  same churn.

### 2026-11-30 · A Wi-Fi password joins through CoreWLAN, never on networksetup's argv

- **Context.** The wifi panel joined a new network with
  `networksetup -setairportnetwork <iface> <ssid> <password>`, so the password sat on
  argv for the life of the process, readable by `ps` (readiness review 2026-11-08,
  section 4).
  `networksetup` takes the password nowhere else: not stdin, not the environment.
- **Decision.** A join with a password calls CoreWLAN in-process
  (`corewlan::associate`): `scanForNetworksWithName:error:` for the SSID, the strongest
  hit, `associateToNetwork:password:error:`. A join without one (a known network, its
  password in the keychain) keeps `networksetup`, which then carries only interface and
  SSID. `wifi::connect_plan` decides, and its tests prove the password never reaches an
  argv; another test checks the selectors' type encodings against the CoreWLAN on the
  machine. No fallback to argv: a CoreWLAN failure is reported, not retried the old way.
  The leading-dash password guard is gone with the argument it guarded.
- **Rejected.** Writing the password to the keychain first and joining without it: the
  Wi-Fi item lives in the System keychain, which needs admin rights.
- **Open.** Unverified live: whether the scan finds the SSID without Location Services
  (macOS 14+ redacts SSIDs in scan results; the scan is by name, so it may still
  match), and that the join asks for nothing (invariant 1). A failure there shows as
  "<ssid> not found nearby" or CoreWLAN's own error in the panel.

### 2026-11-30 · Plugins get the configure screen, and may declare services

- **Context.** In 0.9 widgets moved their settings to a configure screen per widget
  (2026-11-27). Plugins still rendered permissions, prerequisites and settings inline
  on the Plugins page through the same kit, and had no way to take several of a kind.
- **Decision.** The widget configure screen becomes `ConfigureScreen`, shared: a
  `kind` (`widget` | `plugin`) sets the crumb, back button and copy; a plugin is passed
  in the widget row's shape (`pluginAsWidget`, a build failure counting as the error)
  with its own status line, its manifest description, and its permissions as an extra
  section above Services. The Plugins page becomes an inventory like Widgets: toggle,
  status, **configure**, restart, remove, and one line saying what it is, what it asks
  macOS for (so an ask is still named before enabling) and what is configured
  (`configureSummary`, shared with Widgets). No new keyboard handling: the screen
  behaves exactly as the widget one does.
- **Services.** A plugin manifest may declare `services` with the widget shape and
  rules (`validate_service_types`, now shared by both loaders: ≤ 8 types, file-safe
  unique type words, each type's settings held to the settings rules). Instances live
  in the same `config.widgetServices` map under the plugin id, secrets in the Keychain
  under `widget/<plugin>/<service>/<KEY>`. The service gets `SCUTTLER_SERVICES`, the
  complete instances only (invariant 12); tick mode re-reads every tick, stream mode
  at start, so a change needs a restart there (as plain settings already do).
- **IPC.** No new command (still 84): `widget_secret_set`/`widget_secret_keys` with a
  `service` already check the configured instance; the type lookup now falls back from
  widgets to plugins.
- **Alternatives.** A separate `pluginServices` config key: a second copy of the same
  shape for no gain, since widget and plugin ids already share `config.widgets`.
  Copying the configure screen into the Plugins page: two screens to keep alike.

### 2026-11-30 · CI: actions pinned by SHA, secrets scanned blocking, audits informative

- **Context.** Readiness review section 4 (release pipeline): actions on mutable tags in
  the job holding `HOMEBREW_TAP_TOKEN`, repo variables interpolated into `run:`,
  `install.sh` running Homebrew's installer from `HEAD` with no `main()`, and no gitleaks
  or audit step in CI (hooks only). 0.9.1 ships on this pipeline, so nothing may change
  what a run does.
- **Decision.** Every third-party action in `release.yml` and `verify.yml` is pinned to
  the commit its major tag pointed at that day, with a `# vX.Y.Z` comment Dependabot
  keeps current; `dtolnay/rust-toolchain` has no version tags, so it is pinned to its
  `stable` branch head (`# stable`, toolchain still floats via the input's default) and
  is refreshed by hand. `vars.*` and PR SHAs reach scripts through `env:` only.
  `install.sh` runs from a `main()` called on its last line, and fetches Homebrew's
  installer at a fixed commit; refresh that commit when Homebrew changes what a fresh
  install needs, or at a release that touches the installer. CI gains a `gitleaks` job
  (whole history, pinned binary checked by sha256), which **blocks**: a leak is never
  someone else's PR's problem. It gains an `audit` job (`pnpm audit --prod`,
  `cargo audit` on the app's `Cargo.lock`, pinned binary checked by sha256) that is
  **informative**: findings become a warning annotation on a green run.
- **Rejected.** Failing the check on an advisory: a new advisory lands on every open PR
  at once regardless of what it touched, and blocks them until an upstream fix exists.
  Dependabot alerts and its update PRs are where an advisory is acted on; the release
  checklist reads the latest `audit` job. Third-party wrapper actions for gitleaks and
  cargo-audit: each is another mutable dependency in CI for what one pinned binary does.

### 2026-11-30 · Agents: session tiles move by state, in CSS, without illustration

- **Context.** The Notion card "Agent animations on session tiles". The session card
  (2026-11-27) shipped still after its illustration round was turned down ("let's go
  in without illustration for now", animations later). This is the later: motion from
  the tiles' existing treatments, no new artwork, no emoji.
- **Decision.** `tileMotion(state)` (format.ts, tested) maps the wire state to a motion
  class: `working` sweeps a faint accent band across the tile every 2.8 s;
  `attention` dips its warn fill toward the ground and back in step with the glyph's
  1.6 s breathe; `done` (unread) settles its check in once (0.42 s) and is then still;
  `read`, `idle` and unknown states do not move. The state glyphs keep their own spin
  and breathe. Each loop is a pseudo-element on its own layer (`will-change`)
  animating transform or opacity only, in a tile with `contain: paint`, so the
  compositor runs it and nothing repaints per frame (the bar's 2026-11-05 fix, see
  bar.css). Reduce Motion removes the layers and the settle.
- **Cost.** The card exists only while its box is hovered, so with the card closed, or
  open on quiet agents, nothing loops. The card renders in the bar window and the site
  demo, never the launcher, so the keystroke path is untouched. No new command, field
  or illustration.
- **Rejected.** Animating `background-position` for done's stripes or a border colour
  for working: both repaint the tile every frame.

### 2026-11-30 · The empty prompt suggests what you have been launching

- **Context.** Summon showed the input line and nothing else (PRD §4.2, §5.3; open
  question 3 since v1). Mitch, with Raycast's root view as the reference: larger, shows
  suggestions, most recent apps, Enter launches the thing; and an unfinished line, "if
  the thing has configuration, we".
- **Decision.** On an empty query `launchRows` returns suggestions: indexed items with
  launch history, most used first (`suggest`, `packages/core/ranking.ts`), up to 7,
  under one `# suggestions` header. The header is a row tall, so the panel stays inside
  the 8-row footprint and the window height stays whole rows. The first row is selected
  as on any list, so summon then Enter launches it; ⌘1–7, ⌥⏎ and the mouse work as on
  matches. The first keystroke replaces the list. No history, no list: the cold-start
  rule (suggest nothing rather than guess) holds.
- **The signal is the frecency map the panel already holds** (launch count in the past 5
  days plus a residual, `frecency.rs`): fetched at mount and on every `panel-shown`, so
  the rows render from memory on summon. No new command, no new storage, no new round
  trip; the resize on show is the one that already ran. "Most recent" is therefore
  "most launched lately", not strict last-launched order: that needs timestamps the
  snapshot does not carry.
- **System commands are never suggested**, however often they run: the first row is one
  reflexive Enter from firing, and that Enter must not sleep, lock or empty the trash.
  Apps, settings panes, links and scuttler's own actions qualify. Panels, plugins,
  widgets and scripts do not appear yet: they open without `execute`, so they have no
  launch history to rank by.
- **Configuration.** A row whose item has a page in scuttler's Settings gets ⌥⏎
  "configure" (`RowEnter` `configure` → the existing `open_settings { tab }`), shown in
  the hint column while ⌥ is held like every secondary action: the theme switcher,
  next wallpaper and colour picker actions, and the Theme, Agents, Plugins and
  AeroSpace panel rows. It applies to matched rows as well as suggested ones. Plugin
  panels and scripts get nothing: there is no per-plugin or per-script settings page to
  open, and a guess at the Plugins page would be a label that lies.
- **Shared, not copied.** `Row.section` and the header line live in `packages/core` and
  the kit `Launcher`, so the site demo shows the same empty state from its seeded
  frecency (invariant 10).
- **Rejected.** A new `get_recent` command or a `last_ts` field for strict recency
  (IPC and a type change for a first cut; revisit if the order feels wrong). An action
  bar at the foot as Raycast has: a ninth row, and ⌥ already reveals the secondary
  action. Favourites or pinning: new storage. Seeding the list with popular apps on a
  cold database: a guess.

### 2026-11-30 · Summon timing: opt-in, stamped on existing events, read by `scripts/timing.sh`

- **Context.** The receipt's "hotkey → panel visible" was 0.32 ms: the Rust
  `show_and_make_key` call, not what the user sees. Nothing measured the first painted
  frame, keystroke to results on screen, or Enter to the panel gone.
- **Decision.** Launched with `SCUTTLER_TIMING=1` (only `scripts/timing.sh --record`
  does that), Rust stamps its wall clock in epoch ms onto the payloads of the existing
  `panel-shown` and `panel-hidden` events; the panel (`lib/perf.ts`) measures against
  them after the next paint (rAF, then a posted message) and sends each sample back as
  a `timing-sample` event, which `timing.rs` appends to
  `~/Library/Logs/scuttler-timing.log`. Metrics: `summon` (hotkey → first frame, tagged
  with how long the panel had been hidden), `keystroke` (first unreported input →
  results painted), `enter` (Enter → `panel.hide()` returned), and `show` (the native
  half, logged by Rust). `scripts/timing.sh` prints n / p50 / p95 / max per metric and
  splits summon into warm (hidden < 10 s) and cold (hidden >= 60 s).
- **Off means off.** Without the variable the payloads are null, the panel schedules
  nothing, no listener is registered and the log is never opened; the cost is one
  cached bool per show/hide. The old always-on `console.log` per keystroke is gone with it.
- **Not a command.** A JS → Rust event, listened for only when timing is on, carries
  the samples; the command count stays at 84 (invariant 3).
- **Clock.** Cross-process numbers compare the webview's `Date.now()` with Rust's
  `SystemTime`: the same clock, 1 ms resolution. Keystroke stays inside the webview on
  `performance.now()`.

### 2026-11-30 · The panel's webview is throttled while hidden, never suspended

- **Context.** The panel hides with `orderOut` (tauri-nspanel's `hide`), so WebKit sees
  the page as hidden. The main window set no `backgroundThrottling`, which leaves
  WebKit's default inactive scheduling policy, suspend (tauri-utils documents it as the
  default, and the bar already opts out with `disabled`, bar.rs). A suspended
  WebContent process has to be resumed before it can process `panel-shown` and paint,
  which is the first suspect for a slow first frame after the panel sat hidden.
- **Decision.** `"backgroundThrottling": "throttle"` on the main window: hidden, the
  page's timers stay throttled but the process is never suspended. No process, window,
  watcher or cache is added. The panel also drops a non-setup tenant on `panel-hidden`
  (the next summon dropped it anyway, `summonedMode`), so a hidden Wi-Fi or agents
  panel stops polling instead of ticking forever in a webview that no longer suspends.
- **How we know.** `scripts/timing.sh`: cold summon p50/p95 should fall to the warm
  numbers. If cold is still well above warm, the next step is `disabled` (as the bar);
  if warm and cold were already equal before this change, revert it. Check
  `scripts/mem.sh --webkit` too: an unsuspended WebContent process may keep caches it
  used to drop.

### 2026-11-30 · A content security policy, and each window calls only its own commands

- **Context.** The open-source readiness review (`docs/reviews/2026-11-08-opensource-readiness.md`
  §4): `csp` was `null` and one capability named every window, so Tauri allowed all 84
  commands to each. A plugin's `cell.js`/`panel.js` is imported as a `blob:` module
  into the bar's and the launcher's own realm, where `__TAURI_INTERNALS__` reached
  `write_config` (every consent toggle), `setup_run`, `hooks_install` and the
  installers. `script_action` passed an `open` value to `/usr/bin/open` unchecked.
  PLUGINS.md said "the UI never calls Tauri", which was a convention.
- **Decision: the policy.** `default-src 'none'; script-src 'self' blob:; style-src
'self'; img-src 'self' asset: data:; connect-src 'self' ipc:; base-uri 'none';
form-action 'none'`. `'self'` is the Vite bundle. `blob:` is the plugin loader
  (`src/plugins/loader.ts`: the plugin's built module and its shared-module shims).
  `asset:` is the asset protocol, scoped as before to `$APPDATA/icons` and
  `$APPDATA/thumbs` (app icons, favicons, screenshot and wallpaper thumbnails).
  `data:` is two inlined SVGs: the About icon (Vite inlines assets under 4 KB) and the
  theme's checkmark in a CSS variable. `ipc:` is Tauri's command channel; without it
  every `invoke` falls back to the slower postMessage path. `'self'` under
  `connect-src` covers Vite's modulepreload polyfill on a WebKit without native
  support. No font source: the app uses system fonts. No inline script or style, no
  `eval`, no host: a webview makes no network request, plugin UI included. Tauri
  serves the header from its own protocol, so `tauri dev` (pages straight from Vite)
  is not covered; a release build is.
- **Decision: the split.** Any file under `src-tauri/permissions/` gives the app an ACL
  manifest, after which Tauri refuses an app command a window's capability does not
  name. One permission and one capability per window kind: `panel` (`main`), `bar`
  (`bar-*`), `settings`, `loupe`, each listing exactly the commands that window's code
  calls. Settings alone holds `write_config`, `setup_run`, `hooks_install`,
  `plugin_install`/`remove`/`permission_fix`, `widget_install`/`remove`/`tick`/
  `secret_set`/`secret_keys`/`auth`/`auth_cancel`, `theme_install`/`update`/`remove`,
  `desktop_install`/`adopt`/`toml`/`corner_radius` and `wallpaper_pick`; it loads no
  plugin code. `reindex` is registered and granted to no one (nothing calls it).
- **Decision: one new command, `panel_write_config` (85).** The launcher wrote the whole
  config from three places: the theme panel, the light/dark policy, first-launch setup.
  It now sends the same config to a command that re-reads the file and takes only the
  keys those screens own (`config::panel_merge`): `theme`, the appearance policy,
  `appearance.everywhere`/`editors`, `hotkey`, `bar.enabled`, `agents.monitor`/`usage`/
  `claudeCreds`, `desktop.tiling.enabled`, and clearing `setupPending`. A malformed
  file refuses, as `add_quicklink` does. The write that turns the agents monitor on
  registers the Claude hook in Rust and reports it, so setup no longer needs
  `hooks_install`.
- **Decision: `open`.** An `open` action takes an `http(s)` URL, or an absolute path
  (`~/` allowed) to an existing file or folder that opening does not run
  (`open_target.rs`). Refused: other schemes, relative values, app and code bundles,
  files with an execute bit, launcher types (`.command`, `.terminal`, `.pkg`, `.jar`,
  `.webloc`, …); a symlink is judged by its target. A refusal is a toast and a log
  line. SCRIPTS.md used to offer "a URL, file, or app": a script that wants an app
  launched does it itself.
- **What this does not do.** It is not a sandbox. A plugin's service runs as the user.
  Plugin UI shares its window's realm, so it can call whatever that window is granted
  (the launcher's `run_bang`, `execute`, clipboard history, `plugin_send` to any
  plugin, including the built-in updates provider's sudoers request, which still ends
  at Apple's admin dialog) and can drive the window's own screens, setup's answers
  included. The split takes away the reach no launcher or bar screen has. The exec-bit
  rule also refuses documents on volumes that mark every file executable (exFAT, some
  SMB mounts).
- **Rejected.** Checking the window label inside each command: 21 hand-written guards
  against one declarative list Tauri enforces before the handler runs. Narrow typed
  setters (`theme_pick`, `setup_apply`) instead of `panel_write_config`: two commands,
  and setup's rules (`applySetup`, pure and tested) would move into Rust. Leaving
  `hooks_install` with the launcher: a write to `~/.claude` any plugin panel could
  call without the monitor being on. An iframe or a second webview per plugin: the
  real boundary, and a redesign of the kit's single React instance; its own decision
  if third-party plugins grow.
- **Tests.** `surface_tests.rs` reads `tauri.conf.json`, `lib.rs` and the permission
  files: the policy's sources, every registered command granted somewhere, the
  settings-only set. `src/window-reach.test.ts` walks each window's imports: an
  `invoke` without a grant fails, and so does a grant nothing uses. Not proven here:
  the four windows under the policy in a release build (the live checklist is in the
  backlog item).

### 2026-11-29 · Updates: App Store apps upgrade one job each, and the count follows the run

- **Context.** "Update everything" upgraded Homebrew and pnpm, and every App Store app
  stayed. Three causes: all seven apps were one `mas upgrade`, which first downloads
  Final Cut Pro (gigabytes, one line of output); a panel run silent for 15 minutes is
  killed as stalled; and the bar re-checked only when the whole queue drained (that day's
  run also died to an app relaunch mid-download). Mitch: the count should be close to
  live, each upgrade reflected in the bar soon after it lands.
- **Decision.** A root source (mas) always queues one job per pending app; the one
  approval sheet still covers them all. A root run may stay silent for 3 hours before
  it is stalled (`sudo -n` cannot wait at a prompt, the hang the 15 minutes guards).
  After every job the job's package leaves the cached report at once when it exited 0,
  and its source is re-checked on its own thread; the full re-check still runs when the
  queue drains. Inside one `brew upgrade`, each line Homebrew prints when a package is in (the
  `…/Cellar/<name>/<version>: N files` summary, `<name> was successfully upgraded!`) drops that package as it lands.
- **Rejected.** Polling faster while a run is in flight: it counts what the package
  manager reports, not what landed, and runs every check for one change.

### 2026-11-29 · A widget can say it is busy; the media cell claps while downloading

- **Context.** The quiet media cell (0.9.1) dropped the count and the accent, and with
  them any sign that a download was running. Mitch wanted the accent back for that one
  state, and the clapperboard's clapper opening and closing.
- **Decision.** `WidgetView` gains `busy` (bool, absent = false): the thing the widget
  watches is working. The bar moves the glyph: the clapperboard is a `packages/tui`
  copy of lucide's paths with the arm in its own group, clapping on its hinge for
  ~0.5 s of every 2.4 s; any other glyph breathes like a working agent. A cell that
  needs setup or whose tick failed does not move; reduced motion stops it. The arr
  widget sets `busy` and the `accent` tone while an *arr download runs and nothing is
  in error (a warning keeps amber, and still claps). The bar is not the hot path; the
  arm is a transform with `will-change`, as the agent spinner is. No new command.
- **Rejected.** A frame-swapped icon (two glyphs alternating): it jumps rather than
  claps. Animating lucide's own SVG by child index: breaks silently when lucide
  reorders the paths.

### 2026-11-28 · The Wi-Fi cell becomes a network cell

- **Context.** "Online" meant the Wi-Fi link was up, so a Mac on Ethernet showed a red
  "Offline" (Mitch, 2026-11-28, on a Belkin USB-C LAN adapter).
- **Decision.** The cell describes the link that carries traffic. macOS's
  `State:/Network/Global/IPv4` (`PrimaryInterface`, `Router`, one `scutil` read) names
  it; its hardware port (`networksetup -listallhardwareports`, already read for the
  Wi-Fi interface) classifies it: `Wi-Fi` is wifi, an iPhone/iPad/Android port is
  tethered, a tunnel (`utun`, `ipsec`, `ppp`) or bridge is other, any other port is
  ethernet. A non-Wi-Fi primary skips the Wi-Fi probes entirely. Online is a primary
  with a router (a tunnel counts without one); only a Mac with neither reads Offline.
  The glyph is lucide `ethernet-port`, `smartphone` or `network`, Wi-Fi keeps its
  strength arcs; the card titles the link (Ethernet, Tethered, Connected to <SSID>) with
  the adapter as its subtitle and the primary interface's IP and router. The snapshot
  keeps its `wifi` key (and the module its `wifi` id) so layouts keep their slot; the
  Settings label is "Network". Two optional fields on the snapshot (`kind`, `port`),
  no new command.

### 2026-11-27 · Agents: one hover card per session, a tile per agent, and context %

- **Context.** The Notion card "Agents: per-session hover card": the bar boxes agent
  cells by tmux session / herdr workspace, but the hover was per agent. Mitch reviewed
  three rounds on the canvas (`06 Agents session card`): kept the state treatments,
  removed the illustrations ("let's go in without illustration for now", animations
  later), removed the tab line (it repeated the title and a pane number), kept a neutral
  age chip, and asked for a context indicator that goes red as it fills.
- **Decision.** Hovering a box (any cell or its padding, hover key `agents:<group>`,
  `agents:` for the loose box) opens `BarAgentSessionCard` (packages/tui): a 4-column
  grid sized for 16 tiles, the 16th becoming `+N more` past that; tab order. A tile has
  the state glyph, title, a neutral age chip (how long the state has held), one status
  line, and a context bar when known (amber 60 %, red 80 %). State reads without text:
  attention a solid warn fill, working an accent border, done stripes, read and idle
  dimmed; theme tokens only. The footer shows the pointed tile's crumbs, clock and
  `rule`. The per-agent card is gone; click still jumps (done marks read).
- **Context %.** A new optional field on the agent snapshot, `contextPct` (no new
  command): the last real assistant message's input + cache tokens over the window,
  from the transcript tail `claude_sessions.rs` already reads, for every Claude session.
  The transcript doesn't name the window: 200k until the count passes it, then 1M, so a
  1M session reads high below 200k. Other agents have none and show no bar.

### 2026-11-27 · Agents: Claude Code's own session state is the second signal

- **Context.** Since 2026-11-06 the screen decides agent state (rule files over
  `capture-pane`). It breaks when Claude Code redraws its UI. Claude Code keeps
  `~/.claude/sessions/<pid>.json` (`status`: `busy` | `idle` | `shell`, `tmux` pane, ids)
  and a transcript that says when a turn ended; agents-deck trusts those first.
- **Decision.** The signal order for Claude sessions: (1) the screen's **attention** is
  final (neither the file nor the transcript shows a permission prompt or question for
  an interactive session); (2) otherwise the session file's `busy`/`idle` settles working
  vs not where it disagrees with the screen, at once when the file changed after our
  last state change, or after 5 s of disagreement when it is older (Claude rewrites the
  file a moment after a hook); (3) a transcript whose last real message ended the turn
  (`end_turn`, an API error, `[Request interrupted by user`) settles working → done once
  the screen has said working for 30 s (Esc emits no hook); (4) `shell`, unknown, missing
  is no opinion and the screen rules. The file's pane id fills a session whose
  `TMUX_PANE` was scrubbed; a Claude pane whose file says idle and that isn't in
  attention is not read with `capture-pane`. The card's `rule` names the source (`seen:
session file busy`, `seen: transcript end_turn`).
- **How.** `claude_sessions.rs`, plain functions on the existing 2 s tick: stat the
  `*.json` files (never the `.key` files beside them), reparse on size/mtime change, read
  only appended transcript bytes (first read: the last 64 KB). `CLAUDE_CONFIG_DIR` is
  honoured. No watcher, no process, no new IPC.
- **Alternatives.** `claude agents --json` (a spawn, ~0.25 s CPU each); the files as the
  only source (they are private and undocumented, and can't show attention).

### 2026-11-27 · Widget services, a configure screen per widget, and the jobs widget

- **Context.** The Notion card "GitHub Actions monitor becomes a generalized job monitor":
  watch GitHub Actions, Dagu (peekay's jobs moved there on 2026-11-27) and Vercel builds
  from one cell, each under its own header. Widget settings were one flat list of env
  vars per widget, rendered inline on the Widgets page: no way to add two Dagu servers,
  and arr's eight fields already crowded the page.
- **Decision.** A manifest may declare `services`: service types, each with its own
  `settings` (same shape and rules) and `requires`. The user's instances live in a new
  config key, `widgetServices` (widget id → `{ id, type, label, values }[]`), with
  secrets in the Keychain under `widget/<widget>/<service>/<KEY>`. Each tick gets
  `SCUTTLER_SERVICES`, a JSON array of the **complete** instances only: one missing a
  required value is never delivered, so nothing is fetched for it (invariant 12). Every
  widget opens its own configure screen from Settings → Widgets (Claude Design
  `05 Widget services`, layout 5b, Mitch's pick): services stacked and collapsible, Add
  service in the Services header as a dropdown of type names, then the widget's plain
  settings. The Widgets page becomes an inventory. `jobs.ts` (`activity` icon) replaces
  `github-actions.ts` and `vercel.ts`; arr's four apps become services. Card: every row
  in every section, failing first.
- **IPC.** No new command. `widget_secret_set` and `widget_secret_keys` take an optional
  `service`, checked against the configured instance and its type's declared secrets.
- **Migration.** One-time, on config load, only once the new widget file is installed
  and only while that widget has no services: the github-actions and vercel bar slots
  become one `widget:jobs` slot and two jobs services (GitHub keeps `GITHUB_REPOS`); arr's
  URLs become services named after each app, and a service whose id is its type reads
  its key from the old `widget/<widget>/<KEY>` Keychain item when its own is missing,
  copying it forward. Old keys and items stay.
- **Lost.** `github-actions.ts` carried the only example of the dormant OAuth device
  flow (`auth`); it is in git history (before 9daa1d1) and the contract is unchanged.
- **Alternatives.** A jobs-only settings page: solves one widget and leaves arr and the
  rest on the list that was already running out (Mitch: roll it out to the others).

### 2026-11-25 · The wifi card says "Connected", and a signal meter replaces its subtitle

- **Context.** On macOS 27.2.1 every unprivileged source of the network name is
  redacted without Location Services: `ipconfig getsummary`, `networksetup
-getairportnetwork`, and now `system_profiler SPAirPortDataType` too (current and
  nearby networks, 3 of 3 runs from a shell). The card titled that "SSID hidden",
  which is a different thing and was wrong more often than not.
- **Decision.** The title is "Connected to {name}" when the name is known and
  "Connected" when it is not (`wifiTitle`). The "connected · −56 dBm · excellent ·
  en0" line is gone; a 16-bar ramp lit by RSSI takes its place (`wifiMeterLit`: −90
  dBm lights one bar, −50 all, each quarter is one `wifiBars` band). Unlit bars are
  ghosted like the glyph's arcs, a poor link is `warn` as the cell is, offline is
  dark. The reading stays in the meter's `aria-label`. No Rust or IPC change.
- **Not chosen.** Keeping the dBm figure on screen: the interface is still in the
  grid, and the meter is the point. Guessing the name from known networks (the
  standing rule in `bar_modules.rs`).
- **Consequences.** The name itself is still missing on this macOS; how to get it
  back (Location opt-in, or another route) is open. The slow `system_profiler`
  resolve still runs up to three times per join and cannot succeed here.

### 2026-11-25 · Broken Homebrew links: scuttler reports them and removes them only when asked

- **Context.** A `brew upgrade` can leave `opt/<formula>` and
  `var/homebrew/linked/<formula>` pointing at a keg that was never installed; every
  later upgrade then aborts on the first one (JOURNAL 2026-11-25). The panel showed
  brew's raw error once per package: 36 failed rows for one cause.
- **Decision.** The brew check scans those two directories under `brew --prefix`
  (`brewlinks.rs`) and reports each formula as repairable (an older keg remains) or
  stale (none does). The panel and the bar card show them above the packages, each kind
  with its own labelled fix; Enter sends `{ repairLinks: <class> }` through the existing
  plugin message path (invariant 3: still 84 commands). Rust rescans and removes only
  the dangling symlinks of that class, never a keg, and logs each path. While anything
  repairable is broken, Homebrew is left out of an upgrade batch; a brew job that still
  dies on a dangling link drops the rest of the brew queue.
- **Why ask.** The prefix is Homebrew's, not scuttler's (invariant 11). Removing a link
  there is the user's decision each time, even though it is the same two `rm`s Mitch ran
  by hand; `c` on the row copies that command. Mitch chose asking over silent repair.
- **Consequences.** Homebrew's prefix is the one place outside its own config where
  scuttler deletes something it did not write, and only on Enter. Every upgrade run's
  whole output is now kept in `~/Library/Logs/scuttler-upgrades/` (the last twenty), and
  a run that exits 0 but leaves its package outdated reads "not upgraded" rather than
  vanishing.

### 2026-11-25 · A `refresh` action: every widget card gets a refresh button

- **Context.** A widget ticks on its interval; the only way to ask sooner was
  `touch ~/.config/scuttler/triggers/widget.<id>`. Mitch wanted a button in the card.
- **Decision.** The scripts action vocabulary gains `{"type": "refresh", "value":
"<widget id>"}`, run by the existing `script_action` through `widgets::poke`, the same
  call the trigger file makes. `BarWidgetCard` shows a small refresh button in its
  header wherever actions can run; it spins until a newer tick lands. No new command
  (invariant 3: still 84), no per-widget opt-in, nothing for a widget to implement.
- **Consequences.** A widget row or cell click may also carry `refresh`. Plugin cards are
  not widget cards: one that wants the button renders the shared `BarRefreshButton` and
  sends its own service message, as the updates card does with `{ refresh: true }`.

### 2026-11-25 · The Vercel widget asks the CLI to renew its own login

- **Context.** The CLI's token lasts eight hours (JOURNAL 2026-11-25), so the widget
  that piggybacks it (2026-08-20) went to `setup` daily and told the user to run
  `vercel whoami` by hand.
- **Decision.** When the CLI token has expired or is rejected, `vercel.ts` runs
  `vercel whoami` through the login shell, once per tick at most, then reads the store
  again. The CLI refreshes and writes its own credentials; the widget still never reads
  the refresh token or writes the store, so invariant 2 holds as written. A pasted
  `VERCEL_TOKEN` never runs the CLI.
- **Consequences.** A widget may run its provider's CLI to keep a piggybacked login
  alive; `setup` is for what only the user can do (`vercel login`). A login the CLI
  can't renew costs one shell start per tick until it is fixed.

### 2026-11-24 · A `settings` action: a row can open scuttler's Settings at a page

- **Context.** A widget whose fix lives in scuttler (a missing API key) could only name the
  place in text ("Settings → Widgets"); Mitch wanted a "Configure" row that goes there.
- **Decision.** The scripts action vocabulary (`ScriptAction`, shared by script rows and
  widget rows and clicks) gains `{"type": "settings", "value": "<page id>"}`, run by the
  existing `script_action` through `settings_window::open_tab` — the same path and the same
  lowercase-id guard as `open_settings { tab }`. No new command (invariant 3: still 84).
- **Consequences.** Page ids are now a public contract for scripts and widgets; renaming
  one needs a `LEGACY` entry in `settings/pages.ts`, as the pre-redesign tab ids have. The
  action lands on the page, not on one widget's block.

### 2026-11-23 · 0.9: one theme or Match System; wallpaper by theme and by Focus; Focus behind an FDA opt-in

- **Context.** Mitch's 0.9: a light theme and a dark theme that swap with macOS (the pair
  engine existed but hid behind two dropdowns and one light theme), and a wallpaper per
  Focus like the iPad. Research (JOURNAL 2026-11-23): the Focus database needs Full Disk
  Access, scheduled Focus is in no file, Focus Filters don't fire reliably on macOS,
  `INFocusStatusCenter` only says "focused or not", wallpapers reach the current Space
  only. Designs: Claude Design files 03 and 04 (round 2 is what Mitch approved).
- **Decision.**
  - **Theme**: three modes, Match System, Light, Dark; a fresh profile is a single mode
    (the current theme's own). The `schedule` mode and per-Focus themes are retired; old
    configs normalise (`schedule` → `system`, `focus` dropped on the next write). Seven
    built-in themes added: catppuccin-latte, rose-pine-dawn, tokyo-night-day,
    gruvbox-light, flexoki-light, everforest-light (light) and everforest (dark).
  - **Wallpaper** (`config.wallpaper`, off): a light and a dark image swapped with the
    theme in use; a half with none leaves it to the theme's backgrounds.
  - **Focus mode wallpaper** (`config.focusWallpaper`, off): one image per Focus, no
    light/dark, overriding the default while that Focus is on. Turning it on asks
    "Would you like scuttler to manage your wallpaper based on your Focus mode?" and opens
    System Settings to grant **Full Disk Access** — a new named opt-in in invariant 1
    (Mitch's call: option A). Off reads and watches nothing (invariant 12). Rust reports
    raw facts (access, asserted Focus, last "turn off", schedules); TypeScript decides the
    active Focus, evaluating schedules itself.
  - Wallpapers are set with `NSWorkspace` on every display (`wallpaper.rs`), replacing
    the System Events script and its Automation prompt.
  - Two commands (84 registered): `wallpaper_set` (a path, or none to restore the theme's
    background) and `wallpaper_pick` (the image file dialog, invariant 13's picker
    exception). The Full Disk Access pane is a new `open_path` target; thumbnails reuse
    `screenshot_thumb`.
- **Not chosen.** Shortcuts automations opening a `scuttler://` URL (no permission, but a
  URL scheme and per-Focus setup in another app). Focus Filters (App Intents): Swift in the
  bundle and unreliable on macOS. Light/dark images per Focus (Mitch: the default carries
  light/dark, a Focus is one image). HEIC appearance wallpapers: whether one set by an app
  keeps following appearance is untested; two images are certain.
- **Consequences.** Users who mapped a Focus to a theme lose that mapping silently on
  upgrade; the 0.9 release notes say so. Smart Activation can't be seen. The weekday bit
  order and `enabledSetting` meaning are inferred from one Mac. Plan
  `plans/active/2026-11-23-0.9-light-dark-and-wallpaper.md`.

### 2026-11-23 · Settings navigation moves to a grouped sidebar with search; settings stays a window

- **Context.** Seven tabs shared the 760px titlebar with the traffic lights (the CSS
  already clipped and shrank them), five tabs had split into sub-tabs because the strip
  was full, the Theme rung lived inside General, and Mitch is about to add more pages.
  Designs: Claude Design "scuttler settings redesign" (today's record and directions
  1a–1e). Mitch asked whether React is still right: yes — the window is created on
  demand and destroyed on close, so it is outside the receipt, and the webview, not
  React, is its cost.
- **Decision.** A 1080×720 window: a sidebar grouped by the product model (core:
  Launcher, Bar, Quicklinks, Color picker; Rungs: Theme, Desktop, Machine, each showing
  on/off; Extend: Agents, Plugins, Widgets; scuttler: Updates, About), one page at a
  time, no sub-tabs. One grammar for every page (`settings/ui.tsx`: Page → Section →
  Row or Block, booleans as toggles). A registry (`settings/pages.ts`) holds the pages,
  their groups, rung state, the pre-redesign tab ids (`general` → launcher, `menubar` →
  bar, so `open_settings { tab }` callers keep working) and the search index. Search is
  the prompt (`❯`, ⌘F, ↑/↓/↵/Esc) over `@scuttler/core` `fuzzyMatch` on labels plus
  substring hits on terms and hints (invariant 5). A rung that is off shows what
  turning it on does and one labelled Enter row (invariants 12, 13). No new IPC command
  and no new config key.
- **Not chosen.** Settings as a launcher panel (ROADMAP's re-decide): it would reuse the
  warm webview, but a two-pane settings surface does not fit the 8-row panel; the window
  stays. A search index derived from rendered rows: rows only exist on the mounted page;
  the index is declared beside the pages and a test pins every page into it.
- **Consequences.** Adding a page is one registry entry, one view and its index rows.
  A renamed row label must be renamed in the index too (it is the row's anchor). Plan
  `plans/active/2026-11-23-settings-redesign.md`.

### 2026-11-13 · The bar hides on a display the frontmost app covers whole

- **Context.** A borderless-fullscreen game (World of Warcraft, "Windowed
  (Fullscreen)") is a normal-level window the size of the display; the bar is a
  floating panel above it and clipped the game's own top strip.
- **Decision.** While the frontmost app owns a visible, normal-level window that
  covers a display edge to edge, the bar on that display hides (the existing hide
  path) and returns when that stops being true. `cover.rs` reads frames, layers and
  owner pids from `CGWindowListCopyWindowInfo`, which needs no permission (titles and
  pixels do; neither is read). The read is a few milliseconds, so it runs after an
  app activation, a Space change or a workspace trigger and on the 5 s heartbeat,
  never per tick. `bar.hideOverFullscreen`, default on; off asks the window server
  nothing (invariant 12). No new IPC command.
- **Not chosen.** The app's category (`LSApplicationCategoryType`): many games
  declare none, and a small windowed game should keep the bar. A list of bundle ids:
  a chore, and geometry already says what matters. Dropping `full_screen_auxiliary`:
  it only covers native fullscreen, which AeroSpace users avoid.
- **Consequences.** Native-fullscreen windows hide the bar too (on a notched display
  the window stops below the housing, so the bar stays in the notch band). A game
  behind another app keeps the bar. Plan
  `plans/active/2026-11-13-bar-yields-to-fullscreen.md`.

### 2026-11-08 · The sudoers rule names a root-owned copy of mas, and the root step runs nothing user-owned

- **Context.** The readiness review (`reviews/2026-11-08-opensource-readiness.md`, B1
  and B3) found two holes in the 2026-11-06 and 2026-11-07 designs. The rule pinned
  the mas it found, `/opt/homebrew/bin/mas`, a file the user owns in a directory the
  user owns: sudo checks the path, not the owner, so anything running as the user
  could replace that file and be root with no password and no sheet. The 2026-11-06
  entry called that "the same class as the sleep rule"; it is not, `/usr/bin/pmset` is
  SIP-protected. And the admin dialog ran the bundled zsh CLI as root, from a
  user-owned bundle, under the user's environment (`.zshenv`, PATH, TMPDIR, the
  `SCUTTLER_*` overrides), with the rule's temp file in a user-owned directory between
  visudo's check and install.
- **Decision.** The rule names `/usr/local/libexec/scuttler/mas`, a copy the root step
  makes (0755, root:wheel, from the mas the panel found); the panel runs that copy
  under `sudo -n`. The root step behind the dialog is Rust's: the rule text is built in
  `sudoers.rs` (a test holds it byte-equal to the CLI's), and `/usr/bin/env -i` with a
  fixed PATH runs `/bin/sh -c` over a script that is a constant in the binary and
  spells every command with its directory: `mktemp` inside `/etc/sudoers.d` (root-only,
  dotted name so sudo ignores it), `visudo -cf`, two `install`s, one `rm`. Nothing
  user-owned executes as root. The CLI's user halves are `sudoers record | forget`
  (the manifest) and `status --mas --user` (the verdict, with the pins, so it does not
  depend on the app's PATH); `on | off` from a terminal keep doing both halves with one
  sudo and the same copy. A changed mas (Homebrew upgraded it) reads as "differs" in
  status and the row asks for admin again, which refreshes the copy. The user name is
  validated on both sides (a sudoers `User_List` is a grammar).
- **Not chosen.** Per-batch admin dialogs instead of a rule (a password for every
  App Store upgrade; the sheet already gates each run). A SMAppService helper (the
  right long-term shape, still out of scope). Refusing mas unless Homebrew's prefix is
  root-owned (it never is on Apple silicon).
- **Residual.** The copy is taken from the user-writable path at the moment of the
  click: an attacker already present can plant a mas before the user allows admin.
  What the rule no longer gives is escalation on demand afterwards. Recorded in the
  review's section 5.

### 2026-11-08 · A theme is data, enforced: colours are hex, names are plain, cloned themes ship no executable files

- **Context.** The readiness review (`reviews/2026-11-08-opensource-readiness.md`, B2)
  reproduced arbitrary code execution from a theme repo: `render()` substitutes
  `{{ key }}` by raw string replacement, `p10k-colors.zsh` is sourced on every prompt,
  `delta.gitconfig` is included by git and `neovim.lua` is loaded, so
  `muted = "'; touch /tmp/x #"` in a cloned `colors.toml` ran a command. A cloned theme
  could also ship those files verbatim as hand files, while THEMES.md promised "never
  scripts".
- **Decision.** `renderTheme` validates the whole palette before any template sees
  it: colour keys are `#rrggbb` (what `mix` needs anyway), name keys match
  `^[A-Za-z0-9 _.()-]+$`, the theme name too; a violation is a `PaletteError` and no
  file is produced. An installed theme (one with `.git`) contributes only data hand
  files (`claude.json`, `vscode-theme.json`, `btop.theme`); the files something
  executes (`ghostty`, `tmux.conf`, `p10k-colors.zsh`, `delta.gitconfig`,
  `neovim.lua`) are rendered from its palette. A hand-made theme in the directory
  keeps the full hand-file list: it is the user's own.
- **Not chosen.** Escaping per template language (zsh single quotes, gitconfig
  values, Lua strings): three escapers to keep right forever, for values that have no
  business being anything but a colour or a name. Documenting "installing a theme runs
  its code" (the plugin model): a theme is the one tier the docs call data, and a
  palette repo is what people will paste.
- **Consequences.** An Omarchy theme repo that relied on its own `tmux.conf` or
  `neovim.lua` now gets scuttler's rendering of its palette instead; a palette with a
  stray non-hex value fails loudly where it used to render a broken file quietly.

### 2026-11-07 · The sudoers rule installs from the app: the system admin dialog, one password, no terminal

- **Decision.** The rule in `/etc/sudoers.d/scuttler` is written and removed from a
  click. `↵` (or `u`) on an App Store band that reads "needs admin once", or Settings →
  Machine → "allow admin", puts up the system admin-rights dialog
  (`system.privilege.admin`, `authorization.rs` over `security-framework`) with our own
  body text; a password runs the bundled CLI's root half, `scuttler sudoers install
--mas <path> --user <name>`, as root, then `sudoers on` as the user records the
  manifest without asking (`sudoers.rs`). `remove`/`off` mirror it. The rule text stays
  the CLI's (`sudoers.zsh`); the app passes what root cannot look up. No new Tauri
  command: `{"sudoers":"on"|"off"}` on the updates plugin, and `SetupVerb::SudoersOn |
SudoersOff | SudoersStatus` behind the existing `setup_run`. A third OS sheet joins
  invariant 13's exceptions, asked for by a click like the other two.
- **Why.** v0.8.6 gated root upgrades on the approval sheet but still sent the user to a
  terminal for the rule, with a CLI that is not on PATH until `link` and a sudo that on
  this Mac hung behind pam_tid (JOURNAL 2026-11-06). Mitch's bar: install the app,
  confirm in a dialog, done. Spike 2026-11-07, four runs: the dialog appears, runs as
  root, returns in seconds; it is **password only**, lid open or closed, and the rights
  database that could change that is root-owned. So: one password, once, into Apple's
  dialog, never ours and never in a terminal; Touch ID for every run after.
- **Not chosen.** A privileged helper (`SMAppService`): a resident root process, XPC in
  Rust, an approval in System Settings; heavier and worse. `osascript … with
administrator privileges`: the same call with "osascript wants to make changes" as
  its header. `NOPASSWD: ALL`: root for any process running as the user, no sheet.
- **Cost.** `AuthorizationExecuteWithPrivileges` is deprecated since 10.7 and still
  shipped; it lives in one module so the fallback (osascript) is one function away. Its
  API reports no exit status: the effect is read back (`sudoers status`) before the
  panel says ready.

---

### 2026-11-06 · Root upgrades run in the panel: the sudoers rule grants, the system approval sheet gates; the runner never waits on sudo

- **Decision.** `mas` 7 requires root to update, so the App Store source is a _root
  source_ (`SourceDef::root`). Its jobs do not run as the user: with
  `/etc/sudoers.d/scuttler` naming the mas binary (`scuttler sudoers on` now writes
  `SCUTTLER_UPDATES` beside `SCUTTLER_SLEEP`, the path from `command -v mas`), a click
  first puts up `LAContext.evaluatePolicy(deviceOwnerAuthentication)` — the one system
  sheet that offers Touch ID, Apple Watch and the account password (`localauth.rs`, crate
  `objc2-local-authentication`) — and on yes queues the job as
  `/usr/bin/sudo -n <that path> upgrade …`, the string the rule names, matched byte for
  byte. The other jobs of the batch start at once; no leaves a "skipped · not approved"
  line; two minutes without an answer is a no. Without the rule the row reads "needs
  setup once", `c` copies `scuttler sudoers on`, Enter runs nothing, "upgrade everything"
  skips it. Readiness is read off the 0444 rule file, not probed with `sudo -l` (an
  admin's password-gated `ALL` says yes there). Independently, every panel child now
  finds a `sudo` shim first on its PATH (`exec /usr/bin/sudo -n "$@"`, written under the
  state dir), runs in its own process group, is killed after 15 min of silence with a
  line saying so, and cancel is TERM then KILL. No Tauri command added: the click is the
  plugin's existing `upgrade` message.
- **Why.** The runner closed stdin believing sudo fails fast without a terminal. On a
  Mac with `pam_tid.so` first in `/etc/pam.d/sudo` it does not: from a launchd-spawned
  app sudo shows no sheet and cannot read a password, so it blocked for twenty minutes,
  ignored TERM inside PAM, and held the queue (JOURNAL 2026-11-06). "The whole point is
  to take a user and make it really easy and unified for them to update packages. The UX
  is the point" (Mitch): the fix had to keep the run in the panel and offer the three
  ways a Mac authenticates. sudo from the app can never show them; LocalAuthentication
  can, and the root itself is the 2026-10-01 trade already made for `pmset`, extended by
  four commands. The sheet is a UX gate, not a security boundary: once the rule exists
  anything running as the user can run `mas upgrade` as root — App Store updates, the
  same class as the sleep rule. It is an OS sheet, which invariant 13 now names as its
  second exception, beside the file picker.
- **Alternatives.** Hand the row to a terminal pane (rejected: "opening a terminal
  doesn't meet it"). `SUDO_ASKPASS` into a panel row (rejected: password only, a password
  field in the prompt). An `SMAppService` helper (deferred as on 2026-10-01). Letting mas
  reach sudo itself with a `SETENV` rule on the Cellar path (rejected: the path moves per
  version and mas passes `MAS_NO_AUTO_INDEX` through sudo; naming the `bin` symlink and
  running sudo ourselves is one string, stable across upgrades). Casks that want root
  now fail in milliseconds with the reason in their tail; joining the rule is a later
  call.

### 2026-11-06 · A quicklink's name is a trigger word, equal to its shortcode

- **Decision.** A quicklink (a link with `{query}`) fires by its shortcode (`yt`) _and_ by
  its name when the name is one word (`youtube`), case forgiven; a multi-word name fires by
  shortcode only. On collision the shortcode wins. A fuzzy-matched quicklink in launch mode
  is the bare trigger: Enter opens the site root, Tab completes the prompt to the name word
  (`you` ⇥ → `youtube `). Rows carry an optional `complete`; Tab is swallowed in the prompt
  so focus never leaves it. All in `packages/core` (`quicklinkWords`, `findQuicklink`),
  the app and the site demo consume the same functions.
- **Why.** People forget shortcodes, and the name and the code are one and the same (Mitch,
  2026-11-06). Before: `youtube gcn` fell to the Google fallback, and bare `youtube ⏎` opened
  the literal template (`…search_query=%7Bquery%7D`) because the index item carried the raw
  URL and Enter executed it.
- **Not done.** Opening via the quicklink path records no frecency and ignores the link's
  `browser` (same as the existing `yt` trigger path); fold both into one path if either is
  missed.

### 2026-11-06 · The shell stays Tauri; the spike closes on arm (a)

- **Decision.** scuttler keeps Tauri 2 as its shell. The lighter-shell spike (plan
  2026-11-04) closes with its one measured arm: the launcher alone on a bare `objc2`
  WKWebView NSPanel is a 21 MB app process beside Tauri's ~20 MB, and the WebKit
  helpers are the same ~80 MB either way. The zero-native arm and the minimal-Tauri
  control were not built; the Notion item "Try a lighter app shell" is answered by the
  numbers in the plan, and a migration plan does not exist.
- **Why.** The shell is not where the weight is. The receipt is 113.5 MB of which the
  app process is ~40 MB; the rest is WebKit, which no shell removes while the UI is a
  web view. A rewrite would spend the IPC surface, the panel plugin, the global shortcut,
  signing and updater paths to save single-digit MB. The real memory problem is the
  uptime leak (JOURNAL 2026-11-05), which is watched by `mem.sh --webkit` and is a
  WebKit-buffer question, not a shell one.
- **Alternatives.** Build the remaining arms first (two more days for a comparison the
  first arm already bounds); thin Tauri to wry/objc2 (same WebKit, same floor, less
  tooling); revisit if the leak proves to be the shell's (the gauge is in place).

### 2026-11-06 · Agent state comes from the screen; hooks identify and label

- **Decision.** A tmux agent's state (`working`, `attention`, idle) is classified from
  the live bottom of its pane by a rule engine over bundled per-agent TOML rules in
  herdr's manifest shape (regions, matchers, priorities, skip-on-overlay). The Claude
  hook, and any other agent's hook, supplies identity, pid, title and detail, and is a
  reason to look; its state is only a hint for sessions with no pane. `done` / `read`
  stay scuttler's rollup over the screen's idle. Plan:
  `plans/active/2026-11-06-make-agent-statuses-correct.md`.
- **Why.** Two days of hook-order bugs (JOURNAL 2026-11-06): the away recap's
  SubagentStop revived done cells, the idle notification promoted every finished cell to
  "needs you", AskUserQuestion read as working. Hook sequences are not a state machine
  the agent promises; the screen is what the user would look at to decide. herdr
  reached the same conclusion for the same agent (its Claude hook reports identity only
  and ignores SubagentStop) and runs 22 agents on one engine with rules as data,
  patched remotely without a binary update.
- **Alternatives.** Keep mapping hook events (each fix found the next); poll every pane
  every tick (cost scales with panes, not activity; we capture only working/attention
  panes); consume herdr's served catalogue directly (no licence on the files; ask
  first, stay format-compatible so a yes is cheap).

### 2026-11-05 · The bar is fed by one push stream; what did not change is not re-sent; the WebKit floor is measured beside the receipt

- **Decision.** `bar::push()` is a non-blocking poke on one channel. One thread waits
  for a poke or the one-second tick, coalesces the burst behind it (a 30 ms deadline),
  takes one snapshot and evals it; agents, plugins, widgets, the trigger watcher and
  the enable toggle all speak to it the same way. A workspace focus reported by the
  hook while a snapshot is in flight wins over what the snapshot saw. A snapshot
  identical to the last one is not re-sent — the page gets a bare tick so its clock
  moves — and a changed one crosses as a JSON string for `JSON.parse`. The front app
  comes from `NSWorkspace` (a read and an activation observer; no `lsappinfo`), and the
  workspace list is served from a 5 s cache once AeroSpace's hook has been seen
  writing the trigger in this process, asked every tick until then. The idle-memory
  receipt stays the app-only number (DECISIONS 2026-11-01); `scripts/mem.sh --webkit`
  now prints the floor under it — every process macOS holds scuttler responsible for,
  with footprints — so the lighter-shell spike compares like with like.
- **Why.** Ten call sites on ten threads each took a snapshot and evaled it, so two
  could land swapped and show an older focus for a tick. Every tick spawned three
  processes (`aerospace`, `lsappinfo` twice) and made JavaScriptCore parse a 40 KB
  literal whether or not anything had changed; the bar's WebContent spent 14 minutes
  of CPU in a day (JOURNAL 2026-11-05). The cache is gated on the hook being alive so
  a hand-written `aerospace.toml` without it still sees switches within a second.
  Measuring the helpers found the 4 GB instance; a shell comparison that could not see
  them would have been a comparison of nothing.
- **Alternatives.** Keep direct pushes and add a lock (keeps the spawns, keeps the
  parse). An NSWorkspace observer only, no per-push read (a missed notification
  would stick). Make the receipt include the helpers now (a budget change is Mitch's
  call; it is in STATUS as a question, the number is printed either way).

---

### 2026-11-04 · v0.8.1 folded into v0.8.5; a workspace switch reaches the bar without a spawn

- **Decision.** The rename release (v0.8.1, drafted, never cut: the notary profile was
  not on this Mac) ships inside v0.8.5 with the bar work. `releases/v0.8.1.md` became
  `v0.8.5.md`. And the bar's workspace path is instant by contract: AeroSpace's
  generated `exec-on-workspace-change` hook writes `$AEROSPACE_FOCUSED_WORKSPACE` into
  `triggers/workspace`; the trigger watcher pushes that name from the last snapshot in
  memory (`bar::push_focus`) before any coalescing or spawning; the full snapshot
  follows. The 1 Hz poll is the fallback for a hook that is missing or a bare `touch`
  (a user's own `aerospace.toml`), never the path. A managed file written by an older
  build is repointed (`rename::migrate`) and its hook upgraded (`desktop::boot`) at
  launch — ours by its header, invariant 11.
- **Why.** Mitch, 2026-11-04: a one-second gap "is a noticeable gap. It needs to be as
  short as possible, and ideally should feel instant." The rename had killed the hook
  (JOURNAL 2026-11-04) and the poll became the path. Reading the name from the file
  removes the `aerospace` spawn (10–60 ms) and the 30 ms coalesce window from the one
  event a human is watching for. Folding the releases: two releases a few days apart,
  the first with a known regression in its own migration, is worse than one.
- **Alternatives.** AeroSpace's Unix socket (off-limits, DECISIONS 2026-08-15). A
  faster poll (wasteful, still a gap). Keeping `touch` and spawning `aerospace` on the
  event (what we had, ~60–100 ms; the name is free in the hook's environment).

### 2026-11-01 · The last rename: scuttlarr → scuttler at www.scuttler.app, as v0.8.1, bundle id kept

- **Decision.** The product, repo, package scopes (`@scuttler/*`), crate, CLI
  (`bin/scuttler`), config and state homes (`~/.config/scuttler`, `~/.local/state/scuttler`,
  `~/.local/share/scuttler`), built-in theme, Keychain service, env vars (`SCUTTLER_*`),
  cask and site all take the name **scuttler** (always lowercase); the canonical host is
  **www.scuttler.app** (every old domain redirects there, Mitch 2026-11-01). It ships as
  **v0.8.1**, a docs-and-rename release with no feature in it. Tagline unchanged.
  Three things deliberately keep the old name:
  - **The bundle id stays `com.mitchmalone.scuttlarr`.** `selfupdate.rs` refuses a
    downloaded bundle whose id differs from the running one, so a new id would have broken
    the one upgrade path this release depends on (a 0.8.0 install updating itself), and a
    new id resets every TCC grant (Automation, Screen Recording, Bluetooth) for nothing the
    user can see. The id is opaque; `~/Library/Application Support/com.mitchmalone.scuttlarr`
    stays put and only `scuttlarr.db` inside it renames.
  - **History files**: DECISIONS, JOURNAL, `releases/*`, `plans/done/*` keep whatever name
    was true when they were written. The one workbench story title carrying the name stays
    (an external screenshot script keys on titles; STATUS).
  - **The notary profile** `launcharr-notary` (local keychain; physics).
- **Migration (second hop of `rename.rs`, same shape as the first).** Dirs move by
  `rename`; `scuttlarr.plist` is removed and the login item re-registers; names inside
  `config.json` that are ours rewrite in place (`theme`, `appearance.pair`,
  `appearance.focus`, the `themes.scuttlarr` key, shortcuts bound to `scuttlarr — …` rows);
  frecency `scuttlarr:*` ids rewrite when the database opens; the first launch from
  `/Applications/scuttlarr.app` (what the 0.8.0 updater leaves) renames its own bundle
  folder and relaunches. **One symlink, state only:** `~/.local/state/scuttlarr →
scuttler` for one release, because the Machine rung's generated shell files import the
  theme from that absolute path; the setup migration `2026-11-01-rename-to-scuttler.zsh`
  re-renders them, retires `scuttlarr.gitconfig`, and removes the link once no owned file
  names the old path. Config gets no symlink: one owner (invariant 11).
- **Compatibility, one hop back only.** `@scuttlarr/tui` stays a shared plugin external
  mapped to the kit (`@launcharr/tui` retires — two hops is enough); the Keychain reads the
  `scuttlarr` service as a fallback and copies forward, never deletes; the setup CLI
  honours `SCUTTLARR_STATE/OVERLAY/NO_NETWORK` and recognises the previous touched-block
  markers; `sudoers status` reports the root-owned `/etc/sudoers.d/scuttlarr` as on (its
  rule grants by content, not filename) and `sudoers on|off` remove it; the site reads the
  `scuttlarr-theme` storage key as a fallback. Each of these comes out at the release after
  next.
- **Left to the user, said in the notes.** `custom:scuttler` in Claude Code (the theme
  file installs under the new name; the old one is history), `scuttler sudoers on` (so the
  rule file carries the right name), and their own dotfiles that import the old paths.
- **Why.** "Simpler, and this is the last rename" (Mitch). The docs sweep ran first so the
  mechanical rename turned true text into true text.
- **Plan.** `plans/active/2026-11-01-rename-to-scuttler.md`.

### 2026-11-01 · The site imports the panel registry, the bar's default arrangement and the launcher prompt; nothing is retyped

- **Decision.** Three more surfaces move out of `apps/desktop` into packages so
  scuttlarr.com renders them by import (invariant 10): `@scuttlarr/core/panels`
  (`PANEL_INFO`, `PANEL_TRIGGERS` — pure data; the app's `panels/registry.ts` keeps only
  the icons and the settings gates), `@scuttlarr/tui/bar/layout` (`DEFAULT_BAR_LAYOUT`,
  `BAR_MODULE_IDS`, `normalizeBarZones`, `notchedZones` — the arrangement and the one
  normalization; `lib/config.ts` re-exports them), and the kit's `Launcher`, which the demo
  now renders instead of its own prompt markup. `BAR_HOVER_CLOSE_MS` joins
  `@scuttlarr/tui/bar`; the bundled plugins export their `manifest.json` so the demo's panel
  list is the registry plus the plugins' own `panel` blocks, assembled as the app assembles
  it.
- **Why.** The audit of 2026-11-01 found the site's hand-mirrored `PANEL_INFO` missing
  `setup`, `theme` and `plugins` (two of them v0.8.0 headline features), two bar components
  duplicating each other with a right zone matching neither default, and a prompt that
  re-implemented the kit's — each a confident lie that only someone who knows the app would
  catch, exactly the failure invariant 10 names.
- **Cost.** `normalizeBarZones` moves from "config semantics" into the kit; its tests stay
  where they were through the re-export. The demo's `Launcher` carries the kit's unprefixed
  launcher classes onto the page (`.panel`, `.row`, …); nothing on the site used those names.
- **Not done.** Brand assets (`og.png`, the icon, the package description) wait for the
  rename plan; the stats row was dropped rather than fed from `release.json` (perf facts in
  the release feed is a possible follow-up, not a need).

### 2026-11-01 · Release smoke tests are scripted, not two `[y/N]` prompts

- **Decision.** `scripts/release.sh` step 6 no longer stops for a human. The fresh-profile
  test unpacks the release zip and launches it with an empty `HOME` (every path the app
  uses hangs off `$HOME`), reading its own stderr: cold start under the 1 s budget, hotkey
  registered, a config written that owes the first-launch setup, no panic. The
  upgrade-path test installs the build over the running one through `dev-install.sh` and
  checks the new version came up and reported its plugins, that nothing under
  `~/.config/scuttlarr` changed (a tree checksum) and that the frecency db did not
  shrink. A release is one command end to end and can run unattended.
- **Why.** The 2026-08-10/11 split kept these manual as "the two things a script can't
  feel". The gate had become a person typing `y`, which proved less than the checks
  above and made every release a terminal errand (the first 0.8.0 run on 2026-11-01 died
  at the prompt because it was started without a tty). The app reports enough about
  itself now that the script can feel both.
- **Kept local.** Signing, notarization and the smoke tests still need this Mac; the
  split with the CI fan-out is unchanged.

### 2026-11-01 · Updates: a package can be dismissed for a day, keyed to its version

- **Decision.** `d` in `updates ⏎` (or "dismiss 24h" on a failed row) puts one outdated
  package aside for 24 hours: out of the count, the cell, the card and every bulk
  upgrade, listed dim under its manager with its time left, `↵` to bring it back. The
  dismissal is keyed to the version it was made against (`brew:beeper/tap/cli` →
  `0.6.3`, until): a newer version returns the row early, since the fix may have landed.
  State is `~/.local/state/scuttlarr/updates-dismissed.json`, applied to the cached
  report on read, so it takes effect at once and lapses on its own. No new Tauri
  command: `{"dismiss":…,"item":…,"hours":24}` / `{"restore":…}` ride `plugin_send`.
- **Bulk respects it.** `brew upgrade` upgrades everything brew knows, so a dismissed
  formula would fail again on every "upgrade all" and poison the batch. A source with
  any dismissed package therefore gets its pending packages' own commands as its
  command (`brew upgrade gcc && brew upgrade vips`), the in-app runner expands its bulk
  job into one job per pending package, and "upgrade everything" recurses per source.
  A source with everything dismissed contributes nothing.
- **Why not `brew pin`.** It is the native, permanent version for brew alone; the
  checker already honours it. The dismissal covers all four managers and expires, which
  is the shape of "this one is broken today".
- **Not done.** No automatic dismissal after a failure (see the error once, decide), no
  second duration yet (the store holds an until-timestamp; adding one is a field).
  Plan: `plans/done/2026-11-01-updates-dismiss.md`.

### 2026-11-01 · The memory receipt: one measurement definition for the 120 MB budget

- **Problem.** Every release re-argued what "idle memory < 120 MB" meant. Receipts
  v0.2–v0.6 were main-process RSS (90–118 MB); `scripts/mem.sh` (2026-09-16) sums the app
  and its helpers (157 MB); v0.7.0 reported 169 MB on the author's daily config; v0.8.0's
  table read 114 MB on a light config while its prose gave 158 MB for the like-for-like.
  STATUS carried the September number for six weeks. Four metrics, one table cell, and a
  budget that was "undecided" in STATUS while AGENTS, the PRD and the release template all
  said 120.
- **Decision (the receipt).** The number compared with 120 MB is **the receipt**:
  `scripts/mem.sh --receipt` on a release build, panel hidden, **bar on, agents monitor
  off, no plugin services, Desktop rung off, one display**, a minute after launch; three
  readings 10 s apart, the median; the app process plus any helper that is always on under
  that config (none today). The notes name the Mac. `--receipt` prints a warning and calls
  the reading a daily footprint when helpers are running or `agents.monitor` is on, so the
  number produced is the number claimed.
- **Decision (the footprint).** Release notes carry a second, unbudgeted line: the
  **daily footprint**, the author's real config (agents monitor, plugin services, the
  Desktop rung) with the uptime stated. Trend only; it is what the product costs a heavy
  user, and it is allowed to be 500 MB with borders in it without failing a release.
- **Decision (definition of done).** The before/after rule narrows to changes that add
  something resident (a process, window, watcher or cache): they record the receipt in the
  plan file. Everything else is covered by the release receipt.
- **Why the app alone.** The budget is for what we control: the app's own resident set
  under the install defaults. Plugin services are opt-in Bun processes whose cost belongs
  to the plugin; borders is a third-party binary behind a rung that is off by default.
  Budgeting the daily config at a higher ceiling was considered and rejected: it would
  move with the author's plugin list, not with the app.
- **What is open.** Growth with uptime (120 MB after a restart, 240 MB after 25 h,
  `plans/done/2026-10-19-defaults-flip.md`) is the real memory task; ROADMAP carries it
  with a trigger. The receipt baseline for v0.8.0 under this definition is taken at the
  next release build on the primary Mac; the daily footprint on 2026-11-01 was 131 MB for
  the app process and 501 MB with borders (268 MB), three Bun services and the BLE helper.

### 2026-11-01 · One default bar layout: TypeScript's, mirrored in Rust and pinned by tests

- **Decision.** `DEFAULT_BAR_LAYOUT` (`apps/desktop/src/lib/config.ts`: left workspaces,
  agents, frontApp; center clock; right wifi, awake, usage, battery) is the default
  arrangement. `BarConfig::default()` in `config.rs` writes the same lists into a fresh
  `config.json`; a Rust test and a Vitest case pin the two equal, each naming the other.
- **Why.** The Rust default had stayed at `wifi, battery` since v0.4 while the TS default
  grew awake and usage. A fresh install wrote the short list, the renderer appended the
  missing modules at the end of the zone, and the bar came up `wifi, battery, awake,
usage` — an order no file in the repo says. Product opinion is the TS layer's (AGENTS
  "Rust owns the OS, TypeScript owns the experience"); Rust mirrors it the way IPC types
  are mirrored, pair kept adjacent by name and test.
- **Effect.** Only fresh installs change; an existing `config.json` carries its own
  layout. The legacy-migration sentinel (`layout == BarConfig::default().layout`) now
  compares against the full list, which is what an untouched file deserialises to.

### 2026-10-31 · Updates upgrade in the app, per package or in bulk, through a queue

- **Decision.** `updates ⏎` upgrades without leaving scuttlarr. Every `UpdateItem` carries
  its own `upgrade_command` (`brew upgrade gcc`, `brew upgrade --cask repobar`,
  `mas upgrade <id>`, `pnpm update -g <name>`, `mise upgrade <tool>`), computed by the
  parser that read it. `updates::upgrade(source, item)` queues a job instead of refusing
  while one runs: one child at a time, in order; `"all"` expands to one job per present
  package manager so a failure in one does not stop the rest; a job already running or
  waiting is not queued twice; the queue draining kicks the re-check. The report gains
  `queue`, `recent` (finished runs this session, bounded) and `batch` (`done`/`total`
  since the runner was last idle), from which the UI derives each row's state — queued,
  upgrading, upgraded, failed — until the source is re-checked. `cancel_upgrade` kills
  the child and empties the queue. No new Tauri command: the panel speaks through
  `plugin_send` (`{"upgrade":"brew","item":"gcc"}`, `{"upgradeInTerminal":…,"item":…}`).
- **UI.** The ledger (design asset `plans/assets/updates-panel-options.html`, option A,
  picked 2026-10-31 over a two-pane sidebar and framed cards). One list, no view
  switching: a band per package manager with its name, a count chip, its command and its
  own "upgrade all"; its packages under a gutter rule, each a click or `↵` from
  upgrading; a clean manager folds to one dim band; a long group caps at eight rows with
  a "+N more" row that expands. "Upgrade everything" sits in the panel head (`Panel`
  gains a `right` slot). The run block is one meter line (headline · progress · batch)
  and the last output line. The hover card is the same bands, compact, with packages
  listed under each. The first cut of the day borrowed the usage panel's segmented
  control and tiles; Mitch found the managers blurred together, hence the asset.
  Before this a click copied the source's command, which is why "nothing happened"
  (JOURNAL 2026-10-31). `t` keeps the terminal hand-off for a sudo'ing cask, now per
  package too.
- **Why a queue.** Package-at-a-time only works if clicking a second package while the
  first runs does something sensible; refusing it (the 2026-09-10 shape) made the panel
  feel broken. One child at a time keeps brew's own locks out of the picture.
- **Alternatives.** Running jobs in parallel (rejected: brew serialises on its own lock,
  and interleaved tails are unreadable). Multi-select before starting (rejected for now:
  a queue of clicks is the same thing with no mode). A pty for sudo (unchanged: `t`).

### 2026-10-28 · Agent states are read by shape; liveness outranks silence; the subagent indicator is retired

- **Decision.** Each agent state has its own shape, drawn once in `packages/tui`
  (`AgentStateIcon`, lucide geometry at `ICON_PROPS`) and imported by the bar cell, the
  hover card, `agents ⏎` and the site's legend: working is a three-quarter ring that
  spins, attention a ring with a still centre dot whose ring breathes, done · unread a
  filled disc with a check, done · read a bare check, idle a moon, anything else a dotted
  ring. The 2026-08-19 colour rule stands — fg is fine, accent is busy — with one change:
  attention moves from `danger` to `warn`; a question is not a failure, and `danger` is
  kept for an adapter reporting one. Only those two shapes move, and both stop under
  Reduce Motion. The hover card is restructured around the same icon: state and age, the
  title, a verb-plus-object "doing" line built from the hook's new `Tool object` detail
  (`Edit format.ts` → pencil, "editing", `format.ts`; past tense once quiet), location as
  crumbs, and a meta line with the two clocks the store now keeps (`started_at`,
  `state_since`). Visiting a done session marks it `read`, a state only the store writes.
  Design: Claude Design "scuttlarr agent dots", v2.
- **Liveness.** `reap()` no longer sweeps by age before looking: a session whose pane the
  layout lists, or whose pid is alive with the same command, stays however long it has
  been silent. `pruneHours` is a backstop for sessions nothing can vouch for (no pane and
  no pid, or a pane in a layout we couldn't read). `apply()` prunes nothing. Field report
  2026-10-28: nine Claude sessions in tmux panes, five on the bar — the four silent for
  over 12 h had been swept while tmux still listed every pane. Idle is a state, not a
  death.
- **Retired.** The subagent indicator — shoulder count on the cell, lines in the card,
  `Subagent` on the wire and in the store. It never reported reliably and read as noise
  on the site. `SubagentStart`/`SubagentStop` are still registered: they keep a session
  `working` while a fork runs.
- **Hooks.** `boot()` now completes the event set in a Claude config dir where our hook
  is already registered (`mend`): it still adds nothing where we were never installed.
  The psyke dir had sat at 7 of 10 events since `Notification` and the subagent events
  were added.
- **Alternatives.** Reconciling the store against tmux panes running an agent command
  (rejected for now: needs a list of agent names, which 2026-08-18 deliberately avoided;
  missing agents return on their next hook event). Named group boxes and a group hover
  card (designed, parked). Spending colour on done · unread again (rejected: shape now
  carries the distinction colour was failing at).

### 2026-10-20 · The site wears the picked app theme, whole

- **Decision.** scuttlarr.com drops its light/system/dark switch (and `next-themes`). One
  picker in the header lists all 14 app themes; the page, the hero field and the demo
  all wear the chosen one. scuttlarr is the default; the choice is kept per browser in
  `localStorage` and applied by an inline `<head>` script before first paint. The demo's
  own dropdown stays and is the same store, so either retints both. Chosen as option 1a
  in the Claude Design file "Theme Selector", with Mitch's changes: the closed chip shows
  the palette and no name; the menu gives every theme its full name (title-cased slug, scuttlarr lowercase); with a mouse it opens on hover
  and stays open while picking, by touch a tap opens and a pick or outside tap closes.
- **Mapping.** `lib/page-theme.ts` derives every page token from the theme's tokens
  (`--cta` is the theme accent, `--chip` its surface, `--panel` its glass, light or dark
  from the ground; light themes' fg is darkened 30% for headline contrast). The boot
  script carries the precomputed result, so the mapping exists once. `globals.css` no
  longer holds a palette. Supersedes the hero's band-scoped tokens (2026-10-19).
- **Alternatives.** A two-tone chip strip in the nav (1b, too wide for mobile); a
  typeahead field (1c); keeping a light/dark switch beside the theme (rejected: the
  theme already decides it, and two controls for one look is confusing).

### 2026-10-20 · Setup owns the panel theme while it is open; an unpicked theme follows config

- **Decision.** While the `setup` tenant is open, App does not apply `config.theme` to
  the panel; setup does, from `choices.theme`, which also colours the pixel field. Until
  a theme is picked on the theme screen (`SetupChoices.themePicked`, set by
  `chooseSetup`, cleared by Esc on that screen), `choices.theme` follows every
  `config-changed` (`followConfig`), so a macOS appearance flip, a Focus, Settings or a
  hand edit moves the field and the panel together. `applySetup` writes the theme only
  when it was picked; otherwise the config's current theme stands and `pickTheme` never
  runs. When setup closes, App takes the panel theme back.
- **Why.** The field read the theme once on open while App re-applied the config theme
  on every change, so the two split (cream plates on a navy field), and apply wrote the
  stale opening theme over the policy's choice. A fresh install on a light-mode Mac hit
  both unprompted. One owner per surface beats re-applying after App: React runs child
  effects before the parent's, so "the preview re-applies after App" can't be ordered.
- **Alternatives.** Pass App's config into the tenant as a prop (rejected: tenants take
  only `onClose`, and setup already reads config itself); snapshot the theme and ignore
  changes until apply (rejected: the field and panel would still disagree mid-setup).

### 2026-10-19 · The gate checks the layering, purity and coverage it used to trust

- **Decision.** `pnpm verify` (and so CI) gains `cargo fmt --check`, `verify:coverage`
  (`@vitest/coverage-v8`, floors for `packages/core` and `packages/theme` at the measured
  numbers rounded down), `verify:deps` (dependency-cruiser: core and theme are leaves, tui
  → core/theme, plugins → core/tui/theme, packages never import apps, www and desktop
  never import each other, no runtime cycles) and `verify:sh` (shellcheck on the bash
  scripts). The core purity lint extends to the clock and randomness, and `packages/theme/src`
  gets the same rules. CI builds `apps/www`. New devDependencies: dependency-cruiser,
  coverage-v8 (dev only, nothing ships).
- **Why.** A 2026-10-19 review found the rules held by convention only: rustfmt ran in a
  pre-commit hook agent shells skip, the layer rules had one ESLint pattern, nothing
  measured "the most-tested code", and invariant 7 was checked only by Vercel.
- **Alternatives.** knip, fast-check, cargo-deny/machete, gitleaks in CI (deferred to a
  later pass, not rejected). Type-only cycles count as cycles (rejected for now: two exist
  and are erased at build; a runtime cycle still fails).

### 2026-10-19 · Install gets the bar and the launcher: the bar defaults on, Desktop tiling off; upgraders keep theirs

- **Decision.** `bar.enabled` defaults to `true` (config.rs) and
  `desktop.tiling.enabled` to `false` (`DEFAULT_DESKTOP`, core). Desktop, Theme and
  Machine are all opt-in. A fresh install writes no `aerospace.toml` and never probes for
  AeroSpace (`applyDesktop` skips `desktop_status` while tiling is off, invariant 12).
  `config.json` gains `defaultsVersion` (now 2). On load, a file without it is from
  before this change: `migrate_defaults` writes the old effective values into it for
  any key the user never set (`bar.enabled: false`, `desktop.tiling.enabled: true`),
  stamps 2 and saves the file once, adding only those keys. Every other defaults-filled
  key is unchanged. A Settings write that omits the key takes the current version, so it
  can't re-trigger the pin.
- **Why.** AGENTS.md, the PRD and the README all state the product as "install gets the
  bar and the launcher; everything else is a rung", and the code said the opposite on
  both counts (found by the docs-truth pass, same day). Defaults only fill missing keys,
  so without the pin an upgrader with no explicit key would have silently gained a bar
  and lost tiling.
- **Cost.** The bar now runs on every install, so its webview counts against the 120 MB
  idle ceiling everywhere (measurement in `plans/done/2026-10-19-defaults-flip.md`).
- **Alternatives.** Flip without a migration (rejected: silent change on upgrade). Pin
  by detecting "old defaults" without a version marker (rejected: a fresh file and an
  old file both lack `desktop.tiling`, so a fresh install would be pinned to tiling on at
  its second launch).

### 2026-10-19 · Invariant 3 is "a deliberate IPC surface", not "a handful"

- **Decision.** Invariant 3 now reads: every Tauri command is thin, typed and recorded
  here when added; the count is a liability to justify; a command that could be an
  event, a snapshot field or a plugin `host.send` message should be that.
- **Why.** `generate_handler!` registers **82** commands (counted 2026-10-19). "A handful"
  stopped being true around v0.4, and an invariant the code openly breaks teaches that
  invariants are optional. The new wording keeps the intent — every command is a future
  plugin-API liability — and makes it checkable.
- **Alternatives.** Cut the surface back to a handful (rejected for now: most commands
  are panel actions with no event-shaped equivalent; worth an audit pass, not a rule
  change). Drop the invariant (rejected: the pressure toward events and snapshots is the
  point).

### 2026-10-19 · The site hero is a pixel field in the picked app theme

- **Decision.** The landing hero is a full-height band: a dithered pixel field on a
  canvas behind the headline, calm in the centre and busy at the edges, that answers the
  keyboard. With the pointer over it, each key pulses along the prompt row and Enter
  fires a ring; when nobody types, it types its own brand lines. Chosen as option 2c in
  the Claude Design project ("Pixel Hero"), after a round where a centred pixel wordmark
  read as too close to its reference. The long hero paragraph and the video slot move
  below the band.
- **Colour.** The band takes the active app theme, not the page palette: the field's six
  steps are mixed from `bg`, `accent` and `fg`, and the band scopes `--bg`, `--fg`,
  `--border`, `--accent` and `--dim2` to that theme so the copy and outline button follow
  it. The demo's theme picker drives it through one shared store (`lib/app-theme.ts`).
  Invariant 8 gains this as a second named exception, alongside the demo.
- **Shape.** All drawing is pure (`lib/hero-field.ts`: time and randomness arrive as
  parameters, tested); `components/hero-field.tsx` owns the canvas, clock and listeners.
  About 33 fps, paused off-screen, one still frame under reduced motion. Keys are only
  taken while the pointer is on the band and focus isn't in a field; no page shortcuts.
- **Alternatives.** The centred pixel wordmark (1a, rejected as derivative); contours,
  glyph and wave-sim fields (2a, 2b, 2d); a jolly roger cursor (3a, 3b, not taken).

_Superseded by 2026-10-20 "The site wears the picked app theme, whole" (the band-scoped tokens; the field stays)._

### 2026-10-19 · First-launch setup replaces the first-run hint and "no onboarding wizard"

- **Decision.** A fresh install opens the launcher panel on a short setup (`setup` panel
  tenant, `apps/desktop/src/onboarding/`): welcome, hotkey, bar, agents, theme, tiling,
  a recap, then one Enter applies. It writes exactly the keys Settings writes
  (`lib/onboarding.ts` `applySetup`: `hotkey`, `bar.enabled`, `agents.monitor`,
  `agents.usage` + `agents.claudeCreds` only when usage limits are ticked, `pickTheme`,
  `appearance.everywhere` + `editors`, `desktop.tiling.enabled`) and nothing before that
  Enter. Esc skips a step (keeps its starting answer); Esc on the welcome or recap screen
  puts setup off. It stays in the panel (640 x 500, no window, no dialog: invariant 13)
  and survives hide/show so the hotkey step can be tried for real. `setup ⏎` runs it
  again from the current config.
- **How first run reaches the webview.** `config.json` gains `setupPending`. Only a
  freshly created file says true (`load_or_create_at`); `Config::default()` says false,
  so a missing key (every upgrader) and a broken hand-edit's in-memory fallback never
  open it. The webview clears it on apply or put-off. No new Tauri command (invariant 3):
  the flag rides the config the webview already reads, and the hotkey try is
  `panel-hidden` then `panel-shown`.
- **Consent.** Every rung stays opt-in; setup is the place you opt in. Watching agents
  registers the Claude hook (`hooks_install`, as Settings → Agents does), because boot
  only mends it when the monitor was already on. The Keychain read is its own checkbox,
  off by default, and macOS asks later, on the first usage scan, never during setup.
  Tiling never installs AeroSpace; setup says so when it's missing.
- **The real bar.** The bar and agents screens render `barZoneNodes` over the Bar
  stories' sample data (moved to `bar/fixtures.ts`), not a drawing.
- **Why.** First run was an empty prompt; every rung, the hotkey and agent tracking were
  found by reading docs or digging through Settings. The design went through three
  turns (Claude Design "scuttlarr first-launch setup"): settings-shaped screens read as
  settings, not onboarding; one question per screen with the result shown above it did.
- **Alternatives.** A separate onboarding window, as Raycast does (rejected: the ticket
  keeps it in the panel, and a second window is weight). Detect first run with a new
  event from `lib.rs` (rejected: the webview may not be listening yet at first show, and
  a flag survives a quit mid-setup). Derive "fresh" from `defaultsVersion` (rejected:
  after first launch a fresh install and a migrated upgrader both read 2).

### 2026-10-01 · A keep-awake hold lasts until it ends — no age cap, across reboots; the login item relaunches a crash

- **Decision.** Supersedes the resume rules of 2026-08-19. `resume()` re-arms every
  persisted hold except a deadline already past: `manual` no longer expires after 12 h,
  and the `kern.boottime` stamp is gone, so a hold survives a reboot too. Only the user,
  a deadline, a condition, or the battery floor ends one. `awake until <date>` joins the
  grammar (`oct 16`, `16 oct 2026`, `2026-10-16`, optional `[at] 9am`; no time = the end
  of that day), a deadline Rust already enforces. The login item's plist gains
  `KeepAlive { SuccessfulExit = false }` after each registration (`login_item.rs`), so
  launchd relaunches a crashed or killed app and its hold resumes; Quit exits 0 and
  stays quit. Self-update and `scripts/dev-install.sh` relaunch through the launchd job
  when it's loaded, so the new instance stays supervised.
- **Why.** "Until I turn it off" meant "until about lunchtime tomorrow, or the next
  crash": a two-week unattended Mac (Mitch travelling, reaching it over Screens) loses its
  hold to any relaunch after 12 h, any crash, or any authrestart. The cap and the reboot
  rule guarded against a forgotten hold; the bar cell already makes an armed hold
  unmissable, and the battery floor protects an unplugged Mac.
- **Alternatives.** A separate supervisor process (rejected: a second resident thing for
  what launchd already does). An "indefinite" flag beside `manual` (rejected: manual
  already says it). Leaving crash recovery to `pmset disablesleep` (complementary, not a
  replacement: that's root, machine-wide, and outside the app).

### 2026-10-01 · No emoji, anywhere we author

- **Decision.** No emoji in anything scuttlarr authors: UI glyphs (app, bar, plugins,
  site), docs, comments, commit messages, copy. Glyphs are lucide or `packages/tui`
  icons with `ICON_PROPS` and theme colours. The emoji picker's results are the one
  place emoji appear — they are the user's content, not ours. AGENTS.md invariant 14.
- **Why.** An emoji is a full-colour picture the theme can't retint and the icon set
  can't match; the lightbulb emoji the lights cell carried (allowed as an exception
  2026-09-14) sat visibly apart from every other cell. That exception is withdrawn.
- **Alternatives.** Per-cell exceptions (rejected: the one we made was the one that
  looked wrong).

### 2026-10-01 · awake switches macOS sleep off while it holds — via a two-command sudoers rule, not a helper (yet)

- **Decision.** While a hold is armed, `sleep_override.rs` runs
  `sudo -n /usr/bin/pmset -a disablesleep 1`, and `0` when it ends — on release, a rail,
  an orderly quit, or a launch with nothing to resume. A crash keeps it (the gap before
  launchd's relaunch is exactly what it covers). Ownership is a `sleep-override` marker
  beside `awake.json`; sleep someone else disabled is never re-enabled by us. `sudo -n`
  only succeeds under a passwordless rule, installed once by `scuttlarr sudoers on`
  (`/etc/sudoers.d/scuttlarr`, 0444, this user, those two commands; manifest mode
  `root`; `off` and `remove` sudo-delete it). Without the rule nothing prompts and the
  hold runs on assertions alone; the panel says which. AGENTS.md invariant 1 names the
  carve-out. The login item also gains `LANG` (from `AppleLocale`), since launchd
  starts jobs without one.
- **Why.** "Awake modes aren't useful if they don't take care of everything" (Mitch).
  Assertions can't cover lid close on battery or the seconds after a crash with the lid
  shut; `disablesleep` covers both and is root. A sudoers rule is the smallest root:
  hours not days, works from ad-hoc dev builds, and the exact shape Amphetamine ships.
- **Alternatives.** The slice E `SMAppService` helper (deferred, not rejected: replaces
  the rule once releases are signed — needs signing, an XPC surface and days). A password
  dialog per arm (rejected: invariant 13, and an unattended Mac can't type). Asking the
  user to run `pmset` by hand (rejected: that's the gap this closes).

### 2026-10-01 · Away mode is a checkbox on `awake`: BetterDisplay's iPad screen held as the display; `awake_arm` gains `away`

- **Decision.** The awake panel's "What stays on" gains **Away mode — remote in from the
  iPad**. Ticked, the hold also keeps a BetterDisplay virtual screen named `iPad` (4:3,
  1366x1024 HiDPI on a 2732x2048 backing) connected as this Mac's display, re-checked
  every 60 s by `away.rs` (create once, connect, pick the mode by name). Ending the hold
  disconnects it when a real display is back to take over; an orderly quit or crash
  leaves it for the resumed hold. `awake_arm` gains an optional `away: bool` (a
  parameter on an existing command, not a new command); `AwakeState.away`,
  `AwakeStatus.away: AwayReading { installed, screenReady, others }` mirrored in
  `@scuttlarr/core`. The panel line (`awayNote`) says what Screens will show and the one
  thing to do when it isn't only the iPad screen (unplug the external, close the lid).
  Retires the dotfiles `remote-mode` script, its LaunchAgent and its `caffeinate`.
- **Why.** Screens streams every framebuffer at its own size and can't resize the Mac;
  with the Studio Display attached the iPad gets a letterboxed 5K desktop. One
  iPad-shaped screen as the only display fixes it (proven over Screens, 2026-10-01). A
  hold already owns "stay up while I'm away"; the display is the same intent, so it's one
  checkbox, not a second tool with its own keep-awake.
- **Alternatives.** Our own `CGVirtualDisplay` (rejected: private API; BetterDisplay owns
  that hack and ships a CLI). A separate `remote` panel or command (rejected: two places
  to arm one intent). Disconnecting the Studio Display in software (impossible:
  BetterDisplay's `set -connected=off` fails for physical displays — unplug it).

_Superseded by 2026-10-01 "Away mode's screen is 1600x1200 HiDPI" (the resolution only)._

### 2026-10-01 · Away mode's screen is 1600x1200 HiDPI, not the iPad's 1366x1024

- **Decision.** The iPad virtual screen is held at 1600x1200 points (3200x2400 backing),
  still 4:3; Screens scales it to the iPad's 2752x2064 panel. The resolution list gains
  1600x1200 and 2048x1536, and `away.rs` pushes the list onto a screen created before
  either existed.
- **Why.** 1366x1024 is the iPad's own scale: crisp, but a cramped Mac desktop. Tried live
  over Screens: 1600x1200 "looked really good" (Mitch) — MacBook-sized workspace, still
  sharp after the downscale.
- **Alternatives.** A setting for the size (deferred: one size has been asked for; add it
  when a second iPad or taste does). 2048x1536 (too dense to read at iPad distance).

### 2026-09-30 · The usage cell shows pace, not percent

- **Decision.** The bar's usage cell drops its percent and is coloured by **pace**: each
  window's percent used against how far through the window "now" is (`windowPace` in
  `packages/tui/src/components/usage.tsx`). `alert` (red) when used runs ≥ 15 points
  ahead of elapsed or sits ≥ 90%; in a window's first 15% only a 40-point sprint (or
  the 90% wall) alerts, since a burst right after a reset is ordinary. `go` (green, the
  new `good` theme token = palette green) when used trails by ≥ 25 points; `normal`
  otherwise. Worst judged window wins, per account and across accounts for the cell;
  windows that can't be judged — unknown length, or a reset already past (a stale
  reading) — sit out, so they can't hold the cell off green. The glyph fills whole once
  data lands: its colour is the signal, and a part-fill would contradict it. The card
  and panel draw a tick at "now" on every track; the card shows reset countdowns, no
  percents; the panel keeps its percents as the detail view.
- **Why.** 80% used an hour before reset is fine; 80% a day into the week is not. The
  question the cell answers is "will I run out before it resets", not "how much is
  spent". `LimitWindow.windowSecs` (usage.rs) carries the length that makes it
  answerable — fixed for Claude's flat fields, read off `group`/`kind` for `limits[]`,
  `limit_window_seconds` for Codex.
- **Alternatives.** Projecting used/elapsed to a run-out ratio (rejected: explodes in the
  first minutes of a window); keeping the 70/90 absolute tiers beside pace (rejected:
  two colour systems on one cell disagree).

### 2026-09-16 · The ranking corpus, naming roles, an enforced pure layer, off-means-off, no alerts, memory numbers

- **Decision (ranking corpus).** `packages/core/src/corpus.json` is a dense index shaped
  like the real payload — the apps of a working Mac with their derived keywords, every
  settings pane, the system commands, links, panel triggers, scuttlarr's own rows — plus
  cases pinning the row that must come first for a query, cold or warm. **A ranking
  complaint is a new case first**; the scorer moves second and every earlier case is
  re-checked at once. First run found five (JOURNAL).
- **Decision (naming roles).** Every string an item can be found by has one of three
  roles: the _name_ (shown, factor 1), a curated _alias_ (`preferences`, factor 0.9), or a
  derived _keyword_ (bundle id tail, `CFBundleName`, executable — factor 0.8, and it only
  counts contiguously at a word start). Ranking is keyed on role and match strength, never
  on which field supplied the text. `IndexItem.keywords` is optional across IPC so plugins
  and the site's demo index need nothing. Derivation lives once in `indexer::keywords_for`
  and is mirrored by the corpus generator.
- **Decision (pure layer, enforced).** Invariant 5 is now an ESLint failure: nothing in
  `packages/core/src` may import Tauri, React, Node I/O or the kit, or touch `window`,
  `fetch`, timers and friends. A lint rule is the cheapest mechanical guard TypeScript offers and
  runs in `pnpm verify`.
- **Decision (memory numbers).** `scripts/mem.sh` prints resident memory of the app and
  its helpers; the definition of done asks for before/after idle numbers on any change that
  adds a process, window, watcher or cache. First reading (JOURNAL) is over budget.
- **Decision (invariants 12 and 13).** Off means off; no native alerts. Both were already
  the practice; now they are written down so a future toggle that merely hides, or a
  `display dialog` for a yes/no, is a reviewable violation.
- **Alternatives.** Raycast extension compatibility (rejected: drags in Raycast's design
  language and API surface, competes with our plugin protocol); window management in the
  launcher (rejected: needs Accessibility, AeroSpace owns tiling); localised names and CJK
  romanisation as keywords (deferred, no demand — the role model is ready for them).

### 2026-09-16 · Reversal: scuttlarr updates itself, from `updates ⏎`

- **Decision.** The `updates` plugin gains a `scuttlarr` source (`selfupdate.rs`). Every
  6 h, on the same cadence as the package managers, the app reads GitHub's public
  `releases/latest` — the feed `release.json` is cut from — and, when a newer stable
  release exists, shows `scuttlarr 0.6.0 → 0.7.0`. `↵` on that row downloads the release
  zip, checks its sha256 against the release's `SHA256SUMS`, expands it, verifies the
  bundle's signature against the _running_ app's team (`codesign --verify --deep --strict
-R 'anchor apple generic and certificate leaf[subject.OU] = "<team>"'`), refuses a
  quarantined file rather than stripping the flag, swaps the bundle by two renames, and
  relaunches with `open -g` after the same teardown quitting runs. Nothing is installed
  unless every check passes; the running app survives any failure untouched, and a failure
  is the run's exit line with `t` (`brew upgrade --cask scuttlarr`) as the tty route. A
  dev or ad-hoc-signed build never offers it. `config.updates.checkSelf` (Settings →
  General, default on) is the switch: off means no request is ever made. `all` upgrades
  the package managers only; the app's own update relaunches and would cut a chain short.
- **Why.** The 2026-08-10 "no in-app updater, ever" rested on the zero-network invariant,
  retired 2026-09-04. What invariant 2 still bans is a request that exists to tell someone
  about the user; this one carries the app's name and nothing else, and is on the user's
  side of the line the way the favicon fetch is. `brew upgrade` stays the advertised
  channel; this is for the person who never runs it (Mitch, 2026-09-16). Verification is stronger than an appcast signature: the download must be
  code we signed, which the release pipeline already guarantees.
- **Alternatives.** `tauri-plugin-updater` (rejected: a new crate, a minisign key pair to
  mint and keep, a `latest.json` to generate, and it verifies less than `codesign` does);
  a Sparkle-style appcast (rejected: a second release fact to author — invariant 9);
  reading `scuttlarr.com/release.json` (rejected: the site deploys after the release commit
  lands, so it can briefly name an asset that does not exist yet).
- **Consequence for the tap.** The cask must declare `auto_updates true` so `brew outdated`
  stops reporting a self-updated app as stale (RELEASING.md); until `Casks/scuttlarr.rb`
  exists (plan step 1.5) there is nothing to change.

### 2026-09-16 · Live terminal retint is OSC into every pty; the Ghostty reload is an opt-in

- **Decision.** At `theme set`, the OSC colour payload goes into every `/dev/ttysNNN` the
  user owns (owner = `$HOME`'s uid, no libc binding) plus tmux's pane ttys — not tmux
  panes only. That is the baseline: every open shell, in Ghostty, Terminal.app or
  anything else, changes on the spot with no permission, because writing to a tty you
  own is ordinary Unix. On top, `appearance.ghostty` (off by default, "Also reload
  Ghostty's config" in Settings) sends `tell application "Ghostty" to perform action
"reload_config" on first terminal` so open Ghostty windows take the whole rendered
  file, not just colours — one Automation consent, first time. It runs only when a
  Ghostty process exists (`tell application` would launch one), and after the OSC, which
  still covers whatever the reload cannot reach.
- **Why.** The Omarchy moment is the terminal changing under you; on Linux that is
  `SIGUSR2`, which on macOS kills Ghostty (JOURNAL 2026-09-11). Gating the headline on an
  Automation prompt would invert invariant 1, so the consent-free route is the default
  and the prompt buys fidelity, not function.
- **Alternatives.** AppleScript only (rejected: prompt-gated, Ghostty-only, Terminal.app
  untouched); `SIGUSR2` (rejected: kills the process); Accessibility-driven menu clicks
  (rejected: invariant 1). Terminal.app profile colours over its own dictionary:
  deferred, the OSC already reaches its open windows.

### 2026-09-11 · Theme policy: pure TS resolves, Rust reports inputs, a manual pick sticks, `system` mode owns light/dark

- **Decision.** _Which_ theme is active is a policy layered on top of the theme rung,
  and Omarchy has no such layer. `@scuttlarr/core/appearance` is pure: a policy
  (`mode: system | light | dark | schedule`, `schedule {light, dark}` clock times, a
  `pair {light, dark}`, `focus: Record<modeId, theme | pair>`) plus inputs (active
  macOS Focus id, system appearance, wall clock) → one theme name. Resolution: a
  mapping for the active Focus wins, else the pair; mode picks the half. Rust
  (`appearance.rs`) only reports inputs, both permission-free: it watches
  `~/Library/DoNotDisturb/DB/` (Assertions.json = active Focus,
  ModeConfigurations.json = names) and `~/Library/Preferences/` (`AppleInterfaceStyle`
  via `defaults read` on change, never on a timer) and emits `appearance-input`. The
  panel window — the one that lives all session — runs `useAppearancePolicy`: on any
  input, policy edit, or schedule boundary it resolves and, only if different, writes
  `config.theme`. Everything downstream (windows, borders, the "everywhere" fan-out)
  already follows a theme change, so the engine has exactly one side effect. A manual
  pick (Settings select, `theme ⏎`) goes through `withPick`, which writes the slot the
  policy is currently reading (the pair's light or dark half, or the active Focus's
  mapping), so it sticks instead of being undone at the next input. Focus mappings
  are keyed by mode _identifier_, which survives a rename in System Settings.
- **`system` vs "follow it with macOS".** When `mode = system` macOS is the source of
  light/dark (its own sunrise/sunset schedule included) and the rung must not flip the
  OS appearance back, or the two would chase each other; `flipsMacos` is
  `macos && mode !== 'system'`. Our `schedule` exists for people who keep the OS
  feature off.
- **Why not in Rust.** Product opinion belongs in TypeScript (AGENTS); the policy is
  a dozen pure functions with tests, and Rust would have had to learn the config's
  policy shape (it stays `serde(flatten)` opaque). Why not a poll: two file watchers
  cost nothing idle; polling `defaults` is a process spawn per tick.
- **Deferred.** A global hotkey for the switcher (Omarchy's ⌥⌃⇧Space) — `theme ⏎` is
  the keyboard path for now, and custom shortcuts can already map a key to an item.
  Sunrise/sunset of our own: macOS does it; revisit only if `system` proves
  insufficient.

### 2026-09-11 · Theme format is Omarchy's `colors.toml`, verbatim; renders go to a state dir; terminals retint by OSC

- **Decision.** A theme is `themes/<name>/colors.toml` with Omarchy's keys unchanged
  (`mode`, `accent`, `selection`, `muted`, `background`/`dark_`/`darker_`/`lighter_`,
  `foreground`/`dark_`/`light_`/`bright_`, the eight named colours and their `bright_*`),
  plus an optional `[launcher]` table pinning any of our twelve UI tokens. Derivation
  (mixes, luminance → mode, aliases) matches `omarchy-theme-color` so an Omarchy theme
  ports by copying one file. Everything else is rendered from templates by
  `packages/theme` (pure TS: tiny TOML subset parser, `{{ key }}` / `{{ key_rgb }}` /
  `{{ mix a b N% }}`); `@scuttlarr/tui`'s built-in tokens are **generated** from those
  files (`themes.generated.ts`, stale-checked by `pnpm verify:themes`), never hand-typed
  again. Renders live under `~/.local/state/scuttlarr/current/theme/`, staged and
  atomically swapped, with `theme.name` beside them; base configs shipped by setup
  import from that path (Ghostty `config-file`, tmux `source-file`, zsh sources the p10k
  colours). Running terminals retint through OSC 10/11/12/17/19/4 written into every
  tmux pane plus SIGWINCH, exactly Omarchy's `omarchy-theme-set-tmux`; new Ghostty
  windows read the config file. Ghostty's own reload is **not** on the default path.
- **Why.** Omarchy converged on this after two format rewrites (hand-written per-app
  files → templates, 2.x → 3.4) and its theme catalogue is the largest one that exists
  for this shape; matching the keys buys every one of them for free and keeps
  "hackable" honest (a theme is one text file). Generating the tui tokens closes the
  last hand-copy of colours in the repo (invariant 10's spirit). OSC over reload: Ghostty
  1.3.1 on macOS reloads config only from its own keybind or, new in 1.3, AppleScript
  (`perform action "reload_config"` — the sdef now exists, JOURNAL 2026-09-11), and
  AppleScript means an Automation consent prompt (invariant 1). OSC needs nothing and
  reaches every pane under tmux/herdr, which is where scuttlarr users live; a bare
  Ghostty window without tmux retints on its next open. The AppleScript reload can be
  offered as an opt-in later, the same way the loupe is.
- **Also.** `~/.config/scuttlarr/themes/<name>/` overlays a same-named built-in
  file-by-file (Omarchy's `cp -r` order), which is where Dracula Pro and other paid
  themes live — never in the repo (scuttlarr invariant 8 carries over).

### 2026-09-11 · launcharr and scuttlarr fold into one product, named scuttlarr; the launcher is a feature

- **Decision.** The two repos become one: this monorepo absorbs scuttlarr and is renamed
  **scuttlarr**. The runtime-vs-provisioning boundary between them is retired as a _repo_
  boundary and kept only as _package_ boundaries: `apps/desktop` (runtime — bar, launcher,
  panels, settings, live reloads, theme policy), `packages/theme` (new — the Omarchy model:
  `themes/<name>/colors.toml` + templates + a pure renderer + committed per-app renders;
  `@launcharr/tui` tokens derive from it), `packages/setup` (new — scuttlarr's zsh `lib/`,
  `defaults/`, tests, ported as-is: install, defaults, Brewfile, shell, Caps→Hyper, duti,
  migrations, remove, the manifest). Product shape: **install gets the bar and launcher;
  everything else is a toggle** — desktop (tiling, borders), theme (rendered beyond our own
  windows: Ghostty, tmux, prompt, macOS accent/appearance, wallpaper; policy for macOS
  Focus and light/dark by system or schedule), machine (de-shine defaults, shell,
  Caps→Hyper, default apps, Brewfile — asks once with a plan). Plan:
  `plans/active/2026-09-11-unify-into-scuttlarr.md`; rename first, port second, build third.
- **Why.** Every runtime feature that touched the machine — bar, tiling, borders, dark
  mode, and now theme switching — drifted to whichever side was resident, and the
  "scuttlarr contract" (2026-08-25) kept being renegotiated instead of built; progress on
  themes hit zero. scuttlarr was a CLI with no interface, so "scuttlarr owns themes" only
  ever meant "owns the files"; a switcher, Focus reactions, and time-of-day are runtime
  acts and need the resident process. Omarchy has no such split: one name, the shell is
  just another themed surface. The name follows the product: this is a desktop
  environment, and "launcharr" undersells it the moment the bar is what people see.
  Mitch, 2026-09-11: sunk cost in the launcharr name, tap, bundle id, and domain is
  irrelevant; it never gets cheaper than pre-1.0 with one user.
- **Retired by this.** ROADMAP "scuttlarr contract" (its items become plan steps: light
  mode → 3.7, typed `desktop` → 3.3, dark-mode delegation → 4.4); the PRD non-goals
  "theming beyond the built-in look" and the AGENTS.md line "anything distro-shaped".
  scuttlarr's DECISIONS 2026-08-25 (boundary) and 2026-08-28 (launcharr handshake) are
  superseded — no handshake is needed between two packages in one repo; whoever renders
  a file still marks it, but the marker is one product's.
- **New invariant (AGENTS.md).** A path outside our own config has exactly one owner,
  recorded in a manifest; adopt moves, never overwrites. This was scuttlarr's
  ARCHITECTURE rule; it now governs app-side writes too (`aerospace.toml`, borders, the
  Claude hook entries, theme renders). `TomlState`'s adopt-or-leave is the existing
  instance, not a special case.
- **Alternatives.** (a) Keep two repos, scuttlarr a thin installer depending on launcharr
  — rejected, it _is_ the boundary that stalled work. (b) Fold under the launcharr name —
  rejected on product grounds above. (c) Rename last — rejected: every migration,
  decision, and file written in between would carry the wrong name.

### 2026-09-10 · Updates: upgrades run in the panel; the terminal is the fallback

- **Decision.** `↵`/`a` in `updates ⏎` run the source's upgrade command inside the app
  (`updates::upgrade`: `/bin/sh -c`, the checks' environment, stdin closed, output tail on the
  report, `x` cancels). `t` keeps the terminal hand-off. npm is dropped as a source.
- **Why.** The terminal hand-off failed invisibly twice over (bare PATH, wrong tmux session)
  and even when it works the user has to go find the window. A run the panel can watch is
  the honest UI. stdin closed means anything needing a tty (a sudo'ing cask) fails fast with
  a visible exit line and the `t` hint rather than hanging a background process. Not a PTY:
  interactive prompts are the terminal's job, and the weight budget says no to a second
  terminal emulator.
- **Alternatives.** Fix only the hand-off (done too — bang mode needed it); a PTY in the
  panel (rejected, above).

_Superseded by 2026-10-31 "Updates upgrade in the app, per package or in bulk, through a queue"._

### 2026-09-10 · Bluetooth usage string in the bundle, for plugins — still zero granted permissions

- **Decision.** `apps/desktop/src-tauri/Info.plist` carries `NSBluetoothAlwaysUsageDescription`.
  launcharr's own code never opens CoreBluetooth; the string exists so a plugin's service
  (a Bun child of launcharr.app, which macOS holds responsible) can. First user: the
  `amaran` plugin in `~/.config/launcharr/plugins/`, a Swift GATT bridge + a TypeScript
  Bluetooth Mesh stack driving a studio light with no vendor app.
- **Why.** TCC attributes a child process to the responsible app and, when that app's
  Info.plist lacks the usage string, kills the child outright — no prompt, no `.unauthorized`
  state, only a DiagnosticReports entry (proven 2026-09-10, `ble-helper-*.ips`). Invariant 1
  holds: nothing prompts until a plugin actually opens the radio, and the prompt names it.
  Same shape as the loupe's Screen Recording opt-in.
- **Alternatives.** A Rust Bluetooth command (product opinion for one plugin in core —
  rejected, invariant 3); the plugin bundling its own `.app` for the helper (a second
  responsible process to sign, notarise, and explain — rejected).

### 2026-09-10 · Plugins declare permissions; launcharr asks first, blocks on denial, never dies silently

- **Decision.** `manifest.permissions` names the privacy classes a service touches
  (`bluetooth`, `camera`, `microphone`, `location`, `contacts`, `calendars`, `reminders`,
  `photos`, `local-network`). `src-tauri/Info.plist` ships a usage string for every one of
  them. `permissions.rs` (raw `msg_send!` in one place, one framework per class) reads the
  bundle's own plist and TCC, **requests** at service start whatever macOS has not decided,
  and the supervisor treats a denied class — or a bundle missing the string — like an unset
  required setting: the service does not run, the cell dims, Settings → Plugins shows
  "uses: Bluetooth · denied" with a button (`plugin_permission_fix`: ask, or open the
  Privacy pane). A service the OS kills by signal reports `service killed (SIGABRT) — see
DiagnosticReports` and waits the full backoff instead of thrashing. One new command.
- **Why.** The first hardware plugin was killed on start with nothing but a crash file to
  explain it (JOURNAL 2026-09-10). Plugins will want all kinds of permissions; the app
  must recover gracefully rather than fail per class (Mitch, 2026-09-10). A usage string
  can only live in the bundle at build time, so "recover" means: the bundle is never the
  reason, the ask happens at a predictable moment in launcharr's name, and a denial is a
  visible state with a fix — not a restart loop. Invariant 1 holds: strings prompt nothing
  until code uses the API, and only a plugin the user installed does.
- **Alternatives.** Prompt lazily on first use (rejected: the prompt lands mid-service
  with a helper half-started, and a denial looks like a crash); ship only the strings
  plugins currently need (rejected: every new class would need a release before a plugin
  could exist); a Rust command per device class (rejected, invariant 3 — the helper
  pattern keeps hardware out of core).

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-09-04 · Ghostty is the default terminal, reached through its multiplexer (herdr/tmux), never AppleScript

- **Decision.** `Terminal::Ghostty` (`"Ghostty"` on the wire) is a new bang-mode/agent-jump
  target and the new default (`config.rs`), ahead of `iTerm2`/`Terminal`.
  `effective_terminal` falls back Ghostty → iTerm2 → Terminal.app when Ghostty isn't
  installed. Ghostty is never addressed directly — it has no AppleScript dictionary and no
  working `+new-window` on macOS (JOURNAL 2026-09-04), so `terminal.rs` picks a route in
  this order: (1) herdr's socket, if its default-session server is running — create+focus
  a tab, then `pane.send_text` + Enter; (2) the most recently active tmux client's
  session — `tmux new-window -t <session> "<cmd>; exec $SHELL -l"`; (3) `open -na Ghostty`
  when no Ghostty process exists yet (the first launch is the one case `-na` is safe); (4)
  otherwise raise Ghostty and copy the command to the pasteboard, failing visibly — there
  is genuinely no way in. `plan_ghostty` is this decision as a pure, fully unit-tested
  function; the executor around it is thin I/O.
- **Why.** scuttlarr's stack declares Ghostty its only terminal (DECISIONS 2026-08-25); the
  contract item was still unimplemented and Mitch's own config still pointed at iTerm2.
  Losing AppleScript access is a net win for invariant 1: the Automation consent prompt now
  only fires if Ghostty falls back to iTerm2, not on Ghostty's own default path.
- **Mechanics.** `config.rs` (`Terminal::Ghostty`, new default), `terminal.rs`
  (`GhosttyProbe`, `plan_ghostty`, `HandOff`, the executor, `effective_terminal`,
  `raise_tty`), `herdr.rs` (`running`, `ghostty_handoff` — `tab.create` / `pane.current` /
  `pane.send_text` / `pane.send_keys` over the socket, shapes read from the bundled schema
  rather than guessed), `plugins.rs` (`upgrade_in_terminal` breadcrumb). TS: `config.ts`
  union, `SettingsApp.tsx` picker (Ghostty first), `App.tsx` default, `HelpPanel.stories`,
  `apps/www` copy + demo. Plan: `plans/active/ghostty-handoff.md`.

### 2026-09-04 · Zero-network retired: the network is allowed, telemetry is not

- **Decision.** Invariant 2 no longer says "no network requests". The desktop app may use
  the network wherever a feature needs it — fail-visible, cached, off the hot path. The
  carve-out ledger (favicon 2026-08-09, usage limits 2026-08-16, widgets/plugins
  2026-08-15/27) is closed; those entries stand as history. What remains banned is
  telemetry in any form: analytics, crash reporting, update pings, anything whose purpose
  is reporting on the user. Credential rules are unchanged (the user's own stores, consent
  where a provider's settings say so, never written by launcharr).
- **Why.** Mitch, 2026-09-04: "This is no longer a goal. Many upcoming features will touch
  the network." The invariant had already been amended three times; the first feature of
  the day (app-update checks across brew/mas/pnpm/npm/mise) would have been a fourth.
  A rule with four exceptions is not a rule.
- **Mechanics.** AGENTS invariant 2 rewritten in place (numbering kept — invariant 10 is
  cited everywhere). DEVIATIONS row removed. README, PRD, ROADMAP, PLUGINS/WIDGETS/SCRIPTS
  docs and the site docs page reworded. JOURNAL/DECISIONS/plans-done untouched (append-only).

### 2026-08-28 · Boundary amendment: scuttlarr ships desktop files; the managed toggle is the handshake

- **Decision.** Amends 2026-08-25 ("scuttlarr never writes `aerospace.toml`"). scuttlarr
  ships `aerospace.toml` + borders defaults as plain files — its fallback when launcharr
  is off or absent. When "Let launcharr manage AeroSpace" is on (the default under
  scuttlarr), launcharr writes both, themed from its tokens, marked `# generated by
launcharr`; scuttlarr's theme/update/doctor skip files carrying that prefix, and
  launcharr keeps adopt-or-leave for foreign files. **Whoever manages, writes; the other
  never touches the file.** AeroSpace and JankyBorders stay one unit in launcharr.
- **Why.** For a launcharr-only user, tiling + borders + bar are one control surface;
  for a scuttlarr user, the desktop opinion must be a readable, overridable file like
  every other. The existing `TomlState` machinery is exactly the seam — nothing to
  build here; the contract is now written down on both sides
  (scuttlarr `docs/ARCHITECTURE.md`, DECISIONS 2026-08-28).

_Superseded by 2026-09-11 "launcharr and scuttlarr fold into one product" — one owner, the app's `desktop.rs`._

### 2026-08-28 · The Claude hook adapter lives at a stable path launcharr installs — never a checkout

- **Decision.** `hooks/claude-status.py` is compiled into the app (`include_str!`) and
  installed to **`~/.config/launcharr/hooks/claude-status.py`**; `hooks.rs` registers it
  for all ten events in every Claude config dir's `settings.json` (`~/.claude`,
  `~/.claude-*`). Two commands join the surface: `hooks_status`, `hooks_install`
  (Settings → Agents → Local monitoring). At every launch with monitoring on, launcharr
  keeps the installed file current and **repairs** registrations it recognises as its own
  (any command ending `/hooks/claude-status.{py,sh}`) that point elsewhere — it never
  adds one unasked. `serde_json` gains `preserve_order` so the user's file keeps its
  key order; first edit takes a one-time `settings.json.bak-launcharr`.
- **Why.** Hooks were hand-pointed at the git checkout; moving the repo to
  `stackarr/launcharr` broke all sixteen entries at once, and the bar just went quiet.
  A runtime that reads agent state must own the adapter that produces it. The stable
  path is also the file a distro (scuttlarr) can provision or point at — files on disk
  are the provisioning boundary agreed the same day.
- **Boot repair, not boot register.** Rewriting our own stale paths is what would have
  prevented the breakage and touches nothing that isn't ours; adding registrations to
  someone's Claude settings is a consent the settings button gives. Plan:
  `plans/done/hooks-owned-by-launcharr.md`.

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-28 · Mirrored journals are a directory convention, pulled by a plugin

- **Decision.** The usage monitor also scans
  `~/.local/share/launcharr/mirrors/<host>/{codex,claude}/` — journals from other
  machines, merged into the Codex account and the default Claude account. What puts
  them there is not launcharr's business: the reference `mirror` plugin
  (`apps/desktop/plugins/mirror/`, tick mode, `rsync` over the user's own ssh every
  5 min, `*.jsonl` only, hidden cell while healthy) is one way; Syncthing or a cron is
  another. No `agents.mirrors` config knob.
- **Why.** Mitch's Codex use is mostly on the Mac Mini (beebee, running OpenClaw); the
  account limits were already account-wide, but the day/model histograms were local
  only. A convention keeps invariant 2 exactly where the widgets carve-out put it — the
  plugin's network, over the user's ssh, to the user's machine; launcharr reads files.
  One setting (`MIRROR_HOST`) instead of two places to configure the same fact.
- **Not decided.** Mirrors as their own accounts (they merge into the default one);
  pushing from the remote instead of pulling; Claude journals from a machine on a
  different subscription (they would land in the wrong account — label them, or don't
  mirror Claude from it).

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-27 · Plugin host API: four calls, blob-loaded modules, native providers for bundled plugins

- **Decision.** Plugin UI (`cell.tsx`/`panel.tsx`) reaches the app through a `host` of
  exactly four calls — `open(target)`, `copy(text)`, `send(message)` (a JSON line on the
  service's stdin), `openPanel(id?)` — each one an existing or new IPC command
  (`script_action`, `plugin_send`, `open_panel`). No `invoke` from plugin code. New
  commands (invariant 3, recorded): `plugins_list`, `plugin_state`, `plugin_module`,
  `plugin_send`, `plugin_install`, `plugin_remove`, `plugin_restart`; `usage_status`
  retired (the usage plugin's state rides the snapshot). **Loading:** Rust runs
  `bun build --external react/@launcharr/tui/lucide-react` into
  `~/.config/launcharr/.build/<id>/`; the webview registers its own module namespaces
  under `globalThis.__launcharrShared`, generates a per-module ESM shim (`export const
useState = m.useState…`) as a blob: URL, rewrites the plugin's shared specifiers to
  those URLs, and `import()`s the plugin as a blob: URL. `builtAt` is the cache key, so
  an edit hot-swaps. **Bundled plugins** (`packages/plugins/`: usage, calendar) are
  Vite-bundled and take state from a Rust provider named by `manifest.native` — usage.rs
  stays Rust; `native` is refused in user plugins. Layout slot `plugin:<id>`; the old
  `usage` module id migrates in place.
- **Why.** One React instance is non-negotiable (hooks break across two) and a
  Vite-bundled app has no bare `react` to hand out; a custom URI scheme + import map
  would work but adds a protocol handler, CSP work, and an import map that must exist
  before any module loads. Blob URLs need none of it — plain ESM, provable with unit
  tests on the two pure halves (shim generation, specifier rewriting). Keeping usage.rs
  in Rust rather than rewriting 1,400 lines of journal scanning, keychain, and fetch into
  a Bun service: the plugin _contract_ is proven on the UI side (the same `cell.tsx`
  props third parties get) and on the service side by the reference plugin; churning a
  feature Mitch just built for purity would be regression for nothing.
- **Deviation from the plan.** Slice D said "service.ts (moved out of usage.rs)". Not
  done — see above; recorded in the plan.

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-27 · Plugins are code: cells and panels as React on `@launcharr/tui`, service in Bun

- **Decision.** "Widgets are data, never code" (2026-08-19) is **superseded**. A plugin is
  a directory — `manifest.json` (+ `kinds`), optional `service.ts` (long-lived Bun process
  emitting JSON-line state events), optional `cell.tsx` / `panel.tsx` (React components
  importing only `@launcharr/tui` / `@launcharr/core`, receiving `{state, settings, host}`),
  `model.ts` for tested logic. No UI files = today's widget, unchanged; `tick` widgets are
  wrapped as services. Built with `bun build` on install, served over a `launcharr-plugin://`
  scheme, one shared React instance via import map. `host` is a tiny recorded IPC surface
  (`open`, `copy`, `send`, `openPanel`); no direct `invoke` from plugin code. **First-party
  panels become plugins** under `apps/desktop/plugins/` — usage first — so the API is
  dogfooded. Plan: `plans/active/plugins-react-cells-and-panels.md`.
- **Why.** The data-only card (title + dot-rows) is the ceiling every real panel hits —
  usage meters, a month grid, charts — so each becomes a hand-written first-party panel and
  a launcharr PR. Studying Omarchy Quattro: its plugins are UI files on a shared component
  library (`qs.Ui`) over a few OS primitives, and its first-party panels are plugins. We
  already run the equivalent stack (WKWebView + React + `@launcharr/tui`); only the rule was
  in the way, and Mitch called it overstated (2026-08-27). Invariant 10 _improves_: a plugin
  cell renders on launcharr.com from fixture state, which Omarchy's QML cannot.
- **Trade.** Plugins become code (Omarchy/Raycast/VS Code posture): a git URL installs
  something that runs. React/tui become a public API (semver + `schemaVersion`). Resident
  memory moves — measured before usage migrates (118 of 120 MB today).
- **Rejected.** A richer declarative layout JSON (a worse React with a schema we own
  forever); a second component system; per-cell iframes (cells must be cheap; revisit on a
  real need).

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-27 · Omarchy plugins on macOS: rejected (a Quickshell backend, not a proxy)

- **Question.** Could launcharr run Omarchy Quattro plugins unmodified — 0 → many plugins
  overnight — rather than build its own?
- **Finding.** A Quattro plugin is `manifest.json` + QML (`BarWidget.qml`, `Panel.qml`,
  `Service.qml`) on **Quickshell** (Qt 6.6+, Linux/Wayland only, needs `qt6wayland` private
  headers) plus Omarchy's `qs.Ui` (32 components) / `qs.Commons`. Across ten community
  plugins the imports are QtQuick + `Quickshell` + `Quickshell.Io` + `qs.*` in 8/10;
  Hyprland/Mpris/Wayland in the rest; first-party ones lean on Pipewire, UPower, Polkit,
  Pam. Running them means **writing a macOS backend for Quickshell** (Wine, not a shim):
  ship Qt (~50 MB, a QML engine idling at 60–120 MB against a 120 MB whole-app budget),
  reimplement `PanelWindow`/`Process`/`FileView`/`IpcHandler` on Cocoa in a separate helper
  process (Qt and Tauri both want `NSApplication`), vendor `qs.Ui`, and chase a three-week-
  old, weekly-shipping target forever. ~8/10 community bar widgets would load, then shell
  out to `hyprctl`/`nmcli`/`omarchy-*`. Catalogue today is ~100–150 repos, mostly Linux
  system widgets and plugin managers; the data-driven remainder is what a small plugin
  covers. It also ends invariant 10 (QML can't render on the site).
- **Kept.** The _shape_ — manifest with `kinds`, plugin owns its UI on the shell's component
  library, first-party panels are plugins, `Model.js` logic testable outside the shell,
  `plugin add <git-url>`. See the entry above. A launcharr plugin may import an Omarchy
  plugin's `Model.js` directly; the reverse (an Omarchy plugin hosting launcharr's JSON
  widget contract) is cheap if ever wanted.

### 2026-08-27 · Claude accounts are a directory convention; usage rides the bar push

- **Decision.** The usage monitor treats every Claude Code config dir as one account:
  `~/.claude` plus each `~/.claude-*` (how `CLAUDE_CONFIG_DIR` users split a second
  subscription). Identity comes from that dir's `.claude.json` → `oauthAccount`; credentials
  from `<dir>/.credentials.json`, else the keychain item Claude Code derives from the path
  (`Claude Code-credentials-<sha256(dir)[..8]>`, bare for the default dir). No account
  config — `agents.claudeAccounts` only renames or hides. One consent toggle (`claudeCreds`)
  covers all Claude accounts. The bar gets a `usage` cell fed by a `UsageBarState` fold on
  the 1 Hz `BarSnapshot` (no new poll, no new command); the panel moved into
  `@launcharr/tui` so the site renders the real one. One new IPC command, `open_panel(id)`:
  the bar's click-through summons the launcher straight into a panel tenant.
- **Why.** Discovery-by-convention keeps the zero-config promise and matches how the CLI
  actually stores state — inventing an account registry would drift from it. Deriving the
  keychain service name means the second account works the day it's logged in, with no
  launcharr-side setup. Riding the bar push keeps the refresh cadence single-owner (the 60 s
  report cache) and makes the cell the reason the cache stays warm while the panel is closed.
  `open_panel` is the first bar → panel path; `panel-shown` still resets the prompt first, so
  the tenant opens exactly as its trigger word would.
- **Alternatives.** Per-account cells (rejected: minimal is the theme — one meter, the
  tightest window, hover for the rest); a `security-framework` keychain read (rejected: the
  `/usr/bin/security` CLI is what makes macOS show its own consent prompt).

### 2026-08-26 · Liveness comes from the process; tmux only ever adds evidence

- **Decision.** `reap()` consults the pid before it acts on a missing pane. A pane found in the
  layout is still proof of life and still short-circuits (no `ps` sweep for a fleet whose panes
  all turn up); what changes is the reaping direction — a pane _absent_ from even a trusted
  layout no longer reaps a session whose pid is alive and whose `comm` still matches. Only a
  pid-less session, or one whose process is gone or recycled, can be reaped that way. Alongside
  it, `trusted_layout()` demotes a successful-but-empty `list-panes` read to untrusted and
  refuses to cache it.
- **Why.** A pane list is a second-hand report about someone else's process tree, and it fails
  in a way that reads as "the entire fleet died" (JOURNAL 2026-08-26: one empty read emptied
  the bar until the app was restarted). The process table is the thing actually being asked
  about. This also makes the failure _shaped right_: a launcharr that can't read tmux now loses
  pane grouping and jump targets — visible, annoying, honest — instead of silently deleting
  agents that are running.
- **What it costs.** A pane that genuinely closed while its agent process lives on keeps its
  cell (pane-less, so no group border and no jump). That is the trade the module's own comments
  already argue for: a ghost cell is an annoyance, a vanished live agent is a lie. And a fleet
  whose panes stop resolving now pays one cached `ps -Ao` sweep per 2 s — far under budget.
- **Alternatives.** Pid-first ordering outright: rejected because it flips the 2026-08-18 rule
  that a live pane outranks a missing process, and it spends a sweep on every tick in the
  all-tmux case. Trusting an empty layout after N consecutive empties: more machinery, same
  answer, and the honest reading of zero panes on a running server is "the read is broken".

_Superseded by 2026-10-28 "Agent states are read by shape; liveness outranks silence" (refines, does not reverse)._

### 2026-08-25 · scuttlarr is the distro; launcharr is the runtime — the contract, and what it costs us

- **Decision.** The "anything distro-shaped" non-goal gets a name: it's
  [scuttlarr](https://github.com/mitchmalone/scuttlarr), a sibling project. launcharr is the
  runtime (launcher, bar, panels, widgets, agent cells, AeroSpace/borders config generation);
  scuttlarr is provisioning and state (install, defaults, packages, theme source of truth,
  keyboard, default apps, shell, terminal, wallpaper, migrations). **The only interface is
  `~/.config/launcharr/config.json`** — scuttlarr renders a theme into `themes.<name>` +
  `theme`, and desktop opinions into `desktop`. scuttlarr never writes `aerospace.toml` or
  borders config; launcharr never writes outside its own config and generated files.
- **What it costs launcharr.** Four items, now on the roadmap: (1) **light mode stops being a
  non-goal** — scuttlarr ships Solarized Light as a first-class theme, and the token model
  already supports it; the non-goal was about not designing a second look, not about refusing
  a palette. (2) A **Ghostty** terminal hand-off target beside iTerm2/Terminal.app. (3) The
  `desktop` config block becomes a **typed, documented schema** — today it's
  `serde_json::Value`, which would make scuttlarr couple to internals. (4) The **dark mode**
  system command **delegates to `scuttlarr theme`** when the CLI is on PATH, else does the
  naive flip — so appearance and palette can't diverge.
- **Duplication that's fine.** Both can `brew install` AeroSpace/borders. scuttlarr installs
  first; `deps.rs` is detection-first, so launcharr just sees them present.
- **Trigger for "theming beyond the built-in look".** It was "a second user exists" — scuttlarr
  is that user. The theme tokens become a contract (documented in `packages/tui` `./themes`).

---

_Superseded by 2026-09-11 "launcharr and scuttlarr fold into one product"._

### 2026-08-20 · Widgets piggyback CLI credentials first, and say so: `requires` + `setup`

- **Decision.** The primary credential story returns to piggybacking the provider CLI's
  own login (`gh auth token`, the Vercel CLI store) — the CLI keeps it fresh, the user
  already has it. Two contract additions make it fail-visible instead of silently blank:
  manifest **`requires`** (`[{label, fix}]` — static prerequisites, fix copyable) and
  tick **`setup`** (`{message, fix}` — the widget can't run until the user acts: dim
  cell, message + copyable fix in the hover card and the settings row). `setup` replaces
  `hidden` for missing/stale credentials; `hidden` stays for "nothing to say". Pasted
  Keychain tokens remain as the override; in Settings, a widget's fields and prereq lines
  render **only while it needs attention** (or to manage a stored token) — a healthy row
  is just its name and "ok". The OAuth `auth` machinery ships dormant: github-actions
  offers the sign-in button only once a launcharr OAuth App client id is baked in (none
  is registered yet).
- **Why.** Mitch's target UX is add → click → approve → data with zero credential
  fetching; one-click OAuth is blocked on registering an app per provider (a browser
  step only Mitch can do), and the first cut leaked plumbing — client-id and repo-list
  fields, "far too much for a user", and permanent token inputs that read as a token
  form even when optional. CLI piggyback delivers zero-setup for the common case; its
  failure mode (Vercel CLI 58's short-lived tokens, JOURNAL 2026-08-19) is answered by
  `setup` — alerted with the fix — instead of 2026-08-16's silent `hidden`.

### 2026-08-19 · Widget settings: declared in the manifest, kept by launcharr, delivered as env; OAuth is the widget's (try-out)

- **Decision.** A widget manifest may declare `settings: [{key, label, hint?, secret?,
required?}]` and `auth: {label}`. launcharr renders the fields in Settings → Menubar →
  Custom widgets, stores **secrets in the macOS Keychain** (`security-framework`; service
  `launcharr`, account `widget/<id>/<KEY>`; never to a webview, never in config.json) and
  **plain values in `config.widgets[id]`**, and sets each declared key as an **env var**
  on every `tick`/`auth`. A widget with an unset `required` setting is not run — it shows
  "needs setup" (dim cell, keys named) instead of a red one. `auth` is the widget's own
  flow: launcharr runs `<widget> auth`, reads JSON lines (`{url,code}` → shown with an
  open button, `{message}`, `{settings:{KEY:v}}` → stored, secrets only), exit 0 = signed
  in → tick. Four new IPC commands: `widget_secret_set`, `widget_secret_keys`,
  `widget_auth`, `widget_auth_cancel` (invariant 3: recorded). Reference widgets:
  `vercel.ts` = stored token (`VERCEL_TOKEN`, CLI fallback), `github-actions.ts` = OAuth
  device flow against launcharr's own OAuth App (client id baked into the widget; one
  row: sign in _or_ paste a token — the first cut's client-id + repo-list fields were
  rejected on sight as "far too much for a user", Mitch 2026-08-19).
- **Why.** The "credentials the provider CLI already stores" rule (2026-08-16) broke on
  Vercel CLI 58's short-lived tokens (JOURNAL 2026-08-19), and it never matched how a
  user installs a widget — they expect to paste a token or sign in. Declaring needs in
  the manifest keeps widgets data-not-code; env delivery keeps the widget contract a
  child process; Keychain keeps secrets out of dotfiles. OAuth stays widget-owned so
  provider quirks and product opinion stay in TypeScript and launcharr is a store + env
  injector — invariant 2 holds (launcharr still makes no requests; the widget does,
  opt-in, as before). `security-framework` over `/usr/bin/security` because argv leaks
  the secret to `ps`. **Explicitly a try-out** (Mitch, 2026-08-19): built in a worktree
  to judge on use; not a commitment to the final shape.
- **Not decided.** Cross-widget shared secrets (namespaced per widget for now), a
  launcharr-hosted OAuth app, refresh tokens (the widget re-auths), non-secret auth results.

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-19 · Bar colours are theme tokens only; "fine" is fg, `warn` joins the theme

- **Decision.** Every colour on the strip resolves to a theme token — no more literal
  greens/blues/reds in `bar.css`. The theme grows one token, **`warn`** (each built-in
  seeds it from its `bang`), and the panel-kind var set now ships `--warn` and `--danger`
  (the bar is a panel-kind window; before this `--danger` only reached settings, and the
  bar's red was the CSS fallback). Mapping: **agents** working → `accent`, attention /
  blocked → `danger` (still breathing), done / idle / unknown → `fg`. **Widgets** `ok` →
  `fg`, `warn` → `warn`, `error` → `danger`, `muted` → `dim`, `accent` → `accent`.
  **Battery** charging / good → `fg`, low → `warn`, critical → `danger`. **Awake** off →
  `dim`, armed → `fg`. **Wifi** offline → `danger`, poor (1 bar, below −80 dBm) → `warn`,
  otherwise `fg` (`wifiTone` in format.ts). `apps/www` drops its two hand-added
  `--danger` overrides since the kit's `themeVars` carries it.
- **Why.** Mitch: the icons were "all over the place" — a green idle agent beside a blue
  done one beside a blue `ok` widget beside a green battery. Rule now: **if everything is
  `fg`, life is good**; colour is spent only on "busy" (accent) and "needs you" (warn /
  danger), and it retints with the theme like everything else. Custom themes that
  predate `warn` fall through to the built-in they overlay, so nothing blanks.
- **Trade.** A charging battery below 90 % is now visually the same as a healthy one
  (same tier glyph, both `fg`); the card still says charging. Revisit by showing the
  bolt glyph whenever on power if that reads as a loss.

### 2026-08-19 · Plugins are TypeScript, run under Bun — never Python

- **Decision.** Bundled scripts, reference widgets, and any example plugin launcharr ships
  are **TypeScript**. A `.ts`/`.js` file in `~/.config/launcharr/{scripts,widgets}/`
  needs no shebang and no `chmod`: `runtime.rs` runs it under **Bun** (PATH → Homebrew →
  `~/.bun`), falling back to Node (PATH → Homebrew → Volta/fnm/nvm, newest first; Node
  ≥ 22.6 strips types), located once per process because a Finder-launched app has a
  bare PATH. Neither found → the widget cell goes red with `needs bun — brew install
oven-sh/bun/bun`; a script is skipped with a log line. Any executable in any language
  still works — TS is the paved road, not a fence. The Python bundle (`ip.py`,
  `json-format.py`) is retired on sight (`*.py.retired`, mode 644, edits preserved) and
  replaced by `ip.ts`, `json-format.ts`; the four widgets were rewritten in TS with their
  pure `view()` halves under Vitest and shared types from `@launcharr/tui/bar/types`.
- **Why.** Mitch, on seeing `.py` reference widgets: "we've clearly tried to use
  TypeScript wherever possible… TypeScript is far more universal for the user." The
  reference set sets the culture; TS plugins share the repo's types and its gate. Runtime
  paths weighed: user-shebang (dies on Finder's bare PATH), bundling Bun (~60 MB, kills
  "lightweight"), build-to-executable (kills "edit it in place, it's live"); resolving
  the user's own Bun/Node in ~40 lines of Rust keeps both values. Bun first because it
  runs `.ts` natively and starts in ~10 ms — negligible tick latency.

### 2026-08-19 · Bar widgets are the scripts protocol pointed at the bar — data-driven, never code

- **Decision.** User-built bar cells ("widgets", the ROADMAP's Module API) are executables
  in `~/.config/launcharr/widgets/` answering `manifest` / `tick` with JSON — the same
  contract philosophy as `docs/SCRIPTS.md`, full text in `docs/WIDGETS.md`. A tick emits
  **data only** (lucide icon name, short label, a tone from a fixed set, a click action,
  a card of dot-rows); one generic `BarWidgetCell`/`BarWidgetCard` in `@launcharr/tui`
  renders every widget. No widget-supplied HTML/JS/React, ever. Rust (`widgets.rs`) runs
  ticks on their own threads with a hard timeout, keeps the last view per widget, and
  ships them in `BarSnapshot.widgets`; failures keep the last view and paint the cell
  `error` with the reason (fail-visible). Refresh: interval, `triggers/widget.<id>`,
  or any change to the dir (live add/edit/remove). Widgets join `bar.layout` as
  `widget:<id>`. Network + secrets are the widget's own business (2026-08-15 stands);
  a credentialed widget without its credential answers `{"hidden": true}` — no cell, no
  request (2026-08-16 stands, generalised). Cell/row clicks reuse `script_action`.
  **Three commands added** for Settings → Menubar → Custom widgets (same day, after
  Mitch asked where install/uninstall lived): `widget_install` (a picked file's bytes,
  or a URL — one user-initiated download, the favicon carve-out; the file must answer
  `manifest` or it is removed again), `widget_remove` (registry-known files inside the
  widgets dir only), `widget_tick` (= touching the trigger file). Settings reads the
  live widget set from `bar_snapshot` so the zone board can place them.
- **Why.** Data-driven keeps invariant 10 free (the site renders the same widget from a
  fixture), keeps third-party code out of the webview, and keeps every widget wearing
  the theme; the four retired Sketchybar modules (uptime, GitHub Actions, Vercel, TRMNL)
  all fit the shape exactly, so it was proven by porting them (`apps/desktop/widgets/`).
  Rejected: widget-owned rendering (a second UI copy per widget, invariant 10's exact
  failure mode) and a static manifest file (an executable that prints one is strictly
  more hackable and matches scripts). Icons come from lucide by name via
  `lucide-react/dynamic` — ~1,700 tiny chunks in the bundle, only the used ones load;
  custom SVG icons wait for a real need.

_Superseded by 2026-08-27 "Plugins are code" — a widget is now the single-file form of a plugin (WIDGETS.md)._

### 2026-08-19 · The strip is glyph-only: information lives in the hover, not the bar

- **Decision.** Bar cells carry a glyph and a colour, nothing else, unless a value is an
  alarm (battery < 10 % prints its number; wifi offline prints "Offline"). Today that
  retired three always-visible strings: the wifi SSID (the glyph is now a four-arc
  strength indicator from `CWWiFiClient rssiValue`, no permission), the awake
  elapsed/remaining timer, and the battery percentage (lucide tier + colour from the
  **adjusted charge** — the macOS charge limit read from
  `/Library/Preferences/com.apple.powerd.charging.plist` counts as full; blue while
  charging, green ≥ 50 %, amber below, red < 10 %). Every retired value moved into the
  cell's hover card, where the true numbers stay (real %, "limit 80 %", "−66 dBm · good").
- **Why.** "Minimal is the theme" (2026-08-17, workspace app icons rejected on sight) is
  the bar's standing rule, and each of these strings was requested away as clutter within
  hours of being looked at. Colour and glyph carry the state a glance needs; the number is
  a hover away.
- **How to apply.** New bar modules ship glyph-first; a string in the strip needs an alarm
  to justify it. Rich detail is card-side by default.

### 2026-08-19 · A keep-awake hold survives quit/relaunch — persisted at arm, resumed under rules

- **Decision.** `power.rs` mirrors the armed session to `~/.local/state/launcharr/awake.json`
  when it is armed and removes it on any release; `resume()` at launch re-arms it if it
  still makes sense: a deadline only while still ahead; a condition hold always (the TS
  evaluator releases it on its first tick if the condition already fails); `manual` only
  within 12 h of arming; never across a reboot (`kern.boottime` stamped). Rust peeks at the
  spec exactly once (`until.kind == "manual"`) — the spec's meaning stays TypeScript's. A
  resumed hold toasts and the panel says "since relaunch". No helper process: assertions
  stay per-process and crash-safe.
- **Why.** Every rebuild-and-`ditto` (and any quit) silently dropped the running timer.
  Persisting at quit would miss exactly the paths that lose it (kill, crash, reinstall over
  the running app). Proved the same day: an "until agents idle" hold armed 13:06 resumed
  13:11 across a relaunch.

_Superseded by 2026-10-01 "A keep-awake hold lasts until it ends — no age cap"._

### 2026-08-18 · herdr is a second agent _store_, not a second hook source; the monitor goes multiplexer-agnostic

- **Decision.** launcharr reads [herdr](https://herdr.dev) directly over its unix socket
  (`~/.config/herdr/herdr.sock`, newline-JSON) — `session.snapshot` on a 1 s cache, mapped
  into the same `AgentSession` the bar already renders, `agent.focus` to jump. herdr agents
  are **never persisted**: herdr owns them, so they're read live or not at all. The store's
  tmux-shaped fields became multiplexer-agnostic (`mux`, `muxTarget`, `muxGroup`, `muxIndex`,
  `muxLabel`; tmux session/window ↔ herdr workspace/tab), with `serde(alias)` so existing
  state files load. The adapter wire protocol is untouched.
- **Why.** herdr classifies agents itself — `working | blocked | done | idle | unknown`, our
  own vocabulary — so a hook-based integration would duplicate work herdr has already done,
  and only for the two agents that have hook systems. Reading herdr's snapshot covers
  everything it detects (cursor, opencode, grok, droid…) and makes liveness exact: in the
  snapshot means alive, absent means gone. No pane heuristics, no pid fingerprints.
- **Polling, not `events.subscribe`.** herdr's `pane.agent_status_changed` subscription
  requires a `pane_id`, so there's no session-wide status push; a subscriber would have to
  re-subscribe per pane as panes come and go. One `session.snapshot` per second — the same
  cache shape as `tmux_layout()` — buys the same freshness for a fraction of the machinery.
- **One pane, one cell.** Claude inside a herdr pane fires our hook _and_ is seen by herdr.
  The hook now detects `HERDR_PANE_ID` and calls herdr's `pane.report_metadata` with the
  user's prompt instead of emitting to launcharr — enriching the record herdr already owns
  (and herdr's own sidebar) rather than competing with it. `report_metadata` is
  presentation-only by design, so state stays herdr's and the two cannot disagree.
- **Ages.** herdr's snapshot carries no timestamps, only `state_change_seq`. launcharr
  remembers when each seq was first seen, so "3 m ago" means the same thing it does for
  hook-fed agents instead of resetting on every poll. First sighting counts as now — we
  can't know how long herdr has felt this way, and inventing an age would be a lie on the card.

### 2026-08-18 · Agent liveness is observed, not reported: pane + process reaping, `agent_forget` as the escape hatch

- **Decision.** The agent store stops trusting agents to announce their own death. `list()`
  now reaps: a session whose tmux pane is missing from a **successful** `list-panes` read is
  gone, and a pane-less session is checked against the agent **pid** its adapter reports —
  dead when the process is gone or when that pid now runs a different command. The pid's
  command is recorded at first sight and compared thereafter, never matched against a known
  agent name, so a new adapter (herdr, …) needs no reaper change. One new wire field
  (`pid`, optional, blank-inherits like `tmux`; `pidComm` is store-side only), one new
  command — **`agent_forget`**,
  bound to `⌫`/`x` in `agents ⏎`. The hook resolves the agent pid up the parent chain
  (`LAUNCHARR_AGENT_PID` overrides) and now ignores `SessionEnd reason=clear`.
- **Why.** Removal had exactly one path — a `SessionEnd` hook event — so any agent that died
  without getting to speak (closed window, killed pane, crash) haunted the bar for the full
  12 h prune window. Field case: a session quit 30 min earlier, pane-less, ungrouped,
  unjumpable, undismissable. launcharr already re-read the pane layout every tick and
  _noticed_ the pane was gone — it just nulled the location and kept the cell.
- **Direction of error.** Every rule errs towards keeping a session: a failed tmux read reaps
  nothing at all (tmux absent or cold start must never clear a live fleet), a live pane
  outranks a missing process, and a session with no pid rides the prune window as before. A
  ghost cell is an annoyance; a vanished live agent is a lie.
- **Amended same day.** The first cut kept anything it couldn't check, which left the very
  record that prompted this — no pane, no pid — sitting on the bar exactly as before, with
  hand-dismissal as the only cure. Corrected: a session with **nothing to interrogate** is
  judged on silence and held to 15 minutes, not the 12 h sweep. `pruneHours` is a bulk
  sweep, not a liveness test. A session that still claims a pane keeps the full window —
  a tmux read we couldn't make is ignorance, not death.
- **Alternatives.** `kill(pid, 0)` alone — cheaper, but a recycled pid pins a ghost forever.
  Shortening `pruneHours` for _all_ pane-less sessions — wrong about any agent that simply
  thinks for a long time; with a pid we can know instead of guess, so the short window is
  the last resort, not the first.

_Superseded by 2026-08-26 "Liveness comes from the process", then 2026-10-28 "Agent states are read by shape; liveness outranks silence"._

### 2026-08-17 · The launcharr loupe (2×, Screen Recording opt-in) fronts the color picker; the system sampler stays as fallback

- **Decision.** Same-day feedback: Apple's sampler zooms too hard to aim ("decrease
  intensity… try a zoom of 2") and exposes no magnification knob, so `colorpicker` now
  opens **our own loupe** (`loupe.rs` + `src/loupe/`): a transparent non-activating key
  panel over the mouse's screen; the webview draws a 264pt magnifier (default **8×**, 2–8 in
  Settings) from pixels Rust captures with `CGDisplayCreateImageForRect` — the loupe
  window's `sharingType = None` keeps it out of the frame (JOURNAL 2026-08-17 for the
  window-list attempt that skipped Notion), shows the centre pixel's hex, click picks / Esc cancels / losing key cancels.
  Two IPC commands: `loupe_capture(x, y, size)` (binary `Response`: `[w][h][RGBA…]`) and
  `loupe_done(hex?)`. It needs **Screen Recording**: not granted → `CGRequestScreenCapture
Access` once and Apple's `NSColorSampler` handles that pick, so nothing is lost by
  refusing. Invariant 1 reworded to "zero _required_ permissions" with this one opt-in.
  Zoom/diameter are constants in `src/loupe/main.tsx` (hackable), not config — yet.
- **Why.** The magnification is the whole complaint and only a loupe we draw can change it;
  drawing it in the webview keeps the opinion (zoom, ring, label) in TypeScript and Rust to
  byte-moving. The window is created once and hidden after (destroying nspanel-converted
  windows aborts, JOURNAL 2026-08-16), so idle memory only grows after the first pick.

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-17 · Unfocused JankyBorders ring: a solid mid tone (border→fg 57%), not translucent dim

- **Decision.** `inactiveBorderColor` in `@launcharr/core/desktop`: opaque, 57% of the
  way from the theme's `border` to its `fg` (#8083a0 for launcharr). `BorderColors`
  now carries `border` + `fg` instead of `dim`; `INACTIVE_ALPHA` is gone.
- **Why.** With `gaps` fixed to mean the visible gap, the _unfocused_ pair still read
  as ~10px: the ring straddles the frame and a translucent dim ring reads as air, so
  the eye adds it to the gap. Tried live via `borders inactive_color=…` (2026-08-17,
  no reload needed): dim@70/100% — no change; surface/border tones — vanish into a
  dark wallpaper; fg@35% — washed out; solid #9498b8 — visible; solid #7f83a0 — reads
  as edge, gap reads 8. Baked as a ratio so other themes get the same relationship.
  Hypothesis 3 (draw the ring inset so geometry ≡ appearance) stays the eventual fix,
  upstream in JankyBorders.

### 2026-08-17 · `gaps` is the gap you see: borders and the top bar are factored in

- **Decision.** `gapPlan` in `@launcharr/core/desktop` turns the one `gaps` knob into
  AeroSpace numbers: JankyBorders draws its border centred on the frame, so
  `inner = gaps + width`, `outer = gaps + ⌈width/2⌉` (borders off → raw). Top:
  AeroSpace lays out inside `visibleFrame`, which already excludes a _visible_ native
  menu bar and the notch band, so externals add launcharr's strip only when the native
  bar auto-hides (`_HIHideMenuBar`, read via `desktop_status.menuBarHidden` on every
  apply) — and just the overflow (30 − 24) if both show. Bar height comes from
  `BAR_STRIP_HEIGHT` in `@launcharr/tui/bar` (the renderer had 32, the bar is 30 —
  the stray 2px on top).
- **Why.** Mitch measured 4/6/8/7 with `gaps: 8` + 4px borders and asked for 8
  everywhere, borders or not, from whichever bar is present or from 0,0 with none.

### 2026-08-17 · Color picker = Apple's `NSColorSampler`; confirmations are an in-panel toast, never a notification

- **Decision.** `colorpicker` (a `launcharr:` index item, fuzzy-matchable) runs
  `NSColorSampler` — the system loupe — on the main thread; the pick lands as uppercase
  sRGB `#RRGGBB` on the pasteboard, Esc copies nothing. No new IPC command: it rides the
  existing `execute` arm (`colorpicker.rs`, block2 callback). Confirmation is a **toast**:
  a one-row "✓ Copied …" the panel shows for ~1.1 s and then hides itself. Two feeders:
  the frontend (`copy_text` gained an optional `keep_open` so the row can show first) and
  Rust `panel::flash(text)` (`toast` event + `show()` _without_ key, for actions that
  finish after the panel dismissed — the sampler).
- **Why.** The sampler needs zero permissions and zero pixels of our own (invariant 1 and
  the weight budget); a hand-rolled loupe would need Screen Recording. macOS notifications
  need a granted permission, so the toast primitive is the only confirmation channel that
  keeps invariant 1 — and it's reusable for every "copied" action. HEX only for now (the
  ticket's open questions: format + history stay open until real use asks).

### 2026-08-17 · `lorem` is a built-in (five volumes, semi-random); the bundled script retires

- **Decision.** `@launcharr/core/lorem`: rng-injectable generator (Title / 1 sentence /
  2 sentences / Paragraph / 2 paragraphs; the classic opening survives as a paragraph's
  first sentence, everything else is drawn from the vocabulary). Two steps: `lorem`
  shows one row, **Enter opens the volume menu** (Mitch's feedback the same day — the
  keyword confirms first), Enter again copies; generation happens at that Enter so every
  copy is a fresh draw, toast confirms. `lorem.py`
  leaves the bundle (`json-format.py`, `ip.py` remain the reference scripts).
- **Why.** The ticket wants a picker of volumes and non-repeating text; the built-in
  trigger wins precedence over scripts (like `clip`), so keeping the script would only
  shadow it. Site copy and docs examples that used `lorem` as _the_ script example now
  use a `uuid` example.

### 2026-08-17 · Agent mode surface lives in `@launcharr/tui` (`AskSurface`); markdown-lite in core

- **Decision.** The `?` conversation is turns (`AskTurn[]`); the **first question is
  pinned in the header** (`AskPinned`, spinner while busy), the transcript scrolls
  below (`AskSurface`), the follow-up prompt row sits at the bottom — moved there by
  flex `order`, so the `<input>` never re-mounts and keeps focus. Thinking state is a
  Claude-style breathing asterisk cycle + a shimmering rotating verb; streaming shows a
  pulsing block cursor. `parseMarkdownLite` moved from apps/desktop to
  `@launcharr/core/markdown`; the www demo imports the same components (invariant 10 —
  the demo's hand-rolled ask block is gone). Brand icons (GitHub, X) moved to
  `@launcharr/tui/icons` (own entry point: RSC-safe) for the same reason.
- **Why.** Notion "Agent Mode Feedback". Images in answers were **declined**: rendering
  remote images means the desktop app fetching over the network (invariant 2), and the
  caged CLI has no fetch tools anyway — needs an invariant discussion, not a ticket.

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-17 · Settings: Agents split into sub-tabs; Shortcuts tab removed; About fleshed out

- **Decision.** Settings → Agents = SubTabs (Agent mode / Local monitoring / Usage
  monitoring). The Shortcuts tab is gone — `config.shortcuts` and its hot-apply are
  untouched (hand-edit config.json; may return as a panel). About: byline, links to
  launcharr.com / docs / GitHub / releases / X, the zero-permissions line.
- **Why.** Notion tickets ×3 (Mitch, 2026-08-17): the Agents tab had grown three
  features deep; per-item global hotkeys aren't earning their tab yet.

### 2026-08-17 · Unmanaged aerospace.toml: `desktop_toml` (use my own / save a copy), file dialogs via osascript

- **Decision.** Settings → Desktop → "Let launcharr manage AeroSpace". Checked: knobs, no
  file talk. Unchecked: a Config-file row with **edit**, **use my own config…** (pick any
  toml; the canonical `~/.config/aerospace/aerospace.toml` becomes a symlink to it, anything
  there first is `.bak-launcharr`'d) and **save a copy to edit…** (launcharr's rendered
  config written where you choose behind an "exported — yours now" first line, then linked
  to). One new command, `desktop_toml(action)`, returning the chosen path or null on
  cancel. Pickers are `osascript 'choose file' / 'choose file name'` — no dialog plugin
  crate. Re-managing renames a fresh file over the symlink; a user's target is never
  written through. `open_path` gained the `aerospace-toml` target for **edit**.
- **Why.** Mitch (0.4 feedback): the managed/unmanaged switch should be one plain sentence,
  and unchecking should hand you real options rather than prose about a path. Symlinking
  is how dotfiles users already work; the copy-out is the honest way to "start from
  launcharr's and make it mine". Also this round: borders ride on tiling (tiling off →
  borders off, section hidden), Always-float hidden, settings 760px wide, HTML DnD fixed
  (JOURNAL 2026-08-17).

### 2026-08-17 · Screenshots panel: three commands; the first grid + scrolling panel

- **Decision.** `ss ⏎` / `screenshots ⏎` opens a newest-first thumbnail grid of the
  macOS screenshot folder (`defaults read com.apple.screencapture location`, else
  `~/Desktop`); Enter puts the **file** (file URL + image bytes) on the pasteboard and
  hides — ⌘V into Claude/Cursor/a browser is the whole feature. ⌘⏎ reveals, ⌘⇧⏎ opens.
  Three new commands: `list_screenshots` (full listing, TS pages/filters),
  `screenshot_thumb` (320px JPEG cached under `$APPDATA/thumbs`, asset-protocol
  served, decodes serialised), `screenshot_action` (copy | open; reveal reuses
  `reveal_item`). Plan: plans/done/screenshots-panel.md.
- **Why.** @the_mewc: the one Raycast feature a "better Spotlight" user keeps it for —
  "purely as a means to get visual feedback into <insert agent surface here>". A
  screenshot is found by recency, not by name (`Screenshot 2026-08-17 at 11.53.23.png`),
  so the 8-row narrow-by-typing list is the wrong shape: this is deliberately the
  first **grid** and the first **scrolling** surface (24 per page, ↓ past the bottom or
  scrolling to the sentinel loads more). Panels already left the 8-row list behind
  (`clip`, `wifi`); this is a new tenant, not a list exception. Grid nav is a pure
  `nav/grid.ts` in `packages/tui` (+ `useGridNav`, `ThumbGrid`/`ThumbCell`), so the
  site can import it under invariant 10.
- **Rejected.** OCR/text search, a date query language, a recordings tab, drag-out —
  Raycast's surface area, not the need. `NSFilenamesPboardType` (deprecated; file URL
  - image data covers Finder, browsers and terminals).

### 2026-08-17 · v0.4 desktop layer: AeroSpace as a Homebrew dependency, JankyBorders opt-in, never vendored; corner radius via hidden default; CornerFix rejected

- **Decision (delivery).** AeroSpace ships as a **cask dependency** (`depends_on cask:
"nikitabobko/tap/aerospace"`), not a vendored binary — this supersedes the "vendor a
  pinned release binary under launcharr's own directory" clause of 2026-08-15. Zip installs
  get the same via a one-click `brew install` from Settings (or the command shown when
  Homebrew is absent). launcharr downloads nothing itself: zero-network holds.
- **Decision (borders).** JankyBorders is **GPL-3.0** (verified); AeroSpace MIT; launcharr
  MIT. Distributing the `borders` binary inside `launcharr.app` is GPL distribution (grey
  at best); porting its code makes launcharr a derivative (GPL — dealbreaker). Installing
  via Homebrew and spawning it as a process triggers neither. So: borders is an **opt-in
  Homebrew install from Settings → Desktop**, supervised by launcharr, never vendored,
  never ported. Its config is CLI flags rendered from launcharr's theme, no `bordersrc`.
  No MIT alternative exists that is maintained (yabai's pre-v6 border code is the only
  fork candidate; not worth owning a SkyLight hack).
- **Decision (config ownership).** launcharr's `config.json` is the only surface;
  `aerospace.toml` is generated from a pure renderer in `packages/core` and reloaded live.
  Few knobs (modifier, gaps, workspace count, float rules, border width, corner radius).
  `desktop.tiling.managed = false` is the escape hatch **and** the adopt-or-stop
  migration answer for existing installs (adopt = backup + overwrite).
- **Decision (corner radius).** System window corner radius is a look-and-feel knob via
  the hidden AppKit global `defaults write -g NSConvolutionOverride1 -float N` (no SIP,
  no injection; verified 2026-08-17 on 27.0 — `0` reads as unset, min 1; per-app on
  relaunch; Finder/Quick Look exceptions). Undocumented → the UI says so and fails
  visibly. **CornerFix** (makalin, MIT) and macos-corner-fix (m4rkw) are dylib-injection /
  SIP-off tools — rejected outright; incompatible with zero-permissions and with asking
  users to weaken system security for cosmetics.
- **Decision (Mitch's machine).** Hand-installed AeroSpace/borders/aerospace-swipe come
  off before installing 0.4; only launcharr-managed versions from then on. Dotfiles keep
  the toml/bordersrc as historical templates but stop deploying them.
- **Decision (AeroSpace's menu bar item).** Goal: fewer menu bar items, so hide it by
  default. **Not possible from outside**: it's a SwiftUI `MenuBarExtra` without
  `isInserted`, so AppKit forces `NSStatusItem VisibleCC Item-0 = 1` back on every launch
  (tried 2026-08-17, both `Visible` and `VisibleCC` keys) and no config key exists. Instead
  the menu's _contents_ move into the launcher — **`aerospace ⏎` panel** (fuzzy `aero`,
  `tiling`, `workspace`): workspaces (Enter/digit focuses), pause/resume, reload config,
  open config, sponsor — so the icon is redundant and a menu-bar manager (Ice/Bartender)
  or launcharr's own bar covering the strip can hide it. Hiding it for real needs an
  upstream AeroSpace option (MIT — a small PR; not started).
- **New IPC** (thin, plain-function-backed): `desktop_status`, `desktop_apply`,
  `desktop_adopt`, `desktop_install`, `desktop_corner_radius`, plus `aerospace_workspaces`
  / `aerospace_action` (validated enum) for the panel. Plan:
  `plans/done/v0.4-desktop-aerospace-borders.md`.

### 2026-08-16 · awake B–D: sessions split Rust-mechanical / TS-opinionated; one readings command

- **Decision.** A keep-awake session's _semantics_ live in TypeScript: `@launcharr/core/awake`
  owns the spec type, grammar, every user-facing string, and the pure trigger reducer
  `(reading, prev) -> verdict`. Rust stores the spec **verbatim** (never interprets it) and
  enforces only the two mechanical rails — the absolute deadline and the battery floor — in a
  watchdog thread, so they fire with every webview asleep. One further IPC command joins the
  surface: `awake_readings(apps, display, net)` — a single sample (AC, battery, SSID, agent
  states, plus optionally running apps / external display / net bytes, each gathered only when
  the _caller_ asks). The caller decides the flags from the spec, keeping Rust opinion-free.
  `BarSnapshot` gains the cheap `awake` state.
- **Watcher placement.** The bar window evaluates triggers on each Rust-pushed snapshot while a
  conditional session is armed (zero cost idle); the launcher window runs a 10 s fallback
  interval only when the bar is off. Both may run — release is idempotent. Known degradation:
  with the bar off, the fallback rides WebKit timers, which throttle in hidden windows; the
  grace windows and Rust rails bound the damage.
- **Readings sources.** Load via libc `getloadavg`, displays via CGGetOnlineDisplayList /
  CGDisplayIsBuiltin, apps via NSWorkspace on the main thread (all in-process, permission-free);
  network via `netstat -ib` behind a 30 s cache, paid only while a busy session is armed. The
  busy trigger watches **processor and network** — disk I/O has no cheap permission-free
  cumulative counter, so the panel copy says exactly that (plan deviation, recorded there).

### 2026-08-16 · awake: in-process power assertions; three IPC commands; caffeinate slugs deleted

- **Decision.** Keep-awake (`awake ⏎`, plan `plans/active/awake.md`) holds
  `IOPMAssertionCreateWithName` assertions **in-process** in `power.rs` — never by spawning
  `caffeinate`. Three Tauri commands join the surface (tiny-IPC rule): `awake_arm` /
  `awake_release` (sync, two IOKit calls) and `awake_status` (async; spawns
  `pmset -g assertions` for the "also keeping this Mac awake" list — panel/card open only,
  never the bar tick). The `caffeinate` and `decaffeinate` system-command slugs are deleted.
- **Why.** In-process assertions carry launcharr's name in `pmset -g assertions`, are
  introspectable, and release on drop/quit/crash (per-process kernel state — the OS reaps
  them with us). The deleted `decaffeinate` ran `pkill -x caffeinate`, killing **every**
  caffeinate on the machine including ones held by build scripts and agent sessions — a
  footgun, not a feature. Arming always pairs `PreventUserIdleSystemSleep` with
  `PreventSystemSleep`: the latter is what survives lid-close on AC and costs nothing on
  battery (macOS ignores it there by policy).
- **Grammar continuity.** The deleted slugs' aliases (`caffeine`, `caffeinate`,
  `keep-awake`) must resolve to the `awake` grammar when slice B lands, so muscle memory
  still works. `sleep` stays what it is — the existing sleep-now system command.

### 2026-08-16 · Invariant 10 hardened: imported, never ported — and the bar moves to the kit

- **Decision.** Mitch's call: **the website may never hold a second copy of any launcharr
  UI.** Invariant 10's original wording allowed "ported from the app source with the source
  named in a comment" — that escape hatch is closed. Every pixel `apps/www` renders of the
  app is imported from a shared package; if a surface lives only in `apps/desktop`, it gets
  extracted into a package _first_, then imported. Copying is not a shortcut to be
  justified; it is the failure.
- **Why.** The comment-and-port compromise was tested within hours and lost: the ported bar
  shipped four wrong facts (entry below). The deeper reason is scale — every new surface
  doubles the copies, and each one drifts silently. A rule that permits copying with
  paperwork is a rule that gets worse as the app grows.
- **Consequence, done same day.** The bar's presentational layer moved into
  `packages/tui/src/bar/` — `bar.css` from `.bar` down, the strip/workspace/agent/battery
  components, the pure formatters, and the data types. `apps/desktop/src/bar/main.tsx` is
  now a container (Rust snapshots in, `invoke` out) and `apps/www` imports the same
  components. Plan: `plans/done/bar-extraction.md`.
- **What deliberately did NOT move.** Zone resolution (`normalizeBarZones`/`notchedZones`
  encode config semantics including legacy migration — they belong beside `Config`),
  `window.__notched`, every `invoke`, and the bar _window's_ own CSS resets: a web page
  importing `height: 100%; overflow: hidden` on `<body>` would break. `BarModule`/`BarZones`
  _types_ did move, so there is one definition.
- **Hover stayed split, on purpose.** The app polls the cursor from Rust because WebKit
  won't deliver hover to a never-active accessory window; a browser has real pointer events.
  The kit defines `BarHoverApi` and each consumer owns its feed. A hook with an injected
  feed would be abstraction nobody needs yet.
- **Lucide became a kit dependency** rather than icons-as-props, and the battery icon-tier
  logic moved with it — otherwise both consumers would re-derive which glyph a percentage
  gets, which is the duplication being deleted.
- **Also.** `./bar` joins `./themes` as an entry point, for the same reason: server
  components must reach pure modules without pulling the React barrel.

### 2026-08-16 · Invariant 10: the site demos the real thing, never a replica

- **Decision.** Anything in `apps/www` depicting the app is **imported** from the shipping
  code (`packages/tui`, `packages/core`), or **ported from the app source with that source
  named in a comment**. Inventing a component, or building one from a design mockup, is now
  an invariant violation. Only genuinely absent data stays fictional — a fake index, fake OS
  readings — and it's shaped like the real payload. Full text in `AGENTS.md`.
- **Why (the incident).** The www redesign built its bar strip, agent cells and hover card
  from the Claude Design export's hardcoded values instead of `bar/bar.css` and
  `bar/main.tsx`. Mitch caught three errors on sight: the front app and right-side cells
  rendered `--dim` when `.bar-cell` says **"fg, not dim — the dim tone read too dark against
  the strip"**; the `working` cell used the site's pink `--cta` instead of the theme accent,
  so it didn't retint with the theme picker; and the hover card dropped the glyph and
  relative age, used the wrong tmux line, and sat at the wrong offset. The state key was
  `blocked` — that's only the display label; the wire name is `attention`.
- **The sharp edge.** All three facts were decided _that same day_. A design export is a
  snapshot of a proposal, and this app moves faster than any mockup can track — so a mockup
  is input to page layout and copy only, never to app-depicting components.
- **Why it's an invariant, not a preference.** The demo's entire value is that it _is_ the
  app: the matcher, the panels and the keyboard nav are really running. A replica that
  drifts is worse than no demo, because it ships a confident lie about the product and the
  drift stays invisible until someone who knows the app looks at it. This generalises
  invariant 5 (the matcher is never forked or hand-copied) from the engine to every surface.
- **Consequence.** A port is a debt, not a resting state: when a ported surface gains a
  second consumer, extract it into a package. The bar chrome is the live case — it sits in
  `apps/desktop/src/bar/` with the website now a second consumer, so extracting it into
  `packages/tui` is queued for Mitch's call.
- **Also.** `packages/tui` gains a `./themes` entry point (themes are pure data; server
  components can't import the barrel, which re-exports hook-using components), with the
  reason recorded in the package's exports map so a tidy-up doesn't fold it back in.

### 2026-08-16 · Zone board v2: full-width, and retirement replaces show/hide

- **Decision (layout).** The Menubar tab's zone boards deliberately break the settings
  window's 160px-label/control grid — three drag columns need the whole content column
  (`.row-full`). One-tab exception, not a new pattern.
- **Decision (retirement).** The per-module checkbox is gone: ✕ on a widget row retires
  it to a "Retired" tray under the board; tray chips drag back into any zone (or drag a
  widget straight onto the tray). Persistence is the existing `enabled: false` flag left
  in place — no schema change, and the bar renderer already skips disabled modules, so
  the concurrently-edited bar code needed no touches (coordinated with the battery
  session; boundaries held: this change is SettingsApp.tsx + settings.css only).

### 2026-08-16 · Battery hover card: one lazy command, and power mode stays read-only

- **Decision.** The bar's battery cell gets a hover card (capacity, time left, cycles, draw,
  health, active power mode), fed by a new `bar_battery_detail` command that spawns
  `ioreg -rn AppleSmartBattery` + `pmset -g custom` **on hover only**, never on the 1 Hz
  snapshot. The power-profile row is **read-only** — clicking the cell opens System
  Settings → Battery (a validated `open_path` target, not a new command).
- **Why.** The snapshot is pushed to every bar every second; hanging an `ioreg` spawn off it
  would buy a cost nobody sees most of the time — hence the fifth bar command, weighed
  against invariant 3 and taken. Setting power mode needs `pmset` as root, i.e. an admin
  prompt on every switch: invariant 1 (zero granted permissions) says macOS keeps that
  switch and we only report its position.
- **Also.** `bar_set_dropdown` now takes the height the open card needs (cards measure
  themselves), and the `window.__barMouse` hover machinery moved from `AgentCluster` into a
  shared `src/bar/hover.ts` — two hovering cells can't share one global by accident.

### 2026-08-16 · apps/www adopts shadcn/ui, and the site consumes `@launcharr/tui`

- **Decision (shadcn).** `apps/www` gains the shadcn/ui foundation — `components.json`,
  `cn()`, `clsx` + `tailwind-merge` + CVA — and copies components in under
  `src/components/ui/`. Its tokens are **mapped onto the existing launcharr CSS vars**,
  never imported: shadcn's oklch palette would fork the design tokens that invariant 8
  makes single-source. Radix is admitted only where it buys real keyboard a11y (Tabs);
  Button/Badge/Table are CVA-and-markup only, and the agent hover card stays hand-rolled
  because a Radix tooltip fights the fake-menubar aesthetic it lives inside.
- **Why.** The redesign adds a comparison table, tabbed install, and a docs route — the
  ordinary UI vocabulary the site has so far hand-rolled. shadcn is copy-in, so the
  components become repo code we own rather than a dependency that owns us, which is what
  keeps this compatible with "every dependency is a liability."
- **Decision (tui).** The site takes `@launcharr/tui` as a workspace dependency and renders
  the demo's wifi/dns/usage panels from the real kit. `src/lib/demo-themes.ts` — a
  hand-copied theme fork — is deleted in favour of the kit's `BUILTIN_THEMES`.
- **Why.** The fork had already drifted: it carried the retired `#ff176c` accent after the
  app reverted to `#ff6b8c`. The kit is pure presentation with React as its only peer dep,
  so there was never a reason for the website to own a second copy. Same spirit as
  invariant 5 — the site demos the real thing or it isn't a demo.
- **Cost.** The website now breaks if `@launcharr/tui` changes shape. Accepted: that break
  is a typecheck failure in `pnpm verify`, which is exactly the signal a drifted hand-copy
  never gave us.

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-16 · Bar layout becomes explicit zones (left / center / right)

- **Decision.** The clock-anchored flat module list (same day, below) lasted hours:
  Mitch's verdict was that ordering alone can't express alignment. `bar.layout` is now
  `BarZones { left, center, right }` — every module lives in a zone, ordered within
  it, and the clock is an ordinary module. `bar.notchedLayout` is the same shape;
  notched displays render no center zone (camera housing), and when the field is
  absent the arrangement derives from `layout` with center folded into the head of
  right. Legacy `modules`/`notchedModules` migrate at load (split at the clock,
  exactly the old renderer's behavior) and stop being written.
- **UI.** Settings → Menubar is a zone board: one column per zone (three main, two
  notched), drag between and within columns, per-module show/hide. Missing modules
  normalize into their default zone; on notched boards center-homed modules fold
  into right so nothing becomes unreachable.

### 2026-08-16 · Notch profiles + arranger; bar disable hides, never destroys

- **Decision (notch).** Notch detection is automatic per display —
  `NSScreen.safeAreaInsets.top > 0` (notch.rs; safe objc2 API, no new crate, no
  permission). The bar gains an optional second arrangement `bar.notchedModules`
  (None → main `modules` applies everywhere); each bar window learns its profile via
  an initialization script (`window.__notched`). Under a notch the absolute center is
  the camera housing, so notched bars render the clock at the head of the right
  cluster instead of mid-strip.
- **Decision (arranger).** Settings → Menubar's up/down buttons are replaced by an
  HTML5 drag-to-reorder list with per-module show/hide, duplicated for the notched
  profile behind a "separate arrangement" checkbox (seeded from the main list).
  Module normalization now lives once in `lib/config.ts` (`normalizeBarModules`),
  shared by the bar renderer and settings.
- **Decision (crash fix).** `bar.enabled` off now _hides_ the bar panels;
  `window.destroy()` on the NSPanel subclass raised an ObjC exception that crossed
  tao's run-loop observer and aborted the process (crash report 2026-08-16 15:18,
  `__rust_foreign_exception`). Hidden panels idle — the push loop skips invisible
  windows — and re-enable shows them again. Cost: a toggled-off bar keeps its webview
  resident until restart; fresh installs with the bar off never create it.
- **Also.** The launcharr accent reverted to `#ff6b8c` (Mitch: `#FF176C` reads too
  red); the 2026-08-16 ground/fg/dim repaint stands. `tmux_layout` caches successes
  only, so a failed `list-panes` spawn at cold start no longer paints agent cells
  without their session borders for the first seconds.

### 2026-08-16 · Omarchy panel wave: audio + clipboard + help tenants, wifi scan, fuzzy keywords, 5-day ranking

- **Decision (IPC).** Five commands join the surface: `wifi_scan`, `audio_status`,
  `audio_set_volume`, `audio_set_muted`, `audio_set_default`; `wifi_connect` gains an
  optional password argument (validated like SSIDs — no leading dash, bounded length).
- **Decision (wifi scan without Location Services).** The P0 stance "scanning needs the
  Location opt-in" is reversed without spending a permission: `system_profiler
SPAirPortDataType -json` reports nearby SSIDs + security + signal with no TCC prompt.
  It takes ~7 s, so the command is async, one-shot per keypress, spinner in the panel.
  Joining an unknown secured network gets a masked password step (TextPrompt `secret`).
- **Decision (audio, no new crates).** Volumes ride `osascript` (`get/set volume`);
  device enumeration + default switching use the CoreAudio property API via ~5
  hand-declared FFI calls in `coreaudio.rs` (dedicated unsafe module, safety comment per
  block) rather than a binding crate. Permission-free on both paths. Volume applies to
  the default device — same behavior as the hardware volume keys.
- **Decision (clipboard panel).** `clipboard ⏎` opens a TwoPane tenant (search prompt,
  history left, full-text preview right) over the existing `clips` backend; `clip`
  inline rows stay. Text-only, like the store (PRD §5.6) — image capture is a separate
  weight decision, not taken here.
- **Decision (help panel).** `help ⏎` renders the command reference (modes, keys,
  panels, system commands, scripts — `ScriptInfo.description`'s first consumer,
  quicklinks). Panel metadata moved to `panels/registry.ts` (pure) so help and the
  keyword items read it without importing the app shell.
- **Decision (fuzzy keywords).** Panel trigger words become rankable `panel`-kind items
  (`usag` → Usage) through the same `rank()`; exact tokens still dispatch via the
  grammar, so invariant 4 stands.
- **Decision (ranking, Mitch).** The frecency signal becomes "launches in the past
  5 days" (1.0 in-window, 0.1 residual) and the multiplier cap moves 1.5 → 2.0 so a few
  days of launching VS Code beats Codex on `code`. This half-reopens the 2026-08-08
  acronym-vs-prefix worry (JOURNAL) — accepted deliberately: learned preference is now
  _supposed_ to override the default textual order; watched in daily use.
- **Also.** launcharr theme repainted (#1C1D2A / #FF176C / #B5B9D9 / #73747C, mirrored
  in www demo-themes); bar wifi + battery cells draw lucide-react icons (custom
  Lucide-style brand icons can join with the same `ICON_PROPS`).

### 2026-08-16 · `?` agent mode ported; `ask` joins the IPC surface; prefix keys become mode switches

- **Decision (IPC).** One command joins the surface: `ask(prompt, continue_conversation)`
  — spawns the user's own agent CLI (claude or codex per `agents.askProvider`) from a
  caged cwd and streams raw stdout lines to the frontend as `ask-chunk` events; parsing
  is TypeScript's job. Gated by `agents.askMode` (off by default), checked in the command
  itself as well as the UI. launcharr still makes zero network requests here — the
  user's CLI does, on their credentials (same family as the iTerm2 hand-off).
- **Decision (interaction).** Prefix keys (`!` `?` `:`) pressed on an empty prompt now
  switch mode and are consumed; Esc/Backspace return to search, mode keys hop directly.
  This adopts the spike-ask-ai branch's keystroke-switched model (initially skipped in
  the port, requested by Mitch the same day). Pasted prefixed text still parses through
  the grammar, so invariant 4's first-char dispatch remains the substrate.
- **Why.** The spike proved the streaming, caging (TCC inheritance — JOURNAL
  2026-08-10), and markdown surface in July; the panel-framework era made porting cheap.
  Codex support reuses the same spawner with `exec --json --sandbox read-only` +
  `resume --last` (verified against codex-cli 0.147); its cage is weaker than claude's
  (no per-tool disallow flag) — watched in daily use.

### 2026-08-16 · Limits credentials: consent capabilities, not source pickers

- **Decision.** The per-provider source _selects_ (same day, below) are replaced by
  boolean consent toggles — `agents.claudeCreds` / `agents.codexCreds`, "launcharr may
  read the CLI's stored credentials". Source selection and fallback order belong to the
  code: Claude tries the credentials file first (silent, expiry-checked) and the
  keychain second (macOS prompts; last so a denied prompt can't re-fire every scan);
  Codex tiers live fetch → last-good → this device's session snapshot. A `LAST_GOOD`
  cache serves stamped stale limits ("as of 14m ago — offline") through transient
  failures. A future own-sign-in capability can join as another boolean.
- **Why.** Discussed with Mitch 2026-08-16: users should grant capabilities and get the
  best available data, not pick implementation details (the file-vs-keychain choice
  already mispicked once — the file was 5 days stale). Own-OAuth was considered and
  deferred: it makes launcharr a token custodian for near-zero marginal reliability;
  the last-good cache buys most of the resilience for a fraction of the surface.

### 2026-08-16 · Account limits join the usage monitor: opt-in HTTPS, opt-in credentials (invariant 2 amended)

- **Decision.** The usage panel's primary question — "how soon am I limited?" — is
  answered by the providers' own endpoints (`api.anthropic.com/api/oauth/usage`,
  `chatgpt.com/backend-api/wham/usage`), because the windows are account-wide and
  server-computed; local journals can't see other devices (Mitch's openclaw boxes share
  the Codex account). Everything is opt-in in the new Settings → Agents tab: the usage
  monitor itself, then per-provider credential sources — Claude
  `off | credentialsFile (~/.claude/.credentials.json) | keychain (via /usr/bin/security,
macOS consent prompt)`, Codex `off | authFile (~/.codex/auth.json)`. **launcharr never
  refreshes or writes another app's tokens** — expired → a visible "run the CLI" note.
  Invariant 2 gains this as its second carve-out. Local monitoring also becomes opt-in
  (`agents.monitor`, prune window + show-idle options), and `bar.enabled` +
  `bar.modules` (ordered, clock as center anchor) are Settings-managed and hot-applied.
- **Why.** Mitch approved HTTPS for this use-case (2026-08-16); the alternative
  mechanisms CodexBar uses (browser-cookie decryption, PTY-scraping the claude TUI,
  token refresh with keychain rewrite races) are exactly what the invariants exist to
  keep out. Off-by-default keeps the fresh-install posture identical to before.

### 2026-08-16 · Usage monitor is local-only: journals, not APIs

- **Decision.** The `usage ⏎` token monitor (CodexBar-inspired) reads only the journals
  the agent CLIs already write — `~/.claude/projects/**/*.jsonl` (per-message usage,
  deduped by message id across session forks) and `~/.codex/sessions/**/*.jsonl`
  (`token_count` totals + the local `rate_limits` snapshot). One command joins the IPC
  surface: `usage_status`, returning a cached report and kicking a background rescan
  when stale (per-file cache keyed by len+mtime; measured 110ms cold / 12ms warm over
  ~98MB).
- **Why.** CodexBar gets richer data via OAuth APIs and browser-cookie decryption — both
  unthinkable under invariants 1–2. The journals carry everything the panel needs, and
  local-only means the panel works offline and adds zero attack surface. Providers are
  data-driven; more can join without new architecture.

_Superseded by 2026-08-16 "Account limits join the usage monitor: opt-in HTTPS" (same day; journals stay the default)._

### 2026-08-16 · Agent monitoring absorbed: launcharr owns the agent-status socket

- **Decision.** launcharr replaces `sketchybar-agent-status` (Go daemon + sketchybar
  widgets). A Rust listener owns a unix socket at
  `${XDG_STATE_HOME:-~/.local/state}/launcharr/agents.sock` speaking that project's
  newline-JSON event protocol unchanged (`{session, agent, state, title, detail, tmux}`;
  `ended` deletes, blank fields inherit). Claude Code hooks emit via an in-repo adapter
  (`apps/desktop/hooks/claude-status.sh`); the Go launchd daemon is booted out (revert
  path in plans/agent-monitoring.md). Sessions idle >12 h are pruned — the old daemon
  accumulated forever.
- **Decision (IPC).** Two commands join the surface: `agents_status` (panel list) and
  `agent_jump` (tmux switch-client/select-window + `open -a` the configured terminal).
  The bar itself needs no new command — agents ride the existing pushed snapshot.
- **Why.** The bar replaced every other sketchybar module already; agent status was the
  last holdout, and its socket→state→push shape is exactly the bar's architecture. Keeping
  the wire protocol means any future adapter (Codex etc., B4) is just another emitter.
  The socket is local IPC, not network — invariant 2 holds.

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-16 · Panel framework: trigger words open TUI panels; four wifi commands

- **Decision (framework).** Trigger words can now open full keyboard-driven TUI panels
  inside the launcher window (`wifi ⏎`): a `panelMode` state renders a tui-kit panel in
  place of the results list, the prompt collapses to a breadcrumb, Esc pops panel →
  prompt → dismiss. Panels are presentational components (workbench-storied, no tauri
  imports) plus a thin container owning invokes. JS timers are permitted in panel
  containers — panels exist only in the key window, which WebKit doesn't throttle
  (contrast: the bar, JOURNAL 2026-08-16).
- **Decision (IPC).** Four commands join the surface for the wifi panel: `wifi_status`,
  `wifi_known_networks`, `wifi_connect`, `wifi_set_power` — thin async wrappers over
  networksetup/ipconfig/route/scutil with tested parsers (wifi.rs). Permission-free by
  scope; network scanning (Location Services) deliberately excluded — trigger recorded
  in the plan.
- **Why.** Super+Space grows from launcher to control surface (P0/P1 on the ROADMAP);
  wifi first because it exercises list + live data + real actions + failure states.

### 2026-08-16 · First bar-module network carve-out: TRMNL device battery

- **Decision.** The TRMNL bar module polls `https://trmnl.com/api/devices` every 5
  minutes with the user's own API token — the first exercise of the per-module network
  renegotiation reserved in the 2026-08-15 entry. Scope is tight: the module is inert
  without a token (resolved via `TRMNL_API_KEY` or the age/secret decrypt helper the
  Sketchybar module used); no token → no cell, no request. Token present but API down →
  visible error state, never silent. Launcher core and every other bar module remain
  zero-network.
- **Why.** Parity with the retired Sketchybar setup; the module only exists because the
  user provisioned a credential for exactly this purpose — that provisioning is the
  consent. Vercel/GitHub/uptime modules (deliberately saved for later) will follow the
  same shape: credentialed, cadenced, fail-visible.

_Superseded by 2026-09-04 "Zero-network retired"; the TRMNL cell itself became a widget 2026-08-19._

### 2026-08-15 · v0.5 direction: launcharr grows a menubar replacement — own bar, wrapped Aerospace, TUI kit

- **Decision (scope).** The next major version (jumping to 0.5) adds a **menubar
  replacement** and a **nicely wrapped Aerospace integration** to launcharr. This is
  launcharr evolving, not a new product and explicitly **not a distro**: menubar
  replacement + app launcher + config, wearing an Omarchy-inspired TUI-styled look.
  Anything distro-shaped (managing terminals, editors, dotfiles at large) is a non-goal.
- **Decision (build vs wrap the bar).** We build our own bar; we do **not** wrap
  Sketchybar. Rationale from the pressure test: launcharr already owns the hard window
  layer (tauri-nspanel, status-level non-activating windows, M0 focus discipline); we'd
  bypass Sketchybar's layout engine anyway (React on a character grid is the product);
  its popups can't render our rich TUI panels; and our Rust core has to gather all module
  data either way — the wrapper reduces to serializing our own data into `--set` calls
  against a vendored GPL binary, plus a permanent visual seam between an AppKit bar and
  webview popups. **Gate:** a memory spike must show acceptable resident cost for an
  always-visible webview bar before the bar milestone proceeds past spike stage.
- **Decision (Aerospace).** Wrapped, never rebuilt — it is irreplaceable behavior, not
  replaceable rendering. Ship an opinionated generated config, vendor a pinned release
  binary under launcharr's own directory (not via the user's Homebrew), supervise the
  process, integrate via CLI + `exec-on-workspace-change`. Aerospace's Unix socket stays
  off-limits (unofficial/unstable). Users never see Aerospace config; launcharr's config
  is the only surface. Existing-install coexistence needs an adopt-or-stop migration in
  the installer (not in this slice).
- **Decision (modularity).** Install-time and settings-time choice of any combination of:
  app launcher, menubar replacement, Aerospace integration. Launcher-only launcharr keeps
  working exactly as today.
- **Decision (TUI kit).** A complete TUI-like component library (`packages/tui`,
  Omarchy-inspired: charcoal panels, thin light borders, monospace two-column menus,
  keyboard-first) becomes the shared UI substrate for the bar, its panels, menus, and
  future mini-apps. Own components in the webview; never wrap a real terminal for chrome.
- **Invariants.** Zero-network and zero-permissions **hold for the core and for this
  slice** (bar spike needs only IOKit battery, the clock, and the Aerospace CLI). They
  will be renegotiated per-module when a module demands it (wifi SSID → Location Services,
  calendar → EventKit), as visible opt-ins — recorded then, not now.

_Superseded by 2026-09-11 "launcharr and scuttlarr fold into one product" for the "not a distro" line; the bar, panels and wrapped desktop stand (shipped as v0.4)._

### 2026-08-12 · One shared Homebrew tap for all projects — homebrew-launcharr retired

- **Decision.** launcharr's cask moves into `mitchmalone/homebrew-tap` (beside beeptui's
  formula); `mitchmalone/homebrew-launcharr` is archived. Install command becomes
  `brew install mitchmalone/tap/launcharr`. One tap per person scales to N projects with
  one satellite repo and one push credential (`HOMEBREW_TAP_TOKEN`, shared value, stored
  per app repo); per-project taps were an accident of history. Historical docs/release
  notes keep the old command — they record what was true at the time.

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-11 · One monorepo per product (jig reconciliation) — supersedes the two-repo layout

- **Decision (topology).** The 2026-08-10 two-repo layout is dissolved: `launcharr-web` is
  absorbed as `apps/www` (snapshot import; history stays in the archived repo), the app
  lives at `apps/desktop`, and the shared engine is a workspace package `packages/core`.
  Per the jig standard: the sibling-repo arrangement duplicated tooling and forced
  hand-synced ports that a workspace package dissolves. The only external repo is the
  generated satellite tap. The umbrella dir and its CLAUDE.md are gone.
- **Decision (engine).** `@launcharr/core` (matcher, grammar, ranking, rows, emoji, math,
  url, types) is imported by both apps. The app's implementations are canonical — the web
  forks and the "port, don't fork" invariant are deleted. The website contains zero engine
  logic; its demo maps core rows to presentation only.
- **Decision (release split).** "The release IS a script" becomes "the release is the
  script + the tag workflow": local script keeps what physics demands (keychain signing,
  notarization, interactive smoke tests), pushes main, and `gh release create` mints the
  tag remotely — so the fan-out workflow (tap Cask bump, Notion version, mitchmalone.com
  deploy hook; each no-oping without its token) fires with the release already published.
  The release commit now carries `apps/www/src/lib/release.json`; CI fails the release if
  it disagrees with the tag rather than pushing corrections.
- **Absorbed from launcharr-web's DECISIONS.md** (dates preserved, file deleted with the
  repo): 2026-08-10 site consumes generated release.json (now invariant 9 in AGENTS.md);
  2026-08-09 CTA uses GitHub's button greens, not the design's accent green; 2026-08-09
  demo logic as tested pure modules (now subsumed by `packages/core`); 2026-08-09 static
  export, no server (now invariant 7); 2026-08-09 dark is the default theme; 2026-08-09
  Tailwind v4 utilities over inline styles.

### 2026-08-10 · Two-repo project layout + the release IS a script

- **Decision (layout).** The product is a parent dir (`~/Developer/mitch/launcharr`, not a
  repo) holding two sibling repos: `launcharr/` (this app — upstream for all release
  facts) and `launcharr-web/` (the site — consumes `src/lib/release.json`, generated,
  never hand-edited). Cross-repo rules live in the parent CLAUDE.md; one commit never
  spans repos.
- **Decision (determinism).** `scripts/release.sh` is the only way to release; if a step
  isn't in the script it isn't part of the release. Fail-fast preflight (clean trees both
  repos, notes-file-first, cert + notary profile present), all gates, bump, build
  (app + dmg targets), spctl-verified, checksummed, interactive gates for the two manual
  smoke tests (fresh-profile, upgrade-path), tag + GitHub Release, website data push
  (Vercel deploys), cask bump. Mitch's requirement: releasing must not be agent
  improvisation or memory — nothing forgettable.
- **Decision (install methods).** dmg (humans), zip (cask feed), Homebrew (advertised
  install + only update channel), build from source. No curl|sh installer — CLI idiom,
  second script to trust, brew already serves that crowd.

_Superseded by 2026-08-11 "One monorepo per product" (the layout half; the release-is-a-script half stands)._

### 2026-08-10 · Release channel: sign with the personal Developer ID now; Homebrew tap is the installer and the updater

- **Decision (signing).** Releases are signed + notarized with Mitch's existing paid
  personal Apple Developer enrollment, starting with v0.3.0. The business account can come
  whenever; for direct-distributed macOS apps there's no signing continuity requirement —
  switching identity later costs one re-prompt of the single Automation consent (launcharr
  holds zero other permissions) and nothing else. Old releases stay notarized forever.
  Waiting for the business account would block releases for a purely cosmetic gain (the
  name on the ticket).
- **Decision (distribution + updates).** Install channel is a personal Homebrew tap
  (`mitchmalone/homebrew-launcharr`) pointing at the GitHub Release zip; build-from-source
  is the alternative. The advertised path is brew (curl'd artifacts carry no quarantine
  attribute, so even pre-signing builds run clean). **No in-app updater, ever, in this
  design**: tauri-plugin-updater phones home on a schedule, which violates the zero-network
  invariant; `brew upgrade` is the update story, on-brand for the audience. Never instruct
  users to strip quarantine (`xattr`/`--no-quarantine`).
- **Changelog.** Human-written release notes in the GitHub Release body ("what this
  version is"), `git log` as appendix. No CHANGELOG.md file until someone asks.

_Superseded by 2026-09-16 "Reversal: scuttlarr updates itself" (the no-in-app-updater half; signing and the tap stand)._

### 2026-08-10 · Reversal: home stays ~/.config/launcharr (XDG)

- **Decision.** The home-move below is reversed same-day, pre-release: launcharr's home is
  `~/.config/launcharr` after all. `migrate_home` now points the other way, so a dir at
  `~/.launcharr` (only Mitch's machine ever had one) moves back automatically. Everything
  else from that entry — settings Hackables buttons, `open_path`, slimmed tray, themes —
  stands.
- **Why.** Mitch's call on reflection: less clutter for the user. XDG is where this
  audience's dotfile tooling already looks; top-level home dirs are for platform tools
  with toolchains/caches (cargo, oh-my-zsh), and our scripts are user config in spirit,
  which `~/.config/launcharr/scripts` expresses fine.

### 2026-08-10 · Home moves to ~/.launcharr; config/scripts access lives in settings; themes land

- **Decision (home).** launcharr's home is `~/.launcharr` (config.json + scripts/), migrated
  from `~/.config/launcharr` by a one-shot tested `fs::rename` at startup (no-op when already
  moved or fresh). Data caches stay in Application Support. Tray drops "Open config"/"Open
  scripts folder"; settings ▸ General ▸ Hackables gains "edit config.json" and "open scripts
  folder" buttons via one new validated-enum IPC command, `open_path` (config|scripts) —
  recorded here per the tiny-IPC invariant.
- **Decision (themes).** A theme is a flat map of the CSS tokens both windows already use
  (bg, surface, glass, border, fg, dim, accent, sigil, bang, selected, danger). Built-ins
  `launcharr` (brand blue/pink — now the panel's look too), `dracula`, `terminal`
  (matrix black/green) live in `src/lib/themes.ts`; `config.theme` selects; `config.themes`
  holds user themes as partial overrides (may also override a built-in by name). No new IPC:
  themes ride the existing config watcher and hot-apply everywhere. Unknown names fall back
  to `launcharr` so a hand-edit can't blank the UI.
- **Why.** Mitch wants config at `~/.launcharr` and settings as the single gateway (tray
  stays lean); themes were the natural next step after the brand-color pass, and doing them
  as config-resident JSON keeps the hackable value — your theme is a text edit, not a plugin.

_Superseded by 2026-08-10 "Reversal: home stays ~/.config/launcharr (XDG)"._

### 2026-08-10 · Settings goes native-structured: autosave, toolbar tabs, hidden titlebar, hotkey recorder

- **Decision.** The settings window keeps the terminal skin but adopts native macOS settings
  structure (Raycast as the reference): no Save button — every edit autosaves debounced
  (~400ms) and hot-applies via the existing watcher; toolbar-style tabs with Lucide icons
  (new dep `lucide-react`, tree-shaken); `TitleBarStyle::Overlay` + hidden title, tab strip
  is the drag region; hotkeys and custom shortcuts are recorded by keypress
  (`HotkeyRecorder` over pure `acceleratorFromEvent`), not typed as strings. Green is
  reserved for the sigil glyph; interactive accents are the blue.
- **Why.** The v0.2.0 form read as a web page: stacked labels, bordered cards, fixed footer
  with a green Save button, free-text accelerator fields. The web-page tells were structural
  (Save button, full-width inputs, top-labels), not the terminal identity — so we fixed the
  structure and kept the skin. Autosave was nearly free: the config watcher already
  hot-applied everything.
- **Mechanics.** Echo guard: our own `write_config` fires `config-changed`; the window skips
  events matching the last-written JSON so a stale round-trip can't clobber in-flight edits.
  Recorder derives tokens from `event.code` (layout-independent); global-hotkey's
  `parse_key` accepts friendly aliases ("S", "3", "Space", "Up") — verified against crate
  source, format unchanged from hand-written configs.

### 2026-08-09 · Network carve-out: user-initiated favicon fetch at quicklink-add time

- **Decision.** The add-quicklink flow fetches the site's favicon (apple-touch-icon and
  sized icons preferred; favicon.ico as explicit last resort, per Mitch). This is the only
  network launcharr core may touch: one-shot, user-initiated, at add time. No background
  fetches, no refresh jobs, no telemetry — the zero-network invariant otherwise stands.
- **Why.** Quicklinks without icons look broken next to apps; Mitch asked for detection with
  quality preference. A user pressing "Add quicklink" is consenting to exactly one fetch of
  exactly that site.
- **Mechanics.** ureq (4s/6s timeouts, 512KB HTML / 2MB icon caps), pure tested `<link rel>`
  scanner, cached as `link-<hash>.png` beside app icons. Browser choice stored per link
  (`open -a`).

_Superseded by 2026-09-04 "Zero-network retired" (carve-outs are no longer needed; the favicon fetch stays)._

### 2026-08-09 · launcharr gets a menubar icon (accessory policy stays)

- **Decision.** A single NSStatusItem with a template pirate-flag icon (⌘ cut-out) and a
  minimal menu: summon, open config, open scripts folder, reindex, quit. Requested by Mitch
  as the gateway for settings and future surface area. The original "menu-bar-less" PRD line
  is revised; accessory policy (no Dock icon) is unchanged.
- **Why.** Discoverability and a mouse-reachable escape hatch (if the hotkey ever breaks,
  the app is otherwise invisible). Guardrail: the tray must never grow features the prompt
  can't reach — the panel stays the product.
- **Mechanics.** Icon generated from `design/menubar-icon-source.png` by
  `cargo run --example make_tray_icon` (threshold → crop → 44×44 template PNG).

_History: written when launcharr (the app) and scuttlarr (the distro) were two repos; one product named scuttlarr since 2026-09-11, and `@launcharr/tui` is an alias for `@scuttlarr/tui`._

### 2026-08-08 · v1.1: scripts-first Sol parity; invariants hold; three features deferred

- **Decision.** Sol feature-matching lands as v1.1 by pulling the v2 script protocol forward:
  bundled, user-editable scripts (lorem, JSON-format, local IP) + built-ins only where scripts
  can't reach (inline math on the hot path, clipboard watcher, custom links/shortcuts from
  config). **Zero-network and zero-permissions stand** (Mitch, 2026-08-08): Google Translate,
  public IP, and Calendar (EventKit consent) are deferred, not built; clipboard is
  copy-on-Enter only — auto-paste would need Accessibility, which stays banned.
- **Why scripts-first.** Hackability is the differentiator; every feature built as a script is
  both a feature and living documentation of the plugin surface. Built-ins would Raycast-ify
  the codebase and make the v2 protocol a second-class retrofit.
- **Deferred triggers.** Translate/public-IP: if zero-network is ever relaxed, as opt-in
  config. Calendar: if the permission stance softens to "consent-gated, Accessibility still
  banned."

### 2026-08-08 · Repo conventions: pnpm + Lefthook (and a global AGENTS.md change)

- **Decision.** launcharr uses pnpm and Lefthook (pre-commit format/lint on staged files,
  commit-msg commitlint, pre-push tests incl. `cargo test`). This settled PRD open question
  §11.4 and updated the _global_ AGENTS.md at the same time — npm→pnpm and Husky→Lefthook are
  now the standard everywhere, matching emberstash in practice.
- **Why.** The global file said npm+Husky while real projects had moved to pnpm+lefthook; docs
  that disagree with practice are worse than either choice. pnpm's speed/strictness and
  Lefthook's single-binary, YAML-config model won on merits and on incumbency.

### 2026-08-08 · Docs system: adopt the emberstash structure wholesale

- **Decision.** `CLAUDE.md` (stable rules) + `docs/` (STATUS/ROADMAP/JOURNAL/DECISIONS/plans
  with `_TEMPLATE.md → active/ → done/`), docs shipping in the same commit as code. Plus the
  globally-required `AGENTS.md` (project deltas, incl. Rust standards) and `LEARNINGS.md`.
- **Why.** Proven on emberstash; session continuity for agent-driven development depends on it.
  JOURNAL/LEARNINGS overlap resolved by role: JOURNAL is the dated raw log, LEARNINGS the
  pruned per-topic reference — single source of truth per fact, promote don't duplicate.

### 2026-08-08 · Stack: Tauri 2 + tauri-nspanel + TS/React UI, matching in TypeScript

- **Decision.** Tauri 2 (Rust) shell with the community tauri-nspanel plugin for the
  non-activating floating panel; React/TS in the system WKWebView for all UI; fuzzy matching
  and frecency ranking in pure TypeScript in the frontend; Rust owns indexing, FSEvents, icon
  cache, launch, and the AppleScript hand-off; SQLite via rusqlite. (PRD §6.)
- **Why.** The panel/focus problem is the hard native part and tauri-nspanel exists precisely
  for it (Sol/SuperCmd as references). TS matching keeps the product-opinion layer hackable —
  the long-term differentiator — and the index is a few hundred items, so Rust-speed matching
  is premature. The architecture isolates the matcher so it _can_ move to Rust if the 16 ms
  keystroke budget fails (risk R2).
- **Alternatives.** Pure AppKit/Swift (fastest, least hackable, slowest to build); Electron
  (weight budget dead on arrival). Revisit only if M0's exit criterion fails.

### 2026-08-08 · System Settings panes: static curated table, not enumeration

- **Decision.** A versioned, hand-curated table of pane names → `x-apple.systempreferences:`
  deep-link IDs for the current macOS version. (PRD §5.1, risk R4.)
- **Why.** Programmatic enumeration of panes is unreliable and the IDs are undocumented. A
  broken pane link is low-severity; a curated table is greppable and fixable in one line.
