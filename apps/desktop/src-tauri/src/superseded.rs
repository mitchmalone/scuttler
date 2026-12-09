//! Superseded apps (DECISIONS 2026-12-03): an App Store app replaced by a new
//! app under a new App Store id never shows in `mas outdated`, so the old one
//! sits there for good (Pages 14.5 beside Pages 16.0). This module finds
//! them; `updates.rs` carries them on the App Store row and runs the switch.
//!
//! Three ways an app is superseded:
//! - two installed App Store apps share a name under different ids: the lower
//!   version is superseded, and the fix is to remove it (`Action::Remove`);
//! - an installed App Store app whose seller lists another Mac app of the
//!   same name (or the same last bundle-id part) at a higher version, which
//!   is not installed: install that, then remove this (`Action::Switch`).
//!   Found by the App Store lookup below;
//! - an `Xcode…beta….app` in /Applications older than the App Store Xcode:
//!   nothing to install, it goes to the Trash (`Action::Trash`).
//!
//! Detection is pure over `mas list --json`, the lookup cache and the beta
//! bundles read off disk. The lookup is the one request scuttler makes here:
//! `itunes.apple.com/lookup` with the installed App Store ids, then once per
//! seller. It sends ids Apple issued and nothing about the Mac or the person,
//! is cached for a day, runs on its own thread after a check, and a failure
//! is a line on the App Store row (invariant 2).

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The runner's source id for a switch job: not a package manager, so
/// "upgrade everything" never reaches it.
pub const SOURCE_ID: &str = "superseded";
const XCODE_BUNDLE_ID: &str = "com.apple.dt.Xcode";
/// A store answer is good for a day: replacements land months apart.
const LOOKUP_TTL_SECS: u64 = 24 * 60 * 60;
/// After a failed request nothing is asked again for this long.
const LOOKUP_BACKOFF_SECS: u64 = 30 * 60;
/// Sellers asked per pass; the rest wait for the next check (five minutes),
/// so a Mac with many App Store apps never bursts past Apple's rate limit.
const SELLERS_PER_PASS: usize = 12;
/// Ids per lookup request.
const IDS_PER_REQUEST: usize = 50;
/// How many times the switch looks for the new app (five seconds apart)
/// before it gives up and leaves the old one: Spotlight, which `mas list`
/// reads, can trail an install by a few seconds.
const VERIFY_TRIES: u32 = 12;

/// One line of `mas list --json`: an installed App Store app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub id: u64,
    pub name: String,
    pub version: String,
    pub bundle_id: Option<String>,
    /// The bundle on disk, without the `/System/Volumes/Data` firmlink prefix.
    pub path: Option<String>,
}

/// An app bundle read off disk (`read_bundle`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    pub path: String,
    /// The file name without `.app`.
    pub name: String,
    pub bundle_id: String,
    pub version: String,
}

/// What `↵` on the row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    /// Install the new app, confirm it is installed, uninstall the old one.
    Switch,
    /// The new app is installed already: uninstall the old one.
    Remove,
    /// Not from the App Store: move the bundle to the Trash.
    Trash,
}

/// A superseded app, as the panel shows it. Mirrored by `Superseded` in the
/// updates plugin's model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Superseded {
    /// Names the row in `{"supersede": key}` and in the runner: "Pages 14.5".
    pub key: String,
    /// The old app's name.
    pub name: String,
    /// None when the old app is not from the App Store (Xcode-beta).
    pub old_id: Option<u64>,
    pub old_version: String,
    pub new_name: String,
    pub new_id: Option<u64>,
    pub new_version: String,
    pub action: Action,
    /// The replacement costs money: the switch installs it only if it was
    /// bought already, and never tries to get it.
    pub paid: bool,
    /// The old bundle on disk.
    pub path: Option<String>,
    pub bundle_id: Option<String>,
    /// The old app was running at the last check or click: the row asks the
    /// user to quit it, and nothing is removed while it is true.
    pub running: bool,
    /// The same thing by hand: what `c` copies.
    pub command: String,
    /// Why the last attempt that does not go through the runner (the Trash)
    /// failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// ---- reading what is installed ---------------------------------------------

/// `mas list --json`: one JSON object per line (mas 7), or one array. Lines
/// that are not an app are skipped; an older mas without `--json` yields none.
pub fn parse_mas_list(stdout: &str) -> Vec<Installed> {
    let values: Vec<serde_json::Value> =
        match serde_json::from_str::<Vec<serde_json::Value>>(stdout.trim()) {
            Ok(array) => array,
            Err(_) => stdout
                .lines()
                .filter_map(|line| serde_json::from_str(line.trim()).ok())
                .collect(),
        };
    values.iter().filter_map(installed_from).collect()
}

fn installed_from(v: &serde_json::Value) -> Option<Installed> {
    let text = |key: &str| v.get(key).and_then(|s| s.as_str()).map(str::to_owned);
    Some(Installed {
        id: v.get("adamID")?.as_u64()?,
        name: text("name").filter(|n| !n.is_empty())?,
        version: text("version")?,
        bundle_id: text("bundleID"),
        path: text("path").map(|p| {
            p.strip_prefix("/System/Volumes/Data")
                .unwrap_or(&p)
                .to_owned()
        }),
    })
}

