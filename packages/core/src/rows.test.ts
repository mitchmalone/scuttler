import { describe, expect, it } from 'vitest'

import {
  awakeRows,
  clipRows,
  draftRows,
  emojiRows,
  findQuicklink,
  launchRows,
  loremEntryRow,
  loremRows,
  panelRows,
  quicklinkRows,
  quicklinkWords,
  scriptRows,
  searchEngineLabel,
  sectionCount,
} from './rows'
import type { IndexItem, Link } from './types'

const GOOGLE = 'https://www.google.com/search?q={query}'

function app(name: string): IndexItem {
  return {
    id: `/Applications/${name}.app`,
    name,
    kind: 'app',
    path: `/Applications/${name}.app`,
    hint: 'app',
    icon: null,
    aliases: [],
  }
}

const ITEMS = [app('Safari'), app('Slack')]

describe('launchRows', () => {
  it('URL-ish query gets an open row on top, above matches', () => {
    const rows = launchRows('safari.com', ITEMS, {}, GOOGLE)
    expect(rows[0]!.enter).toEqual({
      kind: 'open-url',
      url: 'https://safari.com',
    })
    // Safari still matches "safari.com"? No — dots break the subsequence; either way
    // the URL row must be first.
    expect(rows[0]!.key).toBe('url')
  })

  it('search fallback appears ONLY when nothing else matches (Alfred behaviour)', () => {
    const dead = launchRows('zzqx', ITEMS, {}, GOOGLE)
    expect(dead).toHaveLength(1)
    expect(dead[0]!.title).toBe('Search Google for “zzqx”')
    expect(dead[0]!.enter).toEqual({
      kind: 'open-url',
      url: 'https://www.google.com/search?q=zzqx',
    })

    const alive = launchRows('saf', ITEMS, {}, GOOGLE)
    expect(alive.some((r) => r.key === 'search-fallback')).toBe(false)
  })

  it('math row suppresses the search fallback', () => {
    const rows = launchRows('2+2', ITEMS, {}, GOOGLE)
    expect(rows[0]!.key).toBe('math')
    expect(rows.some((r) => r.key === 'search-fallback')).toBe(false)
  })

  it('empty query with no history yields no rows at all', () => {
    expect(launchRows('', ITEMS, {}, GOOGLE)).toEqual([])
    expect(launchRows('   ', ITEMS, {}, GOOGLE)).toEqual([])
  })

  it('empty query suggests what has been launched, under one section, Enter launching the first', () => {
    const rows = launchRows(
      '',
      ITEMS,
      { '/Applications/Slack.app': 4, '/Applications/Safari.app': 1 },
      GOOGLE,
    )
    expect(rows.map((r) => r.title)).toEqual(['Slack', 'Safari'])
    expect(rows.map((r) => r.section)).toEqual(['suggestions', 'suggestions'])
    expect(rows[0]!.enter).toEqual({
      kind: 'execute',
      id: '/Applications/Slack.app',
    })
    expect(rows[0]!.positions).toEqual([])
    expect(rows[0]!.alt?.label).toBe('reveal in finder')
    expect(sectionCount(rows)).toBe(1)
  })

  it('a typed query carries no section', () => {
    const rows = launchRows(
      'sl',
      ITEMS,
      { '/Applications/Slack.app': 4 },
      GOOGLE,
    )
    expect(rows[0]!.title).toBe('Slack')
    expect(rows.every((r) => r.section === undefined)).toBe(true)
    expect(sectionCount(rows)).toBe(0)
  })

  it('a suggested quicklink opens the site root, as it does when matched', () => {
    const yt: IndexItem = {
      id: 'link:YouTube',
      name: 'YouTube',
      kind: 'link',
      path: 'https://youtube.com/results?search_query={query}',
      hint: 'link',
      icon: null,
      aliases: [],
    }
    const links: Link[] = [{ name: 'YouTube', url: yt.path, trigger: 'yt' }]
    const rows = launchRows('', [yt], { 'link:YouTube': 2 }, GOOGLE, links)
    expect(rows[0]!.enter).toEqual({
      kind: 'open-url',
      url: 'https://youtube.com/',
    })
    expect(rows[0]!.section).toBe('suggestions')
  })

  it('an item with a settings page gets a labelled configure action on alt-Enter', () => {
    const theme: IndexItem = {
      id: 'scuttler:theme',
      name: 'scuttler — Theme switcher',
      kind: 'scuttler',
      path: '',
      hint: 'scuttler',
      icon: null,
      aliases: ['theme'],
    }
    const agents: IndexItem = {
      id: 'panel:agents',
      name: 'Agents',
      kind: 'panel',
      path: 'agents',
      hint: 'coding agent sessions',
      icon: null,
      aliases: ['agents'],
    }
    const wifi: IndexItem = {
      ...agents,
      id: 'panel:wifi',
      name: 'Wi-Fi',
      path: 'wifi',
    }
    const suggested = launchRows('', [theme], { 'scuttler:theme': 1 }, GOOGLE)
    expect(suggested[0]!.alt).toEqual({
      label: 'configure',
      enter: { kind: 'configure', page: 'theme' },
    })
    const matched = launchRows('agen', [agents, wifi], {}, GOOGLE)
    expect(matched[0]!.alt).toEqual({
      label: 'configure',
      enter: { kind: 'configure', page: 'agents' },
    })
    expect(launchRows('wi', [wifi], {}, GOOGLE)[0]!.alt).toBeUndefined()
  })

  it('panel items fuzzy-match like apps and Enter opens the panel', () => {
    const usage: IndexItem = {
      id: 'panel:usage',
      name: 'Usage',
      kind: 'panel',
      path: 'usage',
      hint: 'token monitor ▸',
      icon: null,
      aliases: ['usage'],
    }
    const rows = launchRows('usag', [...ITEMS, usage], {}, GOOGLE)
    expect(rows[0]!.title).toBe('Usage')
    expect(rows[0]!.glyph).toBe('▤')
    expect(rows[0]!.enter).toEqual({ kind: 'open-panel', panel: 'usage' })
  })
})

