//! Summon timing, opt-in (DECISIONS 2026-11-30). Launched with
//! `SCUTTLER_TIMING=1`, the app stamps `panel-shown` / `panel-hidden` with its
//! wall clock, the panel measures what the user sees against those stamps
//! (`apps/desktop/src/lib/perf.ts`) and sends each sample back as the
//! `timing-sample` event; this module appends them to
//! `~/Library/Logs/scuttler-timing.log`, one `<epoch s>\t<metric>\t<ms>\t<hidden>`
//! line each (hidden: ms the panel sat hidden before a summon, else `-`),
//! which `scripts/timing.sh` reads into p50/p95.
//!
//! Off means off (invariant 12): without the variable `stamp()` is one cached
//! bool read returning `None`, the payloads stay null, no listener is
//! registered and the log is never opened.

use std::ffi::OsStr;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tauri::{AppHandle, Listener};

pub const EVENT: &str = "timing-sample";
const ENV: &str = "SCUTTLER_TIMING";
const LOG: &str = "Library/Logs/scuttler-timing.log";
/// Anything slower than a minute is a stalled machine, not a sample.
const MAX_MS: f64 = 60_000.0;

/// What a sample measures. `show` is the native half of `summon` (hotkey →
/// `show_and_make_key` returned), recorded by Rust itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Metric {
    Summon,
    Keystroke,
    Enter,
    Show,
}

impl Metric {
    fn name(self) -> &'static str {
        match self {
            Metric::Summon => "summon",
            Metric::Keystroke => "keystroke",
            Metric::Enter => "enter",
            Metric::Show => "show",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Sample {
    pub metric: Metric,
    pub ms: f64,
    /// Summon only: how long the panel had been hidden before it. A first
    /// frame that slows as this grows is WebKit suspending the hidden page.
    #[serde(default, rename = "hiddenMs")]
    pub hidden_ms: Option<f64>,
}

fn enabled_from(value: Option<&OsStr>) -> bool {
    value.is_some_and(|v| !v.is_empty() && v != "0")
}

pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| enabled_from(std::env::var_os(ENV).as_deref()))
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// The wall clock in epoch ms when timing is on, else `None`. Rides the
/// `panel-shown` / `panel-hidden` payloads.
pub fn stamp() -> Option<f64> {
    enabled().then(now_ms)
}

/// A sample from the panel, or `None` for anything malformed or implausible.
pub fn parse_sample(payload: &str) -> Option<Sample> {
    let sample: Sample = serde_json::from_str(payload).ok()?;
    (sample.ms.is_finite() && (0.0..=MAX_MS).contains(&sample.ms)).then_some(sample)
}

/// `<epoch s>\t<metric>\t<ms>\t<hidden ms or ->`, newline-terminated.
pub fn log_line(at_secs: i64, sample: Sample) -> String {
    let hidden = sample
        .hidden_ms
        .filter(|h| h.is_finite() && *h >= 0.0)
        .map_or_else(|| "-".to_string(), |h| format!("{h:.0}"));
    format!(
        "{at_secs}\t{}\t{:.1}\t{hidden}\n",
        sample.metric.name(),
        sample.ms
    )
}

/// Append one sample to the log. Best-effort: timing never breaks a feature.
pub fn record(sample: Sample) {
    eprintln!(
        "[scuttler perf] {} {:.1}ms",
        sample.metric.name(),
        sample.ms
    );
    let Some(home) = dirs::home_dir() else {
        return;
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.join(LOG))
    {
        use std::io::Write;
        let _ = f.write_all(log_line(crate::frecency::now_secs(), sample).as_bytes());
    }
}

/// Record the native half of a summon that started at `started` (a `stamp()`).
pub fn record_show(started: Option<f64>) {
    if let Some(started) = started {
        record(Sample {
            metric: Metric::Show,
            ms: (now_ms() - started).max(0.0),
            hidden_ms: None,
        });
    }
}

/// Listen for the panel's samples, only when timing is on.
pub fn start(app: &AppHandle) {
    if !enabled() {
        return;
    }
    app.listen(EVENT, |event| {
        if let Some(sample) = parse_sample(event.payload()) {
            record(sample);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_only_for_a_non_empty_non_zero_value() {
        assert!(!enabled_from(None));
        assert!(!enabled_from(Some(OsStr::new(""))));
        assert!(!enabled_from(Some(OsStr::new("0"))));
        assert!(enabled_from(Some(OsStr::new("1"))));
        assert!(enabled_from(Some(OsStr::new("yes"))));
    }

    #[test]
    fn parses_the_three_panel_metrics() {
        assert_eq!(
            parse_sample(r#"{"metric":"summon","ms":23,"hiddenMs":90000}"#),
            Some(Sample {
                metric: Metric::Summon,
                ms: 23.0,
                hidden_ms: Some(90_000.0),
            })
        );
        assert_eq!(
            parse_sample(r#"{"metric":"summon","ms":23,"hiddenMs":null}"#).map(|s| s.hidden_ms),
            Some(None)
        );
        assert_eq!(
            parse_sample(r#"{"metric":"keystroke","ms":4.25}"#).map(|s| s.metric),
            Some(Metric::Keystroke)
        );
        assert_eq!(
            parse_sample(r#"{"metric":"enter","ms":0}"#).map(|s| s.metric),
            Some(Metric::Enter)
        );
    }

    #[test]
    fn rejects_malformed_and_implausible_samples() {
        assert_eq!(parse_sample("not json"), None);
        assert_eq!(parse_sample(r#"{"metric":"paint","ms":3}"#), None);
        assert_eq!(parse_sample(r#"{"metric":"summon"}"#), None);
        assert_eq!(parse_sample(r#"{"metric":"summon","ms":-1}"#), None);
        assert_eq!(parse_sample(r#"{"metric":"summon","ms":60001}"#), None);
    }

    #[test]
    fn a_log_line_is_epoch_metric_ms_tab_separated() {
        let line = log_line(
            1_795_000_000,
            Sample {
                metric: Metric::Keystroke,
                ms: 4.25,
                hidden_ms: None,
            },
        );
        assert_eq!(line, "1795000000\tkeystroke\t4.2\t-\n");
        let line = log_line(
            7,
            Sample {
                metric: Metric::Summon,
                ms: 31.0,
                hidden_ms: Some(90_000.4),
            },
        );
        assert_eq!(line, "7\tsummon\t31.0\t90000\n");
    }
}
