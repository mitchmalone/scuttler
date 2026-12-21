import { describe, expect, it, vi } from 'vitest'

import { PadFiles } from './scratchpad-files'

function latch() {
  let resolve!: () => void
  const promise = new Promise<void>((done) => {
    resolve = done
  })
  return { promise, resolve }
}

function fixture() {
  const io = {
    list: vi.fn(async () => ({ pads: [], reserved: ['untitled'] })),
    write: vi.fn(async () => {}),
    rename: vi.fn(async () => {}),
    remove: vi.fn(async () => {}),
  }
  return { io, files: new PadFiles(io) }
}

describe('scratchpad files', () => {
  it('keeps failed reads read-only until reloaded', async () => {
    const { io, files } = fixture()
    io.list.mockRejectedValueOnce(new Error('offline'))
    await files.open()
    expect(files.snapshot().pads).toBeNull()
    expect(files.snapshot().error).toContain('offline')
    await files.open()
    expect(files.snapshot().pads?.[0]?.name).toBe('untitled 2')
  })

  it('retains unsaved edits through hide and reopen and retries on save', async () => {
    const { io, files } = fixture()
    await files.open()
    io.write.mockRejectedValue(new Error('full'))
    files.edit('untitled 2', '# Title')
    expect(await files.flush()).toBe(false)
    await files.open()
    expect(files.snapshot().pads?.[0]?.content).toBe('# Title')
    expect(files.snapshot().error).toContain('full')
    expect(io.rename).not.toHaveBeenCalled()
    io.write.mockResolvedValue(undefined)
    expect(await files.flush()).toBe(true)
    expect(io.rename).toHaveBeenCalledWith('untitled 2', 'Title', '# Title')
    expect(files.snapshot().pads?.[0]?.name).toBe('Title')
  })

  it('remembers the acknowledged path when a rename fails', async () => {
    const { io, files } = fixture()
    await files.open()
    io.rename.mockRejectedValue(new Error('occupied'))
    files.edit('untitled 2', '# Title')
    expect(await files.flush()).toBe(false)
    files.edit('untitled 2', '# Title\nnext')
    await files.flush()
    expect(io.write).toHaveBeenLastCalledWith(
      'untitled 2',
      '# Title\nnext',
      '# Title',
    )
    expect(files.snapshot().pads?.[0]?.name).toBe('untitled 2')
  })

  it('keeps a failed delete visible and never retries deletion on a save', async () => {
    const { io, files } = fixture()
    await files.open()
    files.edit('untitled 2', 'text')
    await files.flush()
    io.remove.mockRejectedValueOnce(new Error('locked'))
    files.remove('untitled 2')
    expect(await files.flush()).toBe(false)
    expect(files.snapshot().pads?.[0]?.content).toBe('text')
    expect(files.snapshot().error).toContain('locked')
    await files.flush()
    expect(io.remove).toHaveBeenCalledTimes(1)
  })

  it('retries a failed manual rename without copying the original', async () => {
    const { io, files } = fixture()
    await files.open()
    files.edit('untitled 2', 'text')
    await files.flush()
    io.rename.mockRejectedValueOnce(new Error('locked'))
    files.rename('untitled 2', 'manual')
    expect(await files.flush()).toBe(false)
    expect(await files.flush()).toBe(true)
    expect(io.rename).toHaveBeenCalledTimes(2)
    expect(io.write).toHaveBeenCalledTimes(1)
  })

  it('can rescue a failed save under a new exclusive name', async () => {
    const { io, files } = fixture()
    await files.open()
    io.write.mockRejectedValueOnce(new Error('changed'))
    files.edit('untitled 2', 'mine')
    expect(await files.flush()).toBe(false)
    files.rename('untitled 2', 'rescue')
    expect(await files.flush()).toBe(true)
    expect(io.write).toHaveBeenLastCalledWith('rescue', 'mine', null)
    expect(io.rename).not.toHaveBeenCalled()
    expect(files.snapshot().pads?.[0]?.name).toBe('rescue')
    await files.close()
    expect(files.snapshot().pads).toBeNull()
  })

  it('saves edits during an outstanding write against the latest acknowledged text', async () => {
    const { io, files } = fixture()
    await files.open()
    const started = latch()
    const finish = latch()
    io.write.mockImplementationOnce(async () => {
      started.resolve()
      await finish.promise
    })
    files.edit('untitled 2', 'one')
    await started.promise
    files.edit('untitled 2', 'two')
    const closed = files.flush()
    const opened = files.open()
    expect(io.list).toHaveBeenCalledTimes(1)
    finish.resolve()
    await Promise.all([closed, opened])
    expect(io.write).toHaveBeenLastCalledWith('untitled 2', 'two', 'one')
    expect(io.list).toHaveBeenCalledTimes(2)
  })
})
