import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'

import * as jobs from './jobs'

/**
 * The jobs widget's pure halves (docs/WIDGETS.md). Network and credentials
 * are proven by running `jobs.ts tick` by hand with SCUTTLER_SERVICES set.
 */

const NOW = Date.parse('2026-08-19T12:00:00Z')

const service = (
  type: string,
  label = type,
  settings: Record<string, string> = {},
): jobs.Service => ({ id: type, type, label, settings })

describe('jobs: manifest and services', () => {
  it('declares three service types and no flat settings', () => {
    const m = jobs.manifest()
    expect(m.icon).toBe('activity')
    expect(m.settings).toEqual([])
    expect(m.services.map((s) => s.type)).toEqual(['github', 'dagu', 'vercel'])
    expect(m.services[0]!.settings.map((s) => s.key)).toEqual([
      'GITHUB_TOKEN',
      'GITHUB_HIDE',
    ])
    const dagu = m.services[1]!
    expect(
      dagu.settings.map((s) => [s.key, 'required' in s, s.secret ?? false]),
    ).toEqual([
      ['DAGU_URL', true, false],
      ['DAGU_TOKEN', true, true],
      ['DAGU_HIDE', false, false],
    ])
    for (const svc of m.services) {
      const token = svc.settings.find((s) => s.secret)
      expect(token, svc.type).toBeDefined()
    }
  })

  it('parses SCUTTLER_SERVICES defensively', () => {
    expect(jobs.parseServices(undefined)).toEqual([])
    expect(jobs.parseServices('not json')).toEqual([])
    expect(jobs.parseServices('{"id":"x"}')).toEqual([])
    expect(
      jobs.parseServices(
        JSON.stringify([
          {
            id: 'dagu',
            type: 'dagu',
            label: '',
            settings: { DAGU_URL: 'u', N: 3 },
          },
          { type: 'missing-id' },
          null,
        ]),
      ),
    ).toEqual([
      { id: 'dagu', type: 'dagu', label: 'dagu', settings: { DAGU_URL: 'u' } },
    ])
  })

  it('parses lists', () => {
    expect(jobs.parseList('a, b\n a ,,')).toEqual(['a', 'b'])
    expect(jobs.parseList(undefined)).toEqual([])
  })

  it('formats ages from ISO strings and epoch ms', () => {
    expect(jobs.age('2026-08-19T11:59:00Z', NOW)).toBe('1m')
    expect(jobs.age(NOW - 2 * 86400_000, NOW)).toBe('2d')
    expect(jobs.age('nope', NOW)).toBeNull()
    expect(jobs.age(null, NOW)).toBeNull()
    expect(jobs.age('', NOW)).toBeNull()
  })
})

