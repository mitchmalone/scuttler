import type { AwakeSpec, AwakeStatus } from '@scuttler/core/awake'
import {
  UPDATES_PLUGIN,
  updatesReportAt,
} from '@scuttler/plugins/updates/fixtures'
import { USAGE_PLUGIN, usageReportAt } from '@scuttler/plugins/usage/fixtures'
import type {
  AgentSession,
  BarHoverApi,
  BarSnapshot,
  BarWidget,
  BatteryDetail,
  WifiDetail,
} from '@scuttler/tui'
import type { PluginState } from '@scuttler/tui/plugins'

/* Sample data shaped like bar.rs's 1 Hz push and the hover-only commands
 * (`bar_battery_detail`, `wifi_status`, `awake_status`). Stamped at render
 * time, because the cells age agents and count down holds off the clock. */

export const nowSecs = () => Math.floor(Date.now() / 1000)

const agent = (
  over: Partial<AgentSession> & Pick<AgentSession, 'session' | 'state'>,
): AgentSession => ({
  agent: 'claude',
  title: '',
  detail: '',
  mux: 'tmux',
  muxTarget: '%1',
  updatedAt: nowSecs() - 30,
  muxGroup: 'scuttler',
  muxIndex: 1,
  muxLabel: 'main',
  pid: null,
  pidComm: null,
  startedAt: nowSecs() - 3600,
  stateSince: nowSecs() - 30,
  ...over,
})

export function agents(): AgentSession[] {
  const t = nowSecs()
  return [
    agent({
      session: 'a1',
      state: 'working',
      title: 'extract the launcher into the kit',
      detail: 'Edit launcher.tsx',
      updatedAt: t - 12,
      stateSince: t - 160,
      contextTokens: 412_000,
      rule: 'seen: session file busy',
    }),
    agent({
      session: 'a2',
      state: 'attention',
      title: 'release v0.8.0 — awaiting approval',
      detail: 'permission Bash scripts/release.sh',
      muxTarget: '%2',
      muxIndex: 2,
      muxLabel: 'release',
      updatedAt: t - 47,
      contextPct: 86,
    }),
    agent({
      session: 'a3',
      agent: 'codex',
      state: 'done',
      title: 'usage panel — tests green',
      detail: '14 passed, 0 failed',
      muxTarget: '%3',
      muxGroup: 'www',
      muxIndex: 1,
      muxLabel: 'panels',
      updatedAt: t - 184,
    }),
    agent({
      session: 'a4',
      state: 'idle',
      detail: 'waiting for a task',
      muxTarget: '%4',
      muxGroup: 'www',
      muxIndex: 2,
      updatedAt: t - 900,
    }),
  ]
}

/** One tmux session with 20 agents in every state: the session card's 4 × 4
 * cap and its "+N more" tile. */
export function bigSession(): AgentSession[] {
  const t = nowSecs()
  const states = ['working', 'attention', 'done', 'read', 'idle']
  const tools = [
    'Edit agents.rs',
    'Read bar.css',
    'Bash cargo test',
    'Grep rules',
  ]
  return Array.from({ length: 20 }, (_, i) => {
    const state = states[i % states.length]!
    return agent({
      session: `big-${i}`,
      state,
      title: `task ${i + 1}`,
      detail: state === 'working' ? tools[i % tools.length]! : '',
      muxTarget: `%${100 + i}`,
      muxGroup: 'gogogo',
      muxIndex: i + 1,
      muxLabel: `w${i + 1}`,
      stateSince: t - 60 * (i + 1),
      contextPct: state === 'read' ? null : (i * 13) % 100,
    })
  })
}

const AWAKE_SPEC: AwakeSpec = {
  screen: false,
  disks: false,
  until: { kind: 'agents' },
  floor: 20,
}

/** A data-only third-party plugin (no `cell.tsx`): the generic widget cell
 * paints its state, as PluginCellHost does for any plugin without UI. */
const WEATHER_PLUGIN: PluginState = {
  id: 'weather',
  name: 'Weather',
  version: '0.2.0',
  description: 'Current conditions from the BOM — a tick plugin without UI.',
  kinds: ['bar-widget'],
  zone: 'right',
  icon: 'cloud-sun',
  firstParty: false,
  enabled: true,
  hasCell: false,
  hasPanel: false,
  hasService: true,
  interval: 600,
  builtAt: null,
  buildError: null,
  state: {
    icon: 'cloud-sun',
    label: '18°',
    card: {
      title: 'Sydney',
      subtitle: 'partly cloudy',
      rows: [
        { text: 'feels like 16°' },
        { text: 'rain 20%', hint: 'this afternoon' },
      ],
    },
  },
  error: null,
  lastOk: 1_800_000_000,
  updatedAt: 1_800_000_000,
  restarts: 0,
  running: true,
  panel: null,
}

const ARR_RADARR = 'http://media.local:7878'
const ARR_SONARR = 'http://media.local:8989'
const open = (value: string) => ({ type: 'open' as const, value })

/** The arr reference widget (`apps/desktop/widgets/arr.ts`) on a busy day,
 * shaped like its `toView`: an issue on top, all three sections, the footer.
 * The titles are the long ones the card was widened for. The widget itself
 * reads `node:fs`, so the story carries its output rather than running it. */