const YT: Link = {
  name: 'YouTube',
  trigger: 'yt',
  url: 'https://www.youtube.com/results?search_query={query}',
}

function linkItem(link: Link): IndexItem {
  return {
    id: `link:${link.url}`,
    name: link.name,
    kind: 'link',
    path: link.url,
    hint: 'link',
    icon: null,
    aliases: [],
  }
}

describe('launchRows with quicklinks', () => {
  it('a fuzzy-matched quicklink opens the site root, never the raw template', () => {
    const rows = launchRows('youtu', [...ITEMS, linkItem(YT)], {}, GOOGLE, [YT])
    const row = rows.find((r) => r.key === `link:${YT.url}`)!
    expect(row.enter).toEqual({
      kind: 'open-url',
      url: 'https://www.youtube.com/',
    })
    expect(row.title).toBe('YouTube')
    expect(row.hint).toBe('quicklink')
  })

  it('a fuzzy-matched quicklink Tab-completes to its name word', () => {
    const rows = launchRows('you', [linkItem(YT)], {}, GOOGLE, [YT])
    expect(rows[0]!.complete).toBe('youtube ')
  })

  it('without the links list a link item still executes as before', () => {
    const rows = launchRows('you', [linkItem(YT)], {}, GOOGLE)
    expect(rows[0]!.enter).toEqual({ kind: 'execute', id: `link:${YT.url}` })
    expect(rows[0]!.complete).toBeUndefined()
  })

  it('a plain link (no placeholder) executes even when listed', () => {
    const hn: Link = { name: 'HN', url: 'https://news.ycombinator.com' }
    const rows = launchRows('hn', [linkItem(hn)], {}, GOOGLE, [hn])
    expect(rows[0]!.enter).toEqual({ kind: 'execute', id: `link:${hn.url}` })
  })
})