describe('jobs: the view', () => {
  const item = (
    text: string,
    tone: jobs.Item['tone'],
    at: string | null,
  ): jobs.Item => ({ text, tone, at, url: `https://x/${text}` })

  it('asks for a service when none is configured', () => {
    const v = jobs.view([], NOW)
    expect(v).toMatchObject({ tone: 'muted', label: null, icon: 'activity' })
    expect(v.card?.subtitle).toBe('no services')
    expect(v.card?.rows?.[0]?.action).toEqual({
      type: 'settings',
      value: 'widgets',
    })
  })

  it('gives each service a section, failing first, and counts across all', () => {
    const v = jobs.view(
      [
        {
          service: service('github', 'GitHub Actions'),
          items: [
            item('new green', 'ok', '2026-08-19T11:50:00Z'),
            item('old red', 'error', '2026-08-10T00:00:00Z'),
            item('running', 'warn', '2026-08-19T11:00:00Z'),
          ],
        },
        {
          service: service('dagu', 'Dagu'),
          items: [item('rss', 'error', '2026-08-19T02:00:00Z')],
        },
      ],
      NOW,
    )
    expect(v).toMatchObject({ tone: 'error', label: '2', icon: 'activity' })
    expect(v.card?.subtitle).toBe('2 failing · 1 running · 1 ok')
    expect(v.card?.sections?.map((s) => s.title)).toEqual([
      'GitHub Actions · 1 failing',
      'Dagu · 1 failing',
    ])
    expect(v.card?.sections?.[0]?.rows.map((r) => r.text)).toEqual([
      'old red',
      'running',
      'new green',
    ])
    expect(v.card?.sections?.[0]?.rows[2]).toMatchObject({
      dot: 'ok',
      hint: '10m',
      action: { type: 'open', value: 'https://x/new green' },
    })
  })

  it('lists every row, none held back', () => {
    const many = Array.from({ length: 40 }, (_, i) => item(`w${i}`, 'ok', null))
    const v = jobs.view([{ service: service('github'), items: many }], NOW)
    expect(v.card?.sections?.[0]?.rows).toHaveLength(40)
  })

  it('keeps a failed service as a grey row in its own section', () => {
    const v = jobs.view(
      [
        {
          service: service('dagu', 'Dagu'),
          items: [],
          error: 'Dagu rejected the API key',
        },
        {
          service: service('vercel', 'Vercel'),
          items: [item('site', 'ok', null)],
        },
      ],
      NOW,
    )
    expect(v.tone).toBe('warn')
    expect(v.card?.sections?.[0]?.rows).toEqual([
      { dot: 'muted', text: 'Dagu rejected the API key' },
    ])
    expect(v.card?.sections?.[1]?.rows).toHaveLength(1)
  })

  it('goes amber while something runs and shows a running hint', () => {
    const v = jobs.view(
      [
        {
          service: service('dagu'),
          items: [
            {
              text: 'youtube',
              tone: 'warn',
              at: null,
              url: null,
              hint: 'running',
            },
          ],
        },
      ],
      NOW,
    )
    expect(v).toMatchObject({ tone: 'warn', label: null })
    expect(v.card?.sections?.[0]?.rows[0]).toMatchObject({
      hint: 'running',
      action: null,
    })
  })

  it('reads every service and turns a source failure into its error', async () => {
    const reads = await jobs.readAll(
      [service('github'), service('dagu'), service('nope')],
      {
        github: async () => [item('a', 'ok', null)],
        dagu: async () => {
          throw new jobs.SetupNeeded(
            'Dagu rejected the API key',
            'Dagu → API Keys',
          )
        },
      },
    )
    expect(reads.map((r) => [r.items.length, r.error])).toEqual([
      [1, undefined],
      [0, 'Dagu rejected the API key (Dagu → API Keys)'],
      [0, 'unknown service type nope'],
    ])
  })
})

describe('jobs: github', () => {
  it('keeps the latest run of every workflow, not one per repo', () => {
    const items = jobs.latestPerWorkflow('x/peekay', [
      {
        workflow_id: 1,
        name: 'Deploy',
        status: 'completed',
        conclusion: 'success',
        created_at: 't3',
      },
      {
        workflow_id: 2,
        name: 'RSS',
        status: 'completed',
        conclusion: 'failure',
        created_at: 't2',
      },
      {
        workflow_id: 1,
        name: 'Deploy',
        status: 'completed',
        conclusion: 'failure',
        created_at: 't1',
      },
      { workflow_id: 3, name: 'Sync', status: 'in_progress', conclusion: null },
    ])
    expect(items.map((i) => [i.workflow, i.state])).toEqual([
      ['Deploy', 'success'],
      ['RSS', 'failure'],
      ['Sync', 'in_progress'],
    ])
    expect(items[2]?.url).toBe('https://github.com/x/peekay/actions')
  })

  it('drops runs of workflows that are switched off', () => {
    const active = jobs.activeWorkflows([
      { id: 1, state: 'active' },
      { id: 2, state: 'disabled_manually' },
    ])
    const items = jobs.latestPerWorkflow(
      'x/peekay',
      [
        {
          workflow_id: 2,
          name: 'RSS',
          status: 'completed',
          conclusion: 'failure',
        },
        {
          workflow_id: 1,
          name: 'Deploy',
          status: 'completed',
          conclusion: 'success',
        },
        { name: 'no id', status: 'completed', conclusion: 'failure' },
      ],
      active,
    )
    expect(items.map((i) => i.workflow)).toEqual(['Deploy'])
  })

  it('finds the active workflows a full page of runs left out', () => {
    expect(
      jobs.missingWorkflows(
        [
          { id: 1, state: 'active' },
          { id: 2, state: 'active' },
          { id: 3, state: 'disabled_manually' },
        ],
        [{ workflow_id: 1 }],
      ),
    ).toEqual([2])
  })

  it('names a moved repo as GitHub does now, and shows its runs once', () => {
    const run = {
      workflow_id: 1,
      name: 'CI',
      status: 'completed',
      conclusion: 'failure',
      html_url: 'https://github.com/new/peekay/actions/runs/9',
      repository: { full_name: 'new/peekay' },
    }
    const old = jobs.latestPerWorkflow('old/peekay', [run])
    const now = jobs.latestPerWorkflow('new/peekay', [run])
    expect(old[0]?.repo).toBe('new/peekay')
    expect(jobs.githubItems([...old, ...now])).toEqual([
      {
        text: 'peekay · CI',
        tone: 'error',
        at: null,
        url: 'https://github.com/new/peekay/actions/runs/9',
      },
    ])
  })
})

