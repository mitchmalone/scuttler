import { describe, expect, it } from 'vitest'

import {
  PAD_NAME_MAX,
  cleanPadName,
  latestPad,
  lineKinds,
  nextPadName,
  toggleTask,
  uniquePadName,
} from './scratchpad'

describe('cleanPadName', () => {
  it('trims and collapses whitespace', () => {
    expect(cleanPadName('  release   0.9.1 ')).toBe('release 0.9.1')
  })

  it('replaces path separators and control characters', () => {
    expect(cleanPadName('a/b\\c:d\ne')).toBe('a-b-c-d e')
  })

  it('never starts with a dot, so a pad cannot be a hidden file or a parent', () => {
    expect(cleanPadName('..')).toBe('')
    expect(cleanPadName('.env')).toBe('env')
  })

  it('drops a typed .md, which the file name adds itself', () => {
    expect(cleanPadName('notes.md')).toBe('notes')
  })

  it('is bounded', () => {
    expect(cleanPadName('x'.repeat(200))).toHaveLength(PAD_NAME_MAX)
  })
})

describe('nextPadName', () => {
  it('starts at untitled and counts past what exists, case ignored', () => {
    expect(nextPadName([])).toBe('untitled')
    expect(nextPadName(['Untitled'])).toBe('untitled 2')
    expect(nextPadName(['untitled', 'untitled 2', 'sql'])).toBe('untitled 3')
  })
})

describe('uniquePadName', () => {
  it('keeps a free name and numbers a taken one', () => {
    expect(uniquePadName('sql', ['standup'])).toBe('sql')
    expect(uniquePadName('sql', ['SQL', 'sql 2'])).toBe('sql 3')
  })

  it('falls back to untitled when nothing usable was typed', () => {
    expect(uniquePadName(' / ', ['untitled'])).toBe('untitled 2')
  })
})

describe('toggleTask', () => {
  const text = '# t\n- [ ] one\n  * [x] two\nplain'

  it('ticks an open box and clears a ticked one, leaving the rest alone', () => {
    expect(toggleTask(text, 1)).toBe('# t\n- [x] one\n  * [x] two\nplain')
    expect(toggleTask(text, 2)).toBe('# t\n- [ ] one\n  * [ ] two\nplain')
  })

  it('changes nothing on a line that is not a task, or out of range', () => {
    expect(toggleTask(text, 0)).toBe(text)
    expect(toggleTask(text, 3)).toBe(text)
    expect(toggleTask(text, 9)).toBe(text)
  })
})

describe('latestPad', () => {
  it('is the index of the most recently modified pad, 0 when there are none', () => {
    expect(latestPad([])).toBe(0)
    expect(latestPad([{ modified: 5 }, { modified: 9 }, { modified: 7 }])).toBe(
      1,
    )
  })
})

describe('lineKinds', () => {
  it('names each line, and everything inside a fence is code', () => {
    expect(
      lineKinds(
        '# t\n> q\n- [x] done\n- [ ] open\n```sql\n# not a heading\n```\nend',
      ),
    ).toEqual([
      'heading',
      'quote',
      'done',
      'text',
      'fence',
      'code',
      'fence',
      'text',
    ])
  })

  it('keeps an unclosed fence as code to the end', () => {
    expect(lineKinds('```\n> x')).toEqual(['fence', 'code'])
  })
})
