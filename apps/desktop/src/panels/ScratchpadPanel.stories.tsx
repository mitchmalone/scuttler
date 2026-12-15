import type { Pad } from '@scuttler/core/scratchpad'
import { defineStories } from '@scuttler/tui'

import { ScratchpadPanel } from './ScratchpadPanel'

const NOW = 1_797_300_000
const PADS: Pad[] = [
  {
    name: 'standup',
    content: '- updates panel fix is merged\n- scratchpad next\n',
    created: NOW - 86_400,
    modified: NOW - 3600,
  },
  {
    name: 'release 0.9.1',
    content: [
      '# 0.9.1 before tagging',
      '',
      '- [x] merge fix/updates-error-line',
      '- [ ] dev-install, walk the superseded apps run',
      '- [ ] receipt: `scripts/mem.sh --receipt`',
      '',
      '## paste for the notes',
      '',
      '> Updates now replaces an App Store app that a',
      '> newer one has superseded.',
      '',
      '```sql',
      'select day, sum(cost) from spend group by 1;',
      '```',
      '',
      'tap token is **dead**, regenerate before release',
    ].join('\n'),
    created: NOW - 7200,
    modified: NOW - 60,
  },
  { name: 'sql', content: '', created: NOW - 600, modified: NOW - 600 },
]

const noop = () => {}
const base = {
  error: null,
  onChange: noop,
  onCreate: noop,
  onRename: noop,
  onDelete: noop,
  onCopy: noop,
  onHide: noop,
}

export const scratchpadPanelStories = defineStories('ScratchpadPanel (app)', [
  {
    name: 'three pads, opens on the one written last',
    keys: '⌘1-9 pad · ⌘T new · ⌘R rename · ⌘W delete · ⌘P preview · ⌘↵ copy · esc hide',
    render: () => <ScratchpadPanel {...base} pads={PADS} />,
  },
  {
    name: 'first open: one blank pad',
    render: () => (
      <ScratchpadPanel
        {...base}
        pads={[{ name: 'untitled', content: '', created: NOW, modified: NOW }]}
      />
    ),
  },
  {
    name: 'a write failed',
    render: () => (
      <ScratchpadPanel {...base} pads={PADS} error="io error: disk full" />
    ),
  },
])
