# scuttler widgets

> **A widget is the single-file form of a plugin.** A plugin (`docs/PLUGINS.md`) is a
> directory that may add its own `cell.tsx` / `panel.tsx`; a widget is one `.ts` file
> answering the same tick contract, rendered by the generic cell and card. Start here for
> a glyph and a card; move to `PLUGINS.md` when the card isn't enough. The field
> reference (`WidgetView`, `settings`, `requires`, `auth`) lives in PLUGINS.md and is not
> repeated here. **Direction:** `widgets.rs` folds into `plugins.rs` as the first-party
> panels move to plugins (Backlog: "Plugins slice G"); the file format stays, this doc
> then becomes a section of PLUGINS.md.

Widgets are the bar's scripts: drop a **TypeScript file** into
`~/.config/scuttler/widgets/` and it owns a cell in the menubar — a glyph, an optional
short label, a tone, a click, and a hover card of rows. No build, no shebang, no chmod,
no restart: `.ts` runs under **Bun** (or Node when Bun is absent — DECISIONS 2026-08-19).
Any other executable in any language works too. The reference widgets in
`apps/desktop/widgets/` (`uptime.ts`, `jobs.ts`, `trmnl.ts`,
`arr.ts`) are
yours to copy and edit; the shape is deliberately the same as `docs/SCRIPTS.md`.

```ts
// ~/.config/scuttler/widgets/hello.ts
import type { WidgetView } from '@scuttler/tui/bar/types'

// erased at run time

if (process.argv[2] === 'manifest') {
  console.log(
    JSON.stringify({ id: 'hello', name: 'Hello', interval: 60, icon: 'smile' }),
  )
} else {
  const view: WidgetView = {
    icon: 'smile',
    tone: 'ok',
    card: { title: 'Hello', rows: [] },
  }
  console.log(JSON.stringify(view))
}
```

**A widget's output is data, never code.** A widget prints JSON; scuttler renders it
with one generic cell and card, in the theme, on every display. Nothing a widget says
can put markup or script in the bar — which is also why the same widget renders
identically on www.scuttler.app's demo. The bar enforces it twice (DECISIONS
2026-11-30): its window refuses inline script, remote script and any network request,
and it can call no command that changes a setting. An `open` action, whose value is
often built from what a server sent, takes an `http(s)` URL or a file or folder and
nothing that runs: no app, no executable, no other URL scheme.

**The widget file itself is a program.** Each tick runs it under your account with
your files and your network, like any script you run. scuttler does not sandbox it.
Read what you install; a widget from a URL is a download you chose to execute.

## The contract

Any `.ts`/`.js` file (run under Bun/Node) or executable that answers two invocations:

### `<widget> manifest`

Print a JSON manifest to stdout and exit 0:

```json
{
  "id": "uptime",
  "name": "Uptime",
  "interval": 300,
  "zone": "right",
  "icon": "arrow-big-up",
  "timeout": 15
}
```

- `id` — `[a-z0-9-_]`, ≤ 32 chars. Names the layout slot (`widget:<id>`) and the trigger
  file. First registration wins on collision (alphabetical by filename).
- `name` — the card title until a tick sends one. Defaults to `id`.
- `interval` — seconds between ticks. Default 60, minimum 5.
- `zone` — `left` | `center` | `right`; where the cell first appears (default `right`).
  Move it in Settings → Bar afterwards like any module.
