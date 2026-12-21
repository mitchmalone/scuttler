import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { BarRefreshButton, BarWidgetCard, BarWidgetCell } from './components'
import type { BarHoverApi, BarWidget } from './types'

/** Structural checks on the SSR markup for a user widget (docs/WIDGETS.md). */

const hover = (hovered: string | null): BarHoverApi => ({
  hovered,
  enter: () => {},
  leave: () => {},
  stay: () => {},
  cardRef: () => {},
})

const now = new Date(1_000_000 * 1000)

const uptime: BarWidget = {
  id: 'uptime',
  name: 'Uptime',
  zone: 'right',
  icon: 'arrow-big-up',
  view: {
    icon: 'arrow-big-down',
    label: '2',
    tone: 'error',
    click: { type: 'open', value: 'https://status.example' },
    card: {
      title: 'Uptime',
      subtitle: '2 of 9 down',
      rows: [
        {
          dot: 'ok',
          text: 'mitchmalone.com',
          hint: '238 ms',
          action: { type: 'open', value: 'https://mitchmalone.com' },
        },
        { dot: 'error', text: 'psyke.co', hint: 'down' },
      ],
      hint: 'click a site to open it',
    },
  },
  error: null,
  lastOk: 1_000_000 - 30,
  updatedAt: 1_000_000 - 30,
}

describe('BarWidgetCell', () => {
  it('renders the tone, label and hover id from the tick', () => {
    const html = renderToStaticMarkup(
      <BarWidgetCell widget={uptime} now={now} hover={hover(null)} />,
    )
    expect(html).toContain('data-hover="widget:uptime"')
    expect(html).toContain('bar-tone-error')
    expect(html).toContain('>2<')
    expect(html).not.toContain('bar-widget-card')
  })

  it('wears the error tone but keeps the last view when a tick failed', () => {
    const failing = {
      ...uptime,
      error: 'exit 1: boom',
      view: { ...uptime.view, tone: 'ok' },
    }
    const html = renderToStaticMarkup(
      <BarWidgetCell
        widget={failing}
        now={now}
        hover={hover('widget:uptime')}
      />,
    )
    expect(html).toContain('bar-tone-error')
    expect(html).toContain('bar-widget-health')
    expect(html).toContain('exit 1: boom · last ok 30s ago')
    expect(html).toContain('mitchmalone.com')
  })

  it('renders nothing for a hidden view, a plain cell without hover', () => {
    const hidden = { ...uptime, view: { hidden: true } }
    expect(
      renderToStaticMarkup(<BarWidgetCell widget={hidden} now={now} />),
    ).toBe('')
    const plain = renderToStaticMarkup(
      <BarWidgetCell widget={uptime} now={now} />,
    )
    expect(plain).toContain('bar-cell bar-tone-error')
    expect(plain).not.toContain('data-hover')
  })

  it('claps a busy clapperboard, breathes any other busy glyph', () => {
    const media = {
      ...uptime,
      view: { icon: 'clapperboard', tone: 'accent', busy: true },
    }
    const clap = renderToStaticMarkup(
      <BarWidgetCell widget={media} now={now} />,
    )
    expect(clap).toContain('bar-tone-accent')
    expect(clap).toContain('class="bar-clap"')
    const other = { ...uptime, view: { icon: 'cloud', busy: true } }
    expect(
      renderToStaticMarkup(<BarWidgetCell widget={other} now={now} />),
    ).toContain('bar-agent-breathe')
    const idle = { ...media, view: { ...media.view, busy: false } }
    expect(
      renderToStaticMarkup(<BarWidgetCell widget={idle} now={now} />),
    ).not.toContain('bar-clap')
    // A failing tick keeps its last view but stops moving.
    const failing = { ...media, error: 'exit 1' }
    expect(
      renderToStaticMarkup(<BarWidgetCell widget={failing} now={now} />),
    ).not.toContain('bar-clap')
  })
})

