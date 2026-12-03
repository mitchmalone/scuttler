# AGENTS.md — scuttler

> _Scuttle the ship. Sail the wreck._ Always lowercase.

An opinionated macOS desktop for developers who live in the terminal: a menubar
replacement, a launcher that dresses up as a shell prompt, one theme rendered into
everything, keyboard-first — with tiling, de-shined defaults, and a fast shell a toggle
away (the Omarchy shape, without Linux). **Install gets the bar and launcher; everything
else is a rung you turn on**: Desktop, Theme, Machine (README). Full product truth lives
in `docs/PRD.md`. Two values govern every decision: **lightweight** (idle invisibly,
summon instantly) and **hackable** (extending it feels like scripting). When a feature and
the weight budget conflict, the feature loses.

History: launcharr (the launcher) and scuttlarr (the distro) were two repos until
2026-09-11 (DECISIONS); this repo is the fold, renamed twice — scuttlarr (2026-09-11),
then scuttler (2026-11-01, shipped as v0.8.5). Names and paths are scuttler's; the bundle id stays
`com.mitchmalone.scuttlarr` on purpose (DECISIONS 2026-11-01); `rename.rs` migrates old
homes across both hops.

## Standard

This project follows the [jig](https://github.com/mitchmalone/jig) standard, vendored **in this repo** at `docs/STANDARDS.md` (refreshed by re-stamp; `.jig.json` records the jig commit and composition: `www-next` + `desktop-tauri`, layers `ci` + `public`). That copy governs; do not consult or "upgrade to" the jig's current version mid-task. This file carries **deltas only** — identity, stack, invariants, and the Rust rules the standard doesn't cover (`docs/RUST.md` is the jig's flavor baseline; the section below is this repo's stricter delta). Divergences live in `DEVIATIONS.md`, never silently. Refreshing `docs/STANDARDS.md` from the jig is a deliberate reconciliation, done as its own change.

## Sessions

Working state lives outside the repo — see the standard ("Working State") for roles and discipline. Start every session with `/session-start` and end it with `/session-end`; both drive `scripts/session.mjs`, and `session.config.json` holds the pointers below.

- **Backlog:** Notion, The Backlog, `Project` = `Scuttler`. Live-run checklists for native behaviour live in the item's body.
- **Handoffs and learnings:** Vercel Board, team `ramenamok`, channel `scuttler`. Contributor-relevant learnings are also curated into `docs/LEARNINGS.md` (public repo).
- **Decisions:** `docs/DECISIONS.md`, in the commit that makes them.
- **This session's copy and plan:** `local/session/` (gitignored).
- **Kept in the repo, reviewed with code:** `docs/PRD.md` (product truth), `docs/RELEASING.md` + `docs/releases/`, `docs/reviews/`, and the reference docs (`PLUGINS`, `WIDGETS`, `THEMES`, `SCRIPTS`, `SETUP`).

## Repository shape

pnpm monorepo:

| Path             | What it is                                                                                                                                                                            |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `apps/desktop`   | The macOS app — Tauri 2 shell (Rust) + React panel UI (WKWebView)                                                                                                                     |
| `apps/www`       | www.scuttler.app — static-export Next.js marketing site (Vercel)                                                                                                                      |
| `packages/core`  | The shared engine: grammar, fuzzy matcher, ranking, rows — pure TypeScript                                                                                                            |
| `packages/tui`   | The UI kit both apps render: components, bar, theme tokens (generated from `packages/theme`)                                                                                          |
| `packages/theme` | Omarchy model: `themes/<name>/colors.toml`, templates, pure renderer, generated token files (stale-checked)                                                                           |
| `packages/setup` | The Machine rung's zsh CLI, shipped in the bundle: `doctor`, `defaults`, `shell`, `link`, `migrate`, `sudoers`, `remove`; manifest, snapshot, adopt-never-overwrite — `docs/SETUP.md` |

The only external repo is the generated satellite `mitchmalone/homebrew-tap` (shared tap; `Casks/scuttler.rb`, generated whole from `.github/cask/scuttler.rb`;
`scuttlarr.rb` at 0.8.0 and `launcharr.rb` at 0.6.0 stay as deprecated aliases), written by the release pipeline —
fix the generator, not the output.

**Rust owns the OS, TypeScript owns the experience.** Anything touching AppKit, the
filesystem, or process launch is a small, boring, well-named Rust command; everything with
product opinion (grammar, matching, ranking, rendering) is TypeScript. If a change puts
product opinion in Rust or AppKit calls in TypeScript, it's in the wrong layer. Keep the IPC
command surface tiny and typed; adding a Tauri command is an architectural decision — record
it in `docs/DECISIONS.md`.

## Stack

| Layer            | Choice                                                          | Notes                                                                                                                    |
| ---------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Shell            | **Tauri 2** (Rust)                                              | Window mgmt, global shortcut plugin, accessory app (LSUIElement)                                                         |
| Panel            | **tauri-nspanel** (community plugin)                            | Non-activating `NSPanel`, Spotlight-style floating window                                                                |
| UI               | **TypeScript + React** (WKWebView)                              | Vite; 8-row flat list, terminal-prompt visual identity                                                                   |
| Matching/ranking | **`packages/core`** (pure TypeScript)                           | The most unit-tested code in the repo                                                                                    |
| Indexing/launch  | **Rust commands**                                               | FS scan, FSEvents watch, icon cache, launch, terminal hand-off (Ghostty via herdr/tmux, AppleScript→iTerm2/Terminal.app) |
| Persistence      | **SQLite** (rusqlite)                                           | Frecency events + icon cache metadata; config is plain JSON                                                              |
| Site             | **Next.js** static export + Tailwind 4                          | Deploys to Vercel on push to main                                                                                        |
| Tooling          | pnpm · Vitest · ESLint · Prettier · Lefthook · cargo fmt/clippy | One gate: `pnpm verify`                                                                                                  |

## Invariants

1. **Zero required permissions.** The app runs with none (sole exception: the standard
   Automation consent prompt, and only if the effective terminal falls back to iTerm2 —
   Ghostty, the default, needs no consent for the hand-off). Nothing requiring
   Accessibility. Opt-ins that do prompt, each off by default and named as such in
   Settings: "Also reload Ghostty's config" (`appearance.ghostty`, Automation for
   Ghostty; the always-on terminal retint is OSC into the user's own ptys and asks
   nothing).
   One opt-in, off by default: Settings → General → "Use the scuttler loupe" makes
   `colorpicker` ask for **Screen Recording** once (2× magnifier, DECISIONS 2026-08-17);
   off — and until granted — it's Apple's `NSColorSampler`, which needs nothing. Nothing
   ever prompts unless that toggle is flipped.
   One more, off by default: Settings → Focus mode wallpaper asks "Would you like
   scuttler to manage your wallpaper based on your Focus mode?"; yes opens System
   Settings so the user grants **Full Disk Access**, because macOS keeps the Focus
   database behind it, and scuttler reads that folder and nothing else; off reads and
   watches nothing (DECISIONS 2026-11-23). Wallpapers themselves are set with
   `NSWorkspace`, which asks nothing.
   Root, once, by the user's own hand: one rule allowing exactly `pmset -a
disablesleep 0|1`, so `awake` can switch macOS sleep off while a hold is armed, and
   `upgrade|update`, plus `install|get|uninstall` of exactly one App Store id (nine
   or ten digits, no options, so never `uninstall --all`), on scuttler's root-owned
   copy of mas (`/usr/local/libexec/scuttler/mas`, never a user-writable path: sudo
   checks the path, not its owner), so the updates panel can upgrade App Store apps,
   and replace one a newer app has superseded (install the new id, confirm it, then
   uninstall the old), after the system approval sheet (Touch ID, Apple Watch or
   password, `localauth.rs`). A rule written before 2026-12-03 keeps upgrading; a
   superseded row asks for admin once more to widen it. The rule
   is written from a click through the system admin dialog, one Mac password typed into
   Apple's dialog (`authorization.rs`, `sudoers.rs`: a constant `/bin/bash -p` script under
   `env -i`, absolute paths, nothing user-owned runs as root), or by `scuttler sudoers
on` in a terminal; the text is identical either way. The app only runs `sudo -n` — it
   never asks; panel children find a `sudo -n` shim first on PATH for the same reason
   (DECISIONS 2026-10-01, 2026-11-06, 2026-11-07, 2026-11-08, 2026-12-03).
2. **Network is allowed; telemetry is not.** The desktop app may talk to the network
   wherever a feature needs it (retired the zero-network invariant, DECISIONS
   2026-09-04). Fetches are fail-visible, cached, and off the hot path. What stays
   banned: analytics, crash reporting, update pings, any request that exists to tell
   someone about the user rather than to serve them. Credentials the app uses are the
   user's own (the CLIs' stores, the Keychain), read with consent where a provider's
   settings say so, never written or refreshed by scuttler.
3. **A deliberate IPC surface.** Every Tauri command is thin, typed, and recorded in
   DECISIONS when added; the count is a liability to be justified, not a handful — a
   command that could be an event, a field on an existing snapshot, or a plugin
   `host.send` message should be that instead (85 registered, DECISIONS 2026-11-30).
   Each window is granted only the commands it calls (`src-tauri/permissions/`,
   `capabilities/`): a new command needs a grant, and one that changes consent,
   installs, removes or stores a secret is the settings window's alone.
4. **Prefix dispatch is general.** `!` is mode dispatch via first-char lookup, not a special
   case — scripts join the same grammar.
5. **The matcher stays pure.** Fuzzy matching/ranking are I/O-free functions in
   `packages/core`; both apps consume the same implementation — never fork or hand-copy it.
6. **Focus discipline is sacred.** Summon never steals focus irrecoverably; Esc restores it
   exactly. Proven in M0 before anything was built on top.
7. **The site is fully static.** `output: 'export'` in `apps/www` — no API routes, no
   middleware, no server runtime.
8. **Design tokens only** in `apps/www`: page colors are the CSS vars on `<html>`, every
   one derived from the picked app theme (`@scuttler/tui/themes`) by
   `src/lib/page-theme.ts` — never hand-typed — and shadcn/ui's semantic tokens are
   _mapped onto_ those vars in `globals.css`, never imported (DECISIONS 2026-08-16,
   2026-10-20). The site picker, the demo's dropdown and the hero field share one store,
   so the whole page wears one app theme. Exception: the demo renders a dark macOS
   desktop whatever the theme, like a screenshot, with its panel and bar chrome in the
   app's own tokens so it retints exactly as the app does. Page-level design
   source of truth is the Claude Design project "Launcharr landing page design"
   (`02b1ac80-4556-43d7-810b-b5938cc2573e`) — visual changes round-trip through it, but it
   never overrides invariant 10 for anything depicting the app.
9. **Release facts are generated, not authored.** `apps/www/src/lib/release.json` is written
   by `scripts/release.sh` — never hand-edit it. `site.ts` derives version, artifact URLs,
   and install methods from it; site copy is free, release data is not.
10. **The website never holds a second copy of scuttler UI.** Every pixel `apps/www`
    renders of the app — panels, rows, the bar, agent cells, cards, themes, keyboard
    behaviour — is **imported from a shared package** (`packages/tui`, `packages/core`).
    Not ported, not mirrored, not "kept in sync": imported. If a surface the site needs
    lives only in `apps/desktop`, the fix is to **extract it into a package first**, then
    import it — never to retype it with a comment pointing at the original. Copying is not
    a shortcut to be justified; it is the failure. Never invent a component, and never
    build one from a design mockup: a mockup is a proposal, the app is the fact, and
    mockups go stale within hours (proven 2026-08-16, DECISIONS). Only genuinely absent
    **data** is fictional — a fake index, fake OS readings — and it is shaped like the
    real payload. **The demo being the actual app is the site's whole novelty; a replica
    that drifts is worse than no demo at all**, because it ships a confident lie that
    stays invisible until someone who knows the app looks at it. This scales the wrong way
    with complexity: every new surface doubles the copies, and each one drifts silently.
    Generalises invariant 5 from the matcher to the entire UI.
11. **A path outside our own config has exactly one owner, recorded in a manifest; adopt
    moves, never overwrites.** Applies to everything the app or setup writes into the
    user's home — `aerospace.toml`, borders, the Claude hook entries, theme renders,
    macOS defaults — not just the machine rung. `TomlState`'s adopt-or-leave is the
    existing instance. `docs/SETUP.md` (DECISIONS 2026-09-11).
12. **Off means off.** A disabled plugin, rung or opt-in spawns no process, scans no
    directory, makes no request, registers no watcher and holds no state — not "runs but
    hides". `plugins.rs` never starts a disabled id, `setup::boot` returns before anything
    when the machine rung is off, `appearance` is inert until its key exists, and the
    self-update check makes no request when `updates.checkSelf` is off. Turning a thing on
    is consent to what it does; a toggle that merely hides is a lie about what the app is
    doing (DECISIONS 2026-09-16).
13. **No native alerts.** Never `NSAlert`, AppleScript `display dialog`/`display alert`,
    `window.alert`/`confirm`/`prompt`, or a system popover. A question is a row with a
    labelled Enter, a report is a panel line or a bar cell; both keep the prompt's focus
    discipline (invariant 6), a modal breaks it. Three OS sheets are the exceptions, each
    asked for by a click: the file picker (`desktop.rs`, `wallpaper.rs`), the LocalAuthentication
    approval sheet before a root upgrade runs (`localauth.rs`, DECISIONS 2026-11-06), and
    the admin-rights dialog that writes the sudoers rule once (`authorization.rs`,
    DECISIONS 2026-11-07).
14. **No emoji.** Never as a glyph in the app, the bar, plugins or the site — a glyph is
    a lucide icon (or a `packages/tui` icon) sized with `ICON_PROPS`, coloured by theme
    tokens. Never in docs, comments, commit messages or copy either. The only emoji
    scuttler shows are the user's own content: the emoji picker's results
    (DECISIONS 2026-10-01).

## Performance budgets (requirements, not aspirations)

| Metric                                     | Budget                    |
| ------------------------------------------ | ------------------------- |
| Hotkey → panel visible and accepting input | **< 100 ms** (target 50)  |
| Keystroke → updated results on screen      | **< 16 ms** (one frame)   |
| Enter → launch initiated + panel dismissed | **< 50 ms** scuttler-side |
| Idle memory (the receipt, panel hidden)    | **< 120 MB** ceiling      |
| Cold start → hotkey registered             | **< 1 s**                 |
| Full index rebuild (~300 apps)             | **< 500 ms**              |

A budget miss cuts or flags the offending feature. Changes touching summon, matching, or
launch paths must not regress these — measure before claiming; record numbers in the PR
and as a learning. Idle memory is **the receipt** (DECISIONS 2026-11-01): `scripts/mem.sh
--receipt` on a release build under the reference config (bar on, agents monitor off, no
plugin services, Desktop rung off, one display, a minute after launch). Release notes
carry it beside an unbudgeted daily-footprint line; nothing else is compared with 120. No
UI animation on the hot path (keystroke → results). The matcher and ranking are the
highest-value test targets in the repo — exhaustive Vitest coverage, property-style cases
welcome.

## Rust standards

Same spirit as the TypeScript rules: strict, minimal, boring.

- Stable Rust, pinned via `rust-toolchain.toml`. `cargo fmt` with default rustfmt settings.
- `cargo clippy --all-targets -- -D warnings` must pass (it's part of `pnpm verify`). No
  `#[allow]` without a one-line comment saying why.
- No `unwrap()`/`expect()` outside tests. The only exception is a truly infallible case, with
  a comment proving it (`// infallible: regex is a literal`).
- Errors: `thiserror` for typed errors inside modules; Tauri command boundaries map errors to
  a serializable error type for the frontend. Never stringly-typed errors across IPC.
- `unsafe` (and raw `objc2`/AppKit bindings) live in dedicated, small modules with a safety
  comment per block — never inline in command handlers.
- Tauri commands are thin: validate input, call a plain function, map the result. Logic lives
  in plain functions so it's testable without a Tauri runtime.
- Types crossing IPC derive `Serialize`/`Deserialize` and have a mirrored TypeScript type;
  keep the pair adjacent in naming (`AppItem` ↔ `AppItem`).
- TDD applies to Rust wherever the code is testable in-process (index parsing, frecency SQL,
  config parsing). Native AppKit behavior (panel focus, activation, AppleScript hand-off)
  is verified manually against a written checklist in the backlog item; quirks go to the
  Board as learnings.
- Every crate is a liability: prefer std, keep the tree shallow. `cargo audit` at release
  milestones.

## Commands

| Command                                     | What                                                                                   |
| ------------------------------------------- | -------------------------------------------------------------------------------------- |
| `pnpm dev`                                  | All apps in parallel (desktop panel needs `pnpm --filter @scuttler/desktop tauri dev`) |
| `pnpm --filter @scuttler/desktop tauri dev` | The app, for real (Tauri shell + panel)                                                |
| `pnpm --filter @scuttler/www dev`           | The site                                                                               |
| `pnpm verify`                               | The gate: typecheck + lint + format + test + site build + cargo test + clippy          |
| `scripts/dev-install.sh [--build]`          | Run a working-tree build: swap into `/Applications` and relaunch, quietly (no Finder)  |
| `scripts/release.sh X.Y.Z`                  | The only way to release (see `docs/RELEASING.md`)                                      |
| `scripts/mem.sh [--watch\|--receipt]`       | Resident memory of the app and its helpers; `--receipt` is the budget number           |
| `scripts/timing.sh [--record\|--off]`       | Summon, keystroke and Enter p50/p95 from an opt-in `SCUTTLER_TIMING=1` run             |

Local ports: the panel's Vite dev server binds **1420** (HMR 1421), fixed by Tauri (`devUrl`, `strictPort`); the site uses Next's default **3000**. Only one scuttler dev stack runs per machine (the app is a singleton), so no offset.

## Definition of done

- `pnpm verify` green (typecheck, lint, format:check, Vitest, cargo test, clippy `-D warnings`).
- New pure logic (matcher, ranking, grammar) has unit tests written first.
- Performance budgets not regressed. A change that adds something resident (a process, a
  window, a watcher, a cache) records `scripts/mem.sh --receipt` before and after in its
  PR; every other change is covered by the release receipt.
- A ranking complaint becomes a case in `packages/core/src/corpus.json` first; the scorer
  changes second, and every earlier case still holds.
- Decisions in `docs/DECISIONS.md` in the same commit; pushed, CI green; the backlog item
  `In Review` with its PR link (`/session-end` closes the session out).