- `icon` — a [lucide](https://lucide.dev/icons) icon name (kebab-case), shown until the
  first tick. Default `puzzle`.
- `timeout` — seconds a tick may run before it is killed. Default 10, maximum 60.
- `settings` — what the widget needs from the user; see **Settings and sign-in** below.
- `requires` — `[{ "label": "GitHub CLI, signed in", "fix": "brew install gh && gh auth login" }]`:
  static prerequisites, shown under the widget in Settings with the fix copyable — the
  expectation is visible before anything fails.
- `auth` — `{ "label": "Sign in with GitHub" }`: the widget answers `auth` (below).

### `<widget> tick`

Called every `interval` seconds (and on demand, below). Print the cell + card and exit 0:

```json
{
  "icon": "arrow-big-down",
  "label": "2",
  "tone": "error",
  "click": { "type": "open", "value": "https://status.example.com/" },
  "card": {
    "title": "Uptime",
    "subtitle": "2 of 9 down",
    "rows": [
      {
        "dot": "ok",
        "text": "mitchmalone.com",
        "hint": "238 ms",
        "action": { "type": "open", "value": "https://mitchmalone.com" }
      },
      { "dot": "error", "text": "psyke.co", "hint": "down" }
    ],
    "hint": "click a site to open it"
  }
}
```

Every field is optional; `{}` is a valid blank cell. The fields — `icon`, `label`,
`tone`, `busy`, `click`, `card`, `setup`, `hidden` — are the `WidgetView` defined in
[PLUGINS.md](PLUGINS.md) ("`WidgetView` — the generic cell and card").

## Settings and sign-in

`settings`, `requires` and `auth` are defined in [PLUGINS.md](PLUGINS.md) ("Settings and
sign-in") and mean the same here: declared settings are collected in **Settings → Widgets** and arrive as environment variables on every `tick`; secrets go to the
Keychain; piggyback on the provider CLI's own login first and answer `setup` when it is
missing. `jobs.ts`'s Vercel service reads its token, else the Vercel CLI's store, and runs
`vercel whoami` when that login has expired so the CLI renews it.

Each widget's settings live on its own **configure** screen (Settings → Widgets →
configure).

### Services

A widget that watches several things of a kind declares `services` in its manifest:
the types the user can add, each with its own `settings` and `requires`.

```json
"services": [
  { "type": "dagu", "name": "Dagu", "icon": "workflow",
    "settings": [
      { "key": "DAGU_URL", "label": "URL", "required": true },
      { "key": "DAGU_TOKEN", "label": "API key", "secret": true, "required": true }
    ] }
]
```

The configure screen lists the user's services under an **add service** dropdown; the same
type can be added more than once. Instances are stored in `config.widgetServices[<id>]`,
secrets in the Keychain per service. Every tick gets `SCUTTLER_SERVICES`, a JSON array of
the complete ones (`[{ "id", "type", "label", "settings": { KEY: value } }]`); a service
missing a required value is left out, so the widget never sees it. Render one card
section per service. `jobs.ts` and `arr.ts` are the worked examples (DECISIONS
2026-11-27). Plugins declare `services` the same way and share the configure screen
([PLUGINS.md](PLUGINS.md#services), DECISIONS 2026-11-30).

## Refresh, failure, and the rules of the road

- **On demand:** the refresh button in the card's header, or
  `touch ~/.config/scuttler/triggers/widget.<id>`, ticks a widget now —
  wire it to a git hook, a cron, a keybinding, anything.
- **Live:** the dir is watched. Drop a widget in and its cell appears within a second;
  edit it and it re-ticks; delete it and the cell goes.
- **Fail-visible:** timeout, non-zero exit, or unparseable stdout keeps the last good view
  but turns the cell `error`; the card shows the reason (`exit 1: <stderr tail>` /
  `timed out after 15s` / `bad tick output`) and when it last worked. Nothing ever blanks
  silently. Debug by running `<widget> tick` by hand.
- **Off the hot path:** ticks run on their own thread and are stateless child processes —
  nothing resident between ticks, nothing on the 1 Hz push.
- **Network is the widget's business.** What your widget fetches, and with which
  credential, is yours (DECISIONS 2026-08-15). Credentials come
  from declared **settings** (above) or wherever you like (env, the CLI's own store,
  `secret`); scuttler stores only what a manifest declares, and never calls a provider.
- **Layout:** the widget appears in `bar.layout` as `widget:<id>`; toggle or move it in
  Settings → Bar. Removed widgets keep their slot in the layout, so a re-install lands
  where you left it.
- **Runtime:** Bun is found on PATH, Homebrew, `~/.bun` or mise; Node on PATH, Homebrew,
  Volta/fnm/nvm/mise. Anything else is found by asking your login shell for
  `command -v bun`, so a version manager scuttler has never heard of still works.
  The path is checked on every run and looked up again when it has gone, so upgrading
  or moving a runtime needs no relaunch. Neither → the cell reads
  `needs bun — brew install oven-sh/bun/bun`.
  Guard your entry point with `if (import.meta.main)` so the file also imports cleanly
  into a test (the reference widgets do; their `view()` halves are under Vitest).

## Installing, arranging, removing

- **Settings → Widgets** (its own page) lists what's installed with its health ("ok ·
  2m ago", "error · exit 1: …", "hidden"), and offers **install from URL** (one download,
  on click — the file must answer `manifest` or it's discarded with the reason), **add
  file…**, **tick** (run now), **remove** (deletes the file), and **open folder**.
- The **zone board** above it shows custom widgets beside the built-ins as soon as they
  exist — drag them between zones, ✕ retires one to the tray.
- Or skip the UI: `cp`/`ln -s`/`curl -o` into the folder, `rm` to remove — the dir is
  watched either way.

## Reference widgets

| Widget      | Source                           | Cadence | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----------- | -------------------------------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `uptime.ts` | Uptime Kuma status page          | 2 min   | Arrow up/down, down-count label, a row per monitor with its 24 h uptime and latest ping (opens the site when the page shares its URL), grouped as the page is. Set `UPTIME_KUMA_URL` to the status page's address; required.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `jobs.ts`   | GitHub, Dagu, Vercel APIs        | 1 min   | Services: GitHub Actions (the latest runs of active workflows among the first 100 workflows per repo, across the first 1,000 repos ordered by last push, excluding archived and hidden repos. Discovery runs every 15 minutes and retries incomplete scans on the next tick. All GitHub services share 24 request slots and use ETags to reuse unchanged results. Credentials come from `gh auth token` or a pasted token), Dagu (latest run per DAG from `/api/v1/dags` with an API key; suspended, never-run and hidden DAGs left out), Vercel (latest production deployment per project; the CLI's login, renewed by the CLI, or a pasted token). One section per service, failures first. The activity icon shows the failure count. Incomplete results turn it amber and a total outage turns it grey. Stale GitHub runs show the age of the last successful check when known and do not count toward current results. |
| `trmnl.ts`  | TRMNL `/api/devices`             | 5 min   | Key via `TRMNL_API_KEY` or `secret shared/trmnl/api_key`; hidden without one.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `arr.ts`    | Radarr, Sonarr, Prowlarr, Bazarr | 1 min   | Each app is a service: a URL and an API key (Keychain), each app optional; health issues, low disks, disabled indexers, then downloads, then a row per app. Optional `PIPELINE_STATUS_URL` for a post-processing status file. Dim with the fix when nothing is set or every key is rejected.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

Install one: `cp apps/desktop/widgets/uptime.ts ~/.config/scuttler/widgets/` (or
Settings → Widgets → add file) — then it's yours to edit in place.
