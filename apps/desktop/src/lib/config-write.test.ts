import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Config } from './config'
import { updateConfig, updateConfigReport } from './config-write'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

type Disk = { theme: string; extra?: string; locked?: string }
let disk: Disk
const writes: Disk[] = []

beforeEach(() => {
  disk = { theme: 'a' }
  writes.length = 0
  invoke.mockReset()
  invoke.mockImplementation(async (cmd: string, args?: { config: Disk }) => {
    // yield so overlapping callers would interleave if not serialised
    await Promise.resolve()
    if (cmd === 'read_config') return structuredClone(disk)
    if (cmd === 'panel_write_config' && args) {
      // Rust keeps only the keys the panel owns; `locked` stands for the rest.
      disk = { ...structuredClone(args.config), locked: disk.locked }
      if (disk.locked === undefined) delete disk.locked
      writes.push(disk)
      return { config: structuredClone(disk), hooks: null, hooksError: null }
    }
    throw new Error(`unexpected command ${cmd}`)
  })
})

const d = (x: Config) => x as unknown as Disk
const cfg = (x: Disk) => x as unknown as Config

describe('updateConfig', () => {
  it('reads fresh and applies only the mutation', async () => {
    disk = { theme: 'a', extra: 'changed-elsewhere' }
    const out = await updateConfig((c) => cfg({ ...d(c), theme: 'b' }))
    expect(out).toEqual({ theme: 'b', extra: 'changed-elsewhere' })
    expect(disk).toEqual({ theme: 'b', extra: 'changed-elsewhere' })
  })

  it('serialises overlapping calls: the second sees the first write', async () => {
    const seen: string[] = []
    const first = updateConfig((c) => {
      seen.push(d(c).theme)
      return cfg({ ...d(c), theme: 'b' })
    })
    const second = updateConfig((c) => {
      seen.push(d(c).theme)
      return cfg({ ...d(c), extra: 'x' })
    })
    await Promise.all([first, second])
    expect(seen).toEqual(['a', 'b'])
    expect(disk).toEqual({ theme: 'b', extra: 'x' })
    expect(writes).toHaveLength(2)
  })

  it('resolves with what Rust wrote, not with what it asked for', async () => {
    disk = { theme: 'a', locked: 'kept' }
    const out = await updateConfig((c) =>
      cfg({ ...d(c), theme: 'b', locked: 'changed' }),
    )
    expect(out).toEqual({ theme: 'b', locked: 'kept' })
  })

  it('never calls the whole-config writer: that is the settings window', async () => {
    await updateConfig((c) => cfg({ ...d(c), theme: 'b' }))
    expect(invoke.mock.calls.map((c) => c[0])).toEqual([
      'read_config',
      'panel_write_config',
    ])
  })

  it('reports the hook registration a write caused', async () => {
    const report = await updateConfigReport((c) => cfg({ ...d(c), theme: 'b' }))
    expect(report).toEqual({
      config: { theme: 'b' },
      hooks: null,
      hooksError: null,
    })
  })

  it('a failed update does not block the queue', async () => {
    const bad = updateConfig(() => {
      throw new Error('nope')
    })
    await expect(bad).rejects.toThrow('nope')
    await updateConfig((c) => cfg({ ...d(c), theme: 'z' }))
    expect(disk.theme).toBe('z')
  })
})