export function arrWidget(): BarWidget {
  const t = nowSecs()
  return {
    id: 'arr',
    name: 'Media stack',
    zone: 'right',
    icon: 'clapperboard',
    view: {
      icon: 'clapperboard',
      label: null,
      tone: 'warn',
      busy: true,
      click: open(ARR_RADARR),
      card: {
        title: 'Media stack',
        subtitle: '1 issue · 1 downloading · 2 new today',
        rows: [
          {
            dot: 'warn',
            text: 'Severance S02E04 aired, not grabbed',
            hint: 'Sonarr',
            action: open(`${ARR_SONARR}/series/severance`),
          },
        ],
        sections: [
          {
            title: 'In flight',
            rows: [
              {
                dot: 'accent',
                text: 'Monarch: Legacy of Monsters S01E02 · Secrets and Lies',
                hint: '62% · 4m',
                progress: 62,
                action: open(`${ARR_SONARR}/activity/queue`),
              },
            ],
          },
          {
            title: 'Recently added',
            rows: [
              {
                dot: 'ok',
                text: 'Shang-Chi and the Legend of the Ten Rings (2021)',
                hint: '2h',
                badge: { text: '4K DV', tone: 'accent' },
                action: open(`${ARR_RADARR}/movie/shang-chi-2021`),
              },
              {
                dot: 'ok',
                text: 'Monarch: Legacy of Monsters S01E01 · Aftermath',
                hint: '5h',
                badge: { text: '1080p' },
                action: open(`${ARR_SONARR}/series/monarch`),
              },
              {
                dot: 'ok',
                text: 'Eternals (2021)',
                hint: '2d',
                badge: { text: '4K HDR', tone: 'accent' },
                action: open(`${ARR_RADARR}/movie/eternals-2021`),
              },
            ],
          },
          {
            title: 'Coming up',
            rows: [
              {
                dot: 'muted',
                text: 'Monarch: Legacy of Monsters S01E03',
                hint: 'Thu',
                action: open(`${ARR_SONARR}/series/monarch`),
              },
              {
                dot: 'muted',
                text: 'Dune: Part Three',
                hint: 'digital · 3 Dec',
                action: open(`${ARR_RADARR}/movie/dune-part-three`),
              },
            ],
          },
        ],
        footer: { left: '5 movies · 2 shows', right: '2.9 TB free' },
        hint: null,
      },
    },
    error: null,
    lastOk: t,
    updatedAt: t,
  }
}

/** The arr card on Mitch's real data (2026-11-24): nothing downloading, both
 * calendars empty, so Recently added is the only section. */
export function arrWidgetQuiet(): BarWidget {
  const busy = arrWidget()
  const recent = busy.view?.card?.sections?.[1]
  return {
    ...busy,
    view: {
      ...busy.view,
      tone: 'ok',
      busy: false,
      card: {
        title: 'Media stack',
        subtitle: '2 new today',
        rows: [],
        sections: recent ? [recent] : [],
        footer: { left: '5 movies · 2 shows', right: '2.9 TB free' },
        hint: null,
      },
    },
  }
}

export function snapshot(over: Partial<BarSnapshot> = {}): BarSnapshot {
  const t = nowSecs()
  return {
    workspaces: ['1', '2', '3', 'T', 'W'],
    focused: '2',
    frontApp: 'Ghostty',
    batteryPct: 64,
    onAc: false,
    charging: false,
    chargeLimit: 80,
    wifi: { online: true, ssid: 'RamenAmok', rssi: -58 },
    agents: agents(),
    awake: {
      armed: true,
      display: false,
      disks: false,
      elapsedSeconds: 2 * 3600 + 14 * 60,
      untilEpochMs: null,
      batteryFloor: 20,
      spec: JSON.stringify(AWAKE_SPEC),
      released: null,
      resumed: false,
    },
    widgets: [
      {
        id: 'github-actions',
        name: 'GitHub Actions',
        zone: 'right',
        icon: 'git-branch',
        view: {
          icon: 'circle-check',
          label: '3',
          tone: 'ok',
          card: {
            title: 'GitHub Actions',
            subtitle: 'mitchmalone/scuttler',
            rows: [
              { dot: 'ok', text: 'verify', hint: 'main · 4m' },
              { dot: 'ok', text: 'release', hint: 'v0.7.0 · 18d' },
              { dot: 'warn', text: 'www preview', hint: 'queued' },
            ],
          },
        },
        error: null,
        lastOk: t,
        updatedAt: t,
      },
    ],
    plugins: [
      { ...USAGE_PLUGIN, state: usageReportAt(t) },
      { ...UPDATES_PLUGIN, state: updatesReportAt(t) },
      WEATHER_PLUGIN,
    ],
    ...over,
  }
}

export const BATTERY: BatteryDetail = {
  pct: 64,
  onAc: false,
  charging: false,
  fullyCharged: false,
  chargeLimit: 80,
  cycleCount: 212,
  capacityWh: 66.4,
  designWh: 72.6,
  healthPct: 91,
  minutesRemaining: 287,
  batteryWatts: -7.9,
  systemWatts: null,
  powerMode: 'automatic',
}

export const WIFI: WifiDetail = {
  iface: 'en0',
  online: true,
  ssid: 'RamenAmok',
  ip: '192.168.1.199',
  router: '192.168.1.1',
  dns: '1.1.1.1',
}

export function awakeStatus(): AwakeStatus {
  return {
    state: {
      armed: true,
      display: false,
      disks: false,
      away: false,
      elapsedSeconds: 2 * 3600 + 14 * 60,
      untilEpochMs: null,
      batteryFloor: 20,
      spec: JSON.stringify(AWAKE_SPEC),
      released: null,
      resumed: false,
      sleepOff: true,
    },
    others: [
      { app: 'zoom.us', seconds: 1260, display: true },
      { app: 'Music', seconds: 380, display: false },
    ],
    away: { installed: true, screenReady: false, others: [] },
  }
}

/** The workbench's hover feed: one card held open, nothing else moves. */
export const held = (hovered: string | null = null): BarHoverApi => ({
  hovered,
  enter: () => {},
  leave: () => {},
  stay: () => {},
  cardRef: () => {},
})

export const noop = () => {}
