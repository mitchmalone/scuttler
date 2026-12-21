import {
  BatteryCharging,
  BatteryFull,
  BatteryLow,
  BatteryMedium,
  BatteryWarning,
  Bot,
  Coffee,
  EthernetPort,
  Network,
  RefreshCw,
  Smartphone,
  WifiOff,
} from 'lucide-react'
import { DynamicIcon, type IconName } from 'lucide-react/dynamic'
import { type ReactNode, useEffect, useState } from 'react'

import { ClaudeIcon, CodexIcon } from '../components/brand-icons'
import {
  PACE_LABEL,
  fmtCountdown,
  fmtTokens,
  providerName,
  usagePace,
  windowElapsed,
  windowLabel,
  windowPace,
  worstPace,
} from '../components/usage'
import { AgentStateIcon } from './agent-icons'
import {
  type NetworkKind,
  agentCrumbs,
  agentMeta,
  agentStateLabel,
  batteryLook,
  batteryState,
  contextReading,
  contextTone,
  groupAgents,
  networkKind,
  networkTitle,
  networkTone,
  sessionCardHeight,
  sessionCounts,
  sessionHoverKey,
  sessionTiles,
  tileAge,
  tileMotionClass,
  tileName,
  tileStatus,
  timeLeft,
  toneClass,
  widgetHealth,
  widgetToneClass,
  wifiBars,
  wifiMeterLit,
  wifiSignalLabel,
} from './format'
import type {
  AgentSession,
  AwakeHolder,
  BarHoverApi,
  BarSnapshot,
  BarWidget,
  BatteryDetail,
  LimitWindow,
  UsageBarAccount,
  UsageBarState,
  WidgetAction,
  WidgetRow,
  WifiDetail,
} from './types'

/**
 * The bar's presentational layer — the single copy of the strip's chrome,
 * rendered by both the desktop app and www.scuttler.app (AGENTS invariant 10).
 *
 * Nothing here touches the environment: no `invoke`, no Rust, no window
 * globals. Data comes in as props and interactions go out as callbacks, so the
 * app can wire them to Tauri commands and the website to fictional data.
 */

/* ---- strip shell ---------------------------------------------------- */

/**
 * The 30px strip. Zones are handed in already resolved — notch profiles and
 * legacy-config migration are config semantics that live beside `Config`.
 * A notched display passes no `center`: the camera housing owns the middle.
 */
export function Bar({
  left,
  center,
  right,
  sigil = '❯',
}: {
  left?: ReactNode
  center?: ReactNode
  right?: ReactNode
  sigil?: ReactNode
}) {
  const hasCenter = Array.isArray(center) ? center.length > 0 : center != null
  return (
    <div className="bar">
      <div className="bar-left">
        {sigil != null && <span className="bar-logo">{sigil}</span>}
        {left}
      </div>
      {hasCenter && <div className="bar-center">{center}</div>}
      <div className="bar-right">{right}</div>
    </div>
  )
}

/* ---- cards ----------------------------------------------------------- */

/**
 * A dropdown card hanging under the strip. `cardRef` lets the consumer size
 * itself to the card (the desktop grows its window; a web page doesn't need
 * to). Kept generic so a new hovering cell needs no change here.
 */
export function BarCard({
  variant,
  cardRef,
  children,
}: {
  /** Adds `.bar-<variant>-card` for per-card width/anchoring. */
  variant?: string
  cardRef?: (el: HTMLElement | null) => void
  children: ReactNode
}) {
  return (
    <div
      className={`bar-card ${variant ? `bar-${variant}-card` : ''}`}
      ref={cardRef}
    >
      {children}
    </div>
  )
}

export const BarCardTitle = ({ children }: { children: ReactNode }) => (
  <div className="bar-card-title">{children}</div>
)

export const BarCardLine = ({
  className = '',
  children,
}: {
  className?: string
  children: ReactNode
}) => <div className={`bar-card-line ${className}`}>{children}</div>

export const BarCardDim = ({ children }: { children: ReactNode }) => (
  <div className="bar-card-line bar-card-dim">{children}</div>
)

export const BarCardSection = ({ children }: { children: ReactNode }) => (
  <div className="bar-card-section">{children}</div>
)

export const BarCardHint = ({ children }: { children: ReactNode }) => (
  <div className="bar-card-hint">{children}</div>
)

/**
 * Room for kit controls inside a card — a plugin's toggles and sliders
 * (docs/PLUGINS.md). Scopes the kit's tokens (`.tui`) so `Toggle`, `Slider`,
 * `ListRow`, `SegmentedControl` render as they do in a panel, and pins a
 * width, since a slider has no intrinsic one. The bar loads the kit
 * stylesheet for this (apps/desktop bar/main.tsx).
 */
export const BarCardControls = ({ children }: { children: ReactNode }) => (
  <div className="tui bar-card-controls">{children}</div>
)

/* ---- cells ----------------------------------------------------------- */

/** Lucide icons in bar cells, sized to the 12px monospace strip. Custom
 * Lucide-style brand icons (24×24 viewBox, 2px stroke) take the same props. */
export const ICON_PROPS = {
  size: 14,
  strokeWidth: 2.2,
  'aria-hidden': true,
} as const

/** Landscape glyphs (battery ≈ 20×12, wifi ≈ 20×15 of lucide's 24-box) get a
 * bigger box so their *visual* height lands where the squarer icons' does —
 * at a flat 14 they read as squat beside the coffee cup (Mitch, 2026-08-19).
 * Optical sizing, not a different icon. */
export const WIDE_ICON_PROPS = { ...ICON_PROPS, size: 17 } as const

/** Which battery glyph a reading gets. Lives here so no consumer re-derives it. */
/** The lucide icon for a battery glyph tier (format.ts `batteryLook`). */
export const BATTERY_ICONS = {
  charging: BatteryCharging,
  full: BatteryFull,
  medium: BatteryMedium,
  low: BatteryLow,
  warning: BatteryWarning,
} as const

