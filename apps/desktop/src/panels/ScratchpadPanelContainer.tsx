import { invoke } from '@tauri-apps/api/core'
import { useEffect, useRef, useState, useSyncExternalStore } from 'react'

import { ScratchpadPanel } from './ScratchpadPanel'
import { PadFiles, type PadList } from './scratchpad-files'

const files = new PadFiles({
  list: () => invoke<PadList>('scratchpad_list'),
  write: (name, content, expected) =>
    invoke('scratchpad_write', { name, content, expected }),
  rename: (from, to, expected) =>
    invoke('scratchpad_rename', { from, to, expected }),
  remove: (name, expected) => invoke('scratchpad_delete', { name, expected }),
})

export function ScratchpadPanelContainer() {
  const { pads, error } = useSyncExternalStore(files.subscribe, files.snapshot)
  const [copyError, setCopyError] = useState<string | null>(null)

  const [ready, setReady] = useState(false)
  const mounted = useRef(false)
  useEffect(() => {
    mounted.current = true
    let active = true
    void files.open().then(() => {
      if (active) setReady(true)
    })
    return () => {
      active = false
      mounted.current = false
      void files.close()
    }
  }, [])

  const hide = () => invoke('hide_panel').catch(console.error)

  if (!ready) return null
  if (!pads)
    return error ? (
      <div
        className="scratchpad"
        onKeyDown={(e) => {
          if (e.key === 'Escape') void hide()
        }}
      >
        <span className="scratchpad-error">{error}</span>
        <button
          type="button"
          className="scratchpad-tab"
          autoFocus
          onClick={() => void files.open()}
        >
          Retry
        </button>
      </div>
    ) : null

  return (
    <ScratchpadPanel
      pads={pads}
      error={error ?? copyError}
      onChange={files.edit}
      onCreate={files.create}
      onRename={files.rename}
      onDelete={files.remove}
      onRetry={() => void files.flush()}
      onCopy={(text) => {
        setCopyError(null)
        invoke('copy_text', { text, keepOpen: true }).catch((e: unknown) =>
          setCopyError(String(e)),
        )
      }}
      onHide={() => {
        void files.flush().then((saved) => {
          if (saved && mounted.current) void hide()
        })
      }}
    />
  )
}
