import { expect, it, vi } from 'vitest'

import { linkAtEnter } from './clipboard-link'

it('does not touch clipboard text for ordinary links or date expansion', async () => {
  const read = vi.fn(async () => 'old')
  expect(await linkAtEnter('https://example.org', read)).toBe(
    'https://example.org',
  )
  expect(await linkAtEnter('https://example.org/{date}', read)).toMatch(
    /\/\d{4}-/,
  )
  expect(read).not.toHaveBeenCalled()
})

it('reads once at Enter and refuses an unavailable clipboard', async () => {
  const read = vi
    .fn(async (): Promise<string | null> => null)
    .mockResolvedValueOnce('a&b')
  const url = 'https://example.org/?q={clipboard}'
  expect(await linkAtEnter(url, read)).toBe('https://example.org/?q=a%26b')
  expect(await linkAtEnter(url, read)).toBeNull()
  expect(read).toHaveBeenCalledTimes(2)
})