/** A plain right-zone cell: icon + label, tone class chosen by the caller. */
export function BarCell({
  className = 'bar-cell',
  title,
  children,
}: {
  className?: string
  title?: string
  children: ReactNode
}) {
  return (
    <span className={className} title={title}>
      {children}
    </span>
  )
}

/**
 * A cell that owns a hover card. This is the seam every hovering module uses —
 * battery today, anything else tomorrow — so adding one needs no kit change:
 * hand it an id, the height its card wants, the cell body, and the card body.
 */
export function BarHoverCell({
  id,
  cardHeight,
  hover,
  className = 'bar-cell',
  wrapperClassName,
  onClick,
  card,
  children,
}: {
  id: string
  cardHeight: number
  hover: BarHoverApi
  className?: string
  /** Positioning context for the card (e.g. `bar-battery`). */
  wrapperClassName?: string
  onClick?: () => void
  card?: ReactNode
  children: ReactNode
}) {
  const open = hover.hovered === id
  return (
    <span className={wrapperClassName}>
      <button
        type="button"
        data-hover={id}
        data-hover-height={cardHeight}
        className={className}
        onMouseEnter={() => hover.enter(id, cardHeight)}
        onClick={onClick}
      >
        {children}
      </button>
      {open && card}
    </span>
  )
}

/** Aerospace workspaces. The focused one is a solid block, Omarchy-style. */
export function BarWorkspaces({
  workspaces,
  focused,
  onSwitch,
}: {
  workspaces: string[]
  focused: string | null
  onSwitch: (ws: string) => void
}) {
  if (workspaces.length === 0) return null
  return (
    <div className="bar-ws-cluster">
      {workspaces.map((ws) => (
        <button
          key={ws}
          type="button"
          className={`bar-ws ${ws === focused ? 'bar-ws-focused' : ''}`}
          onClick={() => onSwitch(ws)}
        >
          {ws}
        </button>
      ))}
    </div>
  )
}

/** The focused application: dim, truncated at 32ch, never shouts. */
export const BarFrontApp = ({ name }: { name: string }) => (
  <span className="bar-app">{name}</span>
)

export const BarClock = ({ children }: { children: ReactNode }) => (
  <span className="bar-clock">{children}</span>
)

/**
 * Agent session cells: one shape per session (`AgentStateIcon`), boxed by tmux
 * session and ordered by tab. Agents outside tmux share one dashed box — same
 * shape, different texture, so "no pane" reads as a place rather than as a
 * stuck cell. Hovering opens a dropdown card that answers, in order: what
 * state, what is it doing, where is it; clicking jumps to the pane (and marks
 * a done session read).
 */
export function BarAgents({
  agents,
  now,
  hover,
  onJump,
}: {
  agents: AgentSession[]
  now: Date
  hover: BarHoverApi
  /** Unused since the per-session card: its height comes from the tile count. */
  cardHeight?: number
  onJump?: (session: string) => void
}) {
  if (agents.length === 0) return null

  const { groups, loose } = groupAgents(agents)
  const boxes: {
    key: string
    name: string
    list: AgentSession[]
    loose: boolean
  }[] = [
    ...groups.map(([name, list]) => ({
      key: sessionHoverKey(name),
      name,
      list,
      loose: false,
    })),
    ...(loose.length
      ? [
          {
            key: sessionHoverKey(null),
            name: 'outside a multiplexer',
            list: loose,
            loose: true,
          },
        ]
      : []),
  ]
  const open = boxes.find((b) => b.key === hover.hovered) ?? null

  return (
    <div
      className="bar-agents"
      onMouseEnter={hover.stay}
      onMouseLeave={hover.leave}
    >
      {boxes.map((b) => {
        const height = sessionCardHeight(b.list.length)
        return (
          <div
            key={b.key}
            data-hover={b.key}
            data-hover-height={height}
            className={`bar-agent-group${b.loose ? ' bar-agent-group-loose' : ''}${
              open?.key === b.key ? ' bar-agent-group-open' : ''
            }`}
            onMouseEnter={() => hover.enter(b.key, height)}
          >
            {b.list.map((a) => (
              <button
                key={a.session}
                type="button"
                className={`bar-agent bar-agent-${a.state}`}
                aria-label={`${a.title || a.agent}: ${agentStateLabel(a.state)}`}
                onClick={() => onJump?.(a.session)}
              >
                <AgentStateIcon state={a.state} />
              </button>
            ))}
          </div>
        )
      })}
      {open && (
        <BarAgentSessionCard
          key={open.key}
          name={open.name}
          agents={open.list}
          now={now}
          onJump={onJump}
          cardRef={hover.cardRef}
        />
      )}
    </div>
  )
}

/**
 * One tmux session's (or herdr workspace's, or the loose box's) agents as a
 * grid of tiles (Claude Design `06 Agents session card`, round 2, DECISIONS
 * 2026-11-27). State reads before text does: attention is a solid warn fill,
 * working an accent border, done (unread) stripes, read and idle dimmed. Each
 * tile has its state glyph, title, one status line, a neutral age chip and,
 * when known, a context bar that warms at 60 % and heats at 80 %. The footer
 * shows the tile under the pointer: where it is, its clock, and why scuttler
 * thinks so. Tiles move by state (`tileMotion`, DECISIONS 2026-11-30):
 * working sweeps, attention pulses, done settles once; CSS only, still under
 * Reduce Motion. Exported for the site demo and stories.
 */
/** A tile's context line: a bar and percentage when the window is known,
 * the raw token count when it isn't, nothing when the transcript hasn't said. */
function TileContext({ agent }: { agent: AgentSession }) {
  const reading = contextReading(agent)
  if (!reading) return null
  if ('tokens' in reading) {
    return (
      <span
        className="bar-agenttile-ctx"
        title={`context ${reading.tokens} used`}
      >
        <span className="bar-agenttile-ctxlabel">ctx</span>
        <span className="bar-agenttile-ctxpct">{reading.tokens}</span>
      </span>
    )
  }
  return (
    <span
      className={`bar-agenttile-ctx ${contextTone(reading.pct)}`}
      title={`context ${reading.pct}% used`}
    >
      <span className="bar-agenttile-ctxlabel">ctx</span>
      <span className="bar-agenttile-ctxbar">
        <i style={{ width: `${reading.pct}%` }} />
      </span>
      <span className="bar-agenttile-ctxpct">{reading.pct}%</span>
    </span>
  )
}