describe('jobs: github discovery and polling', () => {
  type Route = { body: unknown; etag?: string } | 'same' | Error

  /** A GitHub that answers by path (query dropped) and records each call. */
  const github = (routes: Record<string, Route>) => {
    const calls: [string, string | null][] = []
    const get = (async (path: string, etag?: string | null) => {
      const key = path.split('?')[0]!
      calls.push([key, etag ?? null])
      const route = routes[key]
      if (route === undefined) throw new Error(`no route for ${key}`)
      if (route instanceof Error) throw route
      if (route === 'same') return { fresh: false }
      return { fresh: true, body: route.body, etag: route.etag ?? null }
    }) as jobs.GhGet
    return { get, calls }
  }

  const run = (workflow_id: number, conclusion: string) => ({
    workflow_id,
    name: `wf${workflow_id}`,
    status: 'completed',
    conclusion,
    created_at: 't',
  })

  const repo = (over: Partial<jobs.RepoState> = {}): jobs.RepoState => ({
    pushedAt: 'p1',
    workflows: 1,
    active: [1],
    ...over,
  })

  it('never shows an outage as a healthy empty account', () => {
    const result = jobs.view([
      { service: service('github'), items: [], error: 'offline' },
    ])
    expect(result.tone).toBe('muted')
    expect(result.card?.subtitle).toContain('unavailable')
  })

  it('flags failed workflow discovery and retries next tick', async () => {
    const down = github({
      '/user/repos': { body: [{ full_name: 'me/app' }] },
      '/repos/me/app/actions/workflows': new Error('offline'),
    })
    const state = await jobs.discover(down.get, undefined, [], NOW)
    expect(state.discoveryError).toContain('1 repo')
    const up = github({ '/user/repos': { body: [] } })
    expect(await jobs.githubState(up.get, state, [], NOW + 60000)).toEqual({
      repos: {},
      at: NOW + 60000,
      hide: '',
    })
  })

  it('marks cached runs stale with the time last checked', async () => {
    const state: jobs.GithubState = {
      at: NOW,
      hide: '',
      repos: { 'me/app': repo() },
    }
    const route = '/repos/me/app/actions/runs'
    await jobs.pollRuns(
      github({ [route]: { body: { workflow_runs: [run(1, 'success')] } } }).get,
      state,
      [],
      NOW,
    )
    const items = jobs.githubItems(
      await jobs.pollRuns(
        github({ [route]: new Error('offline') }).get,
        state,
        [],
        NOW + 60000,
      ),
    )
    expect(items[0]).toMatchObject({ tone: 'muted', hint: 'stale · 1m' })
    expect(jobs.view([{ service: service('github'), items }]).tone).toBe(
      'muted',
    )
    expect(state.repos['me/app']?.runs?.[0]?.state).toBe('success')
  })

  it('bounds fallback requests across simultaneous accounts', async () => {
    let active = 0,
      peak = 0
    const get = (async (path: string) => {
      active++
      peak = Math.max(active, peak)
      await new Promise((resolve) => setTimeout(resolve, 1))
      active--
      return {
        fresh: true,
        etag: null,
        body: {
          workflow_runs: path.includes('per_page=100')
            ? Array(100).fill(run(1, 'success'))
            : [],
        },
      }
    }) as jobs.GhGet
    const poll = () =>
      jobs.pollRuns(get, {
        at: 0,
        hide: '',
        repos: Object.fromEntries(
          Array.from({ length: 8 }, (_, i) => [
            'me/r' + i,
            repo({ active: [1, 2, 3, 4, 5, 6, 7, 8] }),
          ]),
        ),
      })
    await Promise.all([poll(), poll()])
    expect(peak).toBeLessThanOrEqual(24)
  })

  it('keeps both services in one tick cache and shows failed discovery', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'jobs-cache-'))
    try {
      vi.stubEnv('XDG_CACHE_HOME', dir)
      vi.stubGlobal('fetch', async (url: string) =>
        url.includes('/user/repos')
          ? Response.json([{ full_name: 'me/app' }])
          : new Response('', { status: 503 }),
      )
      const reads = await jobs.readAll(
        ['a', 'b'].map((id) => ({
          ...service('github', id, { GITHUB_TOKEN: 'fixture' }),
          id,
        })),
      )
      const cache = JSON.parse(
        readFileSync(join(dir, 'scuttler/widgets/jobs.json'), 'utf8'),
      )
      expect(Object.keys(cache.github).sort()).toEqual(['a', 'b'])
      expect(jobs.view(reads).tone).toBe('muted')
      expect(reads[0]?.error).toContain('1 repo')
    } finally {
      vi.unstubAllGlobals()
      vi.unstubAllEnvs()
      rmSync(dir, { recursive: true, force: true })
    }
  })

  it('hides by repo, owner/repo or owner/*, whatever the case', () => {
    const hide = ['slopr', 'Acme/api', 'old-org/*']
    expect(jobs.hidesRepo(hide, 'me/slopr')).toBe(true)
    expect(jobs.hidesRepo(hide, 'other/Slopr')).toBe(true)
    expect(jobs.hidesRepo(hide, 'acme/API')).toBe(true)
    expect(jobs.hidesRepo(hide, 'acme/web')).toBe(false)
    expect(jobs.hidesRepo(hide, 'old-org/anything')).toBe(true)
    expect(jobs.hidesRepo(hide, 'me/slopr-site')).toBe(false)
    expect(jobs.hidesRepo([], 'me/slopr')).toBe(false)
  })

  it('discovers the repos with workflows, leaving out archived and hidden ones', async () => {
    const { get, calls } = github({
      '/user/repos': {
        body: [
          { full_name: 'me/app', pushed_at: 'p1' },
          { full_name: 'me/notes', pushed_at: 'p1' },
          { full_name: 'me/old', pushed_at: 'p1', archived: true },
          { full_name: 'me/slopr', pushed_at: 'p1' },
        ],
      },
      '/repos/me/app/actions/workflows': {
        body: {
          workflows: [
            { id: 1, state: 'active' },
            { id: 2, state: 'disabled_manually' },
          ],
        },
        etag: 'w1',
      },
      '/repos/me/notes/actions/workflows': { body: { workflows: [] } },
    })
    const state = await jobs.discover(get, undefined, ['slopr'], 1000)
    expect(state.at).toBe(1000)
    expect(state.hide).toBe('slopr')
    expect(state.repos).toEqual({
      'me/app': {
        pushedAt: 'p1',
        workflows: 2,
        active: [1],
        workflowsEtag: 'w1',
      },
      'me/notes': {
        pushedAt: 'p1',
        workflows: 0,
        active: [],
        workflowsEtag: null,
      },
    })
    expect(calls.map((c) => c[0])).not.toContain(
      '/repos/me/slopr/actions/workflows',
    )
  })

  it('reads every page of repos', async () => {
    const page = Array.from({ length: 100 }, (_, i) => ({
      full_name: `me/r${i}`,
      archived: true,
    }))
    let asked = 0
    const get = (async (path: string) => {
      asked++
      return {
        fresh: true,
        body: path.includes('page=1&') ? page : [page[0]],
        etag: null,
      }
    }) as jobs.GhGet
    await jobs.discover(get, undefined, [])
    expect(asked).toBe(2)
  })

  it('reads a repo without workflows again only after a push', async () => {
    const prev: jobs.GithubState = {
      at: 0,
      hide: '',
      repos: {
        'me/quiet': repo({ workflows: 0, active: [] }),
        'me/pushed': repo({ workflows: 0, active: [] }),
      },
    }
    const { get, calls } = github({
      '/user/repos': {
        body: [
          { full_name: 'me/quiet', pushed_at: 'p1' },
          { full_name: 'me/pushed', pushed_at: 'p2' },
        ],
      },
      '/repos/me/pushed/actions/workflows': {
        body: { workflows: [{ id: 7, state: 'active' }] },
      },
    })
    const state = await jobs.discover(get, prev, [])
    expect(calls.map((c) => c[0])).toEqual([
      '/user/repos',
      '/repos/me/pushed/actions/workflows',
    ])
    expect(state.repos['me/quiet']).toBe(prev.repos['me/quiet'])
    expect(state.repos['me/pushed']).toMatchObject({
      pushedAt: 'p2',
      active: [7],
    })
  })

  it('keeps the remembered runs while the active workflows are the same', async () => {
    const runs = [
      {
        repo: 'me/a',
        workflow: 'CI',
        state: 'failure',
        url: 'u',
        createdAt: '',
      },
    ]
    const prev: jobs.GithubState = {
      at: 0,
      hide: '',
      repos: {
        'me/same': repo({ workflowsEtag: 'w1', etag: 'r1', runs }),
        'me/changed': repo({ workflowsEtag: 'w1', etag: 'r1', runs }),
        'me/down': repo({ etag: 'r1', runs }),
        'me/gone': repo(),
      },
    }
    const { get, calls } = github({
      '/user/repos': {
        body: [
          { full_name: 'me/same', pushed_at: 'p2' },
          { full_name: 'me/changed', pushed_at: 'p1' },
          { full_name: 'me/down', pushed_at: 'p1' },
          { full_name: 'me/new', pushed_at: 'p1' },
        ],
      },
      '/repos/me/same/actions/workflows': 'same',
      '/repos/me/changed/actions/workflows': {
        body: { workflows: [{ id: 1, state: 'disabled_inactivity' }] },
        etag: 'w2',
      },
      '/repos/me/down/actions/workflows': new Error('boom'),
      '/repos/me/new/actions/workflows': new Error('boom'),
    })
    const state = await jobs.discover(get, prev, [])
    expect(calls).toContainEqual(['/repos/me/same/actions/workflows', 'w1'])
    expect(state.repos['me/same']).toEqual({
      ...prev.repos['me/same'],
      pushedAt: 'p2',
    })
    expect(state.repos['me/changed']).toEqual({
      pushedAt: 'p1',
      workflows: 1,
      active: [],
      workflowsEtag: 'w2',
    })
    expect(state.repos['me/down']).toBe(prev.repos['me/down'])
    expect(Object.keys(state.repos).sort()).toEqual([
      'me/changed',
      'me/down',
      'me/same',
    ])
  })

  it('polls by ETag: an unchanged repo keeps its runs, a changed one is read', async () => {
    const kept = [
      {
        repo: 'me/same',
        workflow: 'CI',
        state: 'failure',
        url: 'u',
        createdAt: '',
      },
    ]
    const state: jobs.GithubState = {
      at: 0,
      hide: '',
      repos: {
        'me/same': repo({ etag: 'r1', runs: kept }),
        'me/moved': repo({ active: [1, 2], etag: 'r1', runs: kept }),
        'me/first': repo({ etag: 'stale' }),
        'me/none': repo({ workflows: 0, active: [] }),
        'me/slopr': repo({ etag: 'r1', runs: kept }),
      },
    }
    const { get, calls } = github({
      '/repos/me/same/actions/runs': 'same',
      '/repos/me/moved/actions/runs': {
        body: {
          workflow_runs: [
            run(1, 'success'),
            run(3, 'failure'),
            run(1, 'failure'),
          ],
        },
        etag: 'r2',
      },
      '/repos/me/first/actions/runs': {
        body: { workflow_runs: [] },
        etag: 'r9',
      },
    })
    const runs = await jobs.pollRuns(get, state, ['slopr'])
    expect(calls).toEqual([
      ['/repos/me/same/actions/runs', 'r1'],
      ['/repos/me/moved/actions/runs', 'r1'],
      ['/repos/me/first/actions/runs', null],
    ])
    expect(runs.map((r) => [r.repo, r.workflow, r.state])).toEqual([
      ['me/same', 'CI', 'failure'],
      ['me/moved', 'wf1', 'success'],
    ])
    expect(state.repos['me/moved']).toMatchObject({ etag: 'r2' })
    expect(state.repos['me/moved']?.runs).toHaveLength(1)
    expect(state.repos['me/first']).toMatchObject({ etag: 'r9', runs: [] })
  })

  it('asks directly for the workflows a full page of runs left out', async () => {
    const state: jobs.GithubState = {
      at: 0,
      hide: '',
      repos: { 'me/busy': repo({ active: [1, 2] }) },
    }
    const { get } = github({
      '/repos/me/busy/actions/runs': {
        body: {
          workflow_runs: Array.from({ length: 100 }, () => run(1, 'success')),
        },
      },
      '/repos/me/busy/actions/workflows/2/runs': {
        body: { workflow_runs: [run(2, 'failure')] },
      },
    })
    const runs = await jobs.pollRuns(get, state)
    expect(runs.map((r) => [r.workflow, r.state])).toEqual([
      ['wf1', 'success'],
      ['wf2', 'failure'],
    ])
  })

  it('makes one unreachable repo a grey row and keeps what it knew', async () => {
    const state: jobs.GithubState = {
      at: 0,
      hide: '',
      repos: {
        'me/ok': repo(),
        'me/lost': repo({ etag: 'r1', runs: [] }),
      },
    }
    const { get } = github({
      '/repos/me/ok/actions/runs': {
        body: { workflow_runs: [run(1, 'success')] },
      },
      '/repos/me/lost/actions/runs': new Error('api.github.com answered 404'),
    })
    const items = jobs.githubItems(await jobs.pollRuns(get, state))
    expect(items.map((i) => [i.text, i.tone])).toEqual([
      ['ok · wf1', 'ok'],
      ['lost · could not read runs', 'muted'],
    ])
    expect(state.repos['me/lost']).toMatchObject({ etag: 'r1' })
  })

  it('fails the service when no repo answers, or the credentials are rejected', async () => {
    const state = (): jobs.GithubState => ({
      at: 0,
      hide: '',
      repos: { 'me/a': repo(), 'me/b': repo() },
    })
    const down = github({
      '/repos/me/a/actions/runs': new Error('offline'),
      '/repos/me/b/actions/runs': new Error('offline'),
    })
    await expect(jobs.pollRuns(down.get, state())).rejects.toThrow('offline')
    const denied = github({
      '/repos/me/a/actions/runs': { body: { workflow_runs: [] } },
      '/repos/me/b/actions/runs': new jobs.SetupNeeded(
        'rejected',
        'gh auth login',
      ),
    })
    await expect(jobs.pollRuns(denied.get, state())).rejects.toThrow('rejected')
  })

  it('discovers when new, stale or the Hide list changed, else not at all', async () => {
    const routes = { '/user/repos': { body: [] } }
    const prev: jobs.GithubState = { at: 1000, hide: 'a', repos: {} }
    const fresh = github(routes)
    expect(await jobs.githubState(fresh.get, prev, ['a'], 1000 + 60_000)).toBe(
      prev,
    )
    expect(fresh.calls).toEqual([])
    for (const [p, hide, now] of [
      [undefined, ['a'], 1000],
      [prev, ['a'], 1000 + 15 * 60_000],
      [prev, ['a', 'b'], 1000],
    ] as const) {
      const gh = github(routes)
      const next = await jobs.githubState(gh.get, p, [...hide], now)
      expect(next).toEqual({ at: now, hide: hide.join(','), repos: {} })
    }
  })

  it('keeps watching what it knew when a discovery fails', async () => {
    const prev: jobs.GithubState = { at: 0, hide: '', repos: {} }
    const down = github({ '/user/repos': new Error('offline') })
    expect(await jobs.githubState(down.get, prev, [], 1e12)).toMatchObject({
      ...prev,
      discoveryError: expect.stringContaining('offline'),
    })
    await expect(
      jobs.githubState(down.get, undefined, [], 1e12),
    ).rejects.toThrow('offline')
    const denied = github({
      '/user/repos': new jobs.SetupNeeded('rejected', 'gh auth login'),
    })
    await expect(jobs.githubState(denied.get, prev, [], 1e12)).rejects.toThrow(
      'rejected',
    )
  })
})

