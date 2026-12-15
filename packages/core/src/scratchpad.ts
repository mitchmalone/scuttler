/**
 * The scratchpad's pure half: pad naming and the one edit the preview makes.
 * A pad is a markdown file (`~/.config/scuttler/scratchpad/<name>.md`); Rust
 * owns the files and checks every name again (scratchpad.rs), this keeps what
 * the user types inside what Rust accepts.
 */
import { TASK } from './markdown'

/** One pad as `scratchpad_list` returns it. Times are unix seconds. */
export interface Pad {
  /** File name without `.md`; also the tab's label. */
  name: string
  content: string
  created: number
  modified: number
}

/** Longest pad name, in characters. scratchpad.rs holds the same number. */
export const PAD_NAME_MAX = 48

/** What a typed name becomes: no path separators, no leading dot or dash, one line. */
export function cleanPadName(raw: string): string {
  return (
    raw
      // eslint-disable-next-line no-control-regex -- control characters are the point
      .replace(/[\u0000-\u001f\u007f]+/g, ' ')
      .replace(/[/\\:]+/g, '-')
      .replace(/\s+/g, ' ')
      .trim()
      .replace(/\.md$/i, '')
      .replace(/^[.\s-]+/, '')
      .slice(0, PAD_NAME_MAX)
      .replace(/[\s-]+$/, '')
  )
}

function taken(name: string, existing: readonly string[]): boolean {
  const lower = name.toLowerCase()
  // The default macOS volume is case-insensitive: `SQL.md` is `sql.md`.
  return existing.some((e) => e.toLowerCase() === lower)
}

/** `wanted` if it is usable and free, else `wanted 2`, `wanted 3`, … */
export function uniquePadName(
  wanted: string,
  existing: readonly string[],
): string {
  const base = cleanPadName(wanted) || 'untitled'
  if (!taken(base, existing)) return base
  for (let n = 2; ; n++) {
    const suffix = ` ${n}`
    const name = base.slice(0, PAD_NAME_MAX - suffix.length) + suffix
    if (!taken(name, existing)) return name
  }
}

/** The name a new pad gets: `untitled`, then `untitled 2`, … */
export function nextPadName(existing: readonly string[]): string {
  return uniquePadName('untitled', existing)
}

/**
 * The pad name its first heading gives: `# Services` is `Services`. Empty when
 * there is no heading with text. A `#` inside a code fence is not a heading.
 */
export function headingName(content: string): string {
  let inFence = false
  for (const line of content.split('\n')) {
    if (/^```/.test(line)) {
      inFence = !inFence
      continue
    }
    if (inFence) continue
    const heading = /^#{1,4}\s+(.*)$/.exec(line)
    if (!heading) continue
    const name = cleanPadName(
      (heading[1] ?? '').replace(/\s+#+\s*$/, '').replace(/[*_`]/g, ''),
    )
    if (name !== '') return name
  }
  return ''
}

/**
 * Whether a pad's name is still scuttler's to change: a default (`untitled 2`)
 * or exactly what its heading gives. A name the user typed is neither, so no
 * state is kept beside the file to say so. `others` are the other pads' names.
 */
export function followsHeading(
  name: string,
  content: string,
  others: readonly string[],
): boolean {
  if (/^untitled( \d+)?$/i.test(name)) return true
  const heading = headingName(content)
  return heading !== '' && uniquePadName(heading, others) === name
}

/**
 * The name a pad that follows its heading should take, or null to keep the one
 * it has: no heading, or already named for it.
 */
export function headingPadName(
  name: string,
  content: string,
  others: readonly string[],
): string | null {
  const heading = headingName(content)
  if (heading === '') return null
  const wanted = uniquePadName(heading, others)
  return wanted === name ? null : wanted
}

/** Flip the task box on 0-based `line`; anything else comes back unchanged. */
export function toggleTask(content: string, line: number): string {
  const lines = content.split('\n')
  const text = lines[line]
  if (text === undefined || !TASK.test(text)) return content
  lines[line] = text.replace(/\[([ xX])\]/, (_, mark: string) =>
    mark === ' ' ? '[x]' : '[ ]',
  )
  return lines.join('\n')
}

/** Which pad to open on: the one written last. */
export function latestPad(pads: readonly { modified: number }[]): number {
  let best = 0
  pads.forEach((p, i) => {
    if (p.modified > (pads[best]?.modified ?? -Infinity)) best = i
  })
  return best
}

/** How the editor tints one source line. Line-level only: the preview does spans. */
export type LineKind = 'text' | 'heading' | 'quote' | 'fence' | 'code' | 'done'

/** One kind per line of `content`, fences tracked across lines. */
export function lineKinds(content: string): LineKind[] {
  let inFence = false
  return content.split('\n').map((line) => {
    if (/^```/.test(line)) {
      inFence = !inFence
      return 'fence'
    }
    if (inFence) return 'code'
    if (/^#{1,4}\s/.test(line)) return 'heading'
    if (/^>/.test(line)) return 'quote'
    const task = TASK.exec(line)
    if (task && task[2] !== ' ') return 'done'
    return 'text'
  })
}
