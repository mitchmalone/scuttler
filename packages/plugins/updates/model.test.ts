import { describe, expect, it } from 'vitest'

import {
  type BrokenFormula,
  DECLINED_SHOWN_SECS,
  GROUP_CAP,
  SUPERSEDED_NOTE,
  type Superseded,
  type UpdateSource,
  type UpdatesReport,
  type UpgradeRun,
  adminRuleMessage,
  approvalLine,
  batchFailures,
  batchHeadline,
  batchLine,
  batchProgress,
  brewBlocked,
  brokenCommand,
  brokenDetail,
  brokenGroups,
  brokenTitle,
  cappedItems,
  cellTone,
  cellVisible,
  checkedAgo,
  countLine,
  dismissedItems,
  dismissedLeft,
  duration,
  explainFailure,
  failedRun,
  hasErrors,
  headline,
  lastLine,
  ledgerRows,
  migrateDetail,
  migrateTitle,
  needsRule,
  rowCommand,
  rowDismissMessage,
  rowSelectable,
  rowUpgradeMessage,
  sourceHeadline,
  sourceLine,
  supersedeMessage,
  supersededAction,
  supersededDetail,
  supersededStatus,
  supersededStatusLabel,
  supersededTitle,
  totalDismissed,
  totalUpdates,
  upgradeBusy,
  upgradeFailed,
  upgradeLine,
  upgradeRunning,
  upgradeStatus,
  upgradeTarget,
} from './model'

const T = 1_800_000_000

const cleanSource: UpdateSource = {
  id: 'pnpm',
  label: 'pnpm',
  upgradeCommand: 'pnpm update -g --latest',
  checkedAt: T,
  error: null,
  items: [],
}

const brewSource: UpdateSource = {
  id: 'brew',
  label: 'Homebrew',
  upgradeCommand: 'brew upgrade',
  checkedAt: T,
  error: null,
  items: [
    {
      name: 'gcc',
      installed: '16.1.0',
      available: '16.2.0',
      upgradeCommand: 'brew upgrade gcc',
    },
    {
      name: 'vips',
      installed: '8.18.5_1',
      available: '8.18.6',
      upgradeCommand: 'brew upgrade vips',
    },
    {
      name: 'repobar',
      installed: '0.6.1',
      available: '0.8.7',
      kind: 'cask',
      upgradeCommand: 'brew upgrade --cask repobar',
    },
  ],
}

const masSource: UpdateSource = {
  id: 'mas',
  label: 'App Store',
  upgradeCommand: 'mas upgrade',
  checkedAt: T,
  error: null,
  items: [
    {
      name: 'Xcode',
      installed: '26.0',
      available: '26.1',
      upgradeCommand: 'mas upgrade 497799835',
    },
  ],
}

const miseSource: UpdateSource = {
  id: 'mise',
  label: 'mise',
  upgradeCommand: 'mise upgrade',
  checkedAt: T,
  error: 'registry timed out',
  items: [],
}

/** brew as `updates.rs` reports it once `beeper/tap/cli` is dismissed: out of
 * `items`, into `dismissed`, the source's command reduced to what is pending. */
const brewWithDismissed: UpdateSource = {
  ...brewSource,
  upgradeCommand: 'brew upgrade gcc && brew upgrade vips',
  items: brewSource.items.filter((i) => i.name !== 'repobar'),
  dismissed: [
    {
      name: 'beeper/tap/cli',
      installed: '0.6.2',
      available: '0.6.3',
      upgradeCommand: 'brew upgrade beeper/tap/cli',
      dismissedUntil: T + 23 * 3600,
    },
  ],
}

function report(overrides: Partial<UpdatesReport> = {}): UpdatesReport {
  return {
    generatedAt: T,
    refreshing: false,
    sources: [brewSource, masSource, cleanSource, miseSource],
    ...overrides,
  }
}

const run = (overrides: Partial<UpgradeRun> = {}): UpgradeRun => ({
  source: 'brew',
  item: null,
  command: 'brew upgrade',
  startedAt: T,
  finishedAt: 0,
  exitCode: null,
  cancelled: false,
  tail: [],
  ...overrides,
})

