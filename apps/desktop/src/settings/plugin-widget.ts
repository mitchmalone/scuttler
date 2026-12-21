import type { BarWidget } from '@scuttler/tui'
import type { PluginState } from '@scuttler/tui/plugins'

/**
 * A plugin in the widget row's shape, for the configure screen and the
 * settings/prereq kit both share (docs/PLUGINS.md: a plugin declares
 * settings, services and prerequisites the way a widget does). A failed
 * build counts as the error, so the screen treats it as needing attention.
 */
export function pluginAsWidget(p: PluginState): BarWidget {
  return {
    id: p.id,
    name: p.name,
    zone: p.zone,
    icon: p.icon,
    view: null,
    error: p.error ?? (p.buildError ? `build failed · ${p.buildError}` : null),
    lastOk: p.lastOk,
    updatedAt: p.updatedAt,
    settings: p.settings,
    auth: p.auth,
    requires: p.requires,
    needs: p.needs,
    services: p.services,
  }
}
