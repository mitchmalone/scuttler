import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

// The site publishes this file verbatim. Run its app step against shell
// functions only, without any real Homebrew, application or network access.
function install(mode: string) {
  const script = readFileSync(
    new URL('../../../../install/install.sh', import.meta.url),
    'utf8',
  )
  const part = script.slice(
    script.indexOf('  # 2. the app'),
    script.indexOf('\n}\n\nmain "$@"'),
  )
  const shell = `
 set -eu
 APP=.
 CASK=mitchmalone/tap/scuttler
 say(){ echo "$*"; }
 ok(){ echo "$*"; }
 fail(){ echo "$*" >&2; exit 1; }
 brew(){
   case "$1" in
     upgrade) echo "$*"; [ "$CASE" != failed ];;
     list) [ "$CASE" != manual ];;
     info) echo '{}';;
     *) exit 99;;
   esac
 }
 plutil(){ echo 0.9.1; }
 plist(){ if [ "$CASE" = stale ]; then echo 0.9.0; else echo 0.9.1; fi; }
 open(){ echo opened; }
 ${part.replaceAll('/usr/libexec/PlistBuddy', 'plist')}
 `
  return spawnSync('/bin/sh', ['-c', shell], {
    encoding: 'utf8',
    env: { NODE_ENV: 'test', PATH: '/nonexistent', CASE: mode },
  })
}

describe('published installer', () => {
  it.each(['failed', 'manual', 'stale'])(
    'does not open a stale app after %s',
    (mode) => {
      const run = install(mode)
      expect(run.status).toBe(1)
      expect(run.stdout).not.toContain('opened')
      expect(run.stdout).not.toContain('installed ')
    },
  )
  it('explicitly upgrades auto-updating casks and checks the installed version', () => {
    const run = install('ok')
    expect(run.status).toBe(0)
    expect(run.stdout).toContain(
      'upgrade --cask --greedy mitchmalone/tap/scuttler',
    )
    expect(run.stdout).toContain('installed 0.9.1')
    expect(run.stdout).toContain('opened')
  })
})
