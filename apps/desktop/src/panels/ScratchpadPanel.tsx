/**
 * Scratchpad panel, presentational half: numbered pad tabs, one pane that is
 * either the markdown text or its rendered preview, key hints. Pure props +
 * @scuttler/tui + @scuttler/core; the container owns the files. The one wide
 * tenant (App.tsx sizes it) and the one that stays open when focus leaves.
 */
import {
  PAD_NAME_MAX,
  type Pad,
  latestPad,
  lineKinds,
  toggleTask,
} from '@scuttler/core/scratchpad'
import { AskMarkdown, KeyHints } from '@scuttler/tui'
import { useEffect, useMemo, useRef, useState } from 'react'

export interface ScratchpadPanelProps {
  /** Never empty: the container supplies a blank pad when there are no files. */
  pads: Pad[]
  error: string | null
  onChange: (name: string, content: string) => void
  /** Append a new blank pad; the panel moves to it. */
  onCreate: () => void
  /** `to` is what was typed; the container cleans it and keeps it unique. */
  onRename: (from: string, to: string) => void
  onDelete: (name: string) => void
  onCopy: (text: string) => void
  onRetry?: () => void
  onHide: () => void
}

/** How long "copied" stays in the footer. */
const NOTE_MS = 1500

export function ScratchpadPanel({
  pads,
  error,
  onChange,
  onCreate,
  onRename,
  onDelete,
  onCopy,
  onHide,
  onRetry,
}: ScratchpadPanelProps) {
  const [active, setActive] = useState(() => latestPad(pads))
  const [preview, setPreview] = useState(false)
  /** The name being typed while a tab is renamed; null when none is. */
  const [draft, setDraft] = useState<string | null>(null)
  const [confirming, setConfirming] = useState(false)
  const [note, setNote] = useState<string | null>(null)

  const index = Math.min(active, pads.length - 1)
  const pad = pads[index]
  const content = pad?.content ?? ''

  const rootRef = useRef<HTMLDivElement>(null)
  const textRef = useRef<HTMLTextAreaElement>(null)
  const tintRef = useRef<HTMLPreElement>(null)

  // Keys land on the textarea while writing and on the panel while previewing.
  useEffect(() => {
    if (draft !== null) return
    if (preview) rootRef.current?.focus()
    else textRef.current?.focus()
  }, [index, preview, draft])

  useEffect(() => {
    if (note === null) return
    const t = setTimeout(() => setNote(null), NOTE_MS)
    return () => clearTimeout(t)
  }, [note])

  const tinted = useMemo(() => {
    const kinds = lineKinds(content)
    return content.split('\n').map((line, i) => ({ line, kind: kinds[i] }))
  }, [content])

  const select = (i: number) => {
    if (i < 0 || i >= pads.length) return
    setActive(i)
    setConfirming(false)
    setDraft(null)
  }

  const create = () => {
    onCreate()
    setActive(pads.length)
    setPreview(false)
    setConfirming(false)
  }

  const commitRename = () => {
    if (draft !== null && pad) onRename(pad.name, draft)
    setDraft(null)
  }

  const remove = () => {
    if (!pad) return
    // An empty pad goes at once; one with text asks for the key twice.
    if (content.trim() !== '' && !confirming) {
      setConfirming(true)
      return
    }
    setConfirming(false)
    onDelete(pad.name)
    setActive(Math.max(0, index - 1))
  }

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault()
      if (draft !== null) setDraft(null)
      else if (confirming) setConfirming(false)
      else onHide()
      return
    }
    if (draft !== null) return
    if (e.ctrlKey && e.key === 'Tab') {
      e.preventDefault()
      select((index + (e.shiftKey ? pads.length - 1 : 1)) % pads.length)
      return
    }
    if (!e.metaKey || e.altKey || e.ctrlKey) {
      if (confirming && !e.metaKey) setConfirming(false)
      return
    }
    const key = e.key.toLowerCase()
    if (/^[1-9]$/.test(key)) {
      e.preventDefault()
      select(Number(key) - 1)
    } else if (key === 's') {
      e.preventDefault()
      onRetry?.()
    } else if (key === 't') {
      e.preventDefault()
      create()
    } else if (key === 'w') {
      e.preventDefault()
      remove()
    } else if (key === 'p') {
      e.preventDefault()
      setPreview((p) => !p)
    } else if (key === 'r') {
      e.preventDefault()
      setDraft(pad?.name ?? '')
    } else if (key === 'enter') {
      e.preventDefault()
      onCopy(content)
      setNote('copied')
    }
  }

  return (
    <div
      className="scratchpad"
      ref={rootRef}
      tabIndex={-1}
      onKeyDown={onKeyDown}
    >
      <div className="scratchpad-tabs" role="tablist">
        {pads.map((p, i) =>
          i === index && draft !== null ? (
            <input
              key={p.name}
              className="scratchpad-rename"
              autoFocus
              aria-label="Pad name"
              value={draft}
              maxLength={PAD_NAME_MAX}
              spellCheck={false}
              onChange={(e) => setDraft(e.target.value)}
              onFocus={(e) => e.target.select()}
              onBlur={commitRename}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault()
                  commitRename()
                }
              }}
            />
          ) : (
            <button
              key={p.name}
              type="button"
              role="tab"
              aria-selected={i === index}
              className={`scratchpad-tab${i === index ? ' selected' : ''}`}
              onClick={() => select(i)}
              onDoubleClick={() => setDraft(p.name)}
            >
              {i < 9 && <span className="scratchpad-tab-n">{i + 1}</span>}
              <span className="scratchpad-tab-name">{p.name}</span>
            </button>
          ),
        )}
        <button
          type="button"
          className="scratchpad-tab"
          aria-label="New pad"
          onClick={create}
        >
          +
        </button>
        <span className="scratchpad-gap" />
        <button
          type="button"
          className={`scratchpad-view${preview ? ' on' : ''}`}
          onClick={() => setPreview((p) => !p)}
        >
          {preview ? 'preview' : 'markdown'}
        </button>
      </div>

      {preview ? (
        <div className="scratchpad-preview" role="tabpanel">
          {content.trim() === '' ? (
            <div className="scratchpad-empty">nothing to preview</div>
          ) : (
            <AskMarkdown
              text={content}
              onToggleTask={(line) => {
                if (pad) onChange(pad.name, toggleTask(content, line))
              }}
            />
          )}
        </div>
      ) : (
        <div className="scratchpad-editor" role="tabpanel">
          <pre
            className="scratchpad-layer scratchpad-tint"
            ref={tintRef}
            aria-hidden
          >
            {tinted.map((t, i) => (
              <span key={i} className={`sp-${t.kind}`}>
                {t.line}
                {'\n'}
              </span>
            ))}
          </pre>
          <textarea
            ref={textRef}
            className="scratchpad-layer scratchpad-text"
            aria-label={pad ? `Pad ${pad.name}` : 'Pad'}
            value={content}
            spellCheck={false}
            autoCapitalize="off"
            autoCorrect="off"
            placeholder="Write. Markdown is welcome."
            onChange={(e) => {
              if (pad) onChange(pad.name, e.target.value)
            }}
            onScroll={(e) => {
              if (tintRef.current)
                tintRef.current.scrollTop = e.currentTarget.scrollTop
            }}
            onKeyDown={(e) => {
              // Tab indents instead of leaving the field; execCommand keeps undo.
              if (e.key === 'Tab' && !e.ctrlKey && !e.metaKey && !e.shiftKey) {
                e.preventDefault()
                document.execCommand('insertText', false, '  ')
              }
            }}
          />
        </div>
      )}

      <div className="tui scratchpad-foot">
        {confirming && pad ? (
          <KeyHints
            hints={[
              { keys: '⌘W', label: `again deletes "${pad.name}"` },
              { keys: 'esc', label: 'keep' },
            ]}
          />
        ) : error ? (
          <span className="scratchpad-error">{error}</span>
        ) : (
          <KeyHints
            hints={[
              { keys: '⌘1-9', label: 'pad' },
              { keys: '⌘T', label: 'new' },
              { keys: '⌘R', label: 'rename' },
              { keys: '⌘W', label: 'delete' },
              { keys: '⌘P', label: preview ? 'edit' : 'preview' },
              { keys: '⌘↵', label: note ?? 'copy pad' },
              { keys: 'esc', label: 'hide' },
            ]}
          />
        )}
      </div>
    </div>
  )
}
