import { defineStories } from '@scuttler/tui'
import { NOOP_HOST } from '@scuttler/tui/plugins'

import {
  UPDATES_PLUGIN,
  idleUpdatesReportAt,
  updatesReportAt,
} from './fixtures'
import type { UpdatesReport } from './model'
import UpdatesPanel from './panel'

const noop = () => {}

/* The panel ticks "checked N ago" off the real clock, so the report is
 * stamped at render time rather than at the fixture's fixed instant. */
const nowSecs = () => Math.floor(Date.now() / 1000)

function panel(state: UpdatesReport | null) {
  return (
    <UpdatesPanel
      plugin={{ ...UPDATES_PLUGIN, state }}
      state={state}
      settings={{}}
      host={NOOP_HOST}
      onClose={noop}
    />
  )
}

export const updatesPanelStories = defineStories('UpdatesPanel (plugin)', [
  {
    name: 'pending updates, nothing running',
    notes:
      'The ledger: a band per manager with its count and upgrade-all, packages under the gutter; pnpm folded, mise’s check failed.',
    keys: '↑↓ row · ⏎ upgrade · u upgrade all in group · a everything · t terminal · c copy · r refresh · esc back',
    render: () => panel(idleUpdatesReportAt(nowSecs())),
  },
  {
    name: 'batch running: gcc upgrading, vips queued',
    notes:
      'The run block at the top: one meter line and the last output line. Rows read upgrading / queued.',
    keys: 'x cancel · ⏎ queue · esc back',
    render: () => panel(updatesReportAt(nowSecs())),
  },
  {
    name: 'App Store waits on the approval sheet',
    notes:
      'mas needs root. `a` queued Homebrew at once and put the system sheet up for the App Store job: Touch ID, Apple Watch or password. Approved, it joins the queue as `sudo -n`; declined, the line says so.',
    keys: 'approve on the sheet · x cancel the running job',
    render: () => {
      const t = nowSecs()
      const r = updatesReportAt(t)
      return panel({
        ...r,
        approval: { state: 'pending', sources: ['mas'], detail: '', at: t - 3 },
      })
    },
  },
  {
    name: 'App Store needs admin once',
    notes:
      'No sudoers rule names mas yet: its band says so and ↵ (or u) puts up the system admin dialog, one Mac password, after which the row reads as any other. Here the dialog was cancelled a moment ago. Everything else upgrades as usual.',
    keys: '↵ allow · u allow · t terminal',
    render: () => {
      const t = nowSecs()
      const r = idleUpdatesReportAt(t)
      return panel({
        ...r,
        sources: r.sources.map((s) =>
          s.id === 'mas' ? { ...s, admin: 'needsRule' as const } : s,
        ),
        approval: {
          state: 'declined',
          sources: ['mas'],
          detail: 'admin rule not written: not approved',
          at: t - 5,
        },
      })
    },
  },
  {
    name: 'The admin dialog is up',
    notes:
      'Between ↵ on the App Store band and the password: the approval block says what the dialog wants. Nothing else is blocked.',
    keys: '',
    render: () => {
      const t = nowSecs()
      const r = idleUpdatesReportAt(t)
      return panel({
        ...r,
        sources: r.sources.map((s) =>
          s.id === 'mas' ? { ...s, admin: 'needsRule' as const } : s,
        ),
        approval: {
          state: 'pending',
          sources: ['mas'],
          detail: 'type your Mac password in the dialog',
          at: t - 2,
        },
      })
    },
  },
  {
    name: 'batch finished: one upgraded, one failed',
    render: () => {
      const t = nowSecs()
      const r = updatesReportAt(t)
      return panel({
        ...r,
        upgrade: {
          source: 'brew',
          item: 'vips',
          command: 'brew upgrade vips',
          startedAt: t - 20,
          finishedAt: t - 2,
          exitCode: 1,
          cancelled: false,
          tail: ['==> Fetching vips', 'Error: vips: checksum mismatch'],
        },
        queue: [],
        recent: [
          {
            ...r.upgrade!,
            finishedAt: t - 21,
            exitCode: 0,
            tail: [...r.upgrade!.tail, '==> Upgraded gcc 16.1.0 -> 16.2.0'],
          },
        ],
        batch: { done: 2, total: 2, failed: 1, startedAt: t - 30 },
      })
    },
  },
  {
    name: 'one package dismissed for a day',
    notes:
      'beeper/tap/cli failed, then `d`: it leaves the count and closes Homebrew’s group as a dim row with its time left; ↵ restores it. Homebrew’s command is now its pending packages’ own.',
    keys: 'd dismiss 24h / restore · ↵ restore',
    render: () => {
      const t = nowSecs()
      const r = idleUpdatesReportAt(t)
      const brew = r.sources[0]!
      return panel({
        ...r,
        sources: [
          {
            ...brew,
            upgradeCommand: brew.items
              .map((i) => i.upgradeCommand)
              .join(' && '),
            dismissed: [
              {
                name: 'beeper/tap/cli',
                installed: '0.6.2',
                available: '0.6.3',
                upgradeCommand: 'brew upgrade beeper/tap/cli',
                dismissedUntil: t + 23 * 3600 + 600,
              },
            ],
          },
          ...r.sources.slice(1),
        ],
      })
    },
  },
  {
    name: 'broken Homebrew links',
    render: () => {
      const r = idleUpdatesReportAt(nowSecs())
      const half = (name: string, missing: string, keg: string) => ({
        name,
        missing,
        kegs: [keg],
        links: [
          `/opt/homebrew/opt/${name}`,
          `/opt/homebrew/var/homebrew/linked/${name}`,
        ],
      })
      return panel({
        ...r,
        sources: r.sources.map((s) =>
          s.id === 'brew'
            ? {
                ...s,
                broken: [
                  half('docker-buildx', '0.39.1', '0.39.0'),
                  half('luajit', '2.1.1795119671', '2.1.1794386141'),
                  half('mole', '1.31.0', '1.30.2'),
                  half('ruby', '4.0.1', '4.0.0'),
                  half('wireshark', '4.6.2', '4.6.1'),
                  {
                    name: 'powerlevel10k',
                    missing: '1.21.0',
                    kegs: [],
                    links: ['/opt/homebrew/var/homebrew/linked/powerlevel10k'],
                  },
                ],
              }
            : s,
        ),
      })
    },
  },
  {
    name: 'superseded apps',
    notes:
      'A newer app under a new App Store id took the old one’s place, so no update ever arrives. Rows of their own after the App Store group, one labelled ↵ each, never part of "upgrade everything". Keynote: the new app is not installed (switch = install, confirm, then uninstall). Pages: both installed (remove the old one). Numbers: the old app is open, so the row asks to quit it. Xcode-beta: older than the App Store’s Xcode, nothing to install, it goes to the Trash.',
    keys: '↵ switch / remove / move to Trash · c copy the manual command',
    render: () => {
      const r = idleUpdatesReportAt(nowSecs())
      const app = {
        paid: false,
        running: false,
        newName: '',
        bundleId: null,
        path: null,
      }
      return panel({
        ...r,
        sources: r.sources.map((s) =>
          s.id === 'mas'
            ? {
                ...s,
                replaceAdmin: 'ready' as const,
                superseded: [
                  {
                    ...app,
                    key: 'Keynote 14.5',
                    name: 'Keynote',
                    newName: 'Keynote',
                    oldId: 409183694,
                    oldVersion: '14.5',
                    newId: 361285480,
                    newVersion: '16.0',
                    action: 'switch' as const,
                    command:
                      'sudo mas install 361285480 && sudo mas uninstall 409183694',
                  },
                  {
                    ...app,
                    key: 'Numbers 14.5',
                    name: 'Numbers',
                    newName: 'Numbers',
                    oldId: 409203825,
                    oldVersion: '14.5',
                    newId: 361304891,
                    newVersion: '16.0',
                    action: 'remove' as const,
                    running: true,
                    command: 'sudo mas uninstall 409203825',
                  },
                  {
                    ...app,
                    key: 'Pages 14.5',
                    name: 'Pages',
                    newName: 'Pages',
                    oldId: 409201541,
                    oldVersion: '14.5',
                    newId: 361309726,
                    newVersion: '16.0',
                    action: 'remove' as const,
                    command: 'sudo mas uninstall 409201541',
                  },
                  {
                    ...app,
                    key: 'Xcode-beta 27.0',
                    name: 'Xcode-beta',
                    newName: 'Xcode',
                    oldId: null,
                    oldVersion: '27.0',
                    newId: 497799835,
                    newVersion: '27.2',
                    action: 'trash' as const,
                    command: "open -R '/Applications/Xcode-beta.app'",
                  },
                ],
              }
            : s,
        ),
      })
    },
  },
  {
    name: 'superseded apps: the rule predates replacing, and the lookup failed',
    notes:
      'A sudoers rule written before 2026-12-03 allows upgrades only: App Store updates run as before, and a superseded row asks for admin once more (the same dialog), then carries on. Below it, the App Store lookup that finds replacements not yet installed failed, and says so.',
    keys: '↵ allow',
    render: () => {
      const r = idleUpdatesReportAt(nowSecs())
      return panel({
        ...r,
        sources: r.sources.map((s) =>
          s.id === 'mas'
            ? {
                ...s,
                replaceAdmin: 'needsRule' as const,
                supersededError: 'App Store lookup failed: HTTP 503',
                superseded: [
                  {
                    key: 'Pages 14.5',
                    name: 'Pages',
                    newName: 'Pages',
                    oldId: 409201541,
                    oldVersion: '14.5',
                    newId: 361309726,
                    newVersion: '16.0',
                    action: 'remove' as const,
                    paid: false,
                    running: false,
                    command: 'sudo mas uninstall 409201541',
                  },
                ],
              }
            : s,
        ),
      })
    },
  },
  {
    name: 'refreshing',
    render: () =>
      panel({ ...idleUpdatesReportAt(nowSecs()), refreshing: true }),
  },
  {
    name: 'everything up to date',
    render: () => {
      const r = idleUpdatesReportAt(nowSecs())
      return panel({
        ...r,
        sources: r.sources.map((s) => ({ ...s, items: [], error: null })),
      })
    },
  },
  {
    name: 'before the first check',
    render: () => panel(null),
  },
])
