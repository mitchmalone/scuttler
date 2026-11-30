import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'

import { BarAgentSessionCard } from './components'
import type { AgentSession } from './types'

/** Structural checks on the SSR markup: each tile carries its motion class. */

const agent = (session: string, state: string): AgentSession => ({
  session,
  agent: 'claude',
  state,
  title: '',
  detail: '',
  mux: 'tmux',
  muxTarget: '%1',
  updatedAt: 0,
  muxGroup: 'dev',
  muxIndex: 1,
  muxLabel: session,
  pid: null,
  pidComm: null,
  startedAt: 0,
  stateSince: 0,
})

const card = (list: AgentSession[]) =>
  renderToStaticMarkup(
    <BarAgentSessionCard name="dev" agents={list} now={new Date(0)} />,
  )

describe('BarAgentSessionCard motion', () => {
  it('marks working, attention and done tiles with their motion', () => {
    const html = card([
      agent('a', 'working'),
      agent('b', 'attention'),
      agent('c', 'done'),
    ])
    expect(html).toContain('bar-agenttile-working bar-agenttile-sweep')
    expect(html).toContain('bar-agenttile-attention bar-agenttile-pulse')
    expect(html).toContain('bar-agenttile-done bar-agenttile-settle')
    expect(html).toContain('bar-agenttile-glyph')
  })

  it('leaves a card of quiet agents with nothing to animate', () => {
    const html = card([agent('a', 'idle'), agent('b', 'read')])
    expect(html).not.toMatch(/bar-agenttile-(sweep|pulse|settle)/)
  })
})
