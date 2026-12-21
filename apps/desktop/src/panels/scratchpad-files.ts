import {
  type Pad,
  cleanPadName,
  followsHeading,
  headingPadName,
  nextPadName,
  uniquePadName,
} from '@scuttler/core/scratchpad'

export type PadList = { pads: Pad[]; reserved: string[] }

type Storage = {
  list(): Promise<PadList>
  write(name: string, content: string, expected: string | null): Promise<void>
  rename(from: string, to: string, expected: string): Promise<void>
  remove(name: string, expected: string): Promise<void>
}

type Entry = {
  pad: Pad
  saved: string | null
  auto: boolean
  requested: { typed: string; saveAs: boolean } | null
  error: string | null
}

function message(error: unknown) {
  if (error instanceof Error) return error.message
  if (error && typeof error === 'object' && 'detail' in error)
    return String(error.detail)
  return String(error)
}

/** One writer across panel mounts. Each entry owns its last acknowledged
 * filename and text. New keystrokes coalesce while an operation is pending. */
export class PadFiles {
  private readonly io: Storage
  private queue = Promise.resolve()
  private entries: Entry[] = []
  private reserved: string[] = []
  private movingTo: string | null = null
  private view: { pads: Pad[] | null; error: string | null } = {
    pads: null,
    error: null,
  }
  private listeners = new Set<() => void>()

  constructor(io: Storage) {
    this.io = io
  }

  snapshot = () => this.view
  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }

  private publish(loadError?: string) {
    this.view = {
      pads: this.entries.length ? this.entries.map((e) => e.pad) : null,
      error: loadError ?? this.entries.find((e) => e.error)?.error ?? null,
    }
    this.listeners.forEach((listener) => listener())
  }

  private names(except?: Entry) {
    return [
      ...this.reserved,
      ...(this.movingTo ? [this.movingTo] : []),
      ...this.entries.filter((e) => e !== except).map((e) => e.pad.name),
    ]
  }

  private enqueue(work: () => Promise<void>) {
    this.queue = this.queue.then(work)
    return this.queue
  }

  open() {
    return this.enqueue(async () => {
      if (this.entries.some((e) => e.error)) return
      this.entries = []
      this.publish()
      try {
        const { pads, reserved } = await this.io.list()
        this.reserved = reserved
        this.entries = pads.map((pad) => ({
          pad,
          saved: pad.content,
          requested: null,
          error: null,
          auto: followsHeading(
            pad.name,
            pad.content,
            pads.filter((p) => p !== pad).map((p) => p.name),
          ),
        }))
        if (this.entries.length === 0) this.create()
        else this.publish()
      } catch (error) {
        this.publish(message(error))
      }
    })
  }

  close() {
    return this.enqueue(async () => {
      if (this.entries.some((e) => e.error)) return
      this.entries = []
      this.reserved = []
      this.publish()
    })
  }

  create = () => {
    const now = Math.floor(Date.now() / 1000)
    const pad = {
      name: nextPadName(this.names()),
      content: '',
      created: now,
      modified: now,
    }
    this.entries.push({
      pad,
      saved: null,
      auto: true,
      requested: null,
      error: null,
    })
    this.publish()
  }

  edit = (name: string, content: string) => {
    const entry = this.entries.find((e) => e.pad.name === name)
    if (!entry) return
    entry.pad = { ...entry.pad, content }
    this.publish()
    this.schedule(entry)
  }

  rename = (name: string, typed: string) => {
    const entry = this.entries.find((e) => e.pad.name === name)
    if (!entry || !cleanPadName(typed)) return
    entry.auto = false
    entry.requested = { typed, saveAs: entry.error !== null }
    this.schedule(entry)
  }

  private schedule(entry: Entry) {
    void this.enqueue(async () => {
      if (!this.entries.includes(entry)) return
      const { name, content } = entry.pad
      const requested = entry.requested
      try {
        const others = this.names(entry)
        const to = requested
          ? uniquePadName(requested.typed, others)
          : entry.auto
            ? headingPadName(name, content, others)
            : null
        this.movingTo = to
        // A failed save can be rescued under a new name without touching the original.
        if (requested?.saveAs && to && to !== name) {
          await this.io.write(to, content, null)
          this.reserved.push(name)
          entry.saved = content
          entry.pad = { ...entry.pad, name: to }
        } else {
          if (
            entry.saved !== content &&
            (entry.saved !== null || content !== '')
          ) {
            await this.io.write(name, content, entry.saved)
            entry.saved = content
          }
          if (to && to !== name) {
            if (entry.saved !== null)
              await this.io.rename(name, to, entry.saved)
            entry.pad = { ...entry.pad, name: to }
          }
        }
        if (entry.requested === requested) entry.requested = null
        entry.error = null
      } catch (error) {
        entry.error = `${name}: ${message(error)} · ⌘S retry · ⌘R save as`
      }
      this.movingTo = null
      this.publish()
    })
  }

  remove = (name: string) => {
    const entry = this.entries.find((e) => e.pad.name === name)
    if (!entry) return
    const content = entry.pad.content
    void this.enqueue(async () => {
      if (!this.entries.includes(entry) || entry.pad.content !== content) return
      try {
        if (entry.saved !== null)
          await this.io.remove(entry.pad.name, entry.saved)
        // A late keystroke after the user confirmed deletion is a new edit.
        if (entry.pad.content !== content) {
          entry.saved = null
          entry.error = null
        } else {
          this.entries = this.entries.filter((e) => e !== entry)
        }
        if (!this.entries.length) this.create()
      } catch (error) {
        entry.error = message(error)
      }
      this.publish()
    })
  }

  async flush() {
    this.entries.filter((e) => e.error).forEach((e) => this.schedule(e))
    while (true) {
      const pending = this.queue
      await pending
      if (pending === this.queue) return !this.entries.some((e) => e.error)
    }
  }
}