export function BarAgentSessionCard({
  name,
  agents,
  now,
  onJump,
  cardRef,
}: {
  name: string
  agents: AgentSession[]
  now: Date
  onJump?: (session: string) => void
  cardRef?: (el: HTMLElement | null) => void
}) {
  const [pointed, setPointed] = useState<string | null>(null)
  const { tiles, more } = sessionTiles(agents)
  const focus = agents.find((a) => a.session === pointed) ?? null
  const nowSecs = Math.floor(now.getTime() / 1000)
  return (
    <BarCard variant="agentsession" cardRef={cardRef}>
      <div className="bar-agentsession-head">
        <span className="bar-agentsession-name">{name}</span>
        <span className="bar-agentsession-counts">
          {sessionCounts(agents).map((c) => (
            <span key={c}>{c}</span>
          ))}
        </span>
      </div>
      <div className="bar-agentsession-grid">
        {tiles.map((a) => (
          <button
            key={a.session}
            type="button"
            className={`bar-agenttile bar-agenttile-${a.state}${tileMotionClass(a.state)}`}
            onMouseEnter={() => setPointed(a.session)}
            onMouseLeave={() => setPointed(null)}
            onClick={() => onJump?.(a.session)}
          >
            <span className="bar-agenttile-top">
              <span className={`bar-agenttile-glyph bar-agent-${a.state}`}>
                <AgentStateIcon state={a.state} />
              </span>
              <span className="bar-agenttile-title">{tileName(a)}</span>
              <span className="bar-agenttile-age">{tileAge(a, now)}</span>
            </span>
            <span className="bar-agenttile-status">{tileStatus(a)}</span>
            <TileContext agent={a} />
          </button>
        ))}
        {more > 0 && (
          <div className="bar-agenttile bar-agenttile-more">
            <span className="bar-agenttile-title">+{more} more</span>
            <span className="bar-agenttile-status">in the agents panel</span>
          </div>
        )}
      </div>
      <div className="bar-agentsession-foot">
        {focus ? (
          <>
            {agentCrumbs(focus).map((c, i) => (
              <span key={`${i}-${c}`} className="bar-agent-crumb">
                {c}
              </span>
            ))}
            <span>{agentMeta(focus, nowSecs)[0]}</span>
            {focus.rule && (
              <span className="bar-agentsession-rule">{focus.rule}</span>
            )}
          </>
        ) : (
          <span>
            click a tile to jump
            {agents.some((a) => a.state === 'done') ? ' · done marks read' : ''}
          </span>
        )}
      </div>
    </BarCard>
  )
}

/* ---- battery --------------------------------------------------------- */

const POWER_MODES: [BatteryDetail['powerMode'], string][] = [
  ['low', 'Low power'],
  ['automatic', 'Automatic'],
  ['high', 'High power'],
]

const Stat = ({ label, value }: { label: string; value: string }) => (
  <>
    <span className="bar-card-dim">{label}</span>
    <span className="bar-battery-value">{value}</span>
  </>
)

/**
 * The battery card's body: the facts that don't fit on the strip — capacity,
 * time left, cycles, draw, health, and the active power mode. Power mode is
 * read-only; macOS owns that switch (setting it needs admin auth, which the
 * zero-permissions invariant won't spend).
 */
export function BarBatteryCard({
  detail,
  icon,
  low,
  cardRef,
}: {
  detail: BatteryDetail
  icon?: ReactNode
  low?: boolean
  cardRef?: (el: HTMLElement | null) => void
}) {
  const d = detail
  const watts = d.charging || !d.onAc ? d.batteryWatts : d.systemWatts
  return (
    <BarCard variant="battery" cardRef={cardRef}>
      <div className="bar-battery-head">
        {icon}
        <div>
          <BarCardTitle>Battery</BarCardTitle>
          <div className="bar-card-dim bar-battery-state">
            {batteryState(d)}
            {d.chargeLimit != null &&
              d.chargeLimit < 100 &&
              ` · limit ${d.chargeLimit}%`}
          </div>
        </div>
        <div className="bar-battery-pct">{d.pct}%</div>
      </div>
      <div className="bar-battery-track">
        <div
          className={`bar-battery-fill ${low ? 'bar-battery-fill-low' : ''}`}
          style={{ width: `${d.pct ?? 0}%` }}
        />
      </div>
      <div className="bar-battery-grid">
        {d.capacityWh != null && (
          <Stat label="Battery size" value={`${Math.round(d.capacityWh)}Wh`} />
        )}
        {d.minutesRemaining != null && (
          <Stat
            label={d.charging ? 'Time to full' : 'Time left'}
            value={timeLeft(d.minutesRemaining)}
          />
        )}
        {d.cycleCount != null && (
          <Stat label="Charge cycles" value={`${d.cycleCount}`} />
        )}
        {watts != null && watts !== 0 && (
          <Stat
            label={
              d.charging ? 'Charging' : d.onAc ? 'System draw' : 'Discharging'
            }
            value={`${Math.abs(watts).toFixed(1)}W`}
          />
        )}
        {d.healthPct != null && (
          <Stat label="Health" value={`${d.healthPct}%`} />
        )}
      </div>
      {d.powerMode && (
        <>
          <BarCardSection>Power mode</BarCardSection>
          {/* Read-only, so it must not read as buttons (Mitch, 2026-08-17):
              plain text, the active mode lit, the others dim. */}
          <div className="bar-battery-modes">
            {POWER_MODES.map(([mode, label], i) => (
              <span key={label} className="bar-battery-mode-item">
                {i > 0 && <span className="bar-battery-mode-sep">·</span>}
                <span
                  className={`bar-battery-mode ${mode === d.powerMode ? 'bar-battery-mode-on' : ''}`}
                >
                  {label}
                </span>
              </span>
            ))}
          </div>
        </>
      )}
      <BarCardHint>click cell for Battery settings</BarCardHint>
    </BarCard>
  )
}

