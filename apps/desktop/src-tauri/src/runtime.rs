//! How a plugin file (script or widget) gets executed. TypeScript is the
//! plugin language (DECISIONS 2026-08-19): a `.ts`/`.js` file runs under
//! **Bun**, falling back to Node when Bun is absent; anything else must be an
//! executable and runs directly (bash, python, a compiled binary — any
//! language still works, TS is simply the one that needs no shebang and no
//! chmod).
//!
//! scuttler launched from Finder inherits a bare PATH — no nvm/Volta/brew
//! shims — so runtimes are located explicitly, the way deps.rs finds
//! `aerospace`: the known homes first, then one question to the user's own
//! shell, which knows every version manager we don't. The answer is cached,
//! and checked on each use: a runtime that was upgraded, moved or removed
//! under us is looked for again rather than spawned into ENOENT until the
//! next relaunch (DECISIONS 2026-12-09).

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Extensions that mean "run me under a JS runtime".
const JS_EXTENSIONS: [&str; 5] = ["ts", "tsx", "js", "mjs", "cjs"];

/// Where mise keeps a tool's installs: one directory per version, plus
/// symlinks (`latest`, `1`, `1.4`) that sort below the versions they point at.
fn mise_installs(home: &Path, tool: &str) -> PathBuf {
    home.join(".local/share/mise/installs").join(tool)
}

/// The version directories under `dir`, newest first.
fn newest_first(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut versions: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    // Lexical sort is wrong for v9 vs v10; sort by parsed semver when possible.
    versions.sort_by_key(|p| semver_key(p));
    versions.reverse();
    versions
}

/// Where Bun installs itself, after PATH and Homebrew: its own home, then the
/// highest mise version installed.
fn bun_candidates(home: &Path) -> Vec<PathBuf> {
    let mut v = vec![home.join(".bun/bin/bun")];
    for p in newest_first(&mise_installs(home, "bun")) {
        v.push(p.join("bin/bun"));
    }
    v
}

/// Node from version managers, after PATH and Homebrew: Volta, then the
/// highest version installed by nvm, fnm or mise.
fn node_candidates(home: &Path) -> Vec<PathBuf> {
    let mut v = vec![home.join(".volta/bin/node")];
    for dir in [
        home.join(".nvm/versions/node"),
        home.join(".local/share/fnm/node-versions"),
        home.join("Library/Application Support/fnm/node-versions"),
        mise_installs(home, "node"),
    ] {
        for p in newest_first(&dir) {
            v.push(p.join("bin/node"));
            v.push(p.join("installation/bin/node")); // fnm layout
        }
    }
    v
}

/// (major, minor, patch) from a `v22.6.0`-style directory name; zeros if not.
fn semver_key(p: &Path) -> (u64, u64, u64) {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let mut parts = name
        .trim_start_matches('v')
        .split('.')
        .map(|s| s.parse().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn first_executable(candidates: Vec<PathBuf>) -> Option<PathBuf> {
    candidates
        .into_iter()
        .find(|p| crate::deps::is_executable(p))
}

/// The JS runtime for plugins: Bun, else Node. `None` = neither found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsRuntime {
    pub path: PathBuf,
    pub bun: bool,
}

/// How long "no runtime anywhere" stands before we look again. The last
/// resort is a login shell, too heavy to start on every tick.
const MISSING_TTL: Duration = Duration::from_secs(60);

/// A shell whose rc files hang must not hang the bar with it.
const SHELL_TIMEOUT: Duration = Duration::from_secs(5);

struct Cache {
    runtime: Option<JsRuntime>,
    /// When the search last came back empty.
    missed: Option<Instant>,
}

static RUNTIME: Mutex<Cache> = Mutex::new(Cache {
    runtime: None,
    missed: None,
});

/// The cached runtime while its file is still there to run; otherwise the
/// result of `resolve`, asked at most once per `MISSING_TTL` while it keeps
/// finding nothing.
fn cached_or(
    cache: &mut Cache,
    now: Instant,
    resolve: impl FnOnce() -> Option<JsRuntime>,
) -> Option<JsRuntime> {
    if let Some(rt) = &cache.runtime {
        if crate::deps::is_executable(&rt.path) {
            return Some(rt.clone());
        }
        cache.runtime = None;
    }
    if cache
        .missed
        .is_some_and(|at| now.duration_since(at) < MISSING_TTL)
    {
        return None;
    }
    cache.runtime = resolve();
    cache.missed = cache.runtime.is_none().then_some(now);
    cache.runtime.clone()
}

/// The path a shell printed for `command -v`: the last line that is an
/// executable file. An interactive shell may greet us first, and an alias or
/// function answers with something that is not a path at all.
fn parse_shell_path(stdout: &str) -> Option<PathBuf> {
    stdout
        .lines()
        .rev()
        .map(|l| PathBuf::from(l.trim()))
        .find(|p| p.is_absolute() && crate::deps::is_executable(p))
}

/// Ask the user's shell where `bin` is, as a terminal would see it (`-lic`,
/// the same flags the terminal hand-off uses): mise, asdf and whatever comes
/// next are set up in rc files this process never read.
fn shell_lookup(bin: &'static str) -> Option<PathBuf> {
    let shell = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|p| crate::deps::is_executable(p))
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"));
    let mut cmd = Command::new(shell);
    cmd.args(["-lic", &format!("command -v {bin}")]);
    let out = crate::widgets::run(&mut cmd, SHELL_TIMEOUT).ok()?;
    parse_shell_path(&out)
}