/// Dotted versions, compared number by number: "14.5" < "16.0", "1.9" <
/// "1.10". A part's leading digits count; a missing part is 0.
pub fn version_cmp(a: &str, b: &str) -> Ordering {
    let parts = |v: &str| -> Vec<u64> {
        v.split('.')
            .map(|part| {
                let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
                digits.parse().unwrap_or(0)
            })
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    (0..a.len().max(b.len()))
        .map(|i| {
            a.get(i)
                .copied()
                .unwrap_or(0)
                .cmp(&b.get(i).copied().unwrap_or(0))
        })
        .find(|order| order.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// Bundle id and version of the app at `path`, from its Info.plist.
pub fn read_bundle(path: &Path) -> Option<Bundle> {
    let info = plist::Value::from_file(path.join("Contents/Info.plist")).ok()?;
    let dict = info.as_dictionary()?;
    let text = |key: &str| dict.get(key).and_then(|v| v.as_string()).map(str::to_owned);
    Some(Bundle {
        path: path.to_str()?.to_owned(),
        name: path.file_stem()?.to_str()?.to_owned(),
        bundle_id: text("CFBundleIdentifier")?,
        version: text("CFBundleShortVersionString")?,
    })
}

/// Every `Xcode…beta….app` directly in `apps_dir`. A beta by its file name
/// only: an older release Xcode kept on purpose (`Xcode-26.app`) is not ours
/// to call superseded.
pub fn beta_xcodes(apps_dir: &Path) -> Vec<Bundle> {
    let Ok(entries) = std::fs::read_dir(apps_dir) else {
        return Vec::new();
    };
    let mut found: Vec<Bundle> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            name.starts_with("xcode") && name.contains("beta") && name.ends_with(".app")
        })
        .filter_map(|path| read_bundle(&path))
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

// ---- detection (pure) ------------------------------------------------------

/// An App Store id the sudoers rule's patterns match: nine or ten digits.
pub fn fits_rule(id: u64) -> bool {
    (100_000_000..=9_999_999_999).contains(&id)
}

/// Installed apps sharing their name with another installed id.
fn has_sibling(app: &Installed, installed: &[Installed]) -> bool {
    installed
        .iter()
        .any(|other| other.name == app.name && other.id != app.id)
}

/// The installed apps the store is asked about: those with no installed
/// replacement, whose ids the rule can name.
pub fn candidates(installed: &[Installed]) -> Vec<&Installed> {
    installed
        .iter()
        .filter(|app| fits_rule(app.id) && !has_sibling(app, installed))
        .collect()
}

/// Same name, different ids, both installed: every copy below the newest.
/// A tie at the top says nothing about which one replaces which, so the
/// name is left alone.
fn installed_pairs(installed: &[Installed]) -> Vec<Superseded> {
    let mut out = Vec::new();
    for app in installed.iter().filter(|a| has_sibling(a, installed)) {
        let group: Vec<&Installed> = installed.iter().filter(|o| o.name == app.name).collect();
        let Some(newest) = group
            .iter()
            .copied()
            .max_by(|a, b| version_cmp(&a.version, &b.version))
        else {
            continue;
        };
        let tied = group
            .iter()
            .filter(|o| version_cmp(&o.version, &newest.version).is_eq())
            .count();
        if tied > 1 || version_cmp(&app.version, &newest.version).is_ge() {
            continue;
        }
        if !fits_rule(app.id) || !fits_rule(newest.id) {
            continue;
        }
        out.push(Superseded {
            key: String::new(),
            name: app.name.clone(),
            old_id: Some(app.id),
            old_version: app.version.clone(),
            new_name: newest.name.clone(),
            new_id: Some(newest.id),
            new_version: newest.version.clone(),
            action: Action::Remove,
            paid: false,
            path: app.path.clone(),
            bundle_id: app.bundle_id.clone(),
            running: false,
            command: format!("sudo mas uninstall {}", app.id),
            error: None,
        });
    }
    out
}

/// Installed apps the store lists a replacement for.
fn store_replacements(installed: &[Installed], cache: &StoreCache) -> Vec<Superseded> {
    candidates(installed)
        .into_iter()
        .filter_map(|app| {
            let new = replacement_for(app, cache)?;
            Some(Superseded {
                key: String::new(),
                name: app.name.clone(),
                old_id: Some(app.id),
                old_version: app.version.clone(),
                new_name: app.name.clone(),
                new_id: Some(new.id),
                new_version: new.version.clone(),
                action: Action::Switch,
                paid: new.paid,
                path: app.path.clone(),
                bundle_id: app.bundle_id.clone(),
                running: false,
                command: format!(
                    "sudo mas install {} && sudo mas uninstall {}",
                    new.id, app.id
                ),
                error: None,
            })
        })
        .collect()
}

/// A beta Xcode older than the App Store's Xcode.
fn stale_betas(betas: &[Bundle], installed: &[Installed]) -> Vec<Superseded> {
    betas
        .iter()
        .filter(|beta| beta.bundle_id == XCODE_BUNDLE_ID)
        .filter_map(|beta| {
            let store = installed.iter().find(|app| {
                app.bundle_id.as_deref() == Some(XCODE_BUNDLE_ID)
                    && app.path.as_deref() != Some(beta.path.as_str())
                    && version_cmp(&app.version, &beta.version).is_gt()
            })?;
            Some(Superseded {
                key: String::new(),
                name: beta.name.clone(),
                old_id: None,
                old_version: beta.version.clone(),
                new_name: store.name.clone(),
                new_id: Some(store.id),
                new_version: store.version.clone(),
                action: Action::Trash,
                paid: false,
                path: Some(beta.path.clone()),
                bundle_id: Some(beta.bundle_id.clone()),
                running: false,
                command: format!("open -R {}", sh_quote(&beta.path)),
                error: None,
            })
        })
        .collect()
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Every superseded app on this Mac, by name, each with a key of its own.
pub fn detect(installed: &[Installed], cache: &StoreCache, betas: &[Bundle]) -> Vec<Superseded> {
    let mut all = installed_pairs(installed);
    all.extend(store_replacements(installed, cache));
    all.extend(stale_betas(betas, installed));
    all.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(version_cmp(&a.old_version, &b.old_version))
    });
    let mut seen: Vec<String> = Vec::new();
    for entry in &mut all {
        let mut key = format!("{} {}", entry.name, entry.old_version);
        if seen.contains(&key) {
            key = match (entry.old_id, entry.path.as_deref()) {
                (Some(id), _) => format!("{key} #{id}"),
                (None, Some(path)) => format!("{key} {path}"),
                (None, None) => key,
            };
        }
        seen.push(key.clone());
        entry.key = key;
    }
    all
}

/// The job the runner gets for a switch or a removal, as `/bin/sh -c` text.
/// Order is the whole point: install (or, for a free app never acquired,
/// get) the new id; look for it in `mas list` until it is there; only then
/// uninstall the old id. Every root step is `/usr/bin/sudo -n <mas> <verb>
/// <id>`, the strings the sudoers rule names; the look runs as the user.
/// Only numbers go into the text. None for the Trash, or for an id the rule
/// cannot name.
///
/// The look matches the JSON the mas binary prints (`"adamID":<id>`), not
/// the text table: that table is Homebrew's wrapper script, and the
/// root-owned copy is the binary alone. An awk on the table's first column
/// never matched, so nothing was ever removed (2026-12-08).
pub fn switch_command(mas: &str, entry: &Superseded) -> Option<String> {
    let old = entry.old_id.filter(|id| fits_rule(*id))?;
    let new = entry.new_id.filter(|id| fits_rule(*id))?;
    let sudo = "/usr/bin/sudo -n";
    let install = match entry.action {
        Action::Trash => return None,
        Action::Remove => String::new(),
        Action::Switch if entry.paid => format!("{sudo} {mas} install {new}; "),
        Action::Switch => format!("{sudo} {mas} install {new} || {sudo} {mas} get {new}; "),
    };
    Some(format!(
        "{install}n=0; until {mas} list {new} 2>/dev/null | /usr/bin/grep -q '\"adamID\":{new}[,}}]'; \
         do n=$((n+1)); if [ \"$n\" -ge {VERIFY_TRIES} ]; then echo \"App Store app {new} is not installed: {old} left in place\"; exit 1; fi; \
         /bin/sleep 5; done; {sudo} {mas} uninstall {old}"
    ))
}

// ---- the App Store lookup --------------------------------------------------

/// A Mac app as the store lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreApp {
    pub id: u64,
    /// The seller: what ties a replacement to the app it replaces.
    pub artist_id: u64,
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub paid: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CachedApp {
    at: u64,
    /// None: the store has no Mac app under this id (delisted).
    app: Option<StoreApp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CachedSeller {
    at: u64,
    apps: Vec<StoreApp>,
}

/// What the store said, kept on disk between checks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreCache {
    #[serde(default)]
    apps: BTreeMap<u64, CachedApp>,
    #[serde(default)]
    sellers: BTreeMap<u64, CachedSeller>,
    /// Why the last pass stopped, and when; None after a clean one.
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    error_at: u64,
}

/// The store's records for these App Store ids.
pub fn ids_url(ids: &[u64]) -> String {
    let ids: Vec<String> = ids.iter().map(u64::to_string).collect();
    format!(
        "https://itunes.apple.com/lookup?media=software&entity=desktopSoftware&id={}",
        ids.join(",")
    )
}

/// Every Mac app one seller lists.
pub fn seller_url(artist_id: u64) -> String {
    format!(
        "https://itunes.apple.com/lookup?media=software&entity=desktopSoftware&limit=200&id={artist_id}"
    )
}

/// The Mac apps in a lookup answer; the seller's own record and anything
/// that is not Mac software are skipped. Err when the body is not a lookup
/// answer at all.
pub fn parse_lookup(body: &str) -> Result<Vec<StoreApp>, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let results = v
        .get("results")
        .and_then(|r| r.as_array())
        .ok_or("no results in the App Store's answer")?;
    Ok(results
        .iter()
        .filter(|r| r.get("kind").and_then(|k| k.as_str()) == Some("mac-software"))
        .filter_map(|r| {
            let text = |key: &str| r.get(key).and_then(|s| s.as_str()).map(str::to_owned);
            Some(StoreApp {
                id: r.get("trackId")?.as_u64()?,
                artist_id: r.get("artistId")?.as_u64()?,
                name: text("trackName")?,
                bundle_id: text("bundleId").unwrap_or_default(),
                version: text("version")?,
                paid: r.get("price").and_then(|p| p.as_f64()).unwrap_or(0.0) > 0.0,
            })
        })
        .collect())
}