describe('updates model', () => {
  describe('totalUpdates / countLine', () => {
    it('sums items across every source', () => {
      expect(totalUpdates(report())).toBe(4)
      expect(countLine(4)).toBe('4 updates')
      expect(countLine(1)).toBe('1 update')
    })

    it('is zero when every source is clean', () => {
      expect(totalUpdates(report({ sources: [cleanSource] }))).toBe(0)
      expect(countLine(0)).toBe('up to date')
    })
  })

  describe('hasErrors', () => {
    it('is true when any source errored', () => {
      expect(hasErrors(report())).toBe(true)
    })

    it('is false when no source errored', () => {
      expect(hasErrors(report({ sources: [brewSource, cleanSource] }))).toBe(
        false,
      )
    })
  })

  describe('cellVisible', () => {
    it('is hidden for a null report', () => {
      expect(cellVisible(null)).toBe(false)
    })

    it('is hidden when generatedAt is 0 (never checked)', () => {
      expect(cellVisible(report({ generatedAt: 0 }))).toBe(false)
    })

    it('is hidden when every source is clean and error-free', () => {
      expect(cellVisible(report({ sources: [cleanSource] }))).toBe(false)
    })

    it('stays while an upgrade runs, even with nothing left pending', () => {
      expect(
        cellVisible(report({ sources: [cleanSource], upgrade: run() })),
      ).toBe(true)
    })

    it('is visible when a source has updates', () => {
      expect(cellVisible(report({ sources: [brewSource] }))).toBe(true)
    })

    it('is visible when a source errored, even with no updates', () => {
      expect(cellVisible(report({ sources: [miseSource] }))).toBe(true)
    })
  })

  describe('cellTone', () => {
    it('is warn when any source errored', () => {
      expect(cellTone(report())).toBe('warn')
    })

    it('is normal when nothing errored', () => {
      expect(cellTone(report({ sources: [brewSource] }))).toBe('normal')
    })
  })

  describe('sourceLine', () => {
    it('shows the count when updates exist', () => {
      expect(sourceLine(brewSource)).toBe('Homebrew · 3')
    })

    it('shows "up to date" when clean', () => {
      expect(sourceLine(cleanSource)).toBe('pnpm · up to date')
    })

    it('shows the error when a source errored', () => {
      expect(sourceLine(miseSource)).toBe('mise · error: registry timed out')
    })
  })

  describe('checkedAgo', () => {
    it('says never checked at 0', () => {
      expect(checkedAgo(0, T + 100)).toBe('never checked')
    })

    it('says just now under a minute', () => {
      expect(checkedAgo(T, T + 30)).toBe('checked just now')
    })

    it('says minutes under an hour', () => {
      expect(checkedAgo(T, T + 720)).toBe('checked 12 min ago')
    })

    it('says hours at or beyond an hour', () => {
      expect(checkedAgo(T, T + 10_800)).toBe('checked 3 h ago')
    })
  })

  describe('ledgerRows', () => {
    it('is a band per source, its items sorted by name, clean sources folded', () => {
      const rows = ledgerRows(report())
      expect(rows.map((r) => r.kind)).toEqual([
        'band',
        'item',
        'item',
        'item',
        'band',
        'item',
        'clean',
        'band',
        'error',
      ])
      expect(
        rows.flatMap((r) => (r.kind === 'item' ? [r.item.name] : [])),
      ).toEqual(['gcc', 'repobar', 'vips', 'Xcode'])
      expect(rows[6]).toEqual({ kind: 'clean', source: cleanSource })
      expect(rows[8]).toEqual({
        kind: 'error',
        source: miseSource,
        error: 'registry timed out',
      })
    })

    it('caps a long group with a "+N more" row until expanded', () => {
      const many: UpdateSource = {
        ...brewSource,
        items: Array.from({ length: GROUP_CAP + 5 }, (_, i) => ({
          name: `pkg-${String(i).padStart(2, '0')}`,
          installed: '1',
          available: '2',
          upgradeCommand: `brew upgrade pkg-${i}`,
        })),
      }
      const capped = ledgerRows(report({ sources: [many] }))
      expect(capped.filter((r) => r.kind === 'item')).toHaveLength(GROUP_CAP)
      expect(capped.at(-1)).toMatchObject({ kind: 'more', hidden: 5 })
      const open = ledgerRows(report({ sources: [many] }), new Set(['brew']))
      expect(open.filter((r) => r.kind === 'item')).toHaveLength(GROUP_CAP + 5)
      expect(open.some((r) => r.kind === 'more')).toBe(false)
    })

    it('only items, the more row and an error row take the cursor', () => {
      for (const row of ledgerRows(report())) {
        expect(rowSelectable(row)).toBe(
          row.kind === 'item' || row.kind === 'more' || row.kind === 'error',
        )
      }
    })

    it('a row knows its command and its message', () => {
      const [band, gcc] = ledgerRows(report({ sources: [brewSource] }))
      expect(rowCommand(band!)).toBe('brew upgrade')
      expect(rowUpgradeMessage(band!)).toEqual({ upgrade: 'brew' })
      expect(rowCommand(gcc!)).toBe('brew upgrade gcc')
      expect(rowUpgradeMessage(gcc!)).toEqual({ upgrade: 'brew', item: 'gcc' })
      const [, err] = ledgerRows(report({ sources: [miseSource] }))
      expect(rowUpgradeMessage(err!)).toEqual({ upgrade: 'mise' })
      expect(
        rowUpgradeMessage({ kind: 'clean', source: cleanSource }),
      ).toBeNull()
      expect(
        rowUpgradeMessage({ kind: 'more', source: brewSource, hidden: 3 }),
      ).toBeNull()
    })

    it('a root source without its rule asks for the rule, then the upgrade', () => {
      const unruled: UpdateSource = { ...masSource, admin: 'needsRule' }
      const [band, xcode] = ledgerRows(report({ sources: [unruled] }))
      expect(needsRule(unruled)).toBe(true)
      expect(needsRule(masSource)).toBe(false)
      expect(rowUpgradeMessage(band!)).toEqual(
        adminRuleMessage({ upgrade: 'mas' }),
      )
      expect(rowUpgradeMessage(xcode!)).toEqual({
        sudoers: 'on',
        then: { upgrade: 'mas', item: 'Xcode' },
      })
      // c still copies the upgrade command: nothing tells anyone to open a terminal.
      expect(rowCommand(band!)).toBe('mas upgrade')
      expect(rowCommand(xcode!)).toBe('mas upgrade 497799835')
      // With the rule the same rows run as any other.
      const ruled: UpdateSource = { ...masSource, admin: 'ready' }
      const [, ready] = ledgerRows(report({ sources: [ruled] }))
      expect(rowUpgradeMessage(ready!)).toEqual({
        upgrade: 'mas',
        item: 'Xcode',
      })
      expect(rowCommand(ready!)).toBe('mas upgrade 497799835')
    })

    it('headline counts updates and the managers holding them', () => {
      expect(headline(report())).toBe('4 updates · 2 managers')
      expect(headline(report({ sources: [masSource] }))).toBe(
        '1 update · 1 manager',
      )
      expect(headline(report({ sources: [cleanSource] }))).toBe('up to date')
    })
  })

  describe('approvalLine', () => {
    it('says what the sheet waits for, by source label', () => {
      const r = report({
        approval: { state: 'pending', sources: ['mas'], detail: '', at: T },
      })
      expect(approvalLine(r, T + 5)).toEqual({
        text: 'App Store: approve with Touch ID, Apple Watch or your password',
        state: 'pending',
      })
    })

    it('says what the admin dialog wants while it is up', () => {
      const r = report({
        approval: {
          state: 'pending',
          sources: ['mas'],
          detail: 'type your Mac password in the dialog',
          at: T,
        },
      })
      expect(approvalLine(r, T + 5)).toEqual({
        text: 'App Store: type your Mac password in the dialog',
        state: 'pending',
      })
    })

    it('says why nothing ran after a refusal, then lets it go', () => {
      const r = report({
        approval: {
          state: 'declined',
          sources: ['mas'],
          detail: 'not approved',
          at: T,
        },
      })
      expect(approvalLine(r, T + 5)).toEqual({
        text: 'App Store skipped · not approved',
        state: 'declined',
      })
      expect(approvalLine(r, T + DECLINED_SHOWN_SECS + 1)).toBeNull()
      expect(approvalLine(report(), T)).toBeNull()
    })
  })

  describe('cappedItems', () => {
    it('caps the list and counts the rest', () => {
      expect(cappedItems(brewSource, 2)).toMatchObject({
        shown: [{ name: 'gcc' }, { name: 'repobar' }],
        more: 1,
      })
      expect(cappedItems(brewSource, 5).more).toBe(0)
    })
  })

  describe('upgradeStatus', () => {
    it('is idle with nothing running', () => {
      expect(upgradeStatus(report(), 'brew', 'gcc')).toBe('idle')
      expect(upgradeStatus(report(), 'brew')).toBe('idle')
    })

    it('is running for the current job and everything a source job covers', () => {
      const r = report({
        upgrade: run({ item: 'gcc', command: 'brew upgrade gcc' }),
      })
      expect(upgradeStatus(r, 'brew', 'gcc')).toBe('running')
      expect(upgradeStatus(r, 'brew', 'vips')).toBe('idle')
      expect(upgradeStatus(r, 'brew')).toBe('running')
      const whole = report({ upgrade: run() })
      expect(upgradeStatus(whole, 'brew', 'vips')).toBe('running')
      expect(upgradeStatus(whole, 'mas', 'Xcode')).toBe('idle')
    })

    it('is queued while a job waits', () => {
      const r = report({
        upgrade: run({ item: 'gcc' }),
        queue: [
          { source: 'brew', item: 'vips', command: 'brew upgrade vips' },
          { source: 'mas', item: null, command: 'mas upgrade' },
        ],
      })
      expect(upgradeStatus(r, 'brew', 'vips')).toBe('queued')
      expect(upgradeStatus(r, 'mas', 'Xcode')).toBe('queued')
      expect(upgradeStatus(r, 'mas')).toBe('queued')
      expect(upgradeBusy(r)).toBe(true)
    })

    it('keeps failed across a re-check, clears done once the source is re-checked', () => {
      const done = run({ item: 'gcc', finishedAt: T + 10, exitCode: 0 })
      const failed = run({ item: 'vips', finishedAt: T + 20, exitCode: 1 })
      const r = report({ upgrade: failed, recent: [done] })
      expect(upgradeStatus(r, 'brew', 'gcc')).toBe('done')
      expect(upgradeStatus(r, 'brew', 'vips')).toBe('failed')
      expect(upgradeStatus(r, 'brew', 'repobar')).toBe('idle')
      const rechecked = report({
        upgrade: failed,
        recent: [done],
        // The re-check no longer lists gcc: the upgrade took.
        sources: [
          {
            ...brewSource,
            checkedAt: T + 30,
            items: brewSource.items.filter((i) => i.name !== 'gcc'),
          },
        ],
      })
      expect(upgradeStatus(rechecked, 'brew', 'gcc')).toBe('idle')
      expect(upgradeStatus(rechecked, 'brew', 'vips')).toBe('failed')
      expect(failedRun(rechecked, 'brew', 'vips')).toBe(failed)
      expect(failedRun(rechecked, 'brew', 'gcc')).toBeNull()
    })

    it('a cancelled run leaves the row idle', () => {
      const r = report({
        upgrade: run({ item: 'gcc', finishedAt: T + 10, cancelled: true }),
      })
      expect(upgradeStatus(r, 'brew', 'gcc')).toBe('idle')
    })
  })

  describe('sourceHeadline', () => {
    it('prefers the runner status, then error, clean, count', () => {
      expect(sourceHeadline(report(), brewSource)).toEqual({
        text: '3',
        status: 'pending',
      })
      expect(sourceHeadline(report(), cleanSource)).toEqual({
        text: 'up to date',
        status: 'clean',
      })
      expect(sourceHeadline(report(), miseSource)).toEqual({
        text: 'check failed',
        status: 'error',
      })
      expect(
        sourceHeadline(report({ upgrade: run({ item: 'gcc' }) }), brewSource),
      ).toEqual({ text: 'upgrading…', status: 'running' })
    })
  })

  describe('batch', () => {
    it('is null until something was queued', () => {
      expect(batchProgress(report())).toBeNull()
      expect(batchProgress(report({ batch: { done: 0, total: 0 } }))).toBeNull()
      expect(batchProgress(report({ batch: { done: 1, total: 3 } }))).toEqual({
        done: 1,
        total: 3,
      })
      expect(batchLine({ done: 1, total: 3 })).toBe('1 of 3')
      expect(batchLine({ done: 4, total: 3 })).toBe('3 of 3')
      expect(batchLine({ done: 3, total: 3, failed: 1 })).toBe(
        '3 of 3 · 1 failed',
      )
    })

    it('headlines a finished batch with who failed', () => {
      const brewFail = run({
        finishedAt: T + 3,
        startedAt: T + 1,
        exitCode: 1,
        tail: ['Error: bin/beeper'],
      })
      const masOk = run({
        source: 'mas',
        command: 'mas upgrade',
        startedAt: T + 3,
        finishedAt: T + 4,
        exitCode: 0,
      })
      const miseOk = run({
        source: 'mise',
        command: 'mise upgrade',
        startedAt: T + 4,
        finishedAt: T + 9,
        exitCode: 0,
      })
      const batch = { done: 3, total: 3, failed: 1, startedAt: T + 1 }
      const r = report({ upgrade: miseOk, recent: [brewFail, masOk], batch })
      expect(batchFailures(r)).toEqual([brewFail])
      expect(batchHeadline(r, batch)).toBe('2 upgraded · Homebrew failed')
      expect(lastLine(brewFail)).toBe('Error: bin/beeper')
      const clean = report({
        upgrade: miseOk,
        recent: [masOk],
        batch: { ...batch, failed: 0 },
      })
      expect(batchHeadline(clean, { ...batch, failed: 0 })).toBe('3 upgraded')
      // An older failure from a previous batch does not count.
      const stale = report({
        upgrade: miseOk,
        recent: [{ ...brewFail, startedAt: T - 50, finishedAt: T - 40 }, masOk],
        batch,
      })
      expect(batchFailures(stale)).toEqual([])
    })
  })

  describe('upgrade run', () => {
    it('knows when a run is in flight', () => {
      expect(upgradeRunning(null)).toBe(false)
      expect(upgradeRunning(report())).toBe(false)
      expect(upgradeRunning(report({ upgrade: run() }))).toBe(true)
      expect(
        upgradeRunning(report({ upgrade: run({ finishedAt: T + 10 }) })),
      ).toBe(false)
    })

    it('names the target by package, source label, or "everything"', () => {
      expect(upgradeTarget(report(), run())).toBe('Homebrew')
      expect(upgradeTarget(report(), run({ item: 'gcc' }))).toBe('gcc')
      expect(upgradeTarget(report(), run({ source: 'all' }))).toBe('everything')
    })

    it('formats durations tersely', () => {
      expect(duration(3)).toBe('3s')
      expect(duration(72)).toBe('1 min 12s')
      expect(duration(7500)).toBe('2 h 5 min')
      expect(duration(-4)).toBe('0s')
    })

    it('headlines running, succeeded, failed, killed and cancelled runs', () => {
      const r = report()
      expect(upgradeLine(r, run(), T + 12)).toBe('upgrading Homebrew · 12s')
      expect(upgradeLine(r, run({ item: 'gcc' }), T + 12)).toBe(
        'upgrading gcc · 12s',
      )
      expect(upgradeLine(r, run({ finishedAt: T + 63, exitCode: 0 }), 0)).toBe(
        'Homebrew upgraded · 1 min 3s',
      )
      expect(upgradeLine(r, run({ finishedAt: T + 1, exitCode: 1 }), 0)).toBe(
        'Homebrew upgrade failed · exit 1',
      )
      expect(upgradeLine(r, run({ finishedAt: T + 1 }), 0)).toBe(
        'Homebrew upgrade failed · killed',
      )
      expect(
        upgradeLine(r, run({ finishedAt: T + 1, cancelled: true }), 0),
      ).toBe('Homebrew upgrade cancelled')
    })

    it('flags failures but not cancels or running', () => {
      expect(upgradeFailed(run())).toBe(false)
      expect(upgradeFailed(run({ finishedAt: 1, exitCode: 0 }))).toBe(false)
      expect(upgradeFailed(run({ finishedAt: 1, exitCode: 2 }))).toBe(true)
      expect(upgradeFailed(run({ finishedAt: 1, cancelled: true }))).toBe(false)
    })
  })

  describe('dismissed packages', () => {
    it('are counted apart and listed by name', () => {
      expect(totalDismissed(report())).toBe(0)
      const r = report({ sources: [brewWithDismissed, cleanSource] })
      expect(totalUpdates(r)).toBe(2)
      expect(totalDismissed(r)).toBe(1)
      expect(dismissedItems(brewWithDismissed).map((i) => i.name)).toEqual([
        'beeper/tap/cli',
      ])
      expect(dismissedItems(cleanSource)).toEqual([])
    })

    it('close their group as dim rows, even under a clean band', () => {
      const rows = ledgerRows(report({ sources: [brewWithDismissed] }))
      expect(rows.map((r) => r.kind)).toEqual([
        'band',
        'item',
        'item',
        'dismissed',
      ])
      const last = rows.at(-1)!
      expect(rowSelectable(last)).toBe(true)
      expect(rowCommand(last)).toBe('brew upgrade beeper/tap/cli')
      expect(rowUpgradeMessage(last)).toEqual({
        restore: 'brew',
        item: 'beeper/tap/cli',
      })
      const allAside = ledgerRows(
        report({
          sources: [{ ...brewWithDismissed, items: [], upgradeCommand: '' }],
        }),
      )
      expect(allAside.map((r) => r.kind)).toEqual(['clean', 'dismissed'])
    })

    it('d puts a pending package aside for a day and brings a dismissed one back', () => {
      const [band, gcc, , aside] = ledgerRows(
        report({ sources: [brewWithDismissed] }),
      )
      expect(rowDismissMessage(gcc!)).toEqual({
        dismiss: 'brew',
        item: 'gcc',
        hours: 24,
      })
      expect(rowDismissMessage(aside!)).toEqual({
        restore: 'brew',
        item: 'beeper/tap/cli',
      })
      expect(rowDismissMessage(band!)).toBeNull()
    })

    it('show in the headline and read how long they have left', () => {
      expect(headline(report({ sources: [brewWithDismissed] }))).toBe(
        '2 updates · 1 manager · 1 dismissed',
      )
      expect(
        headline(report({ sources: [{ ...brewWithDismissed, items: [] }] })),
      ).toBe('up to date · 1 dismissed')
      expect(dismissedLeft(T + 23 * 3600, T)).toBe('23 h left')
      expect(dismissedLeft(T + 90 * 60, T)).toBe('2 h left')
      expect(dismissedLeft(T + 40 * 60, T)).toBe('40 min left')
      expect(dismissedLeft(T + 30, T)).toBe('lapsing')
      expect(dismissedLeft(T - 5, T)).toBe('lapsing')
    })

    it('leave the cell and card counts alone when a source is all dismissed', () => {
      const r = report({
        sources: [{ ...brewWithDismissed, items: [], upgradeCommand: '' }],
      })
      expect(cellVisible(r)).toBe(false)
      expect(sourceHeadline(r, r.sources[0]!)).toEqual({
        text: 'up to date',
        status: 'clean',
      })
    })
  })

  describe('renamed Homebrew formulae', () => {
    const stuck: UpdateSource = {
      ...brewSource,
      items: [],
      error: 'brew migrate cloudflare-wrangler',
      migrations: [{ from: 'cloudflare-wrangler', to: 'wrangler' }],
    }
    const rows = () => ledgerRows(report({ sources: [stuck, masSource] }))

    it('puts a migrate row first, in place of the failed check', () => {
      const kinds = rows().map((r) => r.kind)
      expect(kinds[0]).toBe('migrate')
      expect(kinds).not.toContain('error')
      expect(rows()[0]).toMatchObject({
        kind: 'migrate',
        migration: { from: 'cloudflare-wrangler', to: 'wrangler' },
      })
    })

    it('says what happened and runs brew migrate on enter', () => {
      const row = rows()[0]!
      expect(rowSelectable(row)).toBe(true)
      expect(rowUpgradeMessage(row)).toEqual({ migrate: 'cloudflare-wrangler' })
      expect(rowCommand(row)).toBe('brew migrate cloudflare-wrangler')
      if (row.kind !== 'migrate') throw new Error('not a migrate row')
      expect(migrateTitle(row.migration)).toBe(
        'cloudflare-wrangler was renamed to wrangler',
      )
      expect(migrateDetail()).toMatch(/Homebrew checks nothing until/)
    })

    it('keeps the error row when the failure is something else', () => {
      const plain = ledgerRows(
        report({ sources: [{ ...stuck, migrations: [] }] }),
      )
      expect(plain.map((r) => r.kind)).toEqual(['band', 'error'])
    })
  })

  describe('broken Homebrew links', () => {
    const half = (name: string): BrokenFormula => ({
      name,
      missing: '2.0',
      kegs: ['1.0'],
      links: [
        `/opt/homebrew/opt/${name}`,
        `/opt/homebrew/var/homebrew/linked/${name}`,
      ],
    })
    const stale: BrokenFormula = {
      name: 'powerlevel10k',
      missing: '1.21.0',
      kegs: [],
      links: ['/opt/homebrew/var/homebrew/linked/powerlevel10k'],
    }
    const names = ['luajit', 'mole', 'ruby', 'wireshark', 'docker-buildx']
    const brokenBrew: UpdateSource = {
      ...brewSource,
      broken: [...names.map(half), stale],
    }
    const broken = report({ sources: [brokenBrew, masSource, cleanSource] })

    it('splits into what a fix repairs and what is only debris, repairable first', () => {
      const groups = brokenGroups(broken)
      expect(groups.map((g) => g.class)).toEqual(['repairable', 'stale'])
      expect(groups[0]!.formulae).toHaveLength(5)
      expect(groups[1]!.formulae).toEqual([stale])
      expect(brokenGroups(report())).toEqual([])
    })

    it('says how many, names a few, and why it matters', () => {
      const [fix, debris] = brokenGroups(broken)
      expect(brokenTitle(fix!)).toBe('5 formulae half-upgraded')
      expect(brokenDetail(fix!)).toBe(
        'luajit, mole, ruby, wireshark +1 · Homebrew upgrades fail until this is fixed',
      )
      expect(brokenTitle(debris!)).toBe('1 leftover Homebrew link')
      expect(brokenDetail(debris!)).toBe(
        'powerlevel10k · not installed any more',
      )
      const one = brokenGroups(
        report({ sources: [{ ...brewSource, broken: [half('luajit')] }] }),
      )[0]!
      expect(brokenTitle(one)).toBe('1 formula half-upgraded')
    })

    it('copies the exact removal, links quoted for a shell', () => {
      const [, debris] = brokenGroups(broken)
      expect(brokenCommand(debris!)).toBe(
        "rm '/opt/homebrew/var/homebrew/linked/powerlevel10k'",
      )
      const [fix] = brokenGroups(
        report({ sources: [{ ...brewSource, broken: [half('luajit')] }] }),
      )
      expect(brokenCommand(fix!)).toBe(
        "rm '/opt/homebrew/opt/luajit' '/opt/homebrew/var/homebrew/linked/luajit'",
      )
    })

    it('puts the fix rows above every package, selectable, sending the repair', () => {
      const rows = ledgerRows(broken)
      expect(rows.slice(0, 2).map((r) => r.kind)).toEqual(['broken', 'broken'])
      expect(rows[2]!.kind).toBe('band')
      expect(rowSelectable(rows[0]!)).toBe(true)
      expect(rowUpgradeMessage(rows[0]!)).toEqual({ repairLinks: 'repairable' })
      expect(rowUpgradeMessage(rows[1]!)).toEqual({ repairLinks: 'stale' })
      expect(rowDismissMessage(rows[0]!)).toBeNull()
      expect(rowCommand(rows[1]!)).toContain('rm ')
    })

    it('shows the cell, in the warn tone, even with nothing to upgrade', () => {
      const only = report({
        sources: [{ ...cleanSource, id: 'brew', broken: [half('luajit')] }],
      })
      expect(cellVisible(only)).toBe(true)
      expect(cellTone(only)).toBe('warn')
    })

    it('blocks Homebrew upgrades only while something repairable is broken', () => {
      expect(brewBlocked(brokenBrew)).toBe(true)
      expect(brewBlocked({ ...brewSource, broken: [stale] })).toBe(false)
      expect(brewBlocked(brewSource)).toBe(false)
    })

    it("explains brew's error line and passes anything else through", () => {
      expect(
        explainFailure(
          'Error: /opt/homebrew/Cellar/docker-buildx/0.39.1 is not a directory',
        ),
      ).toBe(
        'docker-buildx is half-upgraded: its links point at 0.39.1, which was never installed',
      )
      expect(explainFailure('Error: no bottle available')).toBe(
        'Error: no bottle available',
      )
    })
  })

  describe('a run that exits 0 but leaves the package outdated', () => {
    const finished = run({ finishedAt: T + 100, exitCode: 0 })

    it('reads not upgraded once the re-check still lists it', () => {
      const r = report({
        sources: [{ ...brewSource, checkedAt: T + 101 }],
        recent: [finished],
      })
      expect(upgradeStatus(r, 'brew', 'gcc')).toBe('unchanged')
      // The band speaks for the source, not for one package.
      expect(upgradeStatus(r, 'brew')).toBe('idle')
    })

    it('reads upgraded until the re-check lands, and lets go after an hour', () => {
      const before = report({ recent: [finished] })
      expect(upgradeStatus(before, 'brew', 'gcc')).toBe('done')
      const later = report({
        sources: [{ ...brewSource, checkedAt: T + 100 + 3601 }],
        recent: [finished],
      })
      expect(upgradeStatus(later, 'brew', 'gcc')).toBe('idle')
    })
  })

  describe('superseded apps', () => {
    const pages: Superseded = {
      key: 'Pages 14.5',
      name: 'Pages',
      oldId: 409201541,
      oldVersion: '14.5',
      newName: 'Pages',
      newId: 361309726,
      newVersion: '16.0',
      action: 'remove',
      paid: false,
      path: '/Applications/Pages.app',
      bundleId: 'com.apple.iWork.Pages',
      running: false,
      command: 'sudo mas uninstall 409201541',
    }
    const keynote: Superseded = {
      ...pages,
      key: 'Keynote 14.5',
      name: 'Keynote',
      oldId: 409183694,
      newName: 'Keynote',
      newId: 361285480,
      action: 'switch',
      path: '/Applications/Keynote.app',
      command: 'sudo mas install 361285480 && sudo mas uninstall 409183694',
    }
    const beta: Superseded = {
      key: 'Xcode-beta 27.0',
      name: 'Xcode-beta',
      oldId: null,
      oldVersion: '27.0',
      newName: 'Xcode',
      newId: 497799835,
      newVersion: '27.2',
      action: 'trash',
      paid: false,
      path: '/Applications/Xcode-beta.app',
      bundleId: 'com.apple.dt.Xcode',
      running: false,
      command: "open -R '/Applications/Xcode-beta.app'",
    }
    const mas = (overrides: Partial<UpdateSource> = {}): UpdateSource => ({
      ...masSource,
      admin: 'ready',
      replaceAdmin: 'ready',
      superseded: [keynote, pages, beta],
      ...overrides,
    })
    const switching = (overrides: Partial<UpgradeRun> = {}): UpgradeRun =>
      run({
        source: 'superseded',
        item: 'Keynote 14.5',
        command: 'sudo -n mas install …',
        ...overrides,
      })

    it('says which version replaces which, naming the old app when it differs', () => {
      expect(supersededTitle(pages)).toBe('Pages 16.0 replaces 14.5')
      expect(supersededTitle(beta)).toBe('Xcode 27.2 replaces Xcode-beta 27.0')
    })

    it('lists them as rows of their own after the App Store group', () => {
      const rows = ledgerRows(report({ sources: [brewSource, mas()] }))
      expect(rows.map((r) => r.kind)).toEqual([
        'band',
        'item',
        'item',
        'item',
        'band',
        'item',
        'superseded',
        'superseded',
        'superseded',
      ])
      expect(rows.slice(6).every(rowSelectable)).toBe(true)
    })

    it('shows them under an App Store that is otherwise up to date', () => {
      const rows = ledgerRows(report({ sources: [mas({ items: [] })] }))
      expect(rows.map((r) => r.kind)).toEqual([
        'clean',
        'superseded',
        'superseded',
        'superseded',
      ])
    })

    it('leaves the counts, the cell and upgrade-everything alone', () => {
      const with_ = report({ sources: [mas({ items: [] })] })
      const without = report({ sources: [{ ...masSource, items: [] }] })
      expect(totalUpdates(with_)).toBe(0)
      expect(headline(with_)).toBe(headline(without))
      expect(cellVisible(with_)).toBe(false)
      expect(cellTone(with_)).toBe('normal')
      expect(sourceLine(mas({ items: [] }))).toBe('App Store · up to date')
      // The group's own upgrade-all and a package's ↵ send what they did.
      const rows = ledgerRows(report({ sources: [mas()] }))
      expect(rowUpgradeMessage(rows[0]!)).toEqual({ upgrade: 'mas' })
      expect(rowUpgradeMessage(rows[1]!)).toEqual({
        upgrade: 'mas',
        item: 'Xcode',
      })
    })

    it('sends one supersede message per row, by key, and copies the manual command', () => {
      const rows = ledgerRows(report({ sources: [mas()] })).filter(
        (r) => r.kind === 'superseded',
      )
      expect(rows.map(rowUpgradeMessage)).toEqual([
        { supersede: 'Keynote 14.5' },
        { supersede: 'Pages 14.5' },
        { supersede: 'Xcode-beta 27.0' },
      ])
      expect(rows.map(rowCommand)).toEqual([
        keynote.command,
        pages.command,
        beta.command,
      ])
      expect(rows.map(rowDismissMessage)).toEqual([null, null, null])
    })

    it('labels the one action by what it does', () => {
      expect(supersededAction(mas(), keynote)).toBe('switch')
      expect(supersededAction(mas(), pages)).toBe('remove 14.5')
      expect(supersededAction(mas(), beta)).toBe('move to Trash')
    })

    it('says what will happen, and that preferences may not carry over', () => {
      const r = report({ sources: [mas()] })
      expect(supersededDetail(r, mas(), keynote)).toEqual({
        text: `installs 16.0, then removes 14.5 · ${SUPERSEDED_NOTE}`,
        tone: 'normal',
      })
      expect(supersededDetail(r, mas(), pages)).toEqual({
        text: `16.0 is installed; removes 14.5 · ${SUPERSEDED_NOTE}`,
        tone: 'normal',
      })
      expect(SUPERSEDED_NOTE).toMatch(/preferences may not carry over/)
      expect(SUPERSEDED_NOTE).toMatch(/documents are unaffected/)
      expect(supersededDetail(r, mas(), beta)).toEqual({
        text: 'moves Xcode-beta 27.0 to the Trash · nothing to install',
        tone: 'normal',
      })
    })

    it('asks the user to quit a running old app and still sends the same message', () => {
      const open = { ...pages, running: true }
      const source = mas({ superseded: [open] })
      const r = report({ sources: [source] })
      expect(supersededDetail(r, source, open)).toEqual({
        text: 'Pages 14.5 is open · quit it, then ↵ again',
        tone: 'error',
      })
      // Rust looks again on every press; the row never offers to quit it.
      expect(supersedeMessage(source, open)).toEqual({
        supersede: 'Pages 14.5',
      })
      expect(supersededAction(source, open)).toBe('remove 14.5')
    })

    it('asks for admin once more when the rule predates replacing', () => {
      const source = mas({ replaceAdmin: 'needsRule' })
      const r = report({ sources: [source] })
      expect(needsRule(source)).toBe(false)
      expect(supersededAction(source, pages)).toBe('allow')
      expect(supersededDetail(r, source, pages).text).toBe(
        'needs admin once more, to replace apps · ↵ asks for your Mac password',
      )
      expect(supersedeMessage(source, pages)).toEqual({
        sudoers: 'on',
        then: { supersede: 'Pages 14.5' },
      })
      // The Trash needs no root: no rule, no dialog.
      expect(supersededAction(source, beta)).toBe('move to Trash')
      expect(supersedeMessage(source, beta)).toEqual({
        supersede: 'Xcode-beta 27.0',
      })
      // Updates under the old rule upgrade as they did.
      const rows = ledgerRows(r)
      expect(rowUpgradeMessage(rows[1]!)).toEqual({
        upgrade: 'mas',
        item: 'Xcode',
      })
    })

    it('never tries to get a paid replacement, and says to buy it first', () => {
      const paid = { ...keynote, paid: true }
      const source = mas({ superseded: [paid] })
      expect(
        supersededDetail(report({ sources: [source] }), source, paid).text,
      ).toBe(
        '16.0 is a paid app: buy it in the App Store, then ↵ installs it and removes 14.5',
      )
    })

    it('follows its own job through the runner without touching the App Store band', () => {
      const queued = report({
        sources: [mas()],
        queue: [{ source: 'superseded', item: 'Keynote 14.5', command: '' }],
      })
      expect(supersededStatus(queued, keynote)).toBe('queued')
      expect(supersededStatus(queued, pages)).toBe('idle')
      const running = report({ sources: [mas()], upgrade: switching() })
      expect(supersededStatus(running, keynote)).toBe('running')
      expect(supersededStatusLabel(keynote, 'running')).toBe('replacing…')
      expect(supersededStatusLabel(pages, 'running')).toBe('removing…')
      expect(supersededStatusLabel(keynote, 'done')).toBe('replaced')
      expect(supersededStatusLabel(pages, 'done')).toBe('removed')
      expect(upgradeStatus(running, 'mas')).toBe('idle')
      expect(upgradeStatus(running, 'mas', 'Xcode')).toBe('idle')
      expect(upgradeLine(running, switching(), T + 12)).toBe(
        'replacing Keynote 14.5 · 12s',
      )
      expect(
        upgradeLine(
          running,
          switching({ finishedAt: T + 63, exitCode: 0 }),
          T + 70,
        ),
      ).toBe('Keynote 14.5 replaced · 1 min 3s')
    })

    it('says the old app was left in place when the switch fails', () => {
      const failed = switching({
        finishedAt: T + 60,
        exitCode: 1,
        tail: [
          'App Store app 361285480 is not installed: 409183694 left in place',
        ],
      })
      const r = report({ sources: [mas()], recent: [failed] })
      expect(supersededStatus(r, keynote)).toBe('failed')
      expect(supersededDetail(r, mas(), keynote)).toEqual({
        text: 'App Store app 361285480 is not installed: 409183694 left in place · Keynote 14.5 is still installed',
        tone: 'error',
      })
      expect(upgradeLine(r, failed, T + 70)).toBe(
        'replacing Keynote 14.5 failed · exit 1',
      )
      expect(
        upgradeLine(r, switching({ finishedAt: T + 5, cancelled: true }), T),
      ).toBe('replacing Keynote 14.5 cancelled')
    })

    it('reads done only until the re-check, then is a plain row again', () => {
      const finished = switching({ finishedAt: T + 60, exitCode: 0 })
      expect(
        supersededStatus(
          report({ sources: [mas()], recent: [finished] }),
          keynote,
        ),
      ).toBe('done')
      expect(
        supersededStatus(
          report({
            sources: [mas({ checkedAt: T + 61 })],
            recent: [finished],
          }),
          keynote,
        ),
      ).toBe('idle')
    })

    it('shows why the Trash refused', () => {
      const stuck = {
        ...beta,
        error: 'could not move it to the Trash: you don’t have permission',
      }
      const source = mas({ superseded: [stuck] })
      expect(
        supersededDetail(report({ sources: [source] }), source, stuck),
      ).toEqual({ text: stuck.error, tone: 'error' })
    })

    it('reports a failed lookup as a line that cannot be activated', () => {
      const source = mas({
        superseded: [pages],
        supersededError: 'App Store lookup failed: HTTP 503',
      })
      const rows = ledgerRows(report({ sources: [source] }))
      const last = rows.at(-1)!
      expect(last).toMatchObject({
        kind: 'supersededError',
        error: 'App Store lookup failed: HTTP 503',
      })
      expect(rowSelectable(last)).toBe(false)
      expect(rowUpgradeMessage(last)).toBeNull()
      // It shows without any superseded app too: fail-visible.
      const alone = ledgerRows(
        report({ sources: [mas({ superseded: [], supersededError: 'x' })] }),
      )
      expect(alone.at(-1)!.kind).toBe('supersededError')
    })
  })
})
