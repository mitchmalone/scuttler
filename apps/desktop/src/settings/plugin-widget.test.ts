import type { PluginState } from '@scuttler/tui/plugins'
import { describe, expect, it } from 'vitest'

import { pluginAsWidget } from './plugin-widget'

const plugin: PluginState = {
  id: 'hosts',
  name: 'Hosts',
  version: '0.1.0',
  description: '',
  kinds: ['bar-widget'],
  zone: 'right',
  icon: 'server',
  firstParty: false,
  enabled: true,
  hasCell: true,
  hasPanel: false,
  hasService: true,
  interval: 30,
  builtAt: null,
  buildError: null,
  state: null,
  error: 'exit 1',
  lastOk: 10,
  updatedAt: 20,
  restarts: 0,
  running: false,
  panel: null,
  settings: [{ key: 'A', label: 'A' }],
  auth: { label: 'Sign in' },
  requires: [{ label: 'ssh' }],
  needs: ['A'],
  services: [
    { type: 'ssh', name: 'SSH', settings: [], requires: [], icon: 'server' },
  ],
}

describe('pluginAsWidget', () => {
  it('carries everything the configure screen reads, services included', () => {
    expect(pluginAsWidget(plugin)).toEqual({
      id: 'hosts',
      name: 'Hosts',
      zone: 'right',
      icon: 'server',
      view: null,
      error: 'exit 1',
      lastOk: 10,
      updatedAt: 20,
      settings: plugin.settings,
      auth: plugin.auth,
      requires: plugin.requires,
      needs: ['A'],
      services: plugin.services,
    })
  })

  it('reads a build failure as the error', () => {
    const w = pluginAsWidget({ ...plugin, error: null, buildError: 'syntax' })
    expect(w.error).toBe('build failed · syntax')
  })
})
