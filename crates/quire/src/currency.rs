//! The ECB reference-rate cache: fetch once, cache under
//! `~/.cache/quire/ecb.xml`, seed the unit engine from the cache at
//! startup. Stale rates fully work offline (spec.md "Currency");
//! the fetch runs on a background thread and never blocks a sheet.

use std::path::{Path, PathBuf};
use std::time::Duration;

const ECB_URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
/// The fetch must never hang the refresh thread on a dead network.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

/// Seed from the cache if present, then refresh in the background
/// when the cache is older than the GSettings interval. Idempotent
/// per process: the engine's rates are set-once (spec.md
/// "Currency"), so a refresh applies from the next launch. Runs
/// after `settings::install()` (the staleness check reads
/// GSettings; an uninstalled schema aborts the process).
pub fn ensure() {
    // the cache seeds only after validation: a truncated or
    // poisoned file left by an older release would otherwise seed
    // numbat with nothing and sit fresh until the interval ages it
    match cached_xml().filter(|xml| is_ecb_xml(xml)) {
        Some(xml) => {
            quire_eval::set_exchange_rates(&xml);
            if stale() {
                spawn_fetch();
            }
        }
        None => spawn_fetch(),
    }
}

/// Force a background fetch (the menu's refresh item).
pub fn spawn_fetch() {
    std::thread::spawn(|| {
        if let Some(xml) = fetch()
            && store_under(&cache_path(), &xml)
        {
            quire_eval::set_exchange_rates(&xml);
        }
    });
}

/// Fetch and validate: a non-success status, a timeout, or a body
/// that is not ECB XML (a 502 page, captive-portal HTML) yields
/// nothing, so the valid cached rates are never overwritten.
fn fetch() -> Option<String> {
    let resp = attohttpc::get(ECB_URL).timeout(FETCH_TIMEOUT).send().ok()?;
    if !resp.is_success() {
        return None;
    }
    let xml = resp.text().ok()?;
    is_ecb_xml(&xml).then_some(xml)
}

/// The payload must look like the ECB daily reference XML before it
/// may touch the cache: the envelope plus at least one currency/rate
/// cube entry.
fn is_ecb_xml(body: &str) -> bool {
    body.contains("<gesmes:Envelope")
        && body.contains("<Cube")
        && body.contains("currency=")
        && body.contains("rate=")
}

/// Write validated XML through a per-fetch temp file in the same
/// directory and rename it over the cache, so a crash or full disk
/// never truncates the one file offline conversions depend on, and
/// concurrent fetches (startup staleness plus a menu refresh) never
/// interleave through one shared temp name.
fn store_under(path: &Path, xml: &str) -> bool {
    static FETCH_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let Some(parent) = path.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let seq = FETCH_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("xml.fetch-{seq}.tmp"));
    if std::fs::write(&tmp, xml).is_err() {
        return false;
    }
    if std::fs::rename(&tmp, path).is_ok() {
        true
    } else {
        let _ = std::fs::remove_file(&tmp);
        false
    }
}

fn cached_xml() -> Option<String> {
    std::fs::read_to_string(cache_path()).ok()
}

/// The cache is stale when it is older than the GSettings interval
/// (or unreadable as a file at all).
fn stale() -> bool {
    let hours = crate::settings::currency_refresh_hours() as u64;
    let max_age = Duration::from_secs(hours.max(1) * 3600);
    std::fs::metadata(cache_path())
        .and_then(|m| m.modified())
        .map(|modified| modified.elapsed().unwrap_or(max_age) > max_age)
        .unwrap_or(true)
}

fn cache_path() -> PathBuf {
    cache_file_under(&cache_dir())
}

fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn cache_file_under(dir: &std::path::Path) -> PathBuf {
    dir.join("quire/ecb.xml")
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_XML: &str = "<gesmes:Envelope xmlns=\"http://www.gesmes.org/xml/2002-08-01\">\
<gesmes:subject>Reference rates</gesmes:subject><Cube><Cube time=\"2026-12-18\">\
<Cube currency=\"USD\" rate=\"1.0512\"/><Cube currency=\"JPY\" rate=\"157.31\"/>\
</Cube></Cube></gesmes:Envelope>";

    #[test]
    fn cache_file_sits_under_quire_in_the_cache_dir() {
        assert!(cache_file_under(std::path::Path::new("/tmp/any")).ends_with("quire/ecb.xml"));
    }

    #[test]
    fn validation_accepts_ecb_xml_and_rejects_pages() {
        assert!(is_ecb_xml(VALID_XML));
        // a captive portal, a 502 page, JSON, and truncation all fail
        assert!(!is_ecb_xml("<html><body>Please log in</body></html>"));
        assert!(!is_ecb_xml("{\"error\":\"upstream timeout\"}"));
        assert!(!is_ecb_xml("<gesmes:Envelope></gesmes:Envelope>"));
        assert!(!is_ecb_xml(""));
    }

    #[test]
    fn store_writes_atomically_without_corrupting_the_cache() {
        let dir = std::env::temp_dir().join(format!("quire-currency-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = cache_file_under(&dir);
        assert!(store_under(&path, VALID_XML));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), VALID_XML);
        // a second write replaces the file cleanly, and no temp file
        // survives the rename
        assert!(store_under(&path, VALID_XML));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), VALID_XML);
        assert!(!path.with_extension("xml.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
