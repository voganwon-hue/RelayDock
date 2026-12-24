pub mod install;
use crate::config::{
    ConfigStore,
    store::{read_json_or_default, write_json_atomic},
};
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const CURRENT: &str = match option_env!("APP_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
pub const RELEASES: &str = "https://github.com/voganwon-hue/RelayDock/releases";
const DAY: i64 = 86_400;

#[derive(Default, Serialize, Deserialize)]
pub struct UpdateCache {
    checked_at: Option<i64>,
    latest: Option<String>,
    pub failed: bool,
}

impl UpdateCache {
    pub fn load(config: &ConfigStore) -> Self {
        read_json_or_default(&config.data_dir().join("update.json")).unwrap_or_default()
    }

    pub fn due(&self, now: i64) -> bool {
        self.checked_at
            .is_none_or(|last| now < last || now.saturating_sub(last) >= DAY)
    }

    pub fn checked(&self) -> bool {
        self.checked_at.is_some()
    }

    pub fn available(&self) -> Option<&str> {
        let latest = self.latest.as_deref()?;
        Version::parse(latest)
            .ok()?
            .cmp_precedence(&Version::parse(CURRENT).ok()?)
            .is_gt()
            .then_some(latest)
    }

    pub fn record(&mut self, config: &ConfigStore, now: i64, result: Option<String>) -> Result<()> {
        self.checked_at = Some(now);
        self.failed = result.is_none();
        if result.is_some() {
            self.latest = result;
        }
        let dir = config.data_dir();
        write_json_atomic(dir, &dir.join("update.json"), self)
    }
}

fn release_version(location: &str) -> Result<String> {
    let tag = location
        .strip_prefix(&format!("{RELEASES}/tag/"))
        .context("Unexpected release URL")?;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag))?;
    ensure!(version.pre.is_empty(), "Unexpected prerelease");
    Ok(version.to_string())
}

pub fn check(proxy: Option<&str>) -> Result<String> {
    let mut builder = reqwest::blocking::Client::builder()
        .user_agent(format!("RelayDock/{CURRENT}"))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none());
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    let response = builder.build()?.head(format!("{RELEASES}/latest")).send()?;
    ensure!(
        response.status().is_redirection(),
        "Unexpected GitHub status"
    );
    release_version(
        response
            .headers()
            .get(reqwest::header::LOCATION)
            .context("Missing release URL")?
            .to_str()?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_stable_release_tags_from_this_repo() {
        for tag in ["v0.1.10", "0.1.10"] {
            assert_eq!(
                release_version(&format!("{RELEASES}/tag/{tag}")).unwrap(),
                "0.1.10"
            );
        }
        for suffix in ["", "/tag/v1.0.0-beta.1", "/tag/nightly"] {
            assert!(release_version(&format!("{RELEASES}{suffix}")).is_err());
        }
        assert!(release_version("https://example.com/releases/tag/v9.0.0").is_err());
    }

    #[test]
    fn daily_check_survives_restarts_and_failed_requests() {
        let dir = tempfile::tempdir().unwrap();
        let config = ConfigStore::with_dir(dir.path().into());
        let mut cache = UpdateCache::load(&config);
        assert!(cache.due(100));
        cache.record(&config, 100, Some(CURRENT.into())).unwrap();
        assert!(cache.available().is_none());
        let mut cache = UpdateCache::load(&config);
        assert!(!cache.due(100 + DAY - 1));
        assert!(cache.due(100 + DAY));
        assert!(cache.due(99));
        cache.record(&config, 200, Some("999.0.0".into())).unwrap();
        cache.record(&config, 201, None).unwrap();
        assert!(cache.failed);
        assert!(!cache.due(202));
        assert_eq!(cache.available(), Some("999.0.0"));
    }

    #[test]
    #[ignore = "requires GitHub access"]
    fn live_release() {
        println!("{}", check(None).unwrap());
    }
}
