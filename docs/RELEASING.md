# Releasing scuttler

**The release is `scripts/release.sh` + `.github/workflows/release.yml`. If a step isn't in
one of those two, it isn't part of the release** — add it there first (decisions 2026-08-10,
2026-08-11). The split follows the jig standard: local steps survive only where physics
demands it (signing, notarization, smoke tests on a real Mac); everything after the GitHub
Release is CI fan-out.

## The flow

```sh
# 1. Write the notes FIRST — the script refuses to run without them:
cp docs/releases/_TEMPLATE.md docs/releases/v0.4.0.md
scripts/release.sh --log          # commit log since last tag, for the appendix
$EDITOR docs/releases/v0.4.0.md   # breaking / highlights / perf receipts / log

# 2. Rehearse:
scripts/release.sh 0.4.0 --dry-run

# 3. Release:
scripts/release.sh 0.4.0          # or --unsigned while the cert is pending
```

Use `--background` on both commands to leave the working Mac alone. This
requires signing and a published predecessor. The disk image uses a plain
Applications link without a Finder layout. The script uploads a draft and
dispatches `release-smoke.yml` on main. A hosted Mac tests the signed archive
and an upgrade over the last published zip using disposable profiles. After
the checks pass the script pushes the version commit and publishes the draft
at that commit. A failed test leaves the draft unpublished for inspection.

Before step 3, read the latest `audit` job in `verify.yml` on `main`. Advisories there are
warning annotations on a green run, never a failure (DECISIONS 2026-11-30), so a release
is the point where each one is fixed, or knowingly shipped with a line in the notes.

### The perf receipts (step 1, before the notes are done)

Taken on a release build installed in `/Applications` (`scripts/dev-install.sh --build`),
the primary Mac, one display. The preflight refuses notes that still hold `_ ms` / `_ MB`.

```sh
scripts/mem.sh --receipt          # idle memory: reference config, a minute after launch

scripts/timing.sh --record        # relaunch with SCUTTLER_TIMING=1, fresh log
# ~30 summons with a few seconds hidden between, at least 5 after a minute or more
# hidden (the cold row), a few queries typed, a few launches with Enter
scripts/timing.sh                 # n / p50 / p95 / max: summon (warm, cold), keystroke, enter
scripts/timing.sh --off           # relaunch without timing
```

The notes' table takes `p50 / p95` for summon (hotkey → first frame), keystroke
(→ results painted) and enter (→ panel hidden), plus the cold summon p95 in the
paragraph under it. Summon and enter cross the Rust/webview boundary on the wall clock
and read to 1 ms. Timing is off in every normal launch: the variable lives only in the
process `--record` started (DECISIONS 2026-11-30).

### Local half (`scripts/release.sh`) — every step fail-fast, nothing optional

1. **Preflight** — tools present; repo clean and on `main`; `gh` authed; repo public; tag
   free locally **and** on origin; notes file exists with real perf numbers, the receipt
   under 120 MB and both memory-check rows present (below); Developer ID +
   notary profile in the keychain (unless `--unsigned`); the terminal may control Finder
   (the dmg layout drives it over AppleScript; JOURNAL 2026-10-20).
2. **Gates** — `pnpm verify` (typecheck, lint, format, Vitest, `cargo test`, clippy
   `-D warnings`).
3. **Bump** — version into `apps/desktop/{package.json,src-tauri/tauri.conf.json,src-tauri/Cargo.toml}`
   (+ lockfile), verified consistent.
4. **Build** — `pnpm --filter @scuttler/desktop tauri build`, app + dmg targets, signed &
   notarized via the stored keychain profile when signing is on.
5. **Verify + package** — `spctl` must accept; `dist/vX.Y.Z/` gets `scuttler-X.Y.Z.zip` (cask feed),
   `scuttler-X.Y.Z.dmg` (human download), `SHA256SUMS`; writes `apps/www/src/lib/release.json` (generated, never
   hand-edited — it ships in the release commit).
6. **Smoke tests, scripted** (interactive `[y/N]` gates until 2026-11-01, DECISIONS) — the
   zip is unpacked and launched with an empty `HOME`: it must report its cold start under
   1 s, register the hotkey, write a config that owes the first-launch setup, and not
   panic. Then this build is installed over the running one (`dev-install.sh`): the new
   version must come up and report its plugins, nothing under `~/.config/scuttler` may
   change, the frecency db may not shrink. The running app is stopped for the first test
   (a second instance would fight it for the hotkey); a bar and tray icon show for a few
   seconds.
7. **Commit + push** — `chore: release vX.Y.Z`. **No local tag.**
8. **GitHub Release** — `gh release create` uploads artifacts + checksums + notes and mints
   the tag remotely, so the fan-out workflow fires with the release already published (no
   race).

### Memory checks (the notes' perf receipts, enforced by preflight)

Read before writing the notes; each is a row in the "Performance receipts" table, and a
failed check stops the release until it is fixed or the notes say why it ships anyway.

- **The receipt** — `scripts/mem.sh --receipt` on the release build under the reference
  config (bar on, agents monitor off, no plugin services, Desktop rung off, one display),
  a minute after launch. **Over 120 MB fails the release**; preflight refuses it.
