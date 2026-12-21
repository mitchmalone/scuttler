// scuttler widget: every place your jobs run, one cell (docs/WIDGETS.md).
//
// The services are the user's: added and configured in Settings → Widgets →
// Jobs, delivered on every tick as SCUTTLER_SERVICES (a JSON array of
// { id, type, label, settings }), complete ones only (DECISIONS 2026-11-27).
// Three types for now:
//
// - github: the latest run of active workflows (first 100 per repo) across
//   up to 1,000 repos, less the ones listed in Hide. Which repos have workflows is looked
//   up every 15 minutes; their runs are asked for on every tick with the
//   ETag of the last answer, so an unchanged repo costs no rate limit.
//   Credentials piggyback on the GitHub CLI (`gh auth token`) unless a token
//   is pasted.
// - dagu: the latest run of each DAG on a Dagu server (`/api/v1/dags`, an API
//   key as a bearer token). Suspended DAGs, DAGs that never ran and the ones
//   listed in Hide are left out.
// - vercel: the latest production deployment of each project. The Vercel
//   CLI's login unless a token is pasted; an expired CLI login is renewed by
//   the CLI itself (`vercel whoami`), never by this widget.
//
// The card has one section per service, every row in each, failing first,
// then running, then newest. One service failing to load is a grey row in
// its own section; the others still render. The cell is `activity`, red with
// the failing count across every service, amber while anything runs.
//
// Install: copy into ~/.config/scuttler/widgets/. Runs under Bun.
import type {
  WidgetRow,
  WidgetSection,
  WidgetTone,
  WidgetView,
} from '@scuttler/tui/bar/types'
import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join } from 'node:path'

/** Thrown when the fix is the user's (a rejected key): its section says so. */
export class SetupNeeded extends Error {
  fix: string
  constructor(message: string, fix: string) {
    super(message)
    this.fix = fix
  }
}

/** One service as Settings delivers it. */
export type Service = {
  id: string
  type: string
  label: string
  settings: Record<string, string>
}

/** One row before it's ranked: `tone` decides the order and the counts. */
export type Item = {
  text: string
  tone: WidgetTone
  /** ISO-8601 or epoch ms; the hint is its age. */
  at: string | number | null
  url: string | null
  /** Shown instead of the age (e.g. "running"). */
  hint?: string | null
  unavailable?: boolean
}

/** What one service read: its rows, or why it couldn't. */
export type Read = { service: Service; items: Item[]; error?: string }

const FETCH_TIMEOUT_MS = 12000
const UA = 'scuttler-widget'

// ---- the manifest -------------------------------------------------------

export function manifest() {
  return {
    id: 'jobs',
    name: 'Jobs',
    interval: 60,
    zone: 'right',
    icon: 'activity',
    timeout: 30,
    settings: [],
    services: [
      {
        type: 'github',
        name: 'GitHub Actions',
        icon: 'git-branch',
        settings: [
          {
            key: 'GITHUB_TOKEN',
            label: 'Token',
            hint: 'optional: used instead of the GitHub CLI login',
            secret: true,
          },
          {
            key: 'GITHUB_HIDE',
            label: 'Hide',
            hint: 'first 1,000 repos, 100 workflows each. Hide with repo, owner/repo or owner/*, comma separated',
          },
        ],
        requires: [
          {
            label: 'GitHub CLI, signed in (or a pasted token)',
            fix: 'brew install gh && gh auth login',
          },
        ],
      },
      {
        type: 'dagu',
        name: 'Dagu',
        icon: 'workflow',
        settings: [
          {
            key: 'DAGU_URL',
            label: 'URL',
            hint: 'the Dagu server, e.g. https://nas.example.ts.net:8443',
            required: true,
          },
          {
            key: 'DAGU_TOKEN',
            label: 'API key',
            hint: 'Dagu → API Keys: viewer role, REST API only',
            secret: true,
            required: true,
          },
          {
            key: 'DAGU_HIDE',
            label: 'Hide',
            hint: 'DAG names to leave out, comma separated',
          },
        ],
        requires: [],
      },
      {
        type: 'vercel',
        name: 'Vercel',
        icon: 'triangle',
        settings: [
          {
            key: 'VERCEL_TOKEN',
            label: 'Token',
            hint: 'optional: used instead of the Vercel CLI login',
            secret: true,
          },
          {
            key: 'VERCEL_TEAM_ID',
            label: 'Team',
            hint: "optional: a team id; the CLI's current team when empty",
          },
        ],
        requires: [
          {
            label: 'Vercel CLI, signed in (or a pasted token)',
            fix: 'vercel login',
          },
        ],
      },
    ],
    requires: [],
  }
}