fn fresh(at: u64, now: u64) -> bool {
    now.saturating_sub(at) < LOOKUP_TTL_SECS
}

/// The last part of a bundle id, lower-cased: `com.apple.iWork.Pages` and
/// `com.apple.Pages` both end in "pages".
fn bundle_leaf(bundle_id: &str) -> String {
    bundle_id
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// The app that replaces `old`, by the cache: listed by the same seller,
/// under another id, at a higher version than the one installed, with the
/// same name or the same last bundle-id part. The highest version wins. A
/// same-named app from another seller is never a replacement.
pub fn replacement_for<'a>(old: &Installed, cache: &'a StoreCache) -> Option<&'a StoreApp> {
    let record = cache.apps.get(&old.id)?.app.as_ref()?;
    let seller = cache.sellers.get(&record.artist_id)?;
    let same_name = |a: &StoreApp| {
        a.name.eq_ignore_ascii_case(&record.name) || a.name.eq_ignore_ascii_case(&old.name)
    };
    let same_leaf = |a: &StoreApp| {
        let leaf = bundle_leaf(&a.bundle_id);
        !leaf.is_empty() && leaf == bundle_leaf(&record.bundle_id)
    };
    seller
        .apps
        .iter()
        .filter(|a| a.id != old.id && a.artist_id == record.artist_id && fits_rule(a.id))
        .filter(|a| version_cmp(&a.version, &old.version).is_gt())
        .filter(|a| same_name(a) || same_leaf(a))
        .max_by(|a, b| version_cmp(&a.version, &b.version))
}