describe('jobs: dagu', () => {
  const dag = (
    name: string,
    status: number,
    extra: Partial<jobs.DaguDag> = {},
  ): jobs.DaguDag => ({
    fileName: name,
    suspended: false,
    dag: { name },
    latestDAGRun: {
      dagRunId: `run-${name}`,
      name,
      status,
      statusLabel: status === 1 ? 'running' : 'x',
      startedAt: '2026-08-19T11:00:00+10:00',
      finishedAt: status === 1 ? '' : '2026-08-19T11:01:00+10:00',
    },
    ...extra,
  })

  it('trims the base URL', () => {
    expect(jobs.daguBase(' https://nas:8443/ ')).toBe('https://nas:8443')
  })

  it('maps run states and links each run', () => {
    const items = jobs.daguItems('https://nas', [
      dag('putio', 4),
      dag('rss', 2),
      dag('youtube', 1),
      dag('partial', 6),
      dag('queued', 5),
    ])
    expect(items.map((i) => [i.text, i.tone, i.hint ?? null])).toEqual([
      ['putio', 'ok', null],
      ['rss', 'error', null],
      ['youtube', 'warn', 'running'],
      ['partial', 'error', null],
      ['queued', 'warn', 'x'],
    ])
    expect(items[0]).toMatchObject({
      at: '2026-08-19T11:01:00+10:00',
      url: 'https://nas/dag-runs/putio/run-putio',
    })
    expect(items[2]?.at).toBe('2026-08-19T11:00:00+10:00')
  })

  it('leaves out suspended, never-run and hidden DAGs', () => {
    const items = jobs.daguItems(
      'https://nas',
      [
        dag('putio', 4),
        dag('old', 2, { suspended: true }),
        dag('youtube-backfill', 0),
        dag('peekay-sync', 4),
        { fileName: 'bare' },
      ],
      ['Peekay-Sync'],
    )
    expect(items.map((i) => i.text)).toEqual(['putio'])
  })

  it('links the DAG page when the run has no id', () => {
    const [item] = jobs.daguItems('https://nas', [
      { fileName: 'a b', dag: { name: 'a b' }, latestDAGRun: { status: 4 } },
    ])
    expect(item?.url).toBe('https://nas/dags/a%20b/')
  })
})