/**
 * The battery cell and its card. `detail` is fetched by the consumer and only
 * while the card is open — the desktop spawns `ioreg`/`pmset` on hover, never
 * on the 1 Hz snapshot path. The card leans on the live snapshot for
 * percent/state so it never lags the strip it hangs from.
 */
export function BarBatteryCell({
  pct,
  onAc,
  charging,
  chargeLimit = null,
  detail,
  hover,
  cardHeight = 250,
  onClick,
}: {
  pct: number | null
  onAc: boolean
  charging: boolean
  /** The user's charge limit (e.g. 80) — the strip judges fullness against it. */
  chargeLimit?: number | null
  detail: BatteryDetail | null
  hover: BarHoverApi
  cardHeight?: number
  onClick?: () => void
}) {
  if (pct == null) {
    // Desktop Mac: no pack to report on, so no card either.
    return onAc ? (
      <BarCell>
        <BatteryCharging {...WIDE_ICON_PROPS} />
        AC
      </BarCell>
    ) : null
  }

  // Glyph only — colour and lucide tier carry the level; the number shows
  // only in the red tier (minimal is the theme, 2026-08-19).
  const look = batteryLook(pct, charging, chargeLimit, onAc)
  const Icon = BATTERY_ICONS[look.glyph]
  const live = detail && { ...detail, pct, onAc, charging, chargeLimit }

  return (
    <BarHoverCell
      id="battery"
      cardHeight={cardHeight}
      hover={hover}
      className={`bar-cell bar-battery-${look.tone}`}
      wrapperClassName="bar-battery"
      onClick={onClick}
      card={
        live && (
          <BarBatteryCard
            detail={live}
            icon={<Icon size={20} strokeWidth={2.2} aria-hidden />}
            low={look.tone === 'danger'}
            cardRef={hover.cardRef}
          />
        )
      }
    >
      <Icon {...WIDE_ICON_PROPS} />
      {look.showPct && `${pct}%`}
    </BarHoverCell>
  )
}

/* ---- awake ------------------------------------------------------------ */

/**
 * The keep-awake card: what stays on, how the session ends, and who else is
 * holding the Mac awake. All strings arrive as props — the words are product
 * copy owned by @scuttler/core/awake, composed by each consumer.
 */
export function BarAwakeCard({
  armed,
  holdLabel,
  endsLabel,
  elapsed,
  remaining,
  others,
  cardRef,
}: {
  armed: boolean
  /** e.g. "Mac awake, screen can sleep". */
  holdLabel: string | null
  /** e.g. "until agents idle". */
  endsLabel: string | null
  /** e.g. "42m". */
  elapsed: string | null
  /** e.g. "1h 18m left", for deadline sessions. */
  remaining: string | null
  others: AwakeHolder[]
  cardRef?: (el: HTMLElement | null) => void
}) {
  return (
    <BarCard variant="awake" cardRef={cardRef}>
      <BarCardTitle>Awake</BarCardTitle>
      {armed ? (
        <>
          {holdLabel && <BarCardLine>{holdLabel}</BarCardLine>}
          <BarCardDim>
            {[endsLabel, elapsed && `on ${elapsed}`, remaining]
              .filter(Boolean)
              .join(' · ')}
          </BarCardDim>
        </>
      ) : (
        <BarCardDim>sleeping normally</BarCardDim>
      )}
      {others.length > 0 && (
        <>
          <BarCardSection>Also keeping this Mac awake</BarCardSection>
          {others.map((h) => (
            <BarCardLine key={h.app} className="bar-awake-holder">
              <span>{h.app}</span>
              <span className="bar-awake-holder-time">
                {formatHold(h.seconds)}
              </span>
            </BarCardLine>
          ))}
        </>
      )}
      <BarCardHint>
        {armed ? 'click cell to turn off' : 'awake ⏎ to start'}
      </BarCardHint>
    </BarCard>
  )
}

/** "4h 12m" / "22m" / "40s" for the holders list. */
export function formatHold(seconds: number): string {
  if (seconds < 60) return `${seconds}s`
  const m = Math.round(seconds / 60)
  return m >= 60 ? `${Math.floor(m / 60)}h ${m % 60}m` : `${m}m`
}

/**
 * The awake cell: a coffee cup, dim while the Mac sleeps normally, lit while
 * a session holds it awake — glyph only; elapsed/remaining live in the card
 * (minimal is the theme, 2026-08-19). Clicking an armed cell releases the
 * session — the same promise the panel's ⏎ makes.
 */
export function BarAwakeCell({
  armed,
  hover,
  cardHeight = 150,
  onRelease,
  card,
}: {
  armed: boolean
  hover: BarHoverApi
  cardHeight?: number
  onRelease?: () => void
  card?: ReactNode
}) {
  return (
    <BarHoverCell
      id="awake"
      cardHeight={cardHeight}
      hover={hover}
      className={armed ? 'bar-cell bar-awake-on' : 'bar-cell bar-awake-off'}
      wrapperClassName="bar-awake"
      onClick={armed ? onRelease : undefined}
      card={card}
    >
      <Coffee {...ICON_PROPS} />
    </BarHoverCell>
  )
}

/** SSID when online, an alarmed "Offline" when not. */
/**
 * The wifi card: what `dns ⏎` shows, hanging off the cell instead (Notion
 * "DNS → Wifi Hover", 2026-08-17). `detail` is fetched by the consumer on hover
 * only — the desktop spawns `ipconfig`/`networksetup` then, never at 1 Hz.
 */