// ---- shared -------------------------------------------------------------

/** '3m' / '2h' / '4d' since an ISO-8601 string or epoch ms, or null. */
export function age(
  at: string | number | null | undefined,
  now = Date.now(),
): string | null {
  if (at == null || at === '') return null
  const t = typeof at === 'number' ? at : Date.parse(at)
  if (Number.isNaN(t)) return null
  const s = Math.max(0, Math.floor((now - t) / 1000))
  if (s < 3600) return `${Math.floor(s / 60)}m`
  if (s < 86400) return `${Math.floor(s / 3600)}h`
  return `${Math.floor(s / 86400)}d`
}

/** `a, b c` → trimmed, deduped, empties dropped. */
export function parseList(raw: string | undefined): string[] {
  return [
    ...new Set(
      (raw ?? '')
        .split(/[,\s]+/)
        .map((s) => s.trim())
        .filter(Boolean),
    ),
  ]
}

/** SCUTTLER_SERVICES, defensively: anything malformed is dropped. */
export function parseServices(raw: string | undefined): Service[] {
  let data: unknown
  try {
    data = JSON.parse(raw ?? '[]')
  } catch {
    return []
  }
  if (!Array.isArray(data)) return []
  return data.flatMap((s): Service[] => {
    if (!s || typeof s !== 'object') return []
    const o = s as Record<string, unknown>
    if (typeof o.id !== 'string' || typeof o.type !== 'string') return []
    const settings: Record<string, string> = {}
    if (o.settings && typeof o.settings === 'object') {
      for (const [k, v] of Object.entries(o.settings)) {
        if (typeof v === 'string') settings[k] = v
      }
    }
    return [
      {
        id: o.id,
        type: o.type,
        label: typeof o.label === 'string' && o.label ? o.label : o.type,
        settings,
      },
    ]
  })
}

async function getJson<T>(
  url: string,
  headers: Record<string, string>,
  onAuth: (status: number) => Error,
): Promise<T> {
  const res = await fetch(url, {
    headers: { 'User-Agent': UA, ...headers },
    signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
  })
  if (res.status === 401 || res.status === 403) throw onAuth(res.status)
  if (!res.ok) throw new Error(`${new URL(url).host} answered ${res.status}`)
  return (await res.json()) as T
}

// ---- the view -----------------------------------------------------------

const RANK: Partial<Record<WidgetTone, number>> = { error: 0, warn: 1 }
const rank = (i: Item) => RANK[i.tone] ?? 2
const stamp = (i: Item) =>
  i.at == null ? 0 : typeof i.at === 'number' ? i.at : Date.parse(i.at) || 0

/** Failing first, then running, then the rest; newest first within each. */
export function ranked(items: Item[]): Item[] {
  return [...items].sort((a, b) => rank(a) - rank(b) || stamp(b) - stamp(a))
}

/** The view for every service's read — pure, so it's testable. */
export function view(reads: Read[], now = Date.now()): WidgetView {
  if (!reads.length) {
    return {
      icon: 'activity',
      label: null,
      tone: 'muted',
      click: { type: 'settings', value: 'widgets' },
      card: {
        title: 'Jobs',
        subtitle: 'no services',
        rows: [
          {
            dot: 'muted',
            text: 'add a service in Settings → Widgets → Jobs',
            action: { type: 'settings', value: 'widgets' },
          },
        ],
      },
    }
  }
  let failing = 0
  let running = 0
  let ok = 0
  let unavailable = 0
  const sections: WidgetSection[] = reads.map(({ service, items, error }) => {
    const rows: WidgetRow[] = ranked(items).map((i) => ({
      dot: i.tone,
      text: i.text,
      hint: i.hint ?? age(i.at, now),
      action: i.url ? { type: 'open', value: i.url } : null,
    }))
    const bad = items.filter((i) => i.tone === 'error').length
    failing += bad
    running += items.filter((i) => i.tone === 'warn').length
    ok += items.filter((i) => i.tone === 'ok').length
    if (error || items.some((i) => i.unavailable)) unavailable++
    if (error) rows.unshift({ dot: 'muted', text: error })
    if (!rows.length) rows.push({ dot: 'muted', text: 'nothing has run yet' })
    return {
      title: bad ? `${service.label} · ${bad} failing` : service.label,
      rows,
    }
  })
  const counts = [
    failing ? `${failing} failing` : null,
    running ? `${running} running` : null,
    unavailable ? `${unavailable} unavailable` : null,
    ok ? `${ok} ok` : null,
  ].filter(Boolean)
  return {
    icon: 'activity',
    label: failing ? String(failing) : null,
    tone: failing
      ? 'error'
      : running || (unavailable && (ok || unavailable < reads.length))
        ? 'warn'
        : unavailable
          ? 'muted'
          : 'ok',
    click: { type: 'settings', value: 'widgets' },
    card: {
      title: 'Jobs',
      subtitle: counts.length ? counts.join(' · ') : 'nothing has run yet',
      sections,
      hint: 'click a row to open it',
    },
  }
}