/// Bun wherever it can be found, then Node: Bun runs `.ts` natively, starts
/// in ~10 ms and is the only one that builds plugin UI; Node strips types
/// from 22.6.
fn resolve() -> Option<JsRuntime> {
    let home = dirs::home_dir().unwrap_or_default();
    if let Some(path) = crate::deps::locate("bun")
        .or_else(|| first_executable(bun_candidates(&home)))
        .or_else(|| shell_lookup("bun"))
    {
        return Some(JsRuntime { path, bun: true });
    }
    crate::deps::locate("node")
        .or_else(|| first_executable(node_candidates(&home)))
        .or_else(|| shell_lookup("node"))
        .map(|path| JsRuntime { path, bun: false })
}

/// The JS runtime for plugins, located once and kept for as long as it is
/// still on disk.
pub fn js_runtime() -> Option<JsRuntime> {
    // A poisoned lock still holds a usable cache: worst case we look again.
    let mut cache = RUNTIME.lock().unwrap_or_else(|e| e.into_inner());
    cached_or(&mut cache, Instant::now(), resolve)
}

/// Human hint for a plugin that needs a runtime nobody has.
pub const NO_RUNTIME_HINT: &str = "needs bun — brew install oven-sh/bun/bun";

pub fn is_js(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| JS_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Whether this file is a plugin candidate at all: a JS/TS source (runtime
/// decides), or any executable file.
pub fn is_plugin_file(path: &Path) -> bool {
    path.is_file() && (is_js(path) || crate::deps::is_executable(path))
}

/// The command that runs `path`: `bun path` / `node path` for JS/TS, the file
/// itself otherwise. Err with a hint when a JS runtime is needed but missing.
/// The runtime's directory is prepended to the child's PATH so a plugin can
/// spawn `bun`/`node`/`npx` itself.
pub fn command_for(path: &Path) -> Result<Command, String> {
    if !is_js(path) {
        return Ok(Command::new(path));
    }
    let rt = js_runtime().ok_or_else(|| NO_RUNTIME_HINT.to_string())?;
    let mut cmd = Command::new(&rt.path);
    if rt.bun {
        cmd.arg("run");
    }
    cmd.arg(path);
    if let Some(dir) = rt.path.parent() {
        let mut paths: Vec<PathBuf> = vec![dir.to_path_buf()];
        if let Some(existing) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(paths) {
            cmd.env("PATH", joined);
        }
    }
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_files_are_recognised_by_extension() {
        assert!(is_js(Path::new("/x/uptime.ts")));
        assert!(is_js(Path::new("/x/UPTIME.TS")));
        assert!(is_js(Path::new("/x/a.mjs")));
        assert!(!is_js(Path::new("/x/a.py")));
        assert!(!is_js(Path::new("/x/noext")));
    }

    #[test]
    fn semver_dirs_sort_numerically() {
        let mut v = [
            PathBuf::from("/n/v9.11.0"),
            PathBuf::from("/n/v22.6.0"),
            PathBuf::from("/n/v10.0.1"),
        ];
        v.sort_by_key(|p| semver_key(p));
        assert_eq!(v.last().unwrap(), &PathBuf::from("/n/v22.6.0"));
        assert_eq!(v.first().unwrap(), &PathBuf::from("/n/v9.11.0"));
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scuttler-rt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn bun_at(path: &Path) -> JsRuntime {
        JsRuntime {
            path: path.to_path_buf(),
            bun: true,
        }
    }

    fn empty() -> Cache {
        Cache {
            runtime: None,
            missed: None,
        }
    }

    #[test]
    fn a_cached_runtime_is_reused_while_it_is_still_on_disk() {
        let dir = temp_dir("reuse");
        let bun = dir.join("bun");
        executable(&bun);
        let mut cache = empty();
        let now = Instant::now();
        assert_eq!(
            cached_or(&mut cache, now, || Some(bun_at(&bun))),
            Some(bun_at(&bun))
        );
        let again = cached_or(&mut cache, now, || panic!("looked again"));
        assert_eq!(again, Some(bun_at(&bun)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The 2026-12-08 failure: Homebrew's bun was removed under a running app
    /// and every widget spawned the dead path until relaunch.
    #[test]
    fn a_cached_runtime_that_vanished_is_looked_for_again() {
        let dir = temp_dir("vanish");
        let (old, new) = (dir.join("old/bun"), dir.join("new/bun"));
        executable(&old);
        executable(&new);
        let mut cache = empty();
        let now = Instant::now();
        cached_or(&mut cache, now, || Some(bun_at(&old)));
        std::fs::remove_file(&old).unwrap();
        assert_eq!(
            cached_or(&mut cache, now, || Some(bun_at(&new))),
            Some(bun_at(&new))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_miss_is_not_retried_until_the_ttl_passes() {
        let dir = temp_dir("miss");
        let bun = dir.join("bun");
        executable(&bun);
        let mut cache = empty();
        let start = Instant::now();
        assert_eq!(cached_or(&mut cache, start, || None), None);
        let soon = start + Duration::from_secs(1);
        assert_eq!(cached_or(&mut cache, soon, || panic!("looked again")), None);
        let later = start + MISSING_TTL;
        assert_eq!(
            cached_or(&mut cache, later, || Some(bun_at(&bun))),
            Some(bun_at(&bun))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mise_installs_are_candidates_newest_first() {
        let home = temp_dir("mise");
        let installs = home.join(".local/share/mise/installs");
        executable(&installs.join("bun/1.4.5/bin/bun"));
        executable(&installs.join("bun/1.10.0/bin/bun"));
        executable(&installs.join("node/24.23.0/bin/node"));
        assert_eq!(
            first_executable(bun_candidates(&home)),
            Some(installs.join("bun/1.10.0/bin/bun"))
        );
        assert_eq!(
            first_executable(node_candidates(&home)),
            Some(installs.join("node/24.23.0/bin/node"))
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_shell_answer_is_the_last_line_that_is_an_executable() {
        assert_eq!(
            parse_shell_path("welcome back\n/bin/sh\n"),
            Some(PathBuf::from("/bin/sh"))
        );
        // An alias, a function, a path that is not there: no answer.
        assert_eq!(parse_shell_path("alias bun=/nowhere/bun\n"), None);
        assert_eq!(parse_shell_path("bun\n"), None);
        assert_eq!(parse_shell_path("/nowhere/bun\n"), None);
        assert_eq!(parse_shell_path(""), None);
    }

    #[test]
    fn non_js_files_run_directly() {
        let cmd = command_for(Path::new("/bin/echo")).unwrap();
        assert_eq!(cmd.get_program(), "/bin/echo");
    }

    #[test]
    fn js_files_run_under_the_located_runtime() {
        // On a machine with bun or node this proves the argv shape; without
        // either it proves the hint. Both are the contract.
        match command_for(Path::new("/tmp/w.ts")) {
            Ok(cmd) => {
                let args: Vec<_> = cmd
                    .get_args()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect();
                assert_eq!(args.last().map(String::as_str), Some("/tmp/w.ts"));
                assert!(cmd.get_envs().any(|(k, _)| k == "PATH"));
            }
            Err(e) => assert_eq!(e, NO_RUNTIME_HINT),
        }
    }
}