- **Uptime growth** — `scripts/mem.sh --webkit` on an instance up at least a day: the
  app's "owned but unmapped" footprint (shared buffers the bar's WebContent no longer
  maps; 4 GB after 20 h on 2026-11-05, JOURNAL). Single-digit MB passes; anything more
  means the leak is back, and finding it is the release's work.
- **Helper share** — the daily footprint's helpers line (plugin services and Bun) against
  the app's own. When the helpers pass the app, lazy-loading plugin services and showing
  each service's Bun cost in Settings stop being optional and become the next release.

### CI half (`.github/workflows/release.yml`, on tag `v*`)

- **check** — notes exist without placeholders; `release.json` version matches the tag
  (fails the release rather than pushing corrections — branch-protection-safe); release
  assets all present.
- **homebrew** — writes `Casks/scuttler.rb` whole in the tap repo from the template
  `.github/cask/scuttler.rb` (version + zip sha filled in) — change the cask there, never
  in the tap. `Casks/launcharr.rb` stays at 0.6.0 as a deprecated alias: the job adds its
  `deprecate! … replacement_cask: "scuttler"` once and otherwise leaves it alone. Gated on
  `vars.HOMEBREW_TAP_REPO` + `secrets.HOMEBREW_TAP_TOKEN`.
- **notion** — sets `Version` on the Scuttler row. Gated on `vars.NOTION_RELEASE_PAGE` +
  `secrets.NOTION_API_KEY`.
- **deploy-mmcom** — POSTs the mitchmalone.com Vercel deploy hook. Gated on
  `secrets.MMCOM_DEPLOY_HOOK`.

Each fan-out job no-ops with a `::notice` when its variable/secret isn't configured —
honest skips, never silent failures. Actions are pinned by commit SHA and repo variables
reach scripts only through `env:` (DECISIONS 2026-11-30). The website needs no fan-out job: Vercel deploys
`apps/www` on the release commit's push to main.

Post-release (human): watch the fan-out run (`gh run watch`), update the backlog;
announcing anywhere is a deliberate, separate decision.

## Install methods (decision 2026-08-10)

| Method                    | Artifact                                                            | Audience                                                                    |
| ------------------------- | ------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| **Homebrew** (advertised) | tap `mitchmalone/homebrew-tap` (shared, all projects) → release zip | everyone; the cask is `auto_updates` — the app updates itself (`updates ⏎`) |
| dmg                       | GitHub Release                                                      | browser downloads, drag-to-Applications                                     |
| zip                       | GitHub Release                                                      | what the cask consumes; direct download                                     |
| source                    | git clone + `pnpm --filter @scuttler/desktop tauri build`           | the committed                                                               |

**In-app updates (DECISIONS 2026-09-16, hardened 2026-11-30):** the `updates` plugin's
`scuttler` source reads GitHub's `releases/latest` every 6 h and, on `↵`, installs the
release zip after checking its sha256 against `SHA256SUMS` and its signature against the
running app's team (`selfupdate.rs`). Downloads come from GitHub hosts only, the zip is
judged before it is expanded, and a Developer ID signature is required. It therefore depends on every release carrying **the zip, `SHA256SUMS`,
and a Developer ID signature** — `release.sh` produces all three; an `--unsigned` release is
never offered. Homebrew stays the advertised channel. **The cask must declare
`auto_updates true`** (Homebrew's flag for an app that manages its own version) so `brew
outdated` stops reporting a self-updated app as stale; add it when `Casks/scuttler.rb` is
created. Never instruct users to strip quarantine — the updater refuses a quarantined
download rather than clearing the flag.

**Dependencies (v0.4, DECISIONS 2026-08-17):** the cask declares
`depends_on cask: "nikitabobko/tap/aerospace"` — a structural line in
`Casks/scuttler.rb` that CI's version/sha `sed` leaves alone; edit it in the tap when the
dependency changes. JankyBorders is **not** a dependency (GPL-3, opt-in): the app installs
it via `brew install felixkratz/formulae/borders` from Settings → Desktop when asked. dmg/zip installs get the
same in-app install offer for AeroSpace. Nothing is ever vendored.

## One-time setup

- [x] **Developer ID cert** — in the keychain (`security find-identity -v -p codesigning`).
      Signed with Mitch's paid personal enrollment (decision 2026-08-10).
- [x] **Notary profile** — `xcrun notarytool store-credentials launcharr-notary` (the local
      keychain profile keeps its pre-rename name; `scripts/release.sh` `NOTARY_PROFILE`).
- [x] **Tap repo** — `mitchmalone/homebrew-tap` (shared across projects; `Casks/scuttler.rb`,
      `Casks/launcharr.rb` deprecated alias); CI owns updates (no local clone needed).
- [x] **LICENSE** — MIT.
- [x] **Fan-out config** — repo variables `HOMEBREW_TAP_REPO`, `NOTION_RELEASE_PAGE`;
      secrets `HOMEBREW_TAP_TOKEN` (fine-grained PAT, contents:write on the tap), `NOTION_API_KEY`,
      `MMCOM_DEPLOY_HOOK`. Unset ⇒ that job skips with a notice. All four ran green on v0.8.0.

## Versioning

Semver-ish while 0.x: minor per feature batch, patch for fixes. Breaking changes lead the
release notes even when the answer is "none".
