//! scuttler updating itself (DECISIONS 2026-09-16):
//! the `scuttler` source in the `updates` plugin. The check reads the public
//! GitHub Releases feed — the same feed the site's `release.json` is cut from —
//! and sends nothing about the user (invariant 2: the request serves the user,
//! it does not report on them). The install downloads the release zip, checks
//! its sha256 against the release's `SHA256SUMS`, lists its entries and refuses
//! any that would leave the stage, expands it into a fresh private directory,
//! verifies the bundle's signature as Developer ID for the *running* app's
//! team with `codesign`, swaps the bundle in place by two renames, and
//! relaunches. Every request is `https` to a GitHub release host, redirects
//! included (DECISIONS 2026-11-30). Nothing is installed unless every check
//! passes. A failed rollback names the retained backup.
//!
//! Never offered from a build that is not a signed `.app` — a `tauri dev` run
//! or an ad-hoc dev-install has no team to verify against.

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::DirBuilderExt;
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
    #[error("unreadable zip: {0}")]
    Zip(String),
    #[error("zip entry {0:?} is absolute or climbs out with `..`; refused")]
    EntryEscapes(String),
    #[error("zip entry {0:?} sits behind a symlink; refused")]
    EntryThroughSymlink(String),
    #[error("symlink {name:?} points outside the bundle ({target:?}); refused")]
    SymlinkEscapes { name: String, target: String },
    #[error("create {0}: {1}")]
    Stage(String, String),
    #[error("cannot pin the signature to {0:?}")]
    Identity(String),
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
pub const UPGRADE_COMMAND: &str = "brew upgrade --cask --greedy mitchmalone/tap/scuttler";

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
        superseded: Vec::new(),
        superseded_error: None,
        replace_admin: None,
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