describe('jobs: vercel', () => {
  it('picks the newest production deployment per project and links its inspector', () => {
    const items = jobs.vercelItems(
      [
        {
          name: 'site',
          latestDeployments: [
            {
              id: 'dpl_old',
              readyState: 'READY',
              target: 'production',
              createdAt: NOW - 7200_000,
              alias: ['site.vercel.app', 'site.com'],
            },
            {
              id: 'dpl_new',
              readyState: 'ERROR',
              target: 'production',
              createdAt: NOW - 60_000,
              alias: ['site.com'],
            },
            {
              id: 'dpl_preview',
              readyState: 'READY',
              target: null,
              createdAt: NOW,
            },
          ],
        },
        {
          name: 'other',
          latestDeployments: [
            {
              id: 'dpl_o',
              readyState: 'BUILDING',
              target: 'production',
              createdAt: NOW,
            },
          ],
        },
        { name: 'empty', latestDeployments: [] },
      ],
      'team',
    )
    expect(items).toEqual([
      {
        text: 'site → site.com',
        tone: 'error',
        at: NOW - 60_000,
        url: 'https://vercel.com/team/site/new',
      },
      {
        text: 'other',
        tone: 'warn',
        at: NOW,
        url: 'https://vercel.com/team/other/o',
      },
    ])
  })

  describe('renewing the CLI login', () => {
    const T = 1_795_000_000_000
    const cli = (token: string, expiresAt: number | null) => ({
      token,
      team: null,
      cli: true,
      expiresAt,
    })
    const rejected = () => new jobs.SetupNeeded('rejected', 'vercel login')

    it('renews an expired CLI token before the first request', async () => {
      let stored = cli('old', T / 1000 - 10)
      const renew = vi.fn(async () => {
        stored = cli('new', T / 1000 + 28800)
      })
      const load = vi.fn(async (c: jobs.Credentials) => c.token)
      await expect(
        jobs.withRenewal(() => stored, renew, load, T),
      ).resolves.toBe('new')
      expect(renew).toHaveBeenCalledTimes(1)
      expect(load).toHaveBeenCalledTimes(1)
    })

    it('leaves a live token alone', async () => {
      const renew = vi.fn(async () => {})
      await expect(
        jobs.withRenewal(
          () => cli('live', T / 1000 + 3600),
          renew,
          async (c) => c.token,
          T,
        ),
      ).resolves.toBe('live')
      expect(renew).not.toHaveBeenCalled()
    })

    it('renews once and retries when the API rejects a token with no known expiry', async () => {
      let stored = cli('old', null)
      const renew = vi.fn(async () => {
        stored = cli('new', null)
      })
      const load = vi.fn(async (c: jobs.Credentials) => {
        if (c.token === 'old') throw rejected()
        return c.token
      })
      await expect(
        jobs.withRenewal(() => stored, renew, load, T),
      ).resolves.toBe('new')
      expect(renew).toHaveBeenCalledTimes(1)
      expect(load).toHaveBeenCalledTimes(2)
    })

    it('asks for a fresh login when the CLI cannot renew, without a doomed request', async () => {
      const load = vi.fn(async () => 'never')
      await expect(
        jobs.withRenewal(
          () => cli('old', T / 1000 - 10),
          async () => {},
          load,
          T,
        ),
      ).rejects.toMatchObject({ fix: 'vercel login' })
      expect(load).not.toHaveBeenCalled()
    })

    it('renews at most once when the renewed token is rejected too', async () => {
      let stored = cli('old', T / 1000 - 10)
      const renew = vi.fn(async () => {
        stored = cli('new', T / 1000 + 28800)
      })
      await expect(
        jobs.withRenewal(
          () => stored,
          renew,
          async () => {
            throw rejected()
          },
          T,
        ),
      ).rejects.toMatchObject({ fix: 'vercel login' })
      expect(renew).toHaveBeenCalledTimes(1)
    })

    it('never runs the CLI for a pasted token', async () => {
      const renew = vi.fn(async () => {})
      await expect(
        jobs.withRenewal(
          () => ({ token: 'pasted', team: null, cli: false, expiresAt: null }),
          renew,
          async () => {
            throw rejected()
          },
          T,
        ),
      ).rejects.toMatchObject({ message: 'rejected' })
      expect(renew).not.toHaveBeenCalled()
    })
  })
})
