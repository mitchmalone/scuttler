//! scuttler updating itself (DECISIONS 2026-09-16):
//! the `scuttler` source in the `updates` plugin. The check reads the public
//! GitHub Releases feed — the same feed the site's `release.json` is cut from —
//! and sends nothing about the user (invariant 2: the request serves the user,
//! it does not report on them). The install downloads the release zip, checks
//! its sha256 against the release's `SHA256SUMS`, expands it, verifies the
//! bundle's signature against the *running* app's team with `codesign`, swaps
//! the bundle in place by two renames, and relaunches. Nothing is installed
//! unless every check passes; the running app survives any failure untouched.
//!
//! Never offered from a build that is not a signed `.app` — a `tauri dev` run
//! or an ad-hoc dev-install has no team to verify against.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::updates::{UpdateItem, UpdateSource};

pub const SOURCE_ID: &str = "scuttler";
const RELEASES_LATEST: &str = "https://api.github.com/repos/mitchmalone/scuttler/releases/latest";
/// A release zip larger than this is refused rather than downloaded.
const MAX_ZIP_BYTES: u64 = 200 * 1024 * 1024;
/// The only hosts a request may go to, first hop or redirect: the feed, the
/// release assets' `browser_download_url`, and the two hosts GitHub redirects a
/// release download to (DECISIONS 2026-11-30).
const ALLOWED_HOSTS: [&str; 4] = [
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
/// Redirects followed per request, each one checked like the first URL.
const MAX_REDIRECTS: usize = 5;

/// Why the updater refused something before trusting it. Shown as the row's
/// error or the install's last line.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum UpdateError {
    #[error("refused URL: {0} is not a URL")]
    UrlInvalid(String),
    #[error("refused URL: {0} is not https")]
    UrlNotHttps(String),
    #[error("refused URL: {0} is not a GitHub release host")]
    UrlHostNotAllowed(String),
    #[error("refused URL: {0} carries credentials or a port")]
    UrlNotPlain(String),
    #[error("redirect without a Location header")]
    RedirectWithoutLocation,
    #[error("more than {MAX_REDIRECTS} redirects; refused")]
    TooManyRedirects,
    #[error("{0}")]
    Http(String),
}

impl From<UpdateError> for String {
    fn from(e: UpdateError) -> Self {
        e.to_string()
    }
}

/// Pure: a URL the updater may request. `https`, one of `ALLOWED_HOSTS`
/// exactly (no subdomain, no lookalike), no userinfo, the default port.
pub fn check_url(raw: &str) -> Result<url::Url, UpdateError> {
    let url = url::Url::parse(raw).map_err(|_| UpdateError::UrlInvalid(raw.into()))?;
    if url.scheme() != "https" {
        return Err(UpdateError::UrlNotHttps(raw.into()));
    }
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err(UpdateError::UrlNotPlain(raw.into()));
    }
    match url.host_str() {
        Some(host) if ALLOWED_HOSTS.contains(&host) => Ok(url),
        _ => Err(UpdateError::UrlHostNotAllowed(raw.into())),
    }
}

/// Pure: where a redirect leads, resolved against the URL that answered and
/// held to the same rules as a first hop.
pub fn next_hop(from: &url::Url, location: &str) -> Result<url::Url, UpdateError> {
    let to = from
        .join(location)
        .map_err(|_| UpdateError::UrlInvalid(location.into()))?;
    check_url(to.as_str())
}

static CHECK_ENABLED: AtomicBool = AtomicBool::new(true);

/// `config.updates.checkSelf` — off means no request is ever made.
pub fn configure(cfg: &crate::config::UpdatesConfig) {
    CHECK_ENABLED.store(cfg.check_self, Ordering::Relaxed);
}

/// The running bundle, when this process is one: `…/X.app/Contents/MacOS/x`.
fn bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension().and_then(|e| e.to_str()) == Some("app")).then(|| bundle.to_path_buf())
}

/// `TeamIdentifier=…` from `codesign -dv`; None for ad-hoc or unsigned code.
fn team_identifier(bundle: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/codesign")
        .args(["-dv", "--verbose=2"])
        .arg(bundle)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    text.lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set")
        .map(String::from)
}

struct Identity {
    bundle: PathBuf,
    bundle_id: String,
    version: String,
    team: String,
}

