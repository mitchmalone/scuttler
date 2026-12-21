import { describe, expect, it } from 'vitest'

/**
 * Each window may call only the commands its permission names
 * (src-tauri/permissions/<kind>.json, DECISIONS 2026-11-30), and Tauri refuses
 * the rest at run time, where nothing but a console line says so. This walks
 * every window's import graph and holds the two lists together: a new `invoke`
 * without a grant fails here, and so does a grant nothing uses.
 */

const sources = import.meta.glob<string>('./**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
})

const permissions = import.meta.glob<{
  permission: { identifier: string; commands: { allow: string[] } }[]
}>('../src-tauri/permissions/*.json', { import: 'default', eager: true })

/** Window kind → its entry module. */
const ENTRIES = {
  panel: './main.tsx',
  bar: './bar/main.tsx',
  settings: './settings/main.tsx',
  loupe: './loupe/main.tsx',
} as const
type Kind = keyof typeof ENTRIES

/**
 * Commands a window's import graph mentions but never calls: the module that
 * invokes them is shared, the function that does is only used elsewhere.
 */
const IMPORTED_NOT_CALLED: Record<Kind, string[]> = {
  // lib/user-themes (the merged theme list) also exports Settings' installer;
  // lib/hooks (hooksSettled) also exports Settings' install and status.
  panel: [
    'theme_install',
    'theme_update',
    'theme_remove',
    'hooks_install',
    'hooks_status',
  ],
  bar: ['theme_install', 'theme_update', 'theme_remove'],
  // lib/use-appearance-policy (appearanceInputs) imports the panel's writer;
  // usage_status is a dead call in AgentsPage, registered nowhere.
  settings: ['panel_write_config', 'usage_status'],
  loupe: [],
}

function resolve(from: string, spec: string): string | undefined {
  const parts = from.split('/').slice(0, -1)
  for (const part of spec.split('/')) {
    if (part === '..') parts.pop()
    else if (part !== '.') parts.push(part)
  }
  const base = parts.join('/')
  return [base, `${base}.ts`, `${base}.tsx`, `${base}/index.ts`].find(
    (candidate) => candidate in sources,
  )
}

function graph(entry: string): string[] {
  const seen = new Set<string>()
  const todo = [entry]
  for (let file = todo.pop(); file; file = todo.pop()) {
    if (seen.has(file)) continue
    seen.add(file)
    const source = sources[file] ?? ''
    for (const m of source.matchAll(
      /(?:from|import)\s*\(?\s*['"](\.[^'"]+)['"]/g,
    )) {
      const next = m[1] ? resolve(file, m[1]) : undefined
      if (next) todo.push(next)
    }
  }
  return [...seen]
}

function invoked(kind: Kind): string[] {
  const found = new Set<string>()
  for (const file of graph(ENTRIES[kind])) {
    const source = sources[file] ?? ''
    for (const m of source.matchAll(/\binvoke(?:<[^(]*?>)?\(\s*'([a-z_]+)'/gs))
      if (m[1]) found.add(m[1])
  }
  return [...found].sort()
}

function allowed(kind: Kind): string[] {
  const file = permissions[`../src-tauri/permissions/${kind}.json`]
  const entry = file?.permission.find((p) => p.identifier === `window-${kind}`)
  return [...(entry?.commands.allow ?? [])].sort()
}

describe('window reach', () => {
  it('finds every window entry and every command name', () => {
    for (const entry of Object.values(ENTRIES))
      expect(sources).toHaveProperty([entry])
    // A command reached through a variable would slip past the walk below.
    const dynamic = Object.entries(sources)
      .filter(([file]) => !file.endsWith('.test.ts'))
      .filter(([, source]) => /\binvoke(?:<[^(]*?>)?\(\s*[^'\s)]/s.test(source))
      .map(([file]) => file)
    expect(dynamic).toEqual([])
  })

  for (const kind of Object.keys(ENTRIES) as Kind[]) {
    it(`${kind}: calls exactly what it is granted`, () => {
      const skip = new Set(IMPORTED_NOT_CALLED[kind])
      const calls = invoked(kind).filter((c) => !skip.has(c))
      expect(calls).toEqual(allowed(kind))
    })

    it(`${kind}: is granted nothing it only imports`, () => {
      const granted = new Set(allowed(kind))
      expect(IMPORTED_NOT_CALLED[kind].filter((c) => granted.has(c))).toEqual(
        [],
      )
    })
  }
})