export function BarWifiCard({
  detail,
  ssid,
  rssi = null,
  online,
  kind: rawKind,
  port = null,
  cardRef,
}: {
  detail: WifiDetail | null
  ssid: string | null
  rssi?: number | null
  online: boolean
  kind?: string
  port?: string | null
  cardRef?: (el: HTMLElement | null) => void
}) {
  const d = detail
  const kind = networkKind(online, rawKind ?? d?.kind)
  const adapter = port ?? d?.port ?? null
  return (
    <BarCard variant="wifi" cardRef={cardRef}>
      <div className="bar-wifi-head">
        <NetworkGlyph kind={kind} rssi={rssi} size={20} />
        <div>
          <BarCardTitle>{networkTitle(kind, ssid)}</BarCardTitle>
          {kind === 'wifi' || kind === 'offline' ? (
            <WifiMeter rssi={kind === 'wifi' ? rssi : null} />
          ) : (
            adapter && <div className="bar-card-dim">{adapter}</div>
          )}
        </div>
      </div>
      <div className="bar-wifi-grid">
        <Stat label="IP address" value={d ? (d.ip ?? '—') : '…'} />
        <Stat label="Router" value={d ? (d.router ?? '—') : '…'} />
        <Stat label="DNS" value={d ? (d.dns ?? '—') : '…'} />
        <Stat label="Interface" value={d ? (d.iface ?? '—') : '…'} />
      </div>
      {d?.dns === '100.100.100.100' && (
        <div className="bar-card-dim bar-wifi-note">
          100.100.100.100 is Tailscale MagicDNS
        </div>
      )}
      <BarCardHint>wifi ⏎ networks · dns ⏎ details</BarCardHint>
    </BarCard>
  )
}

const WIFI_METER_BARS = 16
const WIFI_METER_BAR = { width: 3, gap: 2, min: 3, max: 11 } as const

/**
 * The card's signal meter: a ramp of bars lit up to the link's strength, in
 * the place a "connected · −56 dBm · excellent" line used to be. Unlit bars
 * are ghosted like the glyph's lost arcs; a poor link takes the cell's warn
 * tone. The reading stays in the label for a screen reader.
 */
function WifiMeter({ rssi }: { rssi: number | null }) {
  const { width, gap, min, max } = WIFI_METER_BAR
  const lit = wifiMeterLit(rssi, WIFI_METER_BARS)
  const poor = rssi != null && wifiBars(rssi) <= 1
  return (
    <svg
      className={`bar-wifi-meter ${poor ? 'bar-wifi-meter-poor' : ''}`}
      width={WIFI_METER_BARS * (width + gap) - gap}
      height={max}
      role="img"
      aria-label={
        rssi == null ? 'No signal' : `Signal ${wifiSignalLabel(rssi)}`
      }
      fill="currentColor"
    >
      {Array.from({ length: WIFI_METER_BARS }, (_, i) => {
        const height = min + ((max - min) * i) / (WIFI_METER_BARS - 1)
        return (
          <rect
            key={i}
            x={i * (width + gap)}
            y={max - height}
            width={width}
            height={height}
            data-lit={i < lit}
            opacity={i < lit ? 1 : 0.25}
          />
        )
      })}
    </svg>
  )
}

/* Lucide's `wifi` paths, dot first then arcs inner → outer. Lucide's own
 * tiers (WifiHigh/Low/Zero) *drop* the outer arcs, so a weaker link drew a
 * smaller glyph inside the same box — it read as a shrunk icon, not a
 * weaker one (Mitch, 2026-08-19). We draw all four every time and ghost the
 * lost arcs instead, so the footprint matches the other cells. */
const WIFI_ARCS = [
  'M8.5 16.429a5 5 0 0 1 7 0',
  'M5 12.859a10 10 0 0 1 14 0',
  'M2 8.82a15 15 0 0 1 20 0',
] as const

/**
 * The Wi-Fi strength glyph: lucide's four-arc wifi with the arcs above the
 * RSSI band ghosted. Same size/stroke props as every other cell icon.
 */
export function WifiStrengthIcon({
  bars,
  size = ICON_PROPS.size,
  strokeWidth = ICON_PROPS.strokeWidth,
  className,
}: {
  bars: 1 | 2 | 3 | 4
  size?: number
  strokeWidth?: number
  className?: string
}) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className={className}
    >
      <path d="M12 20h.01" />
      {WIFI_ARCS.map((d, i) => (
        <path key={d} d={d} opacity={i + 2 <= bars ? 1 : 0.25} />
      ))}
    </svg>
  )
}

/** The network glyph: Wi-Fi as a strength indicator, Ethernet a port, a
 * tethered phone a phone, a VPN or bridge the generic network mark; offline
 * is lucide's WifiOff. */
function NetworkGlyph({
  kind,
  rssi,
  size = WIDE_ICON_PROPS.size,
}: {
  kind: NetworkKind
  rssi: number | null
  size?: number
}) {
  const props = { ...ICON_PROPS, size }
  switch (kind) {
    case 'ethernet':
      return <EthernetPort {...props} />
    case 'tethered':
      return <Smartphone {...props} />
    case 'other':
      return <Network {...props} />
    default:
      return <WifiGlyph online={kind !== 'offline'} rssi={rssi} size={size} />
  }
}

/** The Wi-Fi glyph as a strength indicator; offline is lucide's WifiOff. */
function WifiGlyph({
  online,
  rssi,
  size = WIDE_ICON_PROPS.size,
}: {
  online: boolean
  rssi: number | null
  size?: number
}) {
  if (!online) return <WifiOff {...ICON_PROPS} size={size} />
  return <WifiStrengthIcon bars={wifiBars(rssi)} size={size} />
}

/**
 * The wifi cell — glyph only, a strength indicator (the SSID is card-side:
 * "minimal is the theme", 2026-08-19); with `hover` it opens the wifi card
 * (the site strip and any consumer without hover machinery get the plain
 * cell). Offline reads as an alarmed "Offline"; a poor link tints the arcs warn.
 */