/// What we are, resolved once: the bundle, its id and version from Info.plist,
/// and the team it is signed by. None = self-update is unavailable here.
fn identity() -> Option<&'static Identity> {
    static ID: OnceLock<Option<Identity>> = OnceLock::new();
    ID.get_or_init(|| {
        let bundle = bundle_path()?;
        let (bundle_id, version) = plist_id_version(&bundle)?;
        let team = team_identifier(&bundle)?;
        Some(Identity {
            bundle,
            bundle_id,
            version,
            team,
        })
    })
    .as_ref()
}

fn plist_id_version(bundle: &Path) -> Option<(String, String)> {
    let value = plist::Value::from_file(bundle.join("Contents/Info.plist")).ok()?;
    let dict = value.as_dictionary()?;
    let get = |k: &str| dict.get(k).and_then(|v| v.as_string()).map(String::from);
    Some((
        get("CFBundleIdentifier")?,
        get("CFBundleShortVersionString")?,
    ))
}

/// Whether the `scuttler` source exists at all: a signed bundle, and the check on.
pub fn eligible() -> bool {
    CHECK_ENABLED.load(Ordering::Relaxed) && identity().is_some()
}

/// The terminal route for the same upgrade (`t` / `c` in the panel).
pub const UPGRADE_COMMAND: &str = "brew upgrade --cask scuttler";

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(30))
        // The app's name, nothing about the machine or the person.
        .user_agent("scuttler")
        // Redirects are followed by `get`, one checked hop at a time; ureq
        // would follow them to any host.
        .redirects(0)
        .https_only(true)
        .build()
}

pub struct Latest {
    pub version: String,
    pub zip_url: String,
    pub zip_name: String,
    pub sums_url: String,
}

/// The one way a request leaves this module: `url` and every redirect after
/// it pass `check_url` before anything is sent.
fn get(
    agent: &ureq::Agent,
    url: &str,
    accept: Option<&str>,
) -> Result<ureq::Response, UpdateError> {
    let mut url = check_url(url)?;
    for _ in 0..=MAX_REDIRECTS {
        let mut request = agent.request_url("GET", &url);
        if let Some(accept) = accept {
            request = request.set("Accept", accept);
        }
        let response = request
            .call()
            .map_err(|e| UpdateError::Http(short_err(&e)))?;
        if !(300..400).contains(&response.status()) {
            return Ok(response);
        }
        let location = response
            .header("location")
            .ok_or(UpdateError::RedirectWithoutLocation)?;
        url = next_hop(&url, location)?;
    }
    Err(UpdateError::TooManyRedirects)
}

/// The newest stable release's version and asset URLs, or why not.
fn latest(agent: &ureq::Agent) -> Result<Latest, String> {
    let response = get(agent, RELEASES_LATEST, Some("application/vnd.github+json"))?;
    let text = response.into_string().map_err(|e| e.to_string())?;
    let body: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    parse_latest(&body)
}

/// Pure: the parse of GitHub's `releases/latest` payload.
pub fn parse_latest(body: &serde_json::Value) -> Result<Latest, String> {
    let tag = body["tag_name"].as_str().ok_or("no tag_name in release")?;
    let version = tag.trim_start_matches('v').to_string();
    let zip_name = format!("scuttler-{version}.zip");
    let assets = body["assets"].as_array().ok_or("no assets in release")?;
    let url_of = |name: &str| {
        assets
            .iter()
            .find(|a| a["name"].as_str() == Some(name))
            .and_then(|a| a["browser_download_url"].as_str())
            .map(String::from)
    };
    let zip_url = url_of(&zip_name).ok_or_else(|| format!("release {tag} has no {zip_name}"))?;
    let sums_url =
        url_of("SHA256SUMS").ok_or_else(|| format!("release {tag} has no SHA256SUMS"))?;
    // A release whose assets live anywhere else is not offered at all.
    check_url(&zip_url)?;
    check_url(&sums_url)?;
    Ok(Latest {
        version,
        zip_url,
        zip_name,
        sums_url,
    })
}

