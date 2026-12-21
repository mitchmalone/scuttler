import { describe, expect, it } from 'vitest'

import { ENTER_WINDOW_MS, type TimingSample, createTimer } from './perf'

/** A timer with hand-cranked clocks and a paint queue the test flushes. */
function rig() {
  const clock = { wall: 1_000_000, mono: 50 }
  const painted: Array<() => void> = []
  const samples: TimingSample[] = []
  const timer = createTimer({
    wallNow: () => clock.wall,
    monoNow: () => clock.mono,
    afterPaint: (cb) => painted.push(cb),
    emit: (s) => samples.push(s),
  })
  const paint = () => painted.splice(0).forEach((cb) => cb())
  return { clock, timer, samples, paint, painted }
}

describe('createTimer', () => {
  it('records nothing and schedules nothing while the Rust side sends no stamp', () => {
    const { timer, samples, painted } = rig()
    timer.summoned(null)
    timer.input()
    timer.resultsRendered()
    timer.enter()
    timer.hidden(null)
    expect(painted).toHaveLength(0)
    expect(samples).toEqual([])
  })

  it('measures hotkey to the first painted frame from the Rust stamp', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall - 4)
    clock.wall += 19
    paint()
    expect(samples).toEqual([{ metric: 'summon', ms: 23, hiddenMs: null }])
  })

  it('tags a summon with how long the panel had been hidden', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall)
    paint()
    timer.hidden(clock.wall + 100)
    samples.length = 0
    timer.summoned(clock.wall + 90_100)
    clock.wall += 90_112
    paint()
    expect(samples).toEqual([{ metric: 'summon', ms: 12, hiddenMs: 90_000 }])
  })

  it('drops a summon whose stamp is in the future (clock stepped)', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall + 500)
    paint()
    expect(samples).toEqual([])
  })

  it('measures keystroke to results painted from the first unreported keystroke', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall)
    paint()
    samples.length = 0
    timer.input()
    clock.mono += 3
    timer.input()
    clock.mono += 2
    timer.resultsRendered()
    clock.mono += 4
    paint()
    expect(samples).toEqual([{ metric: 'keystroke', ms: 9 }])
  })

  it('reports a render with no keystroke behind it as nothing', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall)
    paint()
    samples.length = 0
    timer.resultsRendered()
    paint()
    expect(samples).toEqual([])
  })

  it('measures Enter to the panel hidden stamp Rust sends', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall)
    paint()
    samples.length = 0
    timer.enter()
    timer.hidden(clock.wall + 7)
    expect(samples).toEqual([{ metric: 'enter', ms: 7 }])
  })

  it('ignores a hide with no Enter behind it (Esc, click outside)', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall)
    paint()
    samples.length = 0
    timer.hidden(clock.wall + 7)
    expect(samples).toEqual([])
  })

  it('ignores a hide long after an Enter that kept the panel open', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall)
    paint()
    samples.length = 0
    timer.enter()
    timer.hidden(clock.wall + ENTER_WINDOW_MS + 1)
    expect(samples).toEqual([])
  })

  it('forgets a pending Enter on the next summon', () => {
    const { clock, timer, samples, paint } = rig()
    timer.summoned(clock.wall)
    paint()
    timer.enter()
    timer.summoned(clock.wall)
    paint()
    samples.length = 0
    timer.hidden(clock.wall + 3)
    expect(samples).toEqual([])
  })
})
