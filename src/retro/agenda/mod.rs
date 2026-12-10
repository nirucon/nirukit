//! The next calendar event, from the calendars NIRUBAR already keeps.
//!
//! NIRUBAR fetches the feeds in `~/.config/nirubar/calendars.toml` and
//! caches their events in `~/.cache/nirubar/calendar/` (mode 0600). This
//! reads that cache and nothing else: it never fetches, and it never reads,
//! keeps or shows a feed's URL (only the calendars' names, which name the
//! cache files). The event model and recurrence rules are NIRUBAR's own
//! ([`ics`], [`tz`], vendored), so a repeating meeting is expanded the same
//! way the bar's calendar shows it.

pub mod ics;
pub mod tz;

use chrono::{Duration, NaiveDateTime};
use std::path::{Path, PathBuf};

/// How far ahead to look, in days.
const AHEAD: i64 = 8;
/// A cache older than this is not trusted.
const STALE: u64 = 7 * 24 * 3600;

/// One upcoming timed event.
#[derive(Clone, Debug, PartialEq)]
pub struct Upcoming {
    /// Local start time.
    pub start: NaiveDateTime,
    /// UTC seconds.
    pub at: i64,
    pub title: String,
}

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
}

fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache")
        })
        .join("nirubar")
        .join("calendar")
}

/// The cache files of the calendars set up now, in NIRUBAR's naming: the
/// feed's place among the usable feeds and its name made safe.
fn cache_files(config: &Path, cache: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(config) else {
        return Vec::new();
    };
    let Ok(value) = text.parse::<toml::Value>() else {
        return Vec::new();
    };
    let Some(list) = value.get("calendar").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, entry) in list.iter().enumerate() {
        // A feed without a URL is skipped by the bar too. The URL itself
        // is not looked at further.
        if entry.get("url").and_then(|v| v.as_str()).is_none() {
            continue;
        }
        let name = entry
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(40).collect::<String>())
            .unwrap_or_else(|| format!("calendar {}", i + 1));
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .take(24)
            .collect();
        out.push(cache.join(format!("{}-{safe}.json", out.len())));
    }
    out
}

#[derive(serde::Deserialize)]
struct Cache {
    schema: u32,
    fetched: u64,
    events: Vec<ics::Event>,
}

/// The next timed event starting at or after `now` (UTC seconds), from the
/// cached calendars. All-day events are left out.
pub fn next(now: i64) -> Option<Upcoming> {
    next_in(
        &config_dir().join("nirubar").join("calendars.toml"),
        &cache_dir(),
        now,
        &mut tz::Zones::system(),
    )
}

fn next_in(config: &Path, cache: &Path, now: i64, zones: &mut tz::Zones) -> Option<Upcoming> {
    let today = zones.to_local(now).date();
    let to = today + Duration::days(AHEAD);
    let mut best: Option<Upcoming> = None;
    for (i, file) in cache_files(config, cache).iter().enumerate() {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        let Ok(c) = serde_json::from_str::<Cache>(&text) else {
            continue;
        };
        if c.schema != 1 || (now as u64).saturating_sub(c.fetched) > STALE {
            continue;
        }
        for o in ics::expand(&c.events, i, today, to, zones) {
            let ics::Span::Timed(at, _) = o.span else {
                continue;
            };
            if at < now || best.as_ref().is_some_and(|b| b.at <= at) {
                continue;
            }
            best = Some(Upcoming {
                start: zones.to_local(at),
                at,
                title: o.summary.clone(),
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_meeting_from_the_bars_cache() {
        let dir = std::env::temp_dir().join(format!("nirukit-agenda-{}", std::process::id()));
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let config = dir.join("calendars.toml");
        std::fs::write(
            &config,
            "[[calendar]]\nname = \"Work\"\nurl = \"https://example.invalid/a.ics\"\n[[calendar]]\nname = \"Home stuff\"\nurl = \"https://example.invalid/b.ics\"\n",
        )
        .unwrap();
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Standup\r\nDTSTART:20261210T090000Z\r\nDTEND:20261210T091500Z\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20261210\r\nDTEND;VALUE=DATE:20261211\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = ics::parse(ics);
        let morning = 1_796_893_200; // 2026-12-10 08:20 UTC
        let json = |evs: &[ics::Event]| {
            serde_json::json!({"schema": 1, "fetched": morning, "key": "x", "events": evs})
                .to_string()
        };
        std::fs::write(cache.join("0-work.json"), json(&events)).unwrap();
        let home = ics::parse(
            &ics.replace("Standup", "Dentist")
                .replace("RRULE:FREQ=DAILY\r\n", "")
                .replace("20261210T09", "20261211T07"),
        );
        std::fs::write(cache.join("1-home-stuff.json"), json(&home)).unwrap();
        let mut zones = tz::Zones::pinned(tz::Zone::utc());
        // Before the first meeting of 2026-12-10 the standup is next.
        let n = next_in(&config, &cache, morning, &mut zones).unwrap();
        assert_eq!(n.title, "Standup");
        assert_eq!(
            n.start.format("%Y-%m-%d %H:%M").to_string(),
            "2026-12-10 09:00"
        );
        // After it, the dentist at 07:00 the next day beats the next standup.
        let later = morning + 3 * 3600;
        let n = next_in(&config, &cache, later, &mut zones).unwrap();
        assert_eq!(n.title, "Dentist");
        // No configuration, no events.
        assert!(next_in(&dir.join("none.toml"), &cache, later, &mut zones).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