/// Ids whose store record is missing or a day old.
fn stale_ids(installed: &[Installed], cache: &StoreCache, now: u64) -> Vec<u64> {
    candidates(installed)
        .into_iter()
        .map(|app| app.id)
        .filter(|id| !cache.apps.get(id).is_some_and(|c| fresh(c.at, now)))
        .collect()
}

/// Sellers of the candidates whose listing is missing or a day old.
fn stale_sellers(installed: &[Installed], cache: &StoreCache, now: u64) -> Vec<u64> {
    let mut sellers: Vec<u64> = candidates(installed)
        .into_iter()
        .filter_map(|app| cache.apps.get(&app.id)?.app.as_ref())
        .map(|record| record.artist_id)
        .filter(|id| !cache.sellers.get(id).is_some_and(|c| fresh(c.at, now)))
        .collect();
    sellers.sort_unstable();
    sellers.dedup();
    sellers
}

/// Whether a pass would ask the store anything now.
pub fn lookup_due(installed: &[Installed], cache: &StoreCache, now: u64) -> bool {
    if cache.error.is_some() && now.saturating_sub(cache.error_at) < LOOKUP_BACKOFF_SECS {
        return false;
    }
    !stale_ids(installed, cache, now).is_empty() || !stale_sellers(installed, cache, now).is_empty()
}

/// One lookup pass: the stale ids in one request (fifty at a time), then up
/// to `SELLERS_PER_PASS` stale sellers, one request each. `fetch` is the
/// network; the first failure stops the pass and is kept as `cache.error`.
/// Records for apps no longer installed are dropped. Returns how many
/// requests were made.
pub fn lookup_pass(
    installed: &[Installed],
    cache: &mut StoreCache,
    now: u64,
    fetch: &dyn Fn(&str) -> Result<String, String>,
) -> usize {
    if !lookup_due(installed, cache, now) {
        return 0;
    }
    let mut requests = 0;
    let fail = |cache: &mut StoreCache, why: String| {
        cache.error = Some(why);
        cache.error_at = now;
    };
    for chunk in stale_ids(installed, cache, now).chunks(IDS_PER_REQUEST) {
        requests += 1;
        match fetch(&ids_url(chunk)).and_then(|body| parse_lookup(&body)) {
            Ok(found) => {
                for id in chunk {
                    let app = found.iter().find(|a| a.id == *id).cloned();
                    cache.apps.insert(*id, CachedApp { at: now, app });
                }
            }
            Err(why) => {
                fail(cache, why);
                return requests;
            }
        }
    }
    for seller in stale_sellers(installed, cache, now)
        .into_iter()
        .take(SELLERS_PER_PASS)
    {
        requests += 1;
        match fetch(&seller_url(seller)).and_then(|body| parse_lookup(&body)) {
            Ok(apps) => {
                cache.sellers.insert(seller, CachedSeller { at: now, apps });
            }
            Err(why) => {
                fail(cache, why);
                return requests;
            }
        }
    }
    cache.error = None;
    cache.error_at = 0;
    cache
        .apps
        .retain(|id, _| installed.iter().any(|app| app.id == *id));
    let apps = &cache.apps;
    cache.sellers.retain(|seller, _| {
        apps.values()
            .any(|c| c.app.as_ref().is_some_and(|a| a.artist_id == *seller))
    });
    requests
}