describe('BarWidgetCard', () => {
  it('lists rows with dots and hints; only actionable rows are buttons', () => {
    const html = renderToStaticMarkup(
      <BarWidgetCard widget={uptime} now={now} onAction={() => {}} />,
    )
    expect(html).toContain('bar-widget-card')
    expect(html).toContain('2 of 9 down')
    expect(html).toContain('bar-widget-dot bar-tone-ok')
    expect(html).toContain('bar-widget-dot bar-tone-error')
    expect(html).toContain('238 ms')
    expect(html).toContain('click a site to open it')
    // One button (the actionable row), one plain div row.
    expect(html.match(/bar-widget-row-action/g)?.length).toBe(1)
    expect(html.match(/class="bar-widget-row[ "]/g)?.length).toBe(2)
  })

  it('offers a refresh button in the header only where actions can run', () => {
    const live = renderToStaticMarkup(
      <BarWidgetCard widget={uptime} now={now} onAction={() => {}} />,
    )
    expect(live).toContain('class="bar-refresh"')
    expect(live).toContain('aria-label="Refresh Uptime"')
    expect(live).not.toContain('bar-refreshing')
    const still = renderToStaticMarkup(
      <BarWidgetCard widget={uptime} now={now} />,
    )
    expect(still).not.toContain('bar-refresh')
  })

  it('renders sections, a progress bar, a toned badge and a split footer', () => {
    const media: BarWidget = {
      ...uptime,
      view: {
        card: {
          title: 'Media stack',
          rows: [{ dot: 'warn', text: 'Monarch S01E04 aired, not grabbed' }],
          sections: [
            {
              title: 'In flight',
              rows: [
                { dot: 'accent', text: 'Monarch', hint: '62%', progress: 62 },
              ],
            },
            {
              title: 'Recently added',
              rows: [
                {
                  dot: 'ok',
                  text: 'Eternals (2021)',
                  hint: '3h',
                  badge: { text: '4K DV', tone: 'accent' },
                },
              ],
            },
            { title: 'Coming up', rows: [] },
          ],
          footer: { left: '5 movies · 2 shows', right: '3.5 TB free' },
        },
      },
    }
    const html = renderToStaticMarkup(
      <BarWidgetCard widget={media} now={now} />,
    )
    expect(html).toContain('In flight')
    expect(html).toContain('Recently added')
    // An empty section draws nothing, not a bare heading.
    expect(html).not.toContain('Coming up')
    expect(html).toContain('bar-widget-row-progress')
    expect(html).toContain('width:62%')
    expect(html).toContain('bar-widget-badge bar-tone-accent')
    expect(html).toContain('3h · ')
    expect(html).toContain('bar-widget-foot')
    expect(html).toContain('3.5 TB free')
  })

  it('opens a one-section card straight on its label, no empty headers', () => {
    // Nothing downloading and an empty calendar: only Recently added has rows.
    const quiet: BarWidget = {
      ...uptime,
      view: {
        card: {
          title: 'Media stack',
          subtitle: 'all good',
          rows: [],
          sections: [
            { title: 'In flight', rows: [] },
            {
              title: 'Recently added',
              rows: [
                {
                  dot: 'ok',
                  text: 'Shang-Chi and the Legend of the Ten Rings (2021)',
                  hint: '2h',
                  badge: { text: '4K DV', tone: 'accent' },
                },
              ],
            },
            { title: 'Coming up', rows: [] },
          ],
          footer: { left: '5 movies · 2 shows', right: '2.9 TB free' },
        },
      },
    }
    const html = renderToStaticMarkup(
      <BarWidgetCard widget={quiet} now={now} />,
    )
    expect(html.match(/bar-widget-section-title/g)?.length).toBe(1)
    expect(html.match(/class="bar-widget-section"/g)?.length).toBe(1)
    expect(html).not.toContain('In flight')
    expect(html).not.toContain('Coming up')
    // No issue list and no health line: the section is the head's next
    // sibling, which the CSS keys its tighter top margin on.
    expect(html).not.toContain('bar-widget-health')
    expect(html.match(/class="bar-widget-rows"/g)?.length).toBe(1)
    const head = html.indexOf('class="bar-widget-head"')
    const section = html.indexOf('class="bar-widget-section"')
    expect(head).toBeGreaterThan(-1)
    expect(html.slice(head, section)).not.toContain('bar-widget-rows')
    expect(html.slice(head, section)).toMatch(/<\/div><\/div><\/div><div $/)
    // The full title reaches the DOM; the card's width and the row's
    // ellipsis decide what shows, not a cut in the markup.
    expect(html).toContain('Shang-Chi and the Legend of the Ten Rings (2021)')
  })

  it('shows a waiting hint before the first tick', () => {
    const fresh = { ...uptime, view: null, lastOk: null, updatedAt: null }
    const html = renderToStaticMarkup(
      <BarWidgetCard widget={fresh} now={now} />,
    )
    expect(html).toContain('waiting for the first tick')
    expect(html).toContain('Uptime')
  })
})

describe('BarRefreshButton', () => {
  it('spins and goes inert while its refresh is in flight', () => {
    const idle = renderToStaticMarkup(
      <BarRefreshButton
        label="Refresh updates"
        spinning={false}
        onRefresh={() => {}}
      />,
    )
    expect(idle).toContain('aria-label="Refresh updates"')
    expect(idle).not.toContain('disabled')
    const busy = renderToStaticMarkup(
      <BarRefreshButton
        label="Refresh updates"
        spinning
        onRefresh={() => {}}
      />,
    )
    expect(busy).toContain('bar-refresh bar-refreshing')
    expect(busy).toContain('disabled')
  })
})