export function BarWifiCell({
  online,
  ssid,
  rssi = null,
  kind: rawKind,
  port = null,
  hover,
  detail = null,
  cardHeight = 190,
  onClick,
}: {
  online: boolean
  ssid: string | null
  rssi?: number | null
  /** What carries traffic (bar_modules.rs); absent means Wi-Fi. */
  kind?: string
  /** The adapter's name for a wired or tethered link. */
  port?: string | null
  hover?: BarHoverApi
  detail?: WifiDetail | null
  cardHeight?: number
  onClick?: () => void
}) {
  const kind = networkKind(online, rawKind)
  const body = (
    <>
      <NetworkGlyph kind={kind} rssi={rssi} />
      {kind === 'offline' && 'Offline'}
    </>
  )
  if (!hover) {
    return (
      <BarCell
        className={toneClass(networkTone(kind, rssi))}
        title={kind === 'wifi' ? (ssid ?? undefined) : (port ?? undefined)}
      >
        {body}
      </BarCell>
    )
  }
  return (
    <BarHoverCell
      id="wifi"
      cardHeight={cardHeight}
      hover={hover}
      className={toneClass(networkTone(kind, rssi))}
      wrapperClassName="bar-wifi"
      onClick={onClick}
      card={
        <BarWifiCard
          detail={detail}
          ssid={ssid}
          rssi={rssi}
          online={online}
          kind={rawKind}
          port={port}
          cardRef={hover.cardRef}
        />
      }
    >
      {body}
    </BarHoverCell>
  )
}

/* ---- usage ----------------------------------------------------------- */

/**
 * CodexBar's "tiny usage meter" as a Lucide-box glyph: a 20×8 rounded track
 * with a `pct` fill. Drawn, not iconed — no lucide glyph says "how full is
 * the bucket" at 14px. The usage cell fills it whole once data lands: its
 * colour is the pace, and a part-fill beside it would be a second, clashing
 * signal (a nearly full meter in green).
 */
export function UsageMeterIcon({
  pct,
  size = ICON_PROPS.size,
}: {
  pct: number | null
  size?: number
}) {
  const inner = 16
  const fill =
    pct == null ? 0 : Math.max(0, Math.min(inner, (pct / 100) * inner))
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={ICON_PROPS.strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
    >
      <rect x="2" y="8" width="20" height="8" rx="2" />
      {fill > 0 && (
        <rect
          x="4"
          y="10"
          width={fill}
          height="4"
          rx="1"
          fill="currentColor"
          stroke="none"
        />
      )}
    </svg>
  )
}

/** Card height estimate: head, then per provider a header and per account a
 * head + one row per window (+ a note). Only the first frame uses it —
 * hover.ts measures the mounted card and corrects the window. */
export function usageCardHeight(usage: UsageBarState | null): number {
  const accounts = usage?.accounts ?? []
  const providers = new Set(accounts.map((a) => a.provider)).size
  const rows = accounts.reduce(
    (n, a) =>
      n +
      46 +
      a.limits.length * 30 +
      (a.limitsNote || !a.limits.length ? 22 : 0),
    0,
  )
  return 24 + 60 + providers * 56 + rows + 44 + 16
}

/** Full once there's data, an empty outline before the first scan. */
const glyphFill = (usage: UsageBarState | null) =>
  usage && usage.accounts.length > 0 ? 100 : null

const PROVIDER_ICONS: Record<string, ReactNode> = {
  claude: <ClaudeIcon size={18} />,
  codex: <CodexIcon size={18} />,
}

/** One window: label · track (fill = used, tick = how far through the window
 * "now" is) · countdown to reset. Tinted by pace, never labelled with a %. */
function UsageCardWindow({
  window: l,
  nowSecs,
}: {
  window: LimitWindow
  nowSecs: number
}) {
  const elapsed = windowElapsed(l, nowSecs)
  const used = Math.max(0, Math.min(100, l.usedPercent))
  const title =
    elapsed == null
      ? `${l.name}: ${Math.round(used)}% used`
      : `${l.name}: ${Math.round(used)}% used · ${Math.round(elapsed)}% through the window`
  return (
    <div
      className={`bar-usage-row bar-pace-${windowPace(l, nowSecs)}`}
      title={title}
    >
      <span className="bar-usage-row-name">{windowLabel(l.name)}</span>
      <span className="bar-usage-track">
        <span className="bar-usage-fill" style={{ width: `${used}%` }} />
        {elapsed != null && (
          <span className="bar-usage-tick" style={{ left: `${elapsed}%` }} />
        )}
      </span>
      <span className="bar-usage-row-reset">
        {fmtCountdown(l.resetsAt, nowSecs)}
      </span>
    </div>
  )
}

function UsageCardAccount({
  account,
  nowSecs,
}: {
  account: UsageBarAccount
  nowSecs: number
}) {
  const pace = worstPace(account.limits, nowSecs)
  return (
    <div className="bar-usage-account">
      <div className="bar-usage-head">
        <span className="bar-usage-name">{account.label}</span>
        {account.account && (
          <span className="bar-usage-sub">· {account.account}</span>
        )}
        {pace && (
          <span className={`bar-usage-pace bar-pace-${pace}`}>
            {PACE_LABEL[pace]}
          </span>
        )}
      </div>
      {account.limits.map((l) => (
        <UsageCardWindow key={l.name} window={l} nowSecs={nowSecs} />
      ))}
      {account.limits.length === 0 && !account.limitsNote && (
        <div className="bar-usage-note">no limits reported</div>
      )}
      {account.limitsNote && (
        <div className="bar-usage-note" title={account.limitsNote}>
          {account.limitsNote}
        </div>
      )}
    </div>
  )
}

/** The usage card: the overall pace up top, then each provider's accounts and
 * their windows. Clicking the cell opens the full panel. */
