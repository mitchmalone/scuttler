import {
  type Pad,
  cleanPadName,
  followsHeading,
  headingPadName,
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
 *
 * A pad is named for its first heading (`# Services` is `Services.md`) until
 * the user names it themselves; from then on the name is theirs.
 */
export function ScratchpadPanelContainer() {
  const [pads, setPads] = useState<Pad[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  /** Pad name → text not yet written. */
  const pending = useRef(new Map<string, string>())
  /** Names that exist as files. */
  const onDisk = useRef(new Set<string>())
  /** Names that still follow their pad's heading: never one the user typed. */
  const auto = useRef(new Set<string>())
  /** The pads as last rendered, for the save timer. */
  const padsRef = useRef<Pad[] | null>(null)
  /** Old name → new, for a keystroke sent before a heading rename rendered. */
  const moved = useRef(new Map<string, string>())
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
    const names = padsRef.current?.map((p) => p.name) ?? []
    for (const [name, content] of pending.current) {
      run(() => invoke('scratchpad_write', { name, content }))
      onDisk.current.add(name)
      if (!auto.current.has(name)) continue
      const to = headingPadName(
        name,
        content,
        names.filter((n) => n !== name),
      )
      if (to === null) continue
      run(() => invoke('scratchpad_rename', { from: name, to }))
      onDisk.current.delete(name)
      onDisk.current.add(to)
      auto.current.delete(name)
      auto.current.add(to)
      names[names.indexOf(name)] = to
      moved.current.set(name, to)
    }
    pending.current.clear()
    if (moved.current.size === 0) return
    const moves = new Map(moved.current)
    setPads(
      (prev) =>
        prev?.map((p) => {
          const to = moves.get(p.name)
          return to === undefined ? p : { ...p, name: to }
        }) ?? prev,
    )
  }, [run])

  useEffect(() => {
    padsRef.current = pads
    // The panel now holds the new names: nothing can send an old one.
    moved.current.clear()
  }, [pads])

  useEffect(() => {
    invoke<Pad[]>('scratchpad_list')
      .then((list) => {
        onDisk.current = new Set(list.map((p) => p.name))
        auto.current = new Set(
          list
            .filter((p) =>
              followsHeading(
                p.name,
                p.content,
                list.filter((o) => o !== p).map((o) => o.name),
              ),
            )
            .map((p) => p.name),
        )
        auto.current.add('untitled')
        setPads(list.length > 0 ? list : [blank('untitled')])
      })
      .catch((e: unknown) => {
        auto.current.add('untitled')
        setError(String(e))
        setPads([blank('untitled')])
      })
    // The panel unmounts when the window hides: write what is still pending.
    return flush
  }, [flush])

  const onChange = useCallback(
    (sent: string, content: string) => {
      const name = moved.current.get(sent) ?? sent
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
    if (!pads) return
    const name = nextPadName(pads.map((p) => p.name))
    auto.current.add(name)
    setPads([...pads, blank(name)])
  }, [pads])

  const onRename = useCallback(
    (sent: string, typed: string) => {
      if (!pads || cleanPadName(typed) === '' || cleanPadName(typed) === sent)
        return
      flush()
      // The flush may have just renamed this pad for its heading.
      const from = moved.current.get(sent) ?? sent
      const to = uniquePadName(
        typed,
        pads.filter((p) => p.name !== sent).map((p) => p.name),
      )
      // Theirs from here on: the heading no longer renames it.
      auto.current.delete(from)
      if (from === to) return
      if (onDisk.current.delete(from)) {
        run(() => invoke('scratchpad_rename', { from, to }))
        onDisk.current.add(to)
      }
      setPads(
        (prev) =>
          prev?.map((p) => (p.name === from ? { ...p, name: to } : p)) ?? prev,
      )
    },
    [pads, flush, run],
  )

  const onDelete = useCallback(
    (name: string) => {
      if (!pads) return
      pending.current.delete(name)
      auto.current.delete(name)
      if (onDisk.current.delete(name))
        run(() => invoke('scratchpad_delete', { name }))
      const rest = pads.filter((p) => p.name !== name)
      if (rest.length === 0) auto.current.add('untitled')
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