// ---- github -------------------------------------------------------------

const GH_API = 'https://api.github.com'
const GH_RUNS_PER_REPO = 100
/** How often the repos and their workflow lists are looked up again. */
const GH_DISCOVER_MS = 15 * 60_000
/** Requests in flight at once: well under GitHub's limit of 100. */
const GH_POOL = 24
/** Pages of 100 repos read at most. */
const GH_REPO_PAGES = 10
const GH_AFFILIATION = 'owner,collaborator,organization_member'

const GH_TONES: Record<string, WidgetTone> = {
  success: 'ok',
  failure: 'error',
  cancelled: 'error',
  timed_out: 'error',
  action_required: 'error',
  startup_failure: 'error',
  queued: 'warn',
  waiting: 'warn',
  pending: 'warn',
  requested: 'warn',
  in_progress: 'warn',
}

export type WorkflowRun = {
  workflow_id?: number
  repository?: { full_name?: string }
  name?: string
  status?: string
  conclusion?: string | null
  html_url?: string
  created_at?: string
}

export type Workflow = { id?: number; state?: string }

/** One workflow's latest run. */
export type RunItem = {
  repo: string
  workflow: string
  /** `conclusion` once completed, else `status` (queued, in_progress, …). */
  state: string
  url: string
  createdAt: string
  stale?: string
}

/** Ids of the workflows GitHub will still run. */
export function activeWorkflows(workflows: Workflow[]): Set<number> {
  return new Set(
    workflows
      .filter((w) => w.state === 'active' && w.id != null)
      .map((w) => w.id as number),
  )
}

/** Ids of the active workflows that have no run in `runs`. */
export function missingWorkflows(
  workflows: Workflow[],
  runs: WorkflowRun[],
): number[] {
  const seen = new Set(runs.map((r) => r.workflow_id))
  return [...activeWorkflows(workflows)].filter((id) => !seen.has(id))
}

/**
 * The latest run of each workflow in one repo. `runs` is GitHub's list,
 * newest first, so the first run seen per workflow is its latest. With
 * `active`, runs of any other workflow (disabled, deleted) are dropped. The
 * repo is named as GitHub names it now, so an old pinned name and the new one
 * come out the same.
 */
export function latestPerWorkflow(
  repo: string,
  runs: WorkflowRun[],
  active?: Set<number>,
): RunItem[] {
  const seen = new Set<string>()
  const out: RunItem[] = []
  for (const run of runs) {
    if (active && (run.workflow_id == null || !active.has(run.workflow_id)))
      continue
    const key = String(run.workflow_id ?? run.name ?? '')
    if (seen.has(key)) continue
    seen.add(key)
    const name = run.repository?.full_name ?? repo
    out.push({
      repo: name,
      workflow: run.name ?? 'workflow',
      state:
        run.status === 'completed'
          ? (run.conclusion ?? 'unknown')
          : (run.status ?? 'unknown'),
      url: run.html_url ?? `https://github.com/${name}/actions`,
      createdAt: run.created_at ?? '',
    })
  }
  return out
}

/** One row per run: two names for one repo read the same runs. */
export function dedupeRuns(items: RunItem[]): RunItem[] {
  const seen = new Set<string>()
  return items.filter((i) => {
    const key = `${i.repo}\n${i.workflow}\n${i.url}`
    if (seen.has(key)) return false
    seen.add(key)
    return true
  })
}

/** Runs as rows: the owner dropped, since the workflow is what truncates. */
export function githubItems(runs: RunItem[]): Item[] {
  return dedupeRuns(runs).map((r) => ({
    text: `${r.repo.split('/').pop()} · ${r.workflow}`,
    tone: GH_TONES[r.state] ?? 'muted',
    at: r.createdAt || null,
    url: r.url,
    ...(r.state === 'unknown' ? { unavailable: true } : {}),
    ...(r.stale ? { hint: r.stale } : {}),
  }))
}

/**
 * The GitHub CLI's token — gh refreshes its own credential store. Launched
 * from Finder, scuttler's PATH is bare, so the usual homes are probed too.
 */