export function BarUsageCard({
  usage,
  nowSecs,
  cardRef,
}: {
  usage: UsageBarState | null
  nowSecs: number
  cardRef?: (el: HTMLElement | null) => void
}) {
  const accounts = usage?.accounts ?? []
  const pace = usagePace(accounts, nowSecs)
  const groups = new Map<string, UsageBarAccount[]>()
  for (const a of accounts)
    groups.set(a.provider, [...(groups.get(a.provider) ?? []), a])
  return (
    <BarCard variant="usage" cardRef={cardRef}>
      <div className="bar-usage-top">
        <span className="bar-usage-glyph">
          <UsageMeterIcon pct={glyphFill(usage)} size={30} />
        </span>
        <div>
          <div className="bar-usage-title">Usage</div>
          <div className="bar-usage-today">
            {accounts.length === 0
              ? 'scanning journals…'
              : `${fmtTokens(usage?.tokensToday ?? 0)} tokens today`}
          </div>
        </div>
        {pace && (
          <span className={`bar-usage-badge bar-pace-${pace}`}>
            {PACE_LABEL[pace]}
          </span>
        )}
      </div>
      {[...groups].map(([provider, list]) => (
        <div key={provider} className="bar-usage-provider">
          <div className={`bar-usage-provider-head bar-usage-${provider}`}>
            {PROVIDER_ICONS[provider]}
            <span>{providerName(provider)}</span>
          </div>
          {list.map((a) => (
            <UsageCardAccount key={a.id} account={a} nowSecs={nowSecs} />
          ))}
        </div>
      ))}
      <div className="bar-usage-foot">click for usage ⏎</div>
    </BarCard>
  )
}

/**
 * The usage cell: a robot alone, no percent and no meter (the card's head keeps
 * the meter, where the fill can be read). Its colour is the pace
 * across every account (worst wins): green with headroom to spin up agents,
 * fg on pace, red when usage is outrunning the clock. Dim before the first
 * scan.
 */
export function BarUsageCell({
  usage,
  nowSecs,
  hover,
  onClick,
}: {
  usage: UsageBarState | null
  nowSecs: number
  hover?: BarHoverApi
  onClick?: () => void
}) {
  const pace = usage ? usagePace(usage.accounts, nowSecs) : null
  const className = `bar-cell bar-pace-${pace ?? 'off'}`
  const body = <Bot {...ICON_PROPS} />
  const title = pace ? `Agent usage · ${PACE_LABEL[pace]}` : 'Agent usage'
  if (!hover) {
    return (
      <BarCell className={className} title={title}>
        {body}
      </BarCell>
    )
  }
  return (
    <BarHoverCell
      id="usage"
      cardHeight={usageCardHeight(usage)}
      hover={hover}
      className={className}
      wrapperClassName="bar-usage"
      onClick={onClick}
      card={
        <BarUsageCard usage={usage} nowSecs={nowSecs} cardRef={hover.cardRef} />
      }
    >
      {body}
    </BarHoverCell>
  )
}

/* ---- widgets (docs/WIDGETS.md) --------------------------------------- */

/** Glyph for a widget: any lucide icon by kebab-case name, `puzzle` if none. */
export function WidgetGlyph({
  name,
  size = ICON_PROPS.size,
  busy = false,
}: {
  name: string | null | undefined
  size?: number
  /** The widget is working: the clapperboard claps, anything else breathes. */
  busy?: boolean
}) {
  const props = { ...ICON_PROPS, size }
  if (busy && name === 'clapperboard') return <ClapperboardGlyph {...props} />
  const icon = <DynamicIcon name={(name || 'puzzle') as IconName} {...props} />
  return busy ? <span className="bar-agent-breathe">{icon}</span> : icon
}

/**
 * lucide's clapperboard with its arm in a group of its own, so the arm can
 * clap shut on its hinge while downloads run (bar.css `bar-clap`). Same paths,
 * same box, same stroke as the static glyph it stands in for.
 */
function ClapperboardGlyph({
  size,
  strokeWidth,
}: {
  size: number
  strokeWidth: number
}) {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
      className="bar-clapperboard"
    >
      <g className="bar-clap">
        <path d="m12.296 3.464 3.02 3.956" />
        <path d="M20.2 6 3 11l-.9-2.4c-.3-1.1.3-2.2 1.3-2.5l13.5-4c1.1-.3 2.2.3 2.5 1.3z" />
        <path d="m6.18 5.276 3.1 3.899" />
      </g>
      <path d="M3 11h18v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
    </svg>
  )
}

/** One list of a widget card's rows: dot, text, hint and badge, an optional
 * progress bar underneath, and a click when the row carries an action. */
function WidgetRows({
  rows,
  onAction,
}: {
  rows: WidgetRow[]
  onAction?: (action: WidgetAction) => void
}) {
  return (
    <div className="bar-widget-rows">
      {rows.map((row, i) => {
        const progress =
          typeof row.progress === 'number' && Number.isFinite(row.progress)
            ? Math.min(100, Math.max(0, row.progress))
            : null
        const body = (
          <>
            {row.dot != null ? (
              <span className={`bar-widget-dot ${widgetToneClass(row.dot)}`}>
                ●
              </span>
            ) : (
              progress !== null && <span />
            )}
            <span className="bar-widget-text">{row.text}</span>
            {(row.hint || row.badge) && (
              <span className="bar-widget-hint">
                {row.hint}
                {row.hint && row.badge && ' · '}
                {row.badge && (
                  <span
                    className={`bar-widget-badge ${row.badge.tone ? widgetToneClass(row.badge.tone) : ''}`}
                  >
                    {row.badge.text}
                  </span>
                )}
              </span>
            )}
            {progress !== null && (
              <span className="bar-widget-progress">
                <span style={{ width: `${progress}%` }} />
              </span>
            )}
          </>
        )
        const cls = `bar-widget-row${progress !== null ? ' bar-widget-row-progress' : ''}`
        const action = row.action
        return action && action.type !== 'none' && onAction ? (
          <button
            key={i}
            type="button"
            className={`${cls} bar-widget-row-action`}
            onClick={() => onAction(action)}
          >
            {body}
          </button>
        ) : (
          <div key={i} className={cls}>
            {body}
          </div>
        )
      })}
    </div>
  )
}

/**
 * The small refresh button a card's header carries: dim until hovered,
 * spinning (and inert) while the refresh it asked for is in flight. Shared by
 * widget cards and plugin cards so every card refreshes the same way.
 */