describe('quicklinkWords / findQuicklink', () => {
  it('a quicklink fires by shortcode and by one-word name alike', () => {
    expect(quicklinkWords(YT)).toEqual(['yt', 'youtube'])
    expect(findQuicklink([YT], 'yt')).toBe(YT)
    expect(findQuicklink([YT], 'youtube')).toBe(YT)
    expect(findQuicklink([YT], 'you')).toBeUndefined()
  })

  it('a multi-word name fires only by shortcode', () => {
    const chill: Link = {
      name: 'Chill Institute',
      trigger: 'chill',
      url: 'https://chill.institute/search?q={query}',
    }
    expect(quicklinkWords(chill)).toEqual(['chill'])
  })

  it('a name that equals the shortcode is one word, not two', () => {
    const wiki: Link = {
      name: 'wiki',
      trigger: 'wiki',
      url: 'https://en.wikipedia.org/w/index.php?search={query}',
    }
    expect(quicklinkWords(wiki)).toEqual(['wiki'])
  })

  it('a quicklink with no shortcode fires by name', () => {
    const gh: Link = {
      name: 'GitHub',
      url: 'https://github.com/search?q={query}',
    }
    expect(quicklinkWords(gh)).toEqual(['github'])
    expect(findQuicklink([gh], 'github')).toBe(gh)
  })

  it('a plain link is never a quicklink', () => {
    const hn: Link = {
      name: 'hn',
      trigger: 'hn',
      url: 'https://news.ycombinator.com',
    }
    expect(findQuicklink([hn], 'hn')).toBeUndefined()
  })

  it("shortcode beats another link's name on collision", () => {
    const other: Link = { name: 'yt', url: 'https://example.com/?q={query}' }
    expect(findQuicklink([other, YT], 'yt')).toBe(YT)
  })
})

describe('quicklinkRows', () => {
  const yt = YT

  it('substitutes the encoded args into the template', () => {
    const rows = quicklinkRows(yt, 'cute otters')
    expect(rows[0]!.title).toBe('YouTube ▸ cute otters')
    expect(rows[0]!.enter).toEqual({
      kind: 'open-url',
      url: 'https://www.youtube.com/results?search_query=cute%20otters',
    })
  })

  it('bare trigger goes to the site root, titled with the hostname', () => {
    const rows = quicklinkRows(yt, '')
    expect(rows[0]!.title).toBe('YouTube ▸ www.youtube.com')
    expect(rows[0]!.enter).toEqual({
      kind: 'open-url',
      url: 'https://www.youtube.com/',
    })
  })

  it('bare trigger on a plain link (no placeholder) opens the link itself', () => {
    const hn: Link = {
      name: 'HN newest',
      trigger: 'hn',
      url: 'https://news.ycombinator.com/newest',
    }
    const rows = quicklinkRows(hn, '')
    expect(rows[0]!.enter).toEqual({
      kind: 'open-url',
      url: 'https://news.ycombinator.com/newest',
    })
  })
})

describe('searchEngineLabel', () => {
  it('names the engine from the hostname', () => {
    expect(searchEngineLabel(GOOGLE)).toBe('Google')
    expect(searchEngineLabel('https://duckduckgo.com/?q={query}')).toBe(
      'Duckduckgo',
    )
    expect(searchEngineLabel('not a url')).toBe('the web')
  })
})

describe('add-quicklink rows', () => {
  it('URL detection yields Open + Add quicklink rows', () => {
    const rows = launchRows('stripe.com', ITEMS, {}, GOOGLE)
    expect(rows[0]!.key).toBe('url')
    expect(rows[1]!.key).toBe('add-quicklink')
    expect(rows[1]!.enter).toEqual({
      kind: 'add-quicklink',
      url: 'https://stripe.com',
    })
  })

  it('draft name step reflects the typed name', () => {
    const d = { url: 'https://stripe.com', name: '', step: 'name' as const }
    expect(draftRows(d, '', ['Safari'])[0]!.title).toContain('type a name')
    expect(draftRows(d, 'Stripe', ['Safari'])[0]!.title).toContain('“Stripe”')
  })

  it('draft browser step lists default first, then installed browsers', () => {
    const d = {
      url: 'https://stripe.com',
      name: 'Stripe',
      step: 'browser' as const,
    }
    const rows = draftRows(d, '', ['Safari', 'Arc'])
    expect(rows.map((r) => r.title)).toEqual([
      'Default browser',
      'Safari',
      'Arc',
    ])
    expect(rows[0]!.enter).toEqual({ kind: 'pick-browser', browser: null })
    expect(rows[2]!.enter).toEqual({ kind: 'pick-browser', browser: 'Arc' })
  })
})