async function ghCliToken(): Promise<string | null> {
  for (const gh of ['gh', '/opt/homebrew/bin/gh', '/usr/local/bin/gh']) {
    try {
      const proc = Bun.spawn([gh, 'auth', 'token'], {
        stdout: 'pipe',
        stderr: 'ignore',
      })
      const out = await new Response(proc.stdout).text()
      if ((await proc.exited) === 0 && out.trim()) return out.trim()
    } catch {
      // not at this path — try the next
    }
  }
  return null
}

/** A fresh answer with its ETag, or "same as the ETag you sent". */
export type GhResult<T> =
  { fresh: true; body: T; etag: string | null } | { fresh: false }

/** One GET against the GitHub API, conditional when an ETag is passed. */
export type GhGet = <T>(
  path: string,
  etag?: string | null,
) => Promise<GhResult<T>>

export type Repo = {
  full_name: string
  pushed_at?: string | null
  archived?: boolean
}

/** What is remembered about one repo between ticks. */
export type RepoState = {
  /** The repo's last push when its workflows were last read. */
  pushedAt: string
  /** Workflow files it has, active or not. */
  workflows: number
  /** Ids of the workflows GitHub will still run. */
  active: number[]
  workflowsEtag?: string | null
  /** The ETag `runs` was read under. */
  etag?: string | null
  runs?: RunItem[]
  checkedAt?: number
}

/** One GitHub service's memory: what to watch, and what each repo last said. */
export type GithubState = {
  discoveryError?: string
  /** Epoch ms of the last complete discovery. */
  at: number
  /** The Hide list that discovery ran with. */
  hide: string
  repos: Record<string, RepoState>
}

/** Whether a Hide list names this repo: `repo`, `owner/repo` or `owner/*`. */
export function hidesRepo(hide: string[], fullName: string): boolean {
  const full = fullName.toLowerCase()
  const [owner, name] = full.split('/')
  return hide.some((raw) => {
    const h = raw.toLowerCase()
    return h === full || h === name || h === `${owner}/*`
  })
}

/** `fn` over `items`, at most `n` at a time, results in order. */
async function pooled<T, R>(
  items: T[],
  n: number,
  fn: (item: T) => Promise<R>,
): Promise<R[]> {
  const out = new Array<R>(items.length)
  let next = 0
  const worker = async () => {
    while (next < items.length) {
      const i = next++
      out[i] = await fn(items[i] as T)
    }
  }
  await Promise.all(Array.from({ length: Math.min(n, items.length) }, worker))
  return out
}

// Every GitHub account shares the tick's request slots, including fallback
// reads nested inside a repo worker. Release only after the body is read.
let inFlight = 0
const waiting: Array<() => void> = []
function limited(get: GhGet): GhGet {
  return async <T>(path: string, etag?: string | null) => {
    if (inFlight >= GH_POOL)
      await new Promise<void>((resolve) => waiting.push(resolve))
    else inFlight++
    try {
      return await get<T>(path, etag)
    } finally {
      const next = waiting.shift()
      if (next) next()
      else inFlight--
    }
  }
}

const sameIds = (a: number[], b: number[]) =>
  a.length === b.length && a.every((id) => b.includes(id))

/**
 * Which repos have workflows. Every repo you can reach is listed; archived
 * and hidden ones are dropped. A repo with no workflow file can only gain one
 * by a push, so it is read again only when its last push moves; the others
 * are asked each time, by ETag. A repo whose workflows can't be read keeps
 * what was known, or is left for the next discovery.
 */
export async function discover(
  get: GhGet,
  prev: GithubState | undefined,
  hide: string[],
  now = Date.now(),
): Promise<GithubState> {
  get = limited(get)
  let failed = 0
  const listed: Repo[] = []
  for (let page = 1; page <= GH_REPO_PAGES; page++) {
    const res = await get<Repo[]>(
      `/user/repos?sort=pushed&per_page=100&page=${page}&affiliation=${GH_AFFILIATION}`,
    )
    const batch = res.fresh ? (res.body ?? []) : []
    listed.push(...batch)
    if (batch.length < 100) break
  }
  const repos: Record<string, RepoState> = {}
  await pooled(
    listed.filter((r) => !r.archived && !hidesRepo(hide, r.full_name)),
    GH_POOL,
    async (r) => {
      const name = r.full_name
      const pushedAt = r.pushed_at ?? ''
      const old = prev?.repos[name]
      if (old && !old.workflows && old.pushedAt === pushedAt) {
        repos[name] = old
        return
      }
      try {
        const res = await get<{ workflows?: Workflow[] }>(
          `/repos/${name}/actions/workflows?per_page=100`,
          old?.workflowsEtag,
        )
        if (!res.fresh) {
          if (old) repos[name] = { ...old, pushedAt }
          return
        }
        const workflows = res.body.workflows ?? []
        const active = [...activeWorkflows(workflows)]
        // The runs kept are the active workflows' own: a changed set is read again.
        const kept =
          old && sameIds(old.active, active)
            ? { etag: old.etag, runs: old.runs, checkedAt: old.checkedAt }
            : {}
        repos[name] = {
          pushedAt,
          workflows: workflows.length,
          active,
          workflowsEtag: res.etag,
          ...kept,
        }
      } catch (e) {
        if (e instanceof SetupNeeded) throw e
        failed++
        if (old) repos[name] = old
      }
    },
  )
  if (failed)
    return {
      at: prev?.at ?? 0,
      hide: hide.join(','),
      repos,
      discoveryError: `could not read workflows for ${failed} repo${failed === 1 ? '' : 's'}`,
    }
  return { at: now, hide: hide.join(','), repos }
}

