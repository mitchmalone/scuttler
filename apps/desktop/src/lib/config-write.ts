import { invoke } from '@tauri-apps/api/core'

import type { Config } from './config'
import type { HooksStatus } from './hooks'

/** What a panel write did. Mirrors `PanelWrite` in commands.rs. */
export interface PanelWrite {
  /** The config now on disk. */
  config: Config
  /** Set when the write turned the agents monitor on: the Claude hook's state. */
  hooks: HooksStatus | null
  /** Why registering the hook failed; the config was written all the same. */
  hooksError: string | null
}

// Writers in this window queue here so overlapping updates never interleave.
let chain: Promise<unknown> = Promise.resolve()

/**
 * The launcher panel's config writer. Read-modify-write on config.json:
 * re-reads the config fresh, applies `mutate` to that copy, and hands it to
 * `panel_write_config`, which keeps only the keys the panel's own screens
 * set (the theme and its policy, first-launch setup's answers) and leaves
 * every other key as the file has it. Whole-config writes are the settings
 * window's (`write_config`, DECISIONS 2026-11-30); a key this drops needs a
 * Settings row, not a wider command. Calls are serialised: a second update
 * sees the first one's write.
 */
export function updateConfigReport(
  mutate: (c: Config) => Config,
): Promise<PanelWrite> {
  const run = async () => {
    const fresh = await invoke<Config>('read_config')
    return invoke<PanelWrite>('panel_write_config', { config: mutate(fresh) })
  }
  const result = chain.then(run, run)
  // A failed write must not poison the queue for the next caller.
  chain = result.catch(() => undefined)
  return result
}

/** `updateConfigReport`, resolving with the config that was written. */
export function updateConfig(mutate: (c: Config) => Config): Promise<Config> {
  return updateConfigReport(mutate).then((written) => written.config)
}
