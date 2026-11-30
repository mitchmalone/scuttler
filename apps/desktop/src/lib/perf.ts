/**
 * Summon timing (AGENTS.md performance budgets), opt-in: the app launched with
 * `SCUTTLER_TIMING=1` stamps `panel-shown` / `panel-hidden` with its wall clock
 * in epoch ms; without it the payload is null and nothing here schedules,
 * measures or sends anything. Samples go back as the `timing-sample` event
 * (an event, not a command: DECISIONS 2026-11-30), which Rust appends to
 * `~/Library/Logs/scuttler-timing.log` for `scripts/timing.sh`.
 *
 * - summon: hotkey received in Rust → first frame painted after the show,
 *   tagged with how long the panel had been hidden
 * - keystroke: first unreported input → the results it produced painted
 * - enter: Enter keydown → Rust's `panel.hide()` returned
 *
 * Cross-process numbers compare `Date.now()` with Rust's `SystemTime`: one
 * clock, 1 ms resolution. The keystroke number stays inside the webview and
 * uses `performance.now()`.
 */
import { emit } from '@tauri-apps/api/event'

export type TimingMetric = 'summon' | 'keystroke' | 'enter'
/**
 * `hiddenMs` rides summon samples only: how long the panel sat hidden before
 * this summon (null for the first one). A slow first frame that grows with it
 * is WebKit suspending the hidden page (DECISIONS 2026-11-30).
 */
export type TimingSample = {
  metric: TimingMetric
  ms: number
  hiddenMs?: number | null
}

/** An Enter older than this when the panel hides did not cause the hide. */
export const ENTER_WINDOW_MS = 2000

export type TimerDeps = {
  wallNow: () => number
  monoNow: () => number
  afterPaint: (cb: () => void) => void
  emit: (sample: TimingSample) => void
}

export type Timer = {
  summoned: (stamp: number | null) => void
  hidden: (stamp: number | null) => void
  input: () => void
  resultsRendered: () => void
  enter: () => void
}

export function createTimer(deps: TimerDeps): Timer {
  let isEnabled = false
  let inputAt: number | null = null
  let enterAt: number | null = null
  let hiddenAt: number | null = null

  const send = (metric: TimingMetric, ms: number, extra = {}) => {
    if (ms >= 0) deps.emit({ metric, ms, ...extra })
  }

  return {
    summoned(stamp) {
      if (stamp === null) return
      isEnabled = true
      enterAt = null
      inputAt = null
      const hiddenMs = hiddenAt === null ? null : Math.max(stamp - hiddenAt, 0)
      deps.afterPaint(() =>
        send('summon', deps.wallNow() - stamp, { hiddenMs }),
      )
    },
    hidden(stamp) {
      const at = enterAt
      enterAt = null
      if (stamp === null) return
      hiddenAt = stamp
      if (at === null) return
      const ms = stamp - at
      if (ms <= ENTER_WINDOW_MS) send('enter', ms)
    },
    input() {
      if (isEnabled && inputAt === null) inputAt = deps.monoNow()
    },
    resultsRendered() {
      const at = inputAt
      if (at === null) return
      inputAt = null
      deps.afterPaint(() => send('keystroke', deps.monoNow() - at))
    },
    enter() {
      if (isEnabled) enterAt = deps.wallNow()
    },
  }
}

/** rAF runs before the frame is drawn; a message posted from it runs after. */
function afterNextPaint(cb: () => void): void {
  requestAnimationFrame(() => {
    const channel = new MessageChannel()
    channel.port1.onmessage = () => cb()
    channel.port2.postMessage(null)
  })
}

export const timer = createTimer({
  wallNow: () => Date.now(),
  monoNow: () => performance.now(),
  afterPaint: afterNextPaint,
  emit: (sample) => {
    emit('timing-sample', sample).catch(console.error)
  },
})