/**
 * The latest run of every active workflow in every watched repo. Each repo
 * is asked with the ETag of its last answer and its remembered runs stand
 * when GitHub says nothing changed; `state` is updated in place with what
 * came back. Unreachable repos show stale runs or grey rows. If every
 * request failed without cached runs, report the first error.
 */
export async function pollRuns(
  get: GhGet,
  state: GithubState,
  hide: string[] = [],
  now = Date.now(),
): Promise<RunItem[]> {
  get = limited(get)
  const watched = Object.entries(state.repos).filter(
    ([name, r]) => r.active.length > 0 && !hidesRepo(hide, name),
  )
  let firstError: unknown = null
  let failed = 0
  const runs = await pooled(
    watched,
    GH_POOL,
    async ([repo, r]): Promise<RunItem[]> => {
      try {
        const res = await get<{ workflow_runs?: WorkflowRun[] }>(
          `/repos/${repo}/actions/runs?per_page=${GH_RUNS_PER_REPO}`,
          r.runs ? r.etag : null,
        )
        if (!res.fresh) {
          r.checkedAt = now
          return r.runs ?? []
        }
        const list = res.body.workflow_runs ?? []
        // A full page can leave out a workflow that last ran long ago
        // behind busier ones; ask for those directly.
        if (list.length === GH_RUNS_PER_REPO) {
          const known = r.active.map((id) => ({ id, state: 'active' }))
          const rest = await Promise.all(
            missingWorkflows(known, list).map(async (id) => {
              const one = await get<{ workflow_runs?: WorkflowRun[] }>(
                `/repos/${repo}/actions/workflows/${id}/runs?per_page=1`,
              )
              return one.fresh ? one.body.workflow_runs?.[0] : undefined
            }),
          )
          list.push(...rest.filter((run): run is WorkflowRun => run != null))
        }
        r.runs = latestPerWorkflow(repo, list, new Set(r.active))
        r.checkedAt = now
        r.etag = res.etag
        return r.runs
      } catch (e) {
        if (e instanceof SetupNeeded) throw e
        firstError ??= e
        if (r.runs?.length) {
          const last = age(r.checkedAt ?? null, now)
          return r.runs.map((run) => ({
            ...run,
            state: 'unknown',
            stale: last ? `stale · ${last}` : 'stale',
          }))
        }
        failed++
        return [
          {
            repo,
            workflow: 'could not read runs',
            state: 'unknown',
            url: `https://github.com/${repo}/actions`,
            createdAt: '',
          },
        ]
      }
    },
  )
  if (failed > 0 && failed === watched.length) throw firstError
  return runs.flat()
}

/**
 * This service's state, looked up again when it is missing, older than
 * `GH_DISCOVER_MS`, or made with another Hide list. A discovery that fails
 * leaves the known repos watched and is tried again on the next tick.
 */
export async function githubState(
  get: GhGet,
  prev: GithubState | undefined,
  hide: string[],
  now = Date.now(),
): Promise<GithubState> {
  const due =
    !prev ||
    prev.discoveryError ||
    prev.hide !== hide.join(',') ||
    now - prev.at >= GH_DISCOVER_MS
  if (!due) return prev
  try {
    return await discover(get, prev, hide, now)
  } catch (e) {
    if (e instanceof SetupNeeded || !prev) throw e
    return {
      ...prev,
      discoveryError: `repo discovery failed: ${e instanceof Error ? e.message : String(e)}`,
    }
  }
}

type Cache = { github: Record<string, GithubState> }

function cachePath(): string {
  const base =
    process.env.XDG_CACHE_HOME ??
    join(homedir(), process.platform === 'darwin' ? 'Library/Caches' : '.cache')
  return join(base, 'scuttler', 'widgets', 'jobs.json')
}