/// `0.10.0` > `0.9.3`: dotted integers, missing parts are 0, anything after a
/// `-` (a pre-release tag) ignored. Pure.
pub fn is_newer(available: &str, installed: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        v.split('-')
            .next()
            .unwrap_or("")
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    }
    let (a, i) = (parts(available), parts(installed));
    for n in 0..a.len().max(i.len()) {
        let (x, y) = (*a.get(n).unwrap_or(&0), *i.get(n).unwrap_or(&0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// One check: the `scuttler` row of the updates report. An error is the row's
/// `error`, exactly like a package manager's failed check.
pub fn check() -> UpdateSource {
    let mut source = UpdateSource {
        id: SOURCE_ID.into(),
        label: "scuttler".into(),
        upgrade_command: UPGRADE_COMMAND.into(),
        checked_at: now_secs(),
        error: None,
        items: Vec::new(),
        dismissed: Vec::new(),
        admin: None,
        broken: Vec::new(),
        migrations: Vec::new(),
    };
    let Some(id) = identity() else {
        source.error = Some("not an installed, signed build".into());
        return source;
    };
    match latest(&agent()) {
        Err(e) => source.error = Some(e),
        Ok(latest) => {
            if is_newer(&latest.version, &id.version) {
                source.items.push(UpdateItem {
                    name: "scuttler".into(),
                    installed: id.version.clone(),
                    available: latest.version,
                    kind: Some("app".into()),
                    upgrade_command: UPGRADE_COMMAND.into(),
                    dismissed_until: 0,
                });
            }
        }
    }
    source
}

fn update_dir() -> Result<PathBuf, String> {
    let dir = dirs::cache_dir()
        .ok_or("no cache dir")?
        .join("scuttler")
        .join("update");
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Remove what a previous update left (its zip, its stage, the bundle it
/// replaced) — called at boot, once we are demonstrably running the new one.
pub fn cleanup() {
    if let Some(dir) = dirs::cache_dir().map(|d| d.join("scuttler").join("update")) {
        let _ = fs::remove_dir_all(dir);
    }
}

fn get_to_file(agent: &ureq::Agent, url: &str, dest: &Path) -> Result<u64, String> {
    let response = get(agent, url, None)?;
    let mut file = fs::File::create(dest).map_err(|e| e.to_string())?;
    let n = std::io::copy(
        &mut response.into_reader().take(MAX_ZIP_BYTES + 1),
        &mut file,
    )
    .map_err(|e| e.to_string())?;
    if n > MAX_ZIP_BYTES {
        return Err("release zip is implausibly large; refused".into());
    }
    Ok(n)
}

fn get_text(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    get(agent, url, None)?
        .into_string()
        .map_err(|e| e.to_string())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    // sha2 0.11's digest is a byte array with no `LowerHex`, so spell the hex out.
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// The digest `SHA256SUMS` lists for `name` (`<hex>  <name>` per line). Pure.
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut it = line.split_whitespace();
        let hex = it.next()?;
        let file = it.next()?.trim_start_matches('*');
        (file == name).then(|| hex.to_lowercase())
    })
}

/// `codesign --verify` against the running app's team: the download must be
/// intact, strictly valid, nested code included, and signed by *us*.
fn verify_signature(app: &Path, team: &str) -> Result<(), String> {
    let requirement = format!("anchor apple generic and certificate leaf[subject.OU] = \"{team}\"");
    let out = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "-R", &requirement])
        .arg(app)
        .output()
        .map_err(|e| format!("codesign: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr);
        Err(format!(
            "signature rejected: {}",
            msg.lines().last().unwrap_or("").trim()
        ))
    }
}

/// A download we made ourselves carries no quarantine flag; if one is there
/// anyway something else touched the file, and we refuse rather than strip it.
fn quarantined(path: &Path) -> bool {
    Command::new("/usr/bin/xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(path)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Download, verify, swap, relaunch. `progress` gets one line per step for the
/// panel's tail. On `Ok` the process is about to exit; the caller should not
/// touch state after it returns.
pub fn install(progress: &dyn Fn(String)) -> Result<(), String> {
    let id = identity().ok_or("not an installed, signed build")?;
    let agent = agent();
    let latest = latest(&agent)?;
    if !is_newer(&latest.version, &id.version) {
        return Err(format!("{} is already the newest release", id.version));
    }
    let dir = update_dir()?;
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    progress(format!("downloading {} …", latest.zip_name));
    let zip = dir.join(&latest.zip_name);
    let bytes = get_to_file(&agent, &latest.zip_url, &zip)?;
    progress(format!("{:.1} MB", bytes as f64 / 1_048_576.0));

    progress("checking sha256 …".into());
    let sums = get_text(&agent, &latest.sums_url)?;
    let expected = sum_for(&sums, &latest.zip_name)
        .ok_or_else(|| format!("SHA256SUMS has no line for {}", latest.zip_name))?;
    let actual = sha256_file(&zip)?;
    if actual != expected {
        return Err("sha256 mismatch: the download is not the released zip".into());
    }
    if quarantined(&zip) {
        return Err("the download carries a quarantine flag; refused".into());
    }

    progress("expanding …".into());
    let stage = dir.join("stage");
    fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let out = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&zip)
        .arg(&stage)
        .output()
        .map_err(|e| format!("ditto: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "ditto failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let new_app = fs::read_dir(&stage)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("app"))
        .ok_or("the zip holds no .app")?;

    progress("verifying signature …".into());
    let (new_id, new_version) = plist_id_version(&new_app).ok_or("new bundle has no Info.plist")?;
    if new_id != id.bundle_id {
        return Err(format!("bundle id mismatch: {new_id}"));
    }
    if new_version != latest.version {
        return Err(format!(
            "version mismatch: zip says {new_version}, release says {}",
            latest.version
        ));
    }
    verify_signature(&new_app, &id.team)?;
    progress(format!("signed by team {} · ok", id.team));

    progress(format!(
        "installing {} → {}",
        latest.version,
        id.bundle.display()
    ));
    swap_bundle(&id.bundle, &new_app, &dir)?;

    progress("relaunching …".into());
    crate::logbook::breadcrumb(
        "selfupdate",
        &format!(
            "installed {} over {} — relaunching",
            latest.version, id.version
        ),
    );
    relaunch(&id.bundle);
    Ok(())
}

/// Two renames: the running bundle aside (kept until the next boot's
/// `cleanup`, since the process may still page from it), the new one into its
/// place. `rename` across volumes fails, so the aside copy falls back to a
/// sibling path and the install to a `ditto` copy.
fn swap_bundle(installed: &Path, new_app: &Path, dir: &Path) -> Result<(), String> {
    let previous = dir.join("previous.app");
    let _ = fs::remove_dir_all(&previous);
    let aside = match fs::rename(installed, &previous) {
        Ok(()) => previous,
        Err(_) => {
            let sibling = installed.with_extension("app.previous");
            let _ = fs::remove_dir_all(&sibling);
            fs::rename(installed, &sibling)
                .map_err(|e| format!("move the installed app aside: {e}"))?;
            sibling
        }
    };
    if let Err(e) = fs::rename(new_app, installed) {
        // Same-volume rename failed: copy, then restore on any failure so the
        // user is never left without an app.
        let copied = Command::new("/usr/bin/ditto")
            .arg(new_app)
            .arg(installed)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !copied {
            let _ = fs::remove_dir_all(installed);
            let _ = fs::rename(&aside, installed);
            return Err(format!("install the new app: {e}"));
        }
    }
    Ok(())
}

/// Relaunch in a second, from a child that outlives us — through the launchd
/// job when it's loaded, so crash relaunch keeps covering the new instance
/// (`login_item`) — then an orderly exit: the same teardown `RunEvent::Exit`
/// runs, so the supervised `borders` child does not outlive the process.
fn relaunch(bundle: &Path) {
    let path = bundle.to_string_lossy().into_owned();
    let _ = Command::new("/bin/sh")
        .args(["-c", &crate::login_item::relaunch_script(), &path])
        .spawn();
    std::thread::sleep(Duration::from_millis(300));
    crate::desktop::shutdown();
    std::process::exit(0);
}

fn short_err(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        ureq::Error::Transport(t) => t
            .message()
            .map(String::from)
            .unwrap_or_else(|| "network error".into()),
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DL: &str = "https://github.com/mitchmalone/scuttler/releases/download/v0.7.0";

    #[test]
    fn sha256_file_is_lowercase_hex() {
        let path = std::env::temp_dir().join(format!("scuttler-sha256-{}", std::process::id()));
        fs::write(&path, b"abc").unwrap();
        let got = sha256_file(&path);
        let _ = fs::remove_file(&path);
        assert_eq!(
            got.unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn version_order() {
        assert!(is_newer("0.7.0", "0.6.0"));
        assert!(is_newer("0.10.0", "0.9.3"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("0.6.0", "0.6.0"));
        assert!(!is_newer("0.5.9", "0.6.0"));
        assert!(!is_newer("0.6.0-beta.1", "0.6.0"));
        assert!(is_newer("0.6.1", "0.6"));
    }

    #[test]
    fn parses_the_release_feed() {
        let body = serde_json::json!({
            "tag_name": "v0.7.0",
            "assets": [
                {"name": "scuttler-0.7.0.dmg", "browser_download_url": format!("{DL}/scuttler-0.7.0.dmg")},
                {"name": "scuttler-0.7.0.zip", "browser_download_url": format!("{DL}/scuttler-0.7.0.zip")},
                {"name": "SHA256SUMS", "browser_download_url": format!("{DL}/SHA256SUMS")}
            ]
        });
        let l = parse_latest(&body).unwrap();
        assert_eq!(l.version, "0.7.0");
        assert_eq!(l.zip_name, "scuttler-0.7.0.zip");
        assert_eq!(l.zip_url, format!("{DL}/scuttler-0.7.0.zip"));
        assert_eq!(l.sums_url, format!("{DL}/SHA256SUMS"));
        // A release without the zip is not installable and not offered.
        let no_zip = serde_json::json!({"tag_name": "v0.7.0", "assets": [
            {"name": "SHA256SUMS", "browser_download_url": format!("{DL}/SHA256SUMS")}]});
        assert!(parse_latest(&no_zip).is_err());
    }

    #[test]
    fn a_feed_pointing_off_github_is_not_offered() {
        for bad in [
            "https://example.com/scuttler-0.7.0.zip",
            "http://github.com/mitchmalone/scuttler/releases/download/v0.7.0/scuttler-0.7.0.zip",
        ] {
            let body = serde_json::json!({"tag_name": "v0.7.0", "assets": [
                {"name": "scuttler-0.7.0.zip", "browser_download_url": bad},
                {"name": "SHA256SUMS", "browser_download_url": format!("{DL}/SHA256SUMS")}]});
            assert!(parse_latest(&body).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_https_github_hosts_are_requested() {
        // What the pipeline produces and where GitHub sends it.
        for ok in [
            RELEASES_LATEST,
            "https://github.com/mitchmalone/scuttler/releases/download/v0.9.1/scuttler-0.9.1.zip",
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/1/2?X-Amz-Signature=abc",
            "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sp=r&sig=abc",
            "https://GitHub.com/mitchmalone/scuttler/releases/download/v0.9.1/SHA256SUMS",
            "https://github.com:443/mitchmalone/scuttler",
        ] {
            assert!(check_url(ok).is_ok(), "{ok}");
        }
        let refused = |url: &str| check_url(url).unwrap_err();
        assert_eq!(
            refused("http://github.com/a"),
            UpdateError::UrlNotHttps("http://github.com/a".into())
        );
        assert!(matches!(
            refused("file:///etc/passwd"),
            UpdateError::UrlNotHttps(_)
        ));
        assert!(matches!(refused("not a url"), UpdateError::UrlInvalid(_)));
        for host in [
            "https://example.com/a",
            "https://github.com.example.com/a",
            "https://examplegithub.com/a",
            "https://raw.githubusercontent.com/a",
            "https://gist.github.com/a",
            "https://github.com./a",
            "https://127.0.0.1/a",
        ] {
            assert!(
                matches!(refused(host), UpdateError::UrlHostNotAllowed(_)),
                "{host}"
            );
        }
        for odd in [
            "https://github.com@example.com/a",
            "https://user:pw@github.com/a",
            "https://github.com:8443/a",
        ] {
            assert!(matches!(refused(odd), UpdateError::UrlNotPlain(_)), "{odd}");
        }
    }

    #[test]
    fn every_redirect_hop_is_checked() {
        let from = check_url(&format!("{DL}/scuttler-0.9.1.zip")).unwrap();
        let cdn = "https://release-assets.githubusercontent.com/asset/1?sig=abc";
        assert_eq!(next_hop(&from, cdn).unwrap().as_str(), cdn);
        // A relative Location stays on the host that answered.
        assert_eq!(
            next_hop(&from, "/other/path").unwrap().as_str(),
            "https://github.com/other/path"
        );
        assert!(matches!(
            next_hop(&from, "https://example.com/scuttler-0.9.1.zip"),
            Err(UpdateError::UrlHostNotAllowed(_))
        ));
        assert!(matches!(
            next_hop(&from, "//example.com/x"),
            Err(UpdateError::UrlHostNotAllowed(_))
        ));
        assert!(matches!(
            next_hop(&from, "http://objects.githubusercontent.com/x"),
            Err(UpdateError::UrlNotHttps(_))
        ));
    }

    #[test]
    fn reads_the_sums_file() {
        let sums = "abc123  scuttler-0.7.0.zip\nDEF456  scuttler-0.7.0.dmg\n";
        assert_eq!(
            sum_for(sums, "scuttler-0.7.0.zip").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            sum_for(sums, "scuttler-0.7.0.dmg").as_deref(),
            Some("def456")
        );
        assert_eq!(sum_for(sums, "other.zip"), None);
    }

    #[test]
    fn a_dev_build_is_never_eligible() {
        // cargo test runs from target/debug/deps, not a bundle.
        assert!(bundle_path().is_none());
        assert!(!eligible());
    }
}
