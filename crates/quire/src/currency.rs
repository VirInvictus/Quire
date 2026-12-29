//! The ECB reference-rate cache: fetch once, cache under
//! `~/.cache/quire/ecb.xml`, seed the unit engine from the cache at
//! startup. Stale rates fully work offline (spec.md "Currency");
//! the fetch runs on a background thread and never blocks a sheet.

use std::path::{Path, PathBuf};
use std::time::Duration;

use quire_eval::is_valid_exchange_rate_snapshot;

const ECB_URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
/// The fetch must never hang the refresh thread on a dead network.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefreshError {
    Download,
    InvalidSnapshot,
    CacheWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RefreshFailure {
    pub(crate) error: RefreshError,
    pub(crate) cache_available: bool,
}

impl RefreshFailure {
    pub(crate) fn message(self) -> String {
        let reason = match self.error {
            RefreshError::Download => "Could not download currency rates.",
            RefreshError::InvalidSnapshot => "The server returned unusable currency rates.",
            RefreshError::CacheWrite => "Could not save the currency rates.",
        };
        let availability = if self.cache_available {
            "The previous cache is still available."
        } else {
            "No usable rates are cached."
        };
        format!("{reason} {availability}")
    }
}

/// Seed from the cache if present, then refresh in the background
/// when the cache is older than the GSettings interval. Idempotent
/// per process: the engine's rates are set-once (spec.md
/// "Currency"), so a refresh applies from the next launch. Runs
/// after `settings::install()` (the staleness check reads
/// GSettings; an uninstalled schema aborts the process).
pub fn ensure() {
    let path = cache_path();
    if let Some(xml) = cached_xml(&path) {
        quire_eval::set_exchange_rates(&xml);
        if !stale(&path) {
            return;
        }
    }
    std::thread::spawn(move || {
        let _ = refresh_at(&path, fetch);
    });
}

/// Download a snapshot for the next launch. Run on a worker.
pub(crate) fn refresh() -> Result<(), RefreshFailure> {
    refresh_at(&cache_path(), fetch)
}

fn refresh_at(
    path: &Path,
    fetch: impl FnOnce() -> Result<String, RefreshError>,
) -> Result<(), RefreshFailure> {
    let result = fetch().and_then(|xml| {
        if !is_valid_exchange_rate_snapshot(&xml) {
            return Err(RefreshError::InvalidSnapshot);
        }
        if !store_under(path, &xml) {
            return Err(RefreshError::CacheWrite);
        }
        Ok(())
    });
    result.map_err(|error| RefreshFailure {
        error,
        cache_available: cached_xml(path).is_some(),
    })
}

fn fetch() -> Result<String, RefreshError> {
    let response = attohttpc::get(ECB_URL)
        .timeout(FETCH_TIMEOUT)
        .send()
        .map_err(|_| RefreshError::Download)?;
    if !response.is_success() {
        return Err(RefreshError::Download);
    }
    response.text().map_err(|_| RefreshError::Download)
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
    let tmp = path.with_extension(format!("xml.fetch-{}-{seq}.tmp", std::process::id()));
    if std::fs::write(&tmp, xml).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    if std::fs::rename(&tmp, path).is_ok() {
        true
    } else {
        let _ = std::fs::remove_file(&tmp);
        false
    }
}

fn cached_xml(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .filter(|xml| is_valid_exchange_rate_snapshot(xml))
}

/// The cache is stale when it is older than the GSettings interval
/// (or unreadable as a file at all).
fn stale(path: &Path) -> bool {
    let hours = crate::settings::currency_refresh_hours() as u64;
    let max_age = Duration::from_secs(hours.max(1) * 3600);
    std::fs::metadata(path)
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
        assert!(is_valid_exchange_rate_snapshot(VALID_XML));
        for bad in [
            "<html><body>Please log in</body></html>",
            "{\"error\":\"upstream timeout\"}",
            "<gesmes:Envelope></gesmes:Envelope>",
            "",
        ] {
            assert!(!is_valid_exchange_rate_snapshot(bad));
        }
    }

    #[test]
    fn store_writes_atomically_without_corrupting_the_cache() {
        let dir = std::env::temp_dir().join(format!("quire-currency-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = cache_file_under(&dir);
        assert!(store_under(&path, VALID_XML));
        for invalid_rate in ["unknown", "NaN", "inf", "0", "-1"] {
            let broken = VALID_XML.replace("157.31", invalid_rate);
            assert_eq!(
                refresh_at(&path, || Ok(broken)),
                Err(RefreshFailure {
                    error: RefreshError::InvalidSnapshot,
                    cache_available: true,
                })
            );
            assert_eq!(std::fs::read(&path).unwrap(), VALID_XML.as_bytes());
        }
        assert_eq!(
            refresh_at(&path, || Err(RefreshError::Download)),
            Err(RefreshFailure {
                error: RefreshError::Download,
                cache_available: true,
            })
        );
        assert_eq!(std::fs::read(&path).unwrap(), VALID_XML.as_bytes());
        assert_eq!(
            refresh_at(&path.join("unwritable.xml"), || Ok(VALID_XML.into())),
            Err(RefreshFailure {
                error: RefreshError::CacheWrite,
                cache_available: false,
            })
        );
        assert_eq!(std::fs::read(&path).unwrap(), VALID_XML.as_bytes());
        let fresh = VALID_XML.replace("1.0512", "1.25");
        assert_eq!(refresh_at(&path, || Ok(fresh.clone())), Ok(()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), fresh);
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