/// Where an update is staged. The parent exists on return; the directory
/// itself is `install`'s to create, fresh and private, every time.
fn update_dir() -> Result<PathBuf, String> {
    let parent = dirs::cache_dir().ok_or("no cache dir")?.join("scuttler");
    fs::create_dir_all(&parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    Ok(parent.join("update"))
}

/// Preserve the recovery copy until the expected bundle and version boot.
/// A retry from the old process must never erase the last usable app.
fn record_target(dir: &Path, bundle: &Path, version: &str) -> Result<(), String> {
    let target = serde_json::to_vec(&(bundle, version)).map_err(|e| e.to_string())?;
    fs::write(dir.join("target.json"), target).map_err(|e| format!("record update target: {e}"))
}

fn clear_stage(dir: &Path, running: Option<(&Path, &str)>) -> Result<(), String> {
    let previous = dir.join("previous.app");
    if previous.try_exists().map_err(|e| e.to_string())? {
        let target = fs::read(dir.join("target.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<(PathBuf, String)>(&bytes).ok());
        if running.is_none() || target.as_ref().map(|(p, v)| (p.as_path(), v.as_str())) != running {
            return Err(format!(
                "update unfinished, previous app kept at {}",
                previous.display()
            ));
        }
    }
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("clear {}: {e}", dir.display())),
    }
}

pub fn cleanup() {
    if let Some(dir) = dirs::cache_dir().map(|d| d.join("scuttler").join("update")) {
        if !dir.exists() {
            return;
        }
        let running = identity().map(|id| (id.bundle.as_path(), id.version.as_str()));
        if let Err(e) = clear_stage(&dir, running) {
            crate::logbook::breadcrumb("selfupdate", &e);
        }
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

/// Pure: the requirement a release must satisfy, which is the designated
/// requirement Developer ID signing gives the bundle (`scripts/release.sh`
/// signs with "Developer ID Application" and refuses to ship anything else):
/// this bundle id, Apple's root, an intermediate carrying the Developer ID CA
/// extension (…6.2.6), a leaf carrying the Developer ID Application extension
/// (…6.1.13), and our team. Mac App Store, Apple Development and ad-hoc
/// signatures for the same team no longer pass. Both values come from the
/// running bundle and are held to plain characters before they are quoted
/// into the requirement language.
pub fn signing_requirement(bundle_id: &str, team: &str) -> Result<String, UpdateError> {
    let plain = |s: &str, extra: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    if !plain(bundle_id, ".-") {
        return Err(UpdateError::Identity(bundle_id.into()));
    }
    if !plain(team, "") {
        return Err(UpdateError::Identity(team.into()));
    }
    Ok(format!(
        "identifier \"{bundle_id}\" and anchor apple generic \
         and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
         and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
         and certificate leaf[subject.OU] = \"{team}\""
    ))
}

/// `codesign -R` and `csreq -r` read their argument as a *file path* unless it
/// starts with `=`; bare requirement text fails as "No such file or directory
/// / invalid requirement specification", rejecting a good release.
fn requirement_arg(requirement: &str) -> String {
    format!("={requirement}")
}

/// `codesign --verify` against the running app's identity: the download must
/// be intact, strictly valid, nested code included, and Developer ID signed by
/// *us*.
fn verify_signature(app: &Path, bundle_id: &str, team: &str) -> Result<(), String> {
    let requirement = requirement_arg(&signing_requirement(bundle_id, team)?);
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

/// One entry of a zip's central directory: its path, and where it points when
/// it is a symlink.
#[derive(Debug, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    pub link: Option<String>,
}

const EOCD_SIG: u32 = 0x0605_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;
/// Central directories and symlink targets past these are not a release's.
const MAX_CENTRAL_BYTES: u64 = 16 * 1024 * 1024;
const MAX_LINK_BYTES: u32 = 4096;

fn le16(bytes: &[u8], at: usize) -> Result<u16, UpdateError> {
    bytes
        .get(at..at + 2)
        .and_then(|b| b.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or_else(|| UpdateError::Zip("truncated record".into()))
}

fn le32(bytes: &[u8], at: usize) -> Result<u32, UpdateError> {
    bytes
        .get(at..at + 4)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or_else(|| UpdateError::Zip("truncated record".into()))
}

fn read_at<R: Read + Seek>(zip: &mut R, at: u64, len: usize) -> Result<Vec<u8>, UpdateError> {
    let mut buf = vec![0u8; len];
    zip.seek(SeekFrom::Start(at))
        .and_then(|_| zip.read_exact(&mut buf))
        .map_err(|e| UpdateError::Zip(e.to_string()))?;
    Ok(buf)
}

/// The zip's entries, read from its central directory without expanding
/// anything, so they can be judged before `ditto` touches the disk. Strict
/// where a release zip (`ditto -c -k --keepParent`, `scripts/release.sh`) is
/// plain: one disk, no zip64, no trailing comment, and each entry's local
/// header must carry the same name the directory lists, since an extractor may
/// read either.
pub fn list_zip<R: Read + Seek>(zip: &mut R) -> Result<Vec<ZipEntry>, UpdateError> {
    let bad = |why: &str| UpdateError::Zip(why.into());
    let len = zip
        .seek(SeekFrom::End(0))
        .map_err(|e| UpdateError::Zip(e.to_string()))?;
    if len < 22 {
        return Err(bad("no end-of-directory record"));
    }
    let eocd = read_at(zip, len - 22, 22)?;
    if le32(&eocd, 0)? != EOCD_SIG || le16(&eocd, 20)? != 0 {
        return Err(bad("no end-of-directory record"));
    }
    let (count, size, offset) = (le16(&eocd, 10)?, le32(&eocd, 12)?, le32(&eocd, 16)?);
    if le16(&eocd, 4)? != 0 || le16(&eocd, 6)? != 0 || le16(&eocd, 8)? != count {
        return Err(bad("multi-disk archive"));
    }
    if count == u16::MAX || size == u32::MAX || offset == u32::MAX {
        return Err(bad("zip64 archive"));
    }
    if u64::from(size) > MAX_CENTRAL_BYTES || u64::from(offset) + u64::from(size) > len - 22 {
        return Err(bad("directory out of bounds"));
    }
    let central = read_at(zip, u64::from(offset), size as usize)?;

    let mut entries = Vec::with_capacity(usize::from(count));
    let mut at = 0usize;
    for _ in 0..count {
        if le32(&central, at)? != CENTRAL_SIG {
            return Err(bad("bad directory entry"));
        }
        let method = le16(&central, at + 10)?;
        let stored = le32(&central, at + 20)?;
        let name_len = usize::from(le16(&central, at + 28)?);
        let extra_len = usize::from(le16(&central, at + 30)?);
        let comment_len = usize::from(le16(&central, at + 32)?);
        // The Unix mode rides in the high half of the external attributes.
        let mode = le32(&central, at + 38)? >> 16;
        let local = le32(&central, at + 42)?;
        let raw_name = central
            .get(at + 46..at + 46 + name_len)
            .ok_or_else(|| bad("truncated record"))?;
        let name = std::str::from_utf8(raw_name)
            .map_err(|_| bad("entry name is not UTF-8"))?
            .to_string();
        if stored == u32::MAX || local == u32::MAX {
            return Err(bad("zip64 archive"));
        }

        let header = read_at(zip, u64::from(local), 30)?;
        if le32(&header, 0)? != LOCAL_SIG {
            return Err(bad("bad local header"));
        }
        let local_name_len = usize::from(le16(&header, 26)?);
        let local_extra_len = u64::from(le16(&header, 28)?);
        if read_at(zip, u64::from(local) + 30, local_name_len)? != raw_name {
            return Err(bad("local header names a different entry"));
        }

        let link = if mode & 0o170_000 == 0o120_000 {
            // A symlink's target is its content; `ditto` stores it uncompressed.
            if method != 0 || stored > MAX_LINK_BYTES {
                return Err(bad("unreadable symlink"));
            }
            let data = u64::from(local) + 30 + local_name_len as u64 + local_extra_len;
            let target = read_at(zip, data, stored as usize)?;
            Some(String::from_utf8(target).map_err(|_| bad("symlink target is not UTF-8"))?)
        } else {
            None
        };
        entries.push(ZipEntry { name, link });
        at += 46 + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

/// Pure: whether a symlink at the relative path `name` pointing at `target`
/// lands inside the root both paths are relative to. Lexical, which is exact
/// once no entry sits behind another symlink (`check_entries`).
fn link_stays_inside(name: &str, target: &str) -> bool {
    if target.is_empty() || target.starts_with('/') || target.contains('\0') {
        return false;
    }
    let mut depth = name
        .trim_end_matches('/')
        .split('/')
        .filter(|c| !c.is_empty() && *c != ".")
        .count()
        .saturating_sub(1);
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            _ => depth += 1,
        }
    }
    true
}

/// Pure: the listing is safe to expand into an empty directory. No entry is
/// absolute or has a `..` component, no symlink points outside the root, and
/// nothing is written through a symlink.
pub fn check_entries(entries: &[ZipEntry]) -> Result<(), UpdateError> {
    let links: HashSet<&str> = entries
        .iter()
        .filter(|e| e.link.is_some())
        .map(|e| e.name.trim_end_matches('/'))
        .collect();
    for entry in entries {
        let name = entry.name.as_str();
        if name.is_empty()
            || name.starts_with('/')
            || name.contains('\0')
            || name.split('/').any(|c| c == "..")
        {
            return Err(UpdateError::EntryEscapes(name.into()));
        }
        let path = name.trim_end_matches('/');
        if path
            .match_indices('/')
            .any(|(i, _)| links.contains(&path[..i]))
        {
            return Err(UpdateError::EntryThroughSymlink(name.into()));
        }
        if let Some(target) = &entry.link {
            if !link_stays_inside(name, target) {
                return Err(UpdateError::SymlinkEscapes {
                    name: name.into(),
                    target: target.clone(),
                });
            }
        }
    }
    Ok(())
}

/// The same symlink rule, asked of what `ditto` actually wrote: the listing is
/// the gate, this is the check that the extractor agreed with it.
fn check_extracted(root: &Path) -> Result<(), UpdateError> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let read = fs::read_dir(&dir).map_err(|e| UpdateError::Zip(e.to_string()))?;
        for item in read {
            let path = item.map_err(|e| UpdateError::Zip(e.to_string()))?.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| UpdateError::Zip(e.to_string()))?;
            if meta.file_type().is_symlink() {
                let name = path
                    .strip_prefix(root)
                    .ok()
                    .and_then(Path::to_str)
                    .unwrap_or("");
                let target = fs::read_link(&path).map_err(|e| UpdateError::Zip(e.to_string()))?;
                let target = target.to_str().unwrap_or("");
                if name.is_empty() || !link_stays_inside(name, target) {
                    return Err(UpdateError::SymlinkEscapes {
                        name: path.display().to_string(),
                        target: target.into(),
                    });
                }
            } else if meta.is_dir() {
                pending.push(path);
            }
        }
    }
    Ok(())
}

/// A directory that did not exist a moment ago and only this user can enter.
/// Fails rather than adopt one that is already there.
fn fresh_private_dir(path: &Path) -> Result<(), UpdateError> {
    fs::DirBuilder::new()
        .mode(0o700)
        .create(path)
        .map_err(|e| UpdateError::Stage(path.display().to_string(), e.to_string()))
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
    clear_stage(&dir, None)?;
    fresh_private_dir(&dir)?;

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
    let entries =
        list_zip(&mut fs::File::open(&zip).map_err(|e| UpdateError::Zip(e.to_string()))?)?;
    check_entries(&entries)?;
    let stage = dir.join("stage");
    fresh_private_dir(&stage)?;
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
    check_extracted(&stage)?;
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
    verify_signature(&new_app, &id.bundle_id, &id.team)?;
    progress(format!("Developer ID, team {} · ok", id.team));

    progress(format!(
        "installing {} → {}",
        latest.version,
        id.bundle.display()
    ));
    record_target(&dir, &id.bundle, &latest.version)?;
    swap_bundle(&id.bundle, &new_app, &dir)?;

    progress("relaunching …".into());
    let mut helper = Command::new("/bin/sh");
    helper
        .arg("-c")
        .arg(relaunch_script())
        .arg(&id.bundle)
        .arg(dir.join("previous.app"));
    start_relaunch(&id.bundle, &new_app, &dir, &mut helper)?;
    crate::logbook::breadcrumb(
        "selfupdate",
        &format!(
            "installed {} over {} — relaunching",
            latest.version, id.version
        ),
    );
    std::thread::sleep(Duration::from_millis(300));
    crate::desktop::shutdown();
    std::process::exit(0);
}

/// Use two same-volume renames. Cross-volume installs need a manual update.
/// Copying straight into the live location could leave a partial app.
fn swap_bundle(installed: &Path, new_app: &Path, dir: &Path) -> Result<(), String> {
    let previous = dir.join("previous.app");
    fs::rename(installed, &previous)
        .map_err(|e| format!("could not move the installed app aside ({e}). Update manually."))?;
    if let Err(e) = fs::rename(new_app, installed) {
        return restore(&previous, installed, &format!("install new app: {e}"));
    }
    Ok(())
}

/// Even a successful recovery is a failed update for the caller.
fn restore(previous: &Path, installed: &Path, why: &str) -> Result<(), String> {
    match fs::rename(previous, installed) {
        Ok(()) => Err(format!("{why}. Previous app restored.")),
        Err(e) => Err(format!(
            "{why}. Could not restore {} ({e}). Previous app kept at {}",
            installed.display(),
            previous.display()
        )),
    }
}

/// The helper runs after exit, so a failed launch request goes to the system
/// log. Pass paths as positional arguments, including names with spaces.
fn relaunch_script() -> String {
    format!(
        r#"{} || {{ /usr/bin/logger -t scuttler "Relaunch failed. Open $0 manually. Previous app at $1"; exit 1; }}"#,
        crate::login_item::relaunch_script()
    )
}

/// Keep the current process running if the helper cannot even start.
fn start_relaunch(
    installed: &Path,
    new_app: &Path,
    dir: &Path,
    helper: &mut Command,
) -> Result<(), String> {
    if let Err(e) = helper.spawn() {
        let previous = dir.join("previous.app");
        let why = format!("could not start relaunch helper: {e}");
        fs::rename(installed, new_app).map_err(|e| {
            format!(
                "{why}. Could not move the new bundle aside ({e}). Previous app kept at {}",
                previous.display()
            )
        })?;
        return restore(&previous, installed, &why);
    }
    Ok(())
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

    /// A stored-only zip, built by hand: `(name, unix mode, content)`.
    fn zip_of(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for (name, mode, data) in entries {
            let offset = out.len() as u32;
            let sizes = (data.len() as u32).to_le_bytes();
            let name_len = (name.len() as u16).to_le_bytes();
            out.extend(LOCAL_SIG.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // version, flags, method, time, date
            out.extend([0; 4]); // crc, unread here
            out.extend(sizes);
            out.extend(sizes);
            out.extend(name_len);
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            out.extend(*data);
            central.extend(CENTRAL_SIG.to_le_bytes());
            central.extend([20, 3, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // made by unix
            central.extend([0; 4]);
            central.extend(sizes);
            central.extend(sizes);
            central.extend(name_len);
            central.extend([0; 8]); // extra, comment, disk, internal attrs
            central.extend((mode << 16).to_le_bytes());
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let count = (entries.len() as u16).to_le_bytes();
        let (size, offset) = (central.len() as u32, out.len() as u32);
        out.extend(central);
        out.extend(EOCD_SIG.to_le_bytes());
        out.extend([0; 4]);
        out.extend(count);
        out.extend(count);
        out.extend(size.to_le_bytes());
        out.extend(offset.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    const DIR: u32 = 0o040_755;
    const FILE: u32 = 0o100_644;
    const LINK: u32 = 0o120_755;

    fn judge(entries: &[(&str, u32, &[u8])]) -> Result<(), UpdateError> {
        let listed = list_zip(&mut std::io::Cursor::new(zip_of(entries)))?;
        check_entries(&listed)
    }

    #[test]
    fn lists_a_zip_without_expanding_it() {
        let zip = zip_of(&[
            ("scuttler.app/", DIR, b""),
            ("scuttler.app/Contents/Info.plist", FILE, b"<plist/>"),
            ("scuttler.app/Contents/Current", LINK, b"MacOS"),
        ]);
        let listed = list_zip(&mut std::io::Cursor::new(zip)).unwrap();
        let entry = |name: &str, link: Option<&str>| ZipEntry {
            name: name.into(),
            link: link.map(String::from),
        };
        assert_eq!(
            listed,
            vec![
                entry("scuttler.app/", None),
                entry("scuttler.app/Contents/Info.plist", None),
                entry("scuttler.app/Contents/Current", Some("MacOS")),
            ]
        );
        assert_eq!(check_entries(&listed), Ok(()));
    }

    #[test]
    fn a_bundle_shaped_zip_passes() {
        // Framework symlinks, the only kind a macOS bundle carries.
        let fw = "scuttler.app/Contents/Frameworks/X.framework";
        assert_eq!(
            judge(&[
                ("scuttler.app/", DIR, b""),
                ("scuttler.app/Contents/MacOS/scuttler", 0o100_755, b"bin"),
                ("scuttler.app/Contents/._CodeResources", FILE, b"xattr"),
                (&format!("{fw}/Versions/A/X"), FILE, b"lib"),
                (&format!("{fw}/Versions/Current"), LINK, b"A"),
                (&format!("{fw}/X"), LINK, b"Versions/Current/X"),
                (&format!("{fw}/Up"), LINK, b"../../MacOS/scuttler"),
            ]),
            Ok(())
        );
    }

    #[test]
    fn entries_that_leave_the_root_are_refused() {
        for name in [
            "../evil",
            "scuttler.app/../../evil",
            "scuttler.app/Contents/..",
            "/etc/evil",
            "",
        ] {
            assert_eq!(
                judge(&[(name, FILE, b"x")]),
                Err(UpdateError::EntryEscapes(name.into())),
                "{name}"
            );
        }
        // Dots that are not a `..` component are ordinary names.
        assert_eq!(judge(&[("a/..b/c..", FILE, b"x")]), Ok(()));
    }

    #[test]
    fn symlinks_that_point_outside_are_refused() {
        for (name, target) in [
            ("link", ".."),
            ("link", "/etc"),
            ("link", ""),
            ("a/link", "../.."),
            ("a/b/link", "../../../x"),
            ("a/link", "b/../../../x"),
        ] {
            assert_eq!(
                judge(&[(name, LINK, target.as_bytes())]),
                Err(UpdateError::SymlinkEscapes {
                    name: name.into(),
                    target: target.into()
                }),
                "{name} -> {target}"
            );
        }
        assert_eq!(judge(&[("a/b/link", LINK, b"../../x")]), Ok(()));
    }

    #[test]
    fn nothing_is_written_through_a_symlink() {
        // `here -> .` would make `here/here/up -> ../..` climb out for real
        // while looking contained on paper.
        assert_eq!(
            judge(&[("here", LINK, b"."), ("here/here/up", LINK, b"../..")]),
            Err(UpdateError::EntryThroughSymlink("here/here/up".into()))
        );
        // Whatever the order, and for plain files too.
        assert_eq!(
            judge(&[("a/b/file", FILE, b"x"), ("a", LINK, b"elsewhere")]),
            Err(UpdateError::EntryThroughSymlink("a/b/file".into()))
        );
    }

    #[test]
    fn a_zip_that_is_not_plain_is_refused() {
        let list = |bytes: Vec<u8>| list_zip(&mut std::io::Cursor::new(bytes));
        let good = zip_of(&[("a/file", FILE, b"x")]);
        assert!(list(good.clone()).is_ok());
        assert!(matches!(list(Vec::new()), Err(UpdateError::Zip(_))));
        assert!(matches!(
            list(b"not a zip at all, just bytes".to_vec()),
            Err(UpdateError::Zip(_))
        ));
        // Truncated: the directory no longer fits before its end record.
        let mut cut = good.clone();
        cut.drain(0..10);
        assert!(matches!(list(cut), Err(UpdateError::Zip(_))));
        // The local header and the directory disagree about the name.
        let mut split = good.clone();
        split[30] = b'b';
        assert_eq!(
            list(split),
            Err(UpdateError::Zip(
                "local header names a different entry".into()
            ))
        );
        // A compressed symlink cannot be judged.
        let mut packed = zip_of(&[("link", LINK, b"..")]);
        let central = packed.len() - 22 - 46 - 4;
        packed[central + 10] = 8;
        assert_eq!(
            list(packed),
            Err(UpdateError::Zip("unreadable symlink".into()))
        );
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scuttler-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn only_the_updated_app_cleans_up_the_backup() {
        let dir = scratch("swap-ok");
        let old = dir.join("installed.app");
        let new = dir.join("new.app");
        let stage = dir.join("update");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::create_dir_all(&stage).unwrap();
        fs::write(old.join("version"), "old").unwrap();
        fs::write(new.join("version"), "new").unwrap();
        record_target(&stage, &old, "2").unwrap();
        swap_bundle(&old, &new, &stage).unwrap();
        assert_eq!(fs::read_to_string(old.join("version")).unwrap(), "new");
        assert!(clear_stage(&stage, Some((&old, "1"))).is_err());
        assert!(clear_stage(&stage, Some((&new, "2"))).is_err());
        assert!(stage.join("previous.app").exists());
        clear_stage(&stage, Some((&old, "2"))).unwrap();
        assert!(!stage.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn relaunch_shell_is_valid_and_reports_failure() {
        let script = relaunch_script();
        assert!(Command::new("/bin/sh")
            .args(["-n", "-c", &script])
            .status()
            .unwrap()
            .success());
        assert!(script.contains("logger"));
    }

    #[test]
    fn a_failed_swap_restores_the_running_bundle() {
        let dir = scratch("swap-fail");
        let old = dir.join("installed.app");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("version"), "old").unwrap();
        let error = swap_bundle(&old, &dir.join("missing.app"), &dir).unwrap_err();
        assert!(error.contains("restored"), "{error}");
        assert_eq!(fs::read_to_string(old.join("version")).unwrap(), "old");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_restore_preserves_the_backup_and_reports_its_location() {
        let dir = scratch("restore-fail");
        let previous = dir.join("previous.app");
        let installed = dir.join("installed.app");
        fs::create_dir_all(&previous).unwrap();
        fs::create_dir_all(&installed).unwrap();
        fs::write(installed.join("occupied"), "occupied").unwrap();
        let error = restore(&previous, &installed, "failed swap").unwrap_err();
        assert!(error.contains(previous.to_str().unwrap()), "{error}");
        assert!(previous.exists());
        assert!(clear_stage(&dir, None).is_err());
        assert!(previous.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_relaunch_helper_keeps_the_app_alive_and_restores_the_old_version() {
        let dir = scratch("relaunch-fail");
        let old = dir.join("installed.app");
        let new = dir.join("new.app");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("version"), "old").unwrap();
        swap_bundle(&old, &new, &dir).unwrap();
        let error =
            start_relaunch(&old, &new, &dir, &mut Command::new(dir.join("missing"))).unwrap_err();
        assert!(error.contains("relaunch"), "{error}");
        assert_eq!(fs::read_to_string(old.join("version")).unwrap(), "old");
        fs::remove_dir_all(dir).unwrap();
    }

    /// What `scripts/release.sh` runs: `ditto -c -k --keepParent X.app X.zip`.
    #[test]
    fn reads_what_ditto_writes() {
        let dir = scratch("ditto");
        let app = dir.join("demo.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/Info.plist"), "x".repeat(4096)).unwrap();
        fs::write(app.join("Contents/MacOS/demo"), b"bin").unwrap();
        std::os::unix::fs::symlink("MacOS/demo", app.join("Contents/demo")).unwrap();
        let zip = dir.join("demo.zip");
        let made = Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&app)
            .arg(&zip)
            .status()
            .unwrap();
        assert!(made.success());
        let listed = list_zip(&mut fs::File::open(&zip).unwrap());
        let _ = fs::remove_dir_all(&dir);
        let listed = listed.unwrap();
        let names: Vec<&str> = listed.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"demo.app/Contents/Info.plist"), "{names:?}");
        let link = listed
            .iter()
            .find(|e| e.name == "demo.app/Contents/demo")
            .unwrap();
        assert_eq!(link.link.as_deref(), Some("MacOS/demo"));
        assert_eq!(check_entries(&listed), Ok(()));
    }

    #[test]
    fn the_stage_is_fresh_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("stage");
        fresh_private_dir(&dir).unwrap();
        let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        // Never adopts a directory that is already there.
        let again = fresh_private_dir(&dir);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(mode, 0o700);
        assert!(matches!(again, Err(UpdateError::Stage(_, _))));
    }

    #[test]
    fn an_extracted_symlink_that_escapes_is_refused() {
        let dir = scratch("extracted");
        fs::create_dir_all(dir.join("a.app/Contents")).unwrap();
        std::os::unix::fs::symlink("Contents", dir.join("a.app/inside")).unwrap();
        let fine = check_extracted(&dir);
        std::os::unix::fs::symlink("../../..", dir.join("a.app/Contents/out")).unwrap();
        let escaped = check_extracted(&dir);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(fine, Ok(()));
        assert!(matches!(escaped, Err(UpdateError::SymlinkEscapes { .. })));
    }

    #[test]
    fn the_requirement_is_developer_id_for_our_team() {
        assert_eq!(
            signing_requirement("com.mitchmalone.scuttlarr", "ABCDE12345").unwrap(),
            "identifier \"com.mitchmalone.scuttlarr\" and anchor apple generic \
             and certificate 1[field.1.2.840.113635.100.6.2.6] exists \
             and certificate leaf[field.1.2.840.113635.100.6.1.13] exists \
             and certificate leaf[subject.OU] = \"ABCDE12345\""
        );
        // Nothing that could close the quote and extend the requirement.
        for team in ["", "ABC\" or anchor apple", "ABC DEF", "not set"] {
            assert_eq!(
                signing_requirement("com.mitchmalone.scuttlarr", team),
                Err(UpdateError::Identity(team.into()))
            );
        }
        assert!(signing_requirement("com.x\" or \"y", "ABCDE12345").is_err());
    }

    /// The system's own compiler takes the argument exactly as `codesign` is
    /// handed it: as requirement text, and well-formed.
    #[test]
    fn the_requirement_compiles_as_text() {
        let requirement = signing_requirement("com.mitchmalone.scuttlarr", "ABCDE12345").unwrap();
        let compiled = |arg: &str| {
            Command::new("/usr/bin/csreq")
                .args(["-t", "-r", arg])
                .output()
                .unwrap()
        };
        let out = compiled(&requirement_arg(&requirement));
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("1.2.840.113635.100.6.1.13"), "{text}");
        assert!(text.contains("ABCDE12345"), "{text}");
        // Without the `=` the same text is taken for a path and refused.
        assert!(!compiled(&requirement).status.success());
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
