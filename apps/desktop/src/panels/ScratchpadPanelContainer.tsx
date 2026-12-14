import {
  type Pad,
  cleanPadName,
  nextPadName,
  uniquePadName,
} from '@scuttler/core/scratchpad'
import { invoke } from '@tauri-apps/api/core'
import { useCallback, useEffect, useRef, useState } from 'react'

import { ScratchpadPanel } from './ScratchpadPanel'

/** Typing settles this long before a pad is written. */
const SAVE_MS = 400

function blank(name: string): Pad {
  const now = Math.floor(Date.now() / 1000)
  return { name, content: '', created: now, modified: now }
}

/**
 * Owns the pad files. Pads are read once when the panel opens and written a
 * beat after typing stops, and again when the panel goes away. A new pad is a
 * file only once it has text, so opening the scratchpad writes nothing.
 * File calls run one at a time, in order: a rename never races a write.
 */
export function ScratchpadPanelContainer() {
  const [pads, setPads] = useState<Pad[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  /** Pad name → text not yet written. */
  const pending = useRef(new Map<string, string>())
  /** Names that exist as files. */
  const onDisk = useRef(new Set<string>())
  const queue = useRef<Promise<unknown>>(Promise.resolve())
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)

  // Each caller passes its own literal `invoke`: window-reach.test.ts reads the
  // command names out of the source.
  const run = useCallback((call: () => Promise<unknown>) => {
    queue.current = queue.current
      .then(call)
      .then(() => setError(null))
      .catch((e: unknown) => {
        const detail =
          e && typeof e === 'object' && 'detail' in e ? e.detail : e
        setError(String(detail))
      })
  }, [])

  const flush = useCallback(() => {
    if (timer.current) clearTimeout(timer.current)
    timer.current = null
    for (const [name, content] of pending.current) {
      run(() => invoke('scratchpad_write', { name, content }))
      onDisk.current.add(name)
    }
    pending.current.clear()
  }, [run])

  useEffect(() => {
    invoke<Pad[]>('scratchpad_list')
      .then((list) => {
        onDisk.current = new Set(list.map((p) => p.name))
        setPads(list.length > 0 ? list : [blank('untitled')])
      })
      .catch((e: unknown) => {
        setError(String(e))
        setPads([blank('untitled')])
      })
    // The panel unmounts when the window hides: write what is still pending.
    return flush
  }, [flush])

  const onChange = useCallback(
    (name: string, content: string) => {
      setPads(
        (prev) =>
          prev?.map((p) => (p.name === name ? { ...p, content } : p)) ?? prev,
      )
      pending.current.set(name, content)
      if (timer.current) clearTimeout(timer.current)
      timer.current = setTimeout(flush, SAVE_MS)
    },
    [flush],
  )

  const onCreate = useCallback(() => {
    setPads((prev) =>
      prev ? [...prev, blank(nextPadName(prev.map((p) => p.name)))] : prev,
    )
  }, [])

  const onRename = useCallback(
    (from: string, typed: string) => {
      if (!pads || cleanPadName(typed) === '' || cleanPadName(typed) === from)
        return
      const to = uniquePadName(
        typed,
        pads.filter((p) => p.name !== from).map((p) => p.name),
      )
      flush()
      if (onDisk.current.delete(from)) {
        run(() => invoke('scratchpad_rename', { from, to }))
        onDisk.current.add(to)
      }
      setPads(pads.map((p) => (p.name === from ? { ...p, name: to } : p)))
    },
    [pads, flush, run],
  )

  const onDelete = useCallback(
    (name: string) => {
      if (!pads) return
      pending.current.delete(name)
      if (onDisk.current.delete(name))
        run(() => invoke('scratchpad_delete', { name }))
      const rest = pads.filter((p) => p.name !== name)
      setPads(rest.length > 0 ? rest : [blank('untitled')])
    },
    [pads, run],
  )

  // The scratchpad stays open after a copy: the point is pasting elsewhere and
  // coming back.
  const onCopy = useCallback(
    (text: string) => run(() => invoke('copy_text', { text, keepOpen: true })),
    [run],
  )

  const onHide = useCallback(() => {
    flush()
    invoke('hide_panel').catch(console.error)
  }, [flush])

  if (!pads) return null
  return (
    <ScratchpadPanel
      pads={pads}
      error={error}
      onChange={onChange}
      onCreate={onCreate}
      onRename={onRename}
      onDelete={onDelete}
      onCopy={onCopy}
      onHide={onHide}
    />
  )
}