describe('panelRows', () => {
  it('one row that opens the named panel on Enter', () => {
    const rows = panelRows('wifi', 'Wi-Fi', 'networks & status ▸')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.title).toBe('Wi-Fi')
    expect(rows[0]!.enter).toEqual({ kind: 'open-panel', panel: 'wifi' })
  })
})

describe('builtin items', () => {
  it('a builtin index item ranks like an app and enters as its trigger', () => {
    const lorem: IndexItem = {
      id: 'builtin:lorem',
      name: 'Lorem ipsum',
      kind: 'builtin',
      path: 'lorem',
      hint: 'placeholder text ▸',
      icon: null,
      aliases: ['lorem'],
    }
    const rows = launchRows('lor', [lorem], {}, 'https://x/{query}')
    expect(rows[0]!.title).toBe('Lorem ipsum')
    expect(rows[0]!.enter).toEqual({ kind: 'builtin', trigger: 'lorem' })
  })
})

describe('loremEntryRow', () => {
  it('one row whose Enter opens the volume menu', () => {
    const rows = loremEntryRow()
    expect(rows).toHaveLength(1)
    expect(rows[0]!.enter).toEqual({ kind: 'lorem-menu' })
  })
})

describe('loremRows', () => {
  it('five volumes in ticket order, each a lorem Enter', () => {
    const rows = loremRows()
    expect(rows.map((r) => r.title)).toEqual([
      'Title',
      '1 sentence',
      '2 sentences',
      'Paragraph',
      '2 paragraphs',
    ])
    expect(rows[4]!.enter).toEqual({ kind: 'lorem', volume: 'paragraphs2' })
    for (const r of rows) expect(r.hint).toMatch(/copy$/)
  })
})

describe('awakeRows', () => {
  it('a duration arms with the end condition in the title', () => {
    const rows = awakeRows('2h')
    expect(rows).toHaveLength(1)
    expect(rows[0]!.title).toBe('Mac stays awake for 2h')
    expect(rows[0]!.enter).toEqual({
      kind: 'awake-arm',
      until: { kind: 'timer', minutes: 120 },
    })
  })

  it('off releases', () => {
    expect(awakeRows('off')[0]!.enter).toEqual({ kind: 'awake-release' })
  })

  it('unparseable args fall back to opening the panel', () => {
    expect(awakeRows('sideways')[0]!.enter).toEqual({
      kind: 'open-panel',
      panel: 'awake',
    })
  })
})

describe('scriptRows', () => {
  it('numbers rows by position and offers the alt action only when declared', () => {
    const action = { type: 'copy' as const, value: 'x' }
    const rows = scriptRows([
      { title: 'one', subtitle: '', action },
      { title: 'two', subtitle: 'sub', action, altAction: action },
    ])
    expect(rows.map((r) => [r.key, r.hint])).toEqual([
      ['script-0', 'script'],
      ['script-1', 'sub'],
    ])
    expect(rows[0]?.alt).toBeUndefined()
    expect(rows[1]?.alt?.enter).toEqual({ kind: 'script-alt-action', index: 1 })
  })
})

describe('emojiRows', () => {
  it('copies the emoji it found', () => {
    const [first] = emojiRows('fire')
    expect(first?.enter).toEqual({ kind: 'copy', text: first?.glyph })
    expect(first?.hint).toBe('copy')
  })
})

describe('clipRows', () => {
  const clips = [
    { id: 1, content: 'git status', ts: 1 },
    { id: 2, content: 'hello world', ts: 2 },
  ]
  it('lists everything for an empty query, filters fuzzily otherwise', () => {
    expect(clipRows('', clips).map((r) => r.key)).toEqual(['clip-1', 'clip-2'])
    expect(clipRows('hw', clips).map((r) => r.key)).toEqual(['clip-2'])
  })
  it('offers the wipe for `clear`', () => {
    expect(clipRows('clear', clips)).toMatchObject([
      { key: 'clip-clear', hint: '2 items', enter: { kind: 'clear-clips' } },
    ])
  })
})