function readCache(): Cache {
  try {
    const raw = JSON.parse(readFileSync(cachePath(), 'utf8')) as Cache | null
    if (raw && typeof raw.github === 'object' && raw.github) return raw
  } catch {
    // no cache yet, or an unreadable one: start clean
  }
  return { github: {} }
}

function writeCache(cache: Cache): void {
  try {
    const path = cachePath()
    mkdirSync(dirname(path), { recursive: true })
    writeFileSync(`${path}.tmp`, JSON.stringify(cache), { mode: 0o600 })
    renameSync(`${path}.tmp`, path)
  } catch {
    // the cache saves requests; a read-only home must not fail the tick
  }
}

/** GitHub over fetch. Only a 401 is the user's to fix: a 403 can be one repo. */
function ghGet(token: string): GhGet {
  return async <T>(
    path: string,
    etag?: string | null,
  ): Promise<GhResult<T>> => {
    const res = await fetch(GH_API + path, {
      headers: {
        'User-Agent': UA,
        Authorization: `Bearer ${token}`,
        Accept: 'application/vnd.github+json',
        'X-GitHub-Api-Version': '2022-11-28',
        ...(etag ? { 'If-None-Match': etag } : {}),
      },
      signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    })
    if (res.status === 304) return { fresh: false }
    if (res.status === 401) {
      throw new SetupNeeded(
        'GitHub rejected the credentials: sign in again',
        'gh auth login',
      )
    }
    if (!res.ok) throw new Error(`api.github.com answered ${res.status}`)
    return {
      fresh: true,
      body: (await res.json()) as T,
      etag: res.headers.get('etag'),
    }
  }
}

async function readGithub(service: Service, cache: Cache): Promise<Read> {
  const token = service.settings.GITHUB_TOKEN || (await ghCliToken())
  if (!token) {
    throw new SetupNeeded(
      'no GitHub credentials: sign in with the GitHub CLI',
      'gh auth login',
    )
  }
  const get = ghGet(token)
  const hide = parseList(service.settings.GITHUB_HIDE)
  const state = await githubState(get, cache.github[service.id], hide)
  try {
    const last = state.at ? age(state.at, Date.now()) : null
    return {
      service,
      items: githubItems(await pollRuns(get, state, hide)),
      error:
        state.discoveryError && last
          ? `${state.discoveryError} · last complete scan ${last} ago`
          : state.discoveryError,
    }
  } finally {
    cache.github[service.id] = state
  }
}

// ---- dagu ---------------------------------------------------------------

/** Dagu's run status codes (api/v1, 2.27). */
const DAGU_TONES: Record<number, WidgetTone> = {
  1: 'warn', // running
  2: 'error', // failed
  3: 'error', // aborted
  4: 'ok', // succeeded
  5: 'warn', // queued
  6: 'error', // partially succeeded: some step failed
  7: 'warn', // waiting
  8: 'error', // rejected
}
const DAGU_ACTIVE = new Set([1, 5, 7])

export type DaguDag = {
  fileName?: string
  suspended?: boolean
  dag?: { name?: string }
  latestDAGRun?: {
    dagRunId?: string
    name?: string
    status?: number
    statusLabel?: string
    startedAt?: string
    finishedAt?: string
  }
}

/** The server's base URL, without a trailing slash. */
export function daguBase(raw: string): string {
  return raw.trim().replace(/\/+$/, '')
}

/** DAGs as rows: suspended, never-run and hidden ones left out. */
export function daguItems(
  base: string,
  dags: DaguDag[],
  hide: string[] = [],
): Item[] {
  const hidden = new Set(hide.map((h) => h.toLowerCase()))
  return dags.flatMap((d): Item[] => {
    const name = d.dag?.name ?? d.fileName ?? ''
    const run = d.latestDAGRun
    if (!name || d.suspended || !run || !run.status) return []
    if (
      hidden.has(name.toLowerCase()) ||
      hidden.has((d.fileName ?? '').toLowerCase())
    )
      return []
    const active = DAGU_ACTIVE.has(run.status)
    return [
      {
        text: name,
        tone: DAGU_TONES[run.status] ?? 'muted',
        at: run.finishedAt || run.startedAt || null,
        url:
          run.dagRunId && run.name
            ? `${base}/dag-runs/${encodeURIComponent(run.name)}/${encodeURIComponent(run.dagRunId)}`
            : `${base}/dags/${encodeURIComponent(d.fileName ?? name)}/`,
        hint: active ? (run.statusLabel ?? 'running') : null,
      },
    ]
  })
}