pub fn load_cache(path: &Path) -> StoreCache {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Write-to-temp + rename, the dismissals' shape.
pub fn save_cache(path: &Path, cache: &StoreCache) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(cache).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

/// The largest answer read: a seller's two hundred apps run to a megabyte.
const MAX_LOOKUP_BYTES: u64 = 8 * 1024 * 1024;

/// One GET of a lookup URL. The request carries the URL and the app's name
/// as its user agent, nothing else.
pub fn fetch(url: &str) -> Result<String, String> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(6))
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("scuttler")
        .build();
    let response = agent.get(url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("HTTP {code}"),
        ureq::Error::Transport(t) => t.to_string(),
    })?;
    let mut body = String::new();
    response
        .into_reader()
        .take(MAX_LOOKUP_BYTES)
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    // `mas list --json` as mas 7.0.0 prints it (trimmed to a few keys, two
    // lines left whole-ish). The two lookup answers are written by hand in
    // the iTunes lookup API's shape, not captured: no request is made from a
    // test. The new Keynote's id and the seller ids are made up.
    const MAS_LIST: &str = include_str!("fixtures/mas-list.jsonl");
    const LOOKUP_IDS: &str = include_str!("fixtures/appstore-lookup-ids.json");
    const LOOKUP_SELLER: &str = include_str!("fixtures/appstore-lookup-artist.json");

    const APPLE: u64 = 284417353;
    const DOIST: u64 = 572688858;

    fn app(id: u64, name: &str, version: &str) -> Installed {
        Installed {
            id,
            name: name.into(),
            version: version.into(),
            bundle_id: None,
            path: None,
        }
    }

    /// A fetch that serves the fixtures and records what was asked.
    fn store(asked: &RefCell<Vec<String>>) -> impl Fn(&str) -> Result<String, String> + '_ {
        move |url: &str| {
            asked.borrow_mut().push(url.to_owned());
            if url.contains(&format!("id={APPLE}")) {
                Ok(LOOKUP_SELLER.to_owned())
            } else if url.contains(&format!("id={DOIST}")) {
                Ok(r#"{"resultCount":0,"results":[]}"#.to_owned())
            } else {
                Ok(LOOKUP_IDS.to_owned())
            }
        }
    }

    fn filled_cache(installed: &[Installed]) -> StoreCache {
        let asked = RefCell::new(Vec::new());
        let mut cache = StoreCache::default();
        lookup_pass(installed, &mut cache, 1_000, &store(&asked));
        cache
    }

    #[test]
    fn versions_compare_number_by_number() {
        assert!(version_cmp("14.5", "16.0").is_lt());
        assert!(version_cmp("27.2", "27.0").is_gt());
        assert!(version_cmp("1.10.2", "1.9").is_gt());
        assert!(version_cmp("16", "16.0.0").is_eq());
        assert!(version_cmp("3.8.1b2", "3.8.1").is_eq());
        assert!(version_cmp("", "0.1").is_lt());
    }

    #[test]
    fn mas_list_json_is_read_line_by_line_without_the_firmlink_prefix() {
        let installed = parse_mas_list(MAS_LIST);
        assert_eq!(installed.len(), 8);
        let pages = installed.iter().find(|a| a.id == 409201541).unwrap();
        assert_eq!(pages.name, "Pages");
        assert_eq!(pages.version, "14.5");
        assert_eq!(pages.bundle_id.as_deref(), Some("com.apple.iWork.Pages"));
        assert_eq!(pages.path.as_deref(), Some("/Applications/Pages.app"));
        // An array is read too, and the plain-text list of an older mas is
        // nothing rather than an error.
        let array = format!("[{}]", MAS_LIST.trim().replace('\n', ","));
        assert_eq!(parse_mas_list(&array), installed);
        assert!(parse_mas_list(" 409201541  Pages  (14.5)\n").is_empty());
        assert!(parse_mas_list("").is_empty());
    }

    #[test]
    fn the_lower_version_of_two_installed_ids_with_one_name_is_superseded() {
        let installed = parse_mas_list(MAS_LIST);
        let found = detect(&installed, &StoreCache::default(), &[]);
        let keys: Vec<&str> = found.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, ["Numbers 14.5", "Pages 14.5"]);
        let pages = &found[1];
        assert_eq!(pages.old_id, Some(409201541));
        assert_eq!(pages.new_id, Some(361309726));
        assert_eq!(pages.new_version, "16.0");
        assert_eq!(pages.action, Action::Remove);
        assert_eq!(pages.path.as_deref(), Some("/Applications/Pages.app"));
        assert_eq!(pages.bundle_id.as_deref(), Some("com.apple.iWork.Pages"));
        assert_eq!(pages.command, "sudo mas uninstall 409201541");
        assert!(!pages.running);
    }

    #[test]
    fn one_id_listed_twice_and_a_tie_at_the_top_supersede_nothing() {
        let same_id = [
            app(409201541, "Pages", "14.5"),
            app(409201541, "Pages", "14.6"),
        ];
        assert!(detect(&same_id, &StoreCache::default(), &[]).is_empty());
        let tie = [
            app(409201541, "Pages", "16.0"),
            app(361309726, "Pages", "16.0"),
        ];
        assert!(detect(&tie, &StoreCache::default(), &[]).is_empty());
        // Three copies: both older ones go, and the tie-free newest stays.
        let three = [
            app(100000001, "Pages", "12.0"),
            app(409201541, "Pages", "14.5"),
            app(361309726, "Pages", "16.0"),
        ];
        let found = detect(&three, &StoreCache::default(), &[]);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|s| s.new_id == Some(361309726)));
    }

    #[test]
    fn an_id_the_rule_cannot_name_is_never_offered() {
        assert!(fits_rule(409201541));
        assert!(fits_rule(1362171212));
        assert!(!fits_rule(99_999_999));
        assert!(!fits_rule(10_000_000_000));
        let short = [app(12345, "Pages", "14.5"), app(361309726, "Pages", "16.0")];
        assert!(detect(&short, &StoreCache::default(), &[]).is_empty());
    }

    #[test]
    fn two_rows_never_share_a_key() {
        let installed = [
            app(100000001, "Pages", "14.5"),
            app(409201541, "Pages", "14.5"),
            app(361309726, "Pages", "16.0"),
        ];
        let found = detect(&installed, &StoreCache::default(), &[]);
        assert_eq!(found[0].key, "Pages 14.5");
        assert_eq!(found[1].key, "Pages 14.5 #409201541");
    }

    #[test]
    fn lookup_answers_keep_mac_software_only() {
        let apps = parse_lookup(LOOKUP_SELLER).unwrap();
        // The seller's own record and the iOS Keynote are skipped.
        assert_eq!(apps.len(), 4);
        let keynote = apps.iter().find(|a| a.id == 361285480).unwrap();
        assert_eq!(keynote.name, "Keynote");
        assert_eq!(keynote.bundle_id, "com.apple.Keynote");
        assert_eq!(keynote.version, "16.0");
        assert_eq!(keynote.artist_id, APPLE);
        assert!(!keynote.paid);
        assert!(apps.iter().find(|a| a.name == "Logic Pro").unwrap().paid);
        assert!(parse_lookup("<html>busy</html>").is_err());
        assert!(parse_lookup(r#"{"errorMessage":"Invalid value(s) for key(s): [id]"}"#).is_err());
        assert_eq!(
            parse_lookup(r#"{"resultCount":0,"results":[]}"#).unwrap(),
            []
        );
    }

    #[test]
    fn a_pass_asks_for_the_unpaired_ids_once_then_each_seller() {
        let installed = parse_mas_list(MAS_LIST);
        let asked = RefCell::new(Vec::new());
        let mut cache = StoreCache::default();
        let requests = lookup_pass(&installed, &mut cache, 1_000, &store(&asked));
        let asked = asked.into_inner();
        assert_eq!(requests, 3);
        // Pages and Numbers have their replacement installed: not asked about.
        assert_eq!(
            asked[0],
            "https://itunes.apple.com/lookup?media=software&entity=desktopSoftware&id=424389933,409183694,585829637,497799835"
        );
        assert_eq!(asked[1], seller_url(APPLE));
        assert_eq!(asked[2], seller_url(DOIST));
        // Nothing but the endpoint and the ids goes out.
        assert!(asked
            .iter()
            .all(|url| url.starts_with("https://itunes.apple.com/lookup?")
                && !url.contains("Keynote")
                && !url.contains("country")));
        assert_eq!(cache.error, None);
        // Final Cut Pro has no record in the answer: remembered as absent.
        assert_eq!(cache.apps.get(&424389933).unwrap().app, None);
    }

    #[test]
    fn a_fresh_cache_asks_nothing_and_a_day_old_one_asks_again() {
        let installed = parse_mas_list(MAS_LIST);
        let asked = RefCell::new(Vec::new());
        let mut cache = StoreCache::default();
        lookup_pass(&installed, &mut cache, 1_000, &store(&asked));
        assert!(!lookup_due(&installed, &cache, 1_000 + 3_600));
        assert_eq!(
            lookup_pass(&installed, &mut cache, 1_000 + 3_600, &store(&asked)),
            0
        );
        assert_eq!(asked.borrow().len(), 3);
        assert!(lookup_due(&installed, &cache, 1_000 + LOOKUP_TTL_SECS));
        // A newly installed app is asked about on its own.
        let mut more = installed.clone();
        more.push(app(1502839586, "Hand Mirror", "4.0.6"));
        asked.borrow_mut().clear();
        lookup_pass(&more, &mut cache, 2_000, &store(&asked));
        assert!(asked.borrow()[0].ends_with("&id=1502839586"));
    }

    #[test]
    fn a_failed_request_is_kept_as_the_error_and_backs_off() {
        let installed = parse_mas_list(MAS_LIST);
        let mut cache = StoreCache::default();
        let down = |_: &str| Err::<String, String>("HTTP 503".into());
        assert_eq!(lookup_pass(&installed, &mut cache, 1_000, &down), 1);
        assert_eq!(cache.error.as_deref(), Some("HTTP 503"));
        assert!(detect(&installed, &cache, &[])
            .iter()
            .all(|s| s.action == Action::Remove));
        // Quiet for the backoff, then it asks again and the error clears.
        assert!(!lookup_due(&installed, &cache, 1_000 + 60));
        assert_eq!(lookup_pass(&installed, &mut cache, 1_060, &down), 0);
        let asked = RefCell::new(Vec::new());
        let later = 1_000 + LOOKUP_BACKOFF_SECS;
        assert!(lookup_due(&installed, &cache, later));
        lookup_pass(&installed, &mut cache, later, &store(&asked));
        assert_eq!(cache.error, None);
        // An answer that is not a lookup answer is an error too, not "none".
        let mut cache = StoreCache::default();
        let html = |_: &str| Ok::<String, String>("<html>".into());
        lookup_pass(&installed, &mut cache, 1_000, &html);
        assert!(cache.error.is_some());
    }

    #[test]
    fn many_sellers_are_asked_a_dozen_per_pass() {
        let installed: Vec<Installed> = (0..30)
            .map(|i| app(1_000_000_000 + i, &format!("App {i}"), "1.0"))
            .collect();
        let asked = RefCell::new(0usize);
        let each_its_own_seller = |url: &str| {
            *asked.borrow_mut() += 1;
            if url.contains("limit=200") {
                return Ok(r#"{"results":[]}"#.to_owned());
            }
            let results: Vec<String> = (0..30u64)
                .map(|i| {
                    format!(
                        r#"{{"kind":"mac-software","trackId":{},"artistId":{},"trackName":"App {i}","version":"1.0"}}"#,
                        1_000_000_000 + i,
                        500 + i
                    )
                })
                .collect();
            Ok(format!(r#"{{"results":[{}]}}"#, results.join(",")))
        };
        let mut cache = StoreCache::default();
        assert_eq!(
            lookup_pass(&installed, &mut cache, 1_000, &each_its_own_seller),
            1 + SELLERS_PER_PASS
        );
        assert!(lookup_due(&installed, &cache, 1_300));
        assert_eq!(
            lookup_pass(&installed, &mut cache, 1_300, &each_its_own_seller),
            SELLERS_PER_PASS
        );
        assert_eq!(
            lookup_pass(&installed, &mut cache, 1_600, &each_its_own_seller),
            30 - 2 * SELLERS_PER_PASS
        );
        assert!(!lookup_due(&installed, &cache, 1_900));
    }

    #[test]
    fn the_store_names_a_replacement_that_is_not_installed() {
        let installed = parse_mas_list(MAS_LIST);
        let cache = filled_cache(&installed);
        let found = detect(&installed, &cache, &[]);
        let keynote = found.iter().find(|s| s.name == "Keynote").unwrap();
        assert_eq!(keynote.key, "Keynote 14.5");
        assert_eq!(keynote.action, Action::Switch);
        assert_eq!(keynote.old_id, Some(409183694));
        assert_eq!(keynote.new_id, Some(361285480));
        assert_eq!(keynote.new_version, "16.0");
        assert!(!keynote.paid);
        assert_eq!(
            keynote.command,
            "sudo mas install 361285480 && sudo mas uninstall 409183694"
        );
        // Xcode's own listing at its own version, Todoist's seller with no
        // other app, Final Cut Pro with no record: none is a replacement.
        assert_eq!(found.len(), 3);
    }

    #[test]
    fn a_replacement_is_the_same_sellers_newer_app_and_nothing_else() {
        let old = app(409183694, "Keynote", "14.5");
        let listed = |id: u64, artist: u64, name: &str, bundle: &str, version: &str| StoreApp {
            id,
            artist_id: artist,
            name: name.into(),
            bundle_id: bundle.into(),
            version: version.into(),
            paid: false,
        };
        let cache_with = |others: Vec<StoreApp>| {
            let record = listed(
                409183694,
                APPLE,
                "Keynote",
                "com.apple.iWork.Keynote",
                "14.5",
            );
            let mut cache = StoreCache::default();
            cache.apps.insert(
                old.id,
                CachedApp {
                    at: 0,
                    app: Some(record),
                },
            );
            cache.sellers.insert(
                APPLE,
                CachedSeller {
                    at: 0,
                    apps: others,
                },
            );
            cache
        };
        let newer = listed(361285480, APPLE, "Keynote", "com.apple.Keynote", "16.0");
        assert_eq!(
            replacement_for(&old, &cache_with(vec![newer.clone()])),
            Some(&newer)
        );
        // Renamed in the store, same last bundle-id part.
        let renamed = listed(
            361285480,
            APPLE,
            "Keynote: Presentations",
            "com.apple.Keynote",
            "16.0",
        );
        assert!(replacement_for(&old, &cache_with(vec![renamed])).is_some());
        // Not newer; another seller's Keynote; another app; the same id.
        let same_version = listed(361285480, APPLE, "Keynote", "com.apple.Keynote", "14.5");
        assert_eq!(replacement_for(&old, &cache_with(vec![same_version])), None);
        let impostor = listed(361285480, 999, "Keynote", "com.evil.Keynote", "99.0");
        assert_eq!(replacement_for(&old, &cache_with(vec![impostor])), None);
        let other = listed(361285480, APPLE, "Numbers", "com.apple.Numbers", "16.0");
        assert_eq!(replacement_for(&old, &cache_with(vec![other])), None);
        let itself = listed(
            409183694,
            APPLE,
            "Keynote",
            "com.apple.iWork.Keynote",
            "14.6",
        );
        assert_eq!(replacement_for(&old, &cache_with(vec![itself])), None);
        // The highest of several.
        let newest = listed(361285499, APPLE, "Keynote", "com.apple.Keynote", "17.0");
        assert_eq!(
            replacement_for(&old, &cache_with(vec![newer, newest.clone()])),
            Some(&newest)
        );
        // No record for the old id (delisted), or no listing yet: nothing.
        assert_eq!(replacement_for(&old, &StoreCache::default()), None);
    }

    #[test]
    fn an_older_beta_xcode_is_removal_only_and_a_newer_one_is_left() {
        let installed = parse_mas_list(MAS_LIST);
        let beta = |version: &str| Bundle {
            path: "/Applications/Xcode-beta.app".into(),
            name: "Xcode-beta".into(),
            bundle_id: XCODE_BUNDLE_ID.into(),
            version: version.into(),
        };
        let found = detect(&installed, &StoreCache::default(), &[beta("27.0")]);
        let xcode = found.iter().find(|s| s.name == "Xcode-beta").unwrap();
        assert_eq!(xcode.key, "Xcode-beta 27.0");
        assert_eq!(xcode.action, Action::Trash);
        assert_eq!(xcode.old_id, None);
        assert_eq!(xcode.new_name, "Xcode");
        assert_eq!(xcode.new_id, Some(497799835));
        assert_eq!(xcode.new_version, "27.2");
        assert_eq!(xcode.command, "open -R '/Applications/Xcode-beta.app'");
        assert_eq!(switch_command("/m", xcode), None);
        // Ahead of, or level with, the App Store's: a beta in use.
        for version in ["27.2", "27.3", "28.0"] {
            let found = detect(&installed, &StoreCache::default(), &[beta(version)]);
            assert!(found.iter().all(|s| s.action != Action::Trash), "{version}");
        }
        // Something else wearing the name, or no App Store Xcode to compare.
        let mut other = beta("1.0");
        other.bundle_id = "com.example.xcode-beta-helper".into();
        assert!(detect(&installed, &StoreCache::default(), &[other])
            .iter()
            .all(|s| s.action != Action::Trash));
        assert!(detect(&[], &StoreCache::default(), &[beta("27.0")]).is_empty());
    }

    #[test]
    fn beta_xcodes_are_read_off_disk_by_name_and_plist() {
        let dir = std::env::temp_dir().join(format!("scuttler-betas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bundle = |name: &str, id: &str, version: &str| {
            let contents = dir.join(name).join("Contents");
            std::fs::create_dir_all(&contents).unwrap();
            std::fs::write(
                contents.join("Info.plist"),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>"#
                ),
            )
            .unwrap();
        };
        bundle("Xcode-beta.app", XCODE_BUNDLE_ID, "27.0");
        bundle("Xcode.app", XCODE_BUNDLE_ID, "27.2");
        bundle("Xcode-26.app", XCODE_BUNDLE_ID, "26.4");
        bundle("Pages.app", "com.apple.iWork.Pages", "14.5");
        std::fs::create_dir_all(dir.join("Xcode-27-Beta-2.app")).unwrap();
        let found = beta_xcodes(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Xcode-beta");
        assert_eq!(found[0].version, "27.0");
        assert_eq!(found[0].bundle_id, XCODE_BUNDLE_ID);
        assert!(beta_xcodes(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn entry(action: Action, paid: bool) -> Superseded {
        Superseded {
            key: "Keynote 14.5".into(),
            name: "Keynote".into(),
            old_id: Some(409183694),
            old_version: "14.5".into(),
            new_name: "Keynote".into(),
            new_id: Some(361285480),
            new_version: "16.0".into(),
            action,
            paid,
            path: None,
            bundle_id: None,
            running: false,
            command: String::new(),
            error: None,
        }
    }

    #[test]
    fn the_switch_installs_then_looks_then_uninstalls_in_that_order() {
        let m = "/usr/local/libexec/scuttler/mas";
        let cmd = switch_command(m, &entry(Action::Switch, false)).unwrap();
        let install = cmd
            .find("/usr/bin/sudo -n /usr/local/libexec/scuttler/mas install 361285480")
            .unwrap();
        let get = cmd
            .find("|| /usr/bin/sudo -n /usr/local/libexec/scuttler/mas get 361285480")
            .unwrap();
        let look = cmd
            .find("/usr/local/libexec/scuttler/mas list 361285480 2>/dev/null | /usr/bin/grep -q")
            .unwrap();
        let give_up = cmd.find("exit 1").unwrap();
        let uninstall = cmd
            .find("/usr/bin/sudo -n /usr/local/libexec/scuttler/mas uninstall 409183694")
            .unwrap();
        assert!(install < get && get < look && look < give_up && give_up < uninstall);
        // The uninstall is the last thing in the text and appears once.
        assert!(cmd.ends_with("mas uninstall 409183694"));
        assert_eq!(cmd.matches("uninstall").count(), 1);
        // The install's own exit status does not gate the look (`;`, not
        // `&&`): only the list decides whether the old app goes.
        assert!(cmd.contains("get 361285480; n=0; until "));
    }

    #[test]
    fn a_paid_replacement_is_never_got_and_a_removal_installs_nothing() {
        let m = "/m";
        let paid = switch_command(m, &entry(Action::Switch, true)).unwrap();
        assert!(paid.starts_with("/usr/bin/sudo -n /m install 361285480; n=0;"));
        assert!(!paid.contains(" get "));
        let remove = switch_command(m, &entry(Action::Remove, false)).unwrap();
        assert!(remove.starts_with("n=0; until /m list"));
        assert!(!remove.contains("install 3"));
        assert!(remove.ends_with("/usr/bin/sudo -n /m uninstall 409183694"));
        // An id outside the rule's patterns: no command at all.
        let mut odd = entry(Action::Switch, false);
        odd.new_id = Some(42);
        assert_eq!(switch_command(m, &odd), None);
        odd.new_id = None;
        assert_eq!(switch_command(m, &odd), None);
    }

    /// The look is real shell: run it against a fake `mas` (a script in a
    /// temp dir, no sudo involved) to prove an absent id exits 1 before the
    /// uninstall line and a present one reaches it.
    #[test]
    fn the_look_gates_the_uninstall_when_run_by_sh() {
        let dir = std::env::temp_dir().join(format!("scuttler-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mas = dir.join("mas");
        std::fs::write(
            &mas,
            "#!/bin/sh\nif [ \"$1\" = list ]; then cat \"$(dirname \"$0\")/list\"; fi\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&mas, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cmd = switch_command(mas.to_str().unwrap(), &entry(Action::Remove, false)).unwrap();
        // Stand-ins: no sleeping, and "sudo" only records what it was asked.
        let cmd = cmd
            .replace("/bin/sleep 5", "true")
            .replace("/usr/bin/sudo -n", "echo RAN");
        let run = |list: &str| {
            std::fs::write(dir.join("list"), list).unwrap();
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", &cmd])
                .output()
                .unwrap();
            (
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).into_owned(),
            )
        };
        // What the root-owned mas prints: the mas 7 binary's JSON lines, never
        // the text table (that is Homebrew's wrapper, which is not copied).
        let old = r#"{"adamID":409183694,"bundleID":"com.apple.iWork.Keynote","name":"Keynote","version":"14.5"}"#;
        let new = r#"{"adamID":361285480,"bundleID":"com.apple.Keynote","name":"Keynote","version":"16.0"}"#;
        let (code, out) = run(&format!("{old}\n"));
        assert_eq!(code, Some(1));
        assert!(out.contains("361285480 is not installed: 409183694 left in place"));
        assert!(!out.contains("RAN"));
        // A longer id that merely starts with the new one is not it.
        let (code, _) = run(&format!("{}\n", new.replace("361285480", "3612854801")));
        assert_eq!(code, Some(1));
        // Nor is the id as some other key's value, or as the last key.
        let (code, _) = run("{\"adamID\":1,\"other\":361285480}\n");
        assert_eq!(code, Some(1));
        let (code, _) = run("{\"adamID\":361285480}\n");
        assert_eq!(code, Some(0));
        let (code, out) = run(&format!("{new}\n{old}\n"));
        assert_eq!(code, Some(0));
        assert!(out.contains("RAN"));
        assert!(out.trim_end().ends_with("uninstall 409183694"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cache_round_trips_through_its_file() {
        let installed = parse_mas_list(MAS_LIST);
        let cache = filled_cache(&installed);
        let path = std::env::temp_dir().join(format!(
            "scuttler-appstore-lookup-{}.json",
            std::process::id()
        ));
        save_cache(&path, &cache).unwrap();
        assert_eq!(load_cache(&path), cache);
        let _ = std::fs::remove_file(&path);
        assert_eq!(load_cache(&path), StoreCache::default());
    }
}