export function BarRefreshButton({
  label,
  spinning,
  onRefresh,
}: {
  label: string
  spinning: boolean
  onRefresh: () => void
}) {
  return (
    <button
      type="button"
      className={`bar-refresh${spinning ? ' bar-refreshing' : ''}`}
      aria-label={label}
      title="Refresh"
      disabled={spinning}
      onClick={(e) => {
        // The cell under the card has its own click (open the panel).
        e.stopPropagation()
        onRefresh()
      }}
    >
      <RefreshCw {...ICON_PROPS} size={13} />
    </button>
  )
}

/** Past the widget timeout clamp (60 s), a refresh that showed nothing stops spinning. */
const REFRESH_GIVE_UP_MS = 65_000

/**
 * A widget's card: the tick's title/subtitle, untitled rows, titled sections,
 * a split footer, a hint, and — when the last tick failed — the health line.
 * Purely what the widget said, styled once here (docs/PLUGINS.md, WidgetView).
 */
export function BarWidgetCard({
  widget,
  now,
  onAction,
  cardRef,
}: {
  widget: BarWidget
  now: Date
  onAction?: (action: WidgetAction) => void
  cardRef?: (el: HTMLElement | null) => void
}) {
  const view = widget.view
  const card = view?.card
  const needs = widget.needs ?? []
  const setup = view?.setup
  const health = needs.length
    ? `needs setup: ${needs.join(', ')} — Settings → Widgets`
    : setup
      ? setup.message
      : widgetHealth(widget.error, widget.lastOk, now)
  const quiet = needs.length > 0 || setup != null
  const rows = card?.rows ?? []
  const sections = card?.sections ?? []
  const footer = card?.footer
  // The tick the button was pressed on: it spins until a newer one lands.
  const [askedAt, setAskedAt] = useState<number | null | undefined>(undefined)
  const refreshing = askedAt !== undefined && askedAt === widget.updatedAt
  // `updatedAt` is whole seconds, so a tick landing inside the same second
  // looks like no tick: give up spinning after the longest a tick may take.
  useEffect(() => {
    if (askedAt === undefined) return
    const timer = setTimeout(() => setAskedAt(undefined), REFRESH_GIVE_UP_MS)
    return () => clearTimeout(timer)
  }, [askedAt])
  return (
    <BarCard variant="widget" cardRef={cardRef}>
      <div className="bar-widget-head">
        <WidgetGlyph name={view?.icon ?? widget.icon} size={24} />
        <div>
          <BarCardTitle>{card?.title ?? widget.name}</BarCardTitle>
          {card?.subtitle && (
            <div className="bar-card-dim bar-widget-sub">{card.subtitle}</div>
          )}
        </div>
        {onAction && (
          <BarRefreshButton
            label={`Refresh ${widget.name}`}
            spinning={refreshing}
            onRefresh={() => {
              setAskedAt(widget.updatedAt)
              onAction({ type: 'refresh', value: widget.id })
            }}
          />
        )}
      </div>
      {health && (
        <div
          className={`bar-widget-health ${quiet ? 'bar-tone-muted' : 'bar-tone-error'}`}
        >
          {health}
        </div>
      )}
      {setup?.fix && (
        <button
          type="button"
          className="bar-widget-row bar-widget-row-action"
          onClick={
            onAction
              ? () => onAction({ type: 'copy', value: setup.fix! })
              : undefined
          }
        >
          <span className="bar-widget-dot bar-tone-muted">$</span>
          <span className="bar-widget-text">{setup.fix}</span>
          <span className="bar-widget-hint">copy</span>
        </button>
      )}
      {rows.length > 0 && <WidgetRows rows={rows} onAction={onAction} />}
      {sections.map((section, i) =>
        section.rows.length ? (
          <div key={i} className="bar-widget-section">
            {section.title && (
              <div className="bar-card-section bar-widget-section-title">
                {section.title}
              </div>
            )}
            <WidgetRows rows={section.rows} onAction={onAction} />
          </div>
        ) : null,
      )}
      {(footer?.left || footer?.right) && (
        <div className="bar-widget-foot">
          <span>{footer.left}</span>
          <span>{footer.right}</span>
        </div>
      )}
      {(card?.hint || (!view && !health)) && (
        <BarCardHint>{card?.hint ?? 'waiting for the first tick…'}</BarCardHint>
      )}
    </BarCard>
  )
}

/**
 * A user widget's cell: glyph (+ optional short label) in the tick's tone; a
 * failing widget keeps its last view but wears the error tone. With `hover` it
 * opens the widget card; the site strip and other hover-less consumers get
 * the plain cell.
 */
export function BarWidgetCell({
  widget,
  now,
  hover,
  cardHeight = 160,
  onAction,
}: {
  widget: BarWidget
  now: Date
  hover?: BarHoverApi
  cardHeight?: number
  onAction?: (action: WidgetAction) => void
}) {
  const view = widget.view
  if (view?.hidden) return null
  // Needs setup (unset required setting, or the widget said `setup`): a quiet
  // cell — dim manifest glyph — rather than an alarmed one. Nothing broke.
  const needs = (widget.needs?.length ?? 0) > 0 || view?.setup != null
  const tone = needs ? 'muted' : widget.error ? 'error' : view?.tone
  const className = `bar-cell ${widgetToneClass(tone)}`
  const body = (
    <>
      <WidgetGlyph
        name={view?.icon ?? widget.icon}
        busy={view?.busy === true && !needs && !widget.error}
      />
      {view?.label}
    </>
  )
  if (!hover) {
    return (
      <BarCell className={className} title={widget.name}>
        {body}
      </BarCell>
    )
  }
  const click = view?.click
  return (
    <BarHoverCell
      id={`widget:${widget.id}`}
      cardHeight={cardHeight}
      hover={hover}
      className={className}
      wrapperClassName="bar-widget"
      onClick={
        click && click.type !== 'none' && onAction
          ? () => onAction(click)
          : undefined
      }
      card={
        <BarWidgetCard
          widget={widget}
          now={now}
          onAction={onAction}
          cardRef={hover.cardRef}
        />
      }
    >
      {body}
    </BarHoverCell>
  )
}

export type {
  AgentSession,
  BarHoverApi,
  BarSnapshot,
  BarWidget,
  BatteryDetail,
  WidgetAction,
  WifiDetail,
}