async function readDagu(service: Service): Promise<Item[]> {
  const base = daguBase(service.settings.DAGU_URL ?? '')
  const { dags } = await getJson<{ dags?: DaguDag[] }>(
    `${base}/api/v1/dags?perPage=1000`,
    { Authorization: `Bearer ${service.settings.DAGU_TOKEN ?? ''}` },
    (status) =>
      new SetupNeeded(
        `Dagu rejected the API key (${status}): paste a new one in Settings`,
        'Dagu → API Keys',
      ),
  )
  return daguItems(base, dags ?? [], parseList(service.settings.DAGU_HIDE))
}

// ---- vercel -------------------------------------------------------------

const VERCEL_API = 'https://api.vercel.com'
// The CLI's store moved: older CLIs used Application Support; 61 writes the
// XDG data dir and leaves the old file to rot (JOURNAL 2026-10-01). Read both
// and trust whichever token expires last.
const VERCEL_CLI_DIRS = [
  join(
    process.env.XDG_DATA_HOME ?? join(homedir(), '.local/share'),
    'com.vercel.cli',
  ),
  join(homedir(), 'Library/Application Support/com.vercel.cli'),
]
/** Renew this long before the CLI token's expiry, so a tick never races it. */
const RENEW_MARGIN_MS = 60_000
const RENEW_TIMEOUT_MS = 8000

const VERCEL_TONES: Record<string, WidgetTone> = {
  READY: 'ok',
  ERROR: 'error',
  CANCELED: 'muted',
  BUILDING: 'warn',
  QUEUED: 'warn',
  INITIALIZING: 'warn',
}

export type Deployment = {
  id?: string
  url?: string
  readyState?: string
  createdAt?: number
  target?: string | null
  alias?: string[]
}

export type Project = { name: string; latestDeployments?: Deployment[] }

export type Credentials = {
  token: string | null
  team: string | null
  /** True when the token is the CLI's own, which the CLI can renew. */
  cli: boolean
  /** Epoch seconds the CLI token expires at; null when unknown or pasted. */
  expiresAt: number | null
}

function readJson(path: string): Record<string, unknown> {
  try {
    return JSON.parse(readFileSync(path, 'utf8')) as Record<string, unknown>
  } catch {
    return {}
  }
}

/** Token + team from the service, else the Vercel CLI's own store. */
function vercelCredentials(service: Service): Credentials {
  const stores = VERCEL_CLI_DIRS.map((dir) => ({
    auth: readJson(join(dir, 'auth.json')),
    cfg: readJson(join(dir, 'config.json')),
  })).filter((s) => typeof s.auth.token === 'string')
  const expiry = (s: (typeof stores)[number]) =>
    typeof s.auth.expiresAt === 'number' ? s.auth.expiresAt : 0
  const { auth, cfg } = stores.reduce<{
    auth: Record<string, unknown>
    cfg: Record<string, unknown>
  }>((a, b) => (!a.auth.token || expiry(b) > expiry(a) ? b : a), {
    auth: {},
    cfg: {},
  })
  const pasted = service.settings.VERCEL_TOKEN || undefined
  const token = pasted ?? (auth.token as string | undefined)
  const team =
    service.settings.VERCEL_TEAM_ID ||
    (cfg.currentTeam as string | undefined) ||
    null
  return {
    token: token ?? null,
    team,
    cli: !pasted && typeof auth.token === 'string',
    expiresAt:
      !pasted && typeof auth.expiresAt === 'number' ? auth.expiresAt : null,
  }
}

/**
 * Let the Vercel CLI renew its own login: any command that needs the account
 * refreshes an expired token. Through the login shell, because scuttler's
 * PATH is bare and the CLI is usually a node shim behind a version manager.
 * Never throws; the caller reads the store again and judges by the token.
 */
async function renewVercelCli(): Promise<void> {
  try {
    const proc = Bun.spawn(
      [process.env.SHELL ?? '/bin/zsh', '-lic', 'vercel whoami'],
      { stdin: 'ignore', stdout: 'ignore', stderr: 'ignore' },
    )
    const timer = setTimeout(() => proc.kill(), RENEW_TIMEOUT_MS)
    await proc.exited
    clearTimeout(timer)
  } catch {
    // no shell or no CLI: the store is unchanged and the caller says so
  }
}

/** The CLI login is dead and the CLI couldn't renew it: sign in again. */
function unrenewable(): SetupNeeded {
  return new SetupNeeded(
    'the Vercel CLI login expired and the CLI could not renew it',
    'vercel login',
  )
}

/**
 * Run `load` with credentials, renewing a CLI login once when it has expired
 * or the API rejects it. Pure over its three inputs, so it's testable.
 */
