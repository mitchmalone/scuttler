import { expandPlaceholders, placeholdersIn } from '@scuttler/core/url'

/** Never fall back to a saved clip when the current copy is private or unavailable. */
export async function linkAtEnter(
  url: string,
  read: () => Promise<string | null>,
) {
  const fields = placeholdersIn(url)
  if (!fields.size) return url
  const needsText = fields.has('clipboard')
  const clipboard = needsText ? await read() : null
  if (needsText && !clipboard) return null
  return expandPlaceholders(url, { clipboard, now: new Date() })
}