export async function withRenewal<T>(
  read: () => Credentials,
  renew: () => Promise<void>,
  load: (creds: Credentials) => Promise<T>,
  now = Date.now(),
): Promise<T> {
  let creds = read()
  let renewed = false
  const tryRenew = async (): Promise<boolean> => {
    if (renewed || !creds.cli) return false
    renewed = true
    const before = creds.token
    await renew()
    creds = read()
    return creds.token !== before
  }
  const expired =
    creds.expiresAt !== null && creds.expiresAt * 1000 <= now + RENEW_MARGIN_MS
  if (expired && !(await tryRenew())) throw unrenewable()
  try {
    return await load(creds)
  } catch (e) {
    if (!(e instanceof SetupNeeded) || !creds.cli) throw e
    if (renewed || !(await tryRenew())) throw unrenewable()
    return await load(creds)
  }
}

/** Each project's newest production deployment (any, if none is production). */
export function vercelItems(projects: Project[], slug: string | null): Item[] {
  return projects.flatMap((p): Item[] => {
    const deps = p.latestDeployments ?? []
    const prod = deps.filter((d) => d.target === 'production')
    const pool = prod.length ? prod : deps
    if (!pool.length) return []
    const d = pool.reduce((a, b) =>
      (b.createdAt ?? 0) > (a.createdAt ?? 0) ? b : a,
    )
    const state = (d.readyState ?? '').toUpperCase()
    const aliases = d.alias ?? []
    const domain =
      aliases.find((a) => !a.endsWith('.vercel.app')) ?? aliases[0] ?? d.url
    const dpl = (d.id ?? '').replace(/^dpl_/, '')
    return [
      {
        text: domain ? `${p.name} → ${domain}` : p.name,
        tone: VERCEL_TONES[state] ?? 'muted',
        at: d.createdAt ?? null,
        url:
          slug && dpl
            ? `https://vercel.com/${slug}/${p.name}/${dpl}`
            : `https://vercel.com/${slug ?? ''}/${p.name}`,
      },
    ]
  })
}

async function loadVercel({ token, team }: Credentials): Promise<Item[]> {
  if (!token) {
    throw new SetupNeeded(
      'no Vercel credentials: sign in with the Vercel CLI',
      'vercel login',
    )
  }
  const get = <T>(path: string, params: Record<string, string | null> = {}) => {
    const url = new URL(VERCEL_API + path)
    for (const [k, v] of Object.entries(params))
      if (v) url.searchParams.set(k, v)
    return getJson<T>(
      url.toString(),
      { Authorization: `Bearer ${token}` },
      (status) =>
        new SetupNeeded(
          `Vercel rejected the token (${status}): set a new one in Settings`,
          'vercel login',
        ),
    )
  }
  const slug = team
    ? (await get<{ slug?: string }>(`/v2/teams/${team}`)).slug
    : (await get<{ user?: { username?: string } }>('/v2/user')).user?.username
  const { projects } = await get<{ projects: Project[] }>('/v9/projects', {
    teamId: team,
    limit: '100',
  })
  return vercelItems(projects ?? [], slug ?? null)
}

const readVercel = (service: Service): Promise<Item[]> =>
  withRenewal(() => vercelCredentials(service), renewVercelCli, loadVercel)

// ---- the tick -----------------------------------------------------------

const SOURCES: Record<string, (s: Service) => Promise<Item[]>> = {
  dagu: readDagu,
  vercel: readVercel,
}

/** Read every service at once; one failing never blanks the others. */
export async function readAll(
  services: Service[],
  sources = SOURCES,
): Promise<Read[]> {
  const cache =
    sources === SOURCES && services.some((s) => s.type === 'github')
      ? readCache()
      : null
  const reads = await Promise.all(
    services.map(async (service): Promise<Read> => {
      try {
        if (cache && service.type === 'github')
          return await readGithub(service, cache)
        const source = sources[service.type]
        if (!source) {
          return {
            service,
            items: [],
            error: `unknown service type ${service.type}`,
          }
        }
        return { service, items: await source(service) }
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e)
        return {
          service,
          items: [],
          error: e instanceof SetupNeeded ? `${msg} (${e.fix})` : msg,
        }
      }
    }),
  )
  if (cache) writeCache(cache)
  return reads
}

if (import.meta.main) {
  const cmd = process.argv[2]
  if (cmd === 'manifest') console.log(JSON.stringify(manifest()))
  else if (cmd === 'tick') {
    readAll(parseServices(process.env.SCUTTLER_SERVICES))
      .then((reads) => console.log(JSON.stringify(view(reads))))
      .catch((e) => {
        console.error(e instanceof Error ? e.message : String(e))
        process.exit(1)
      })
  } else {
    console.error('usage: jobs.ts manifest|tick')
    process.exit(1)
  }
}
