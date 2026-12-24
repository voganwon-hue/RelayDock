use crate::types::{APP_NAME, AppSettings, ProfilesStore};
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ConfigStore {
    data_dir: PathBuf,
}

impl ConfigStore {
    /// Default per-user data directory:
    /// - macOS: `~/Library/Application Support/RelayDock`
    /// - Windows: `%APPDATA%\RelayDock`
    pub fn default_store() -> Result<Self> {
        let base = directories::BaseDirs::new()
            .map(|d| d.data_dir().join(APP_NAME))
            .unwrap_or_else(|| {
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(".relaydock")
            });
        Ok(Self::with_dir(base))
    }

    pub fn with_dir(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn data_dir(&self) -> &PathBuf {
        &self.data_dir
    }

    pub fn profiles_path(&self) -> PathBuf {
        self.data_dir.join("profiles.json")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    pub fn load_profiles(&self) -> Result<ProfilesStore> {
        read_json_or_default(&self.profiles_path())
    }

    pub fn save_profiles(&self, store: &ProfilesStore) -> Result<()> {
        write_json_atomic(&self.data_dir, &self.profiles_path(), store)
    }

    pub fn load_settings(&self) -> Result<AppSettings> {
        read_json_or_default(&self.settings_path())
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        write_json_atomic(&self.data_dir, &self.settings_path(), settings)
    }
}

pub(crate) fn read_json_or_default<T>(path: &Path) -> Result<T>
where
    T: serde::de::DeserializeOwned + Default,
{
    if !path.exists() {
        return Ok(T::default());
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(T::default());
    }
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse {}", path.display()))
}

pub(crate) fn write_json_atomic<T>(data_dir: &Path, path: &Path, value: &T) -> Result<()>
where
    T: serde::Serialize,
{
    fs::create_dir_all(data_dir)
        .with_context(|| format!("failed to create data directory {}", data_dir.display()))?;

    let json = serde_json::to_string_pretty(value)
        .with_context(|| format!("failed to serialize {}", path.display()))?;
    // Ensure the file ends with a trailing newline for clean diffs / editors.
    let mut content = json;
    content.push('\n');

    let mut tmp_path = path.as_os_str().to_os_string();
    tmp_path.push(".tmp");
    let tmp_path = PathBuf::from(tmp_path);

    if tmp_path.exists() {
        let _ = fs::remove_file(&tmp_path);
    }

    fs::write(&tmp_path, content.as_bytes())
        .with_context(|| format!("failed to write temp file {}", tmp_path.display()))?;

    // Flush to disk before renaming where possible so a crash cannot leave a
    // truncated config file behind.
    if let Ok(file) = fs::File::open(&tmp_path) {
        let _ = file.sync_all();
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| {
            format!(
                "failed to rename {} to {}",
                tmp_path.display(),
                path.display()
            )
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ApiProfile, HarnessId};
    use std::collections::HashMap;

    #[test]
    fn paths_are_under_data_dir() {
        let store = ConfigStore::with_dir(PathBuf::from("/tmp/relaydock-test"));
        assert_eq!(store.data_dir(), &PathBuf::from("/tmp/relaydock-test"));
        assert_eq!(
            store.profiles_path(),
            PathBuf::from("/tmp/relaydock-test/profiles.json")
        );
        assert_eq!(
            store.settings_path(),
            PathBuf::from("/tmp/relaydock-test/settings.json")
        );
    }

    #[test]
    fn default_store_uses_relaydock_suffix() {
        let store = ConfigStore::default_store().expect("default store");
        assert!(store.data_dir().ends_with("RelayDock"));
    }

    #[test]
    fn missing_files_return_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ConfigStore::with_dir(tmp.path().to_path_buf());
        let profiles = store.load_profiles().unwrap();
        assert_eq!(profiles, ProfilesStore::default());
        let settings = store.load_settings().unwrap();
        assert_eq!(settings, AppSettings::default());
    }

    #[test]
    fn profiles_roundtrip_pretty_json_and_atomic_write() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let store = ConfigStore::with_dir(dir.clone());

        let mut profiles = ProfilesStore::default();
        profiles.profiles.push(ApiProfile {
            id: "p1".into(),
            name: "Demo".into(),
            source: Some("AIRelay.site".into()),
            harness: Some(HarnessId::ClaudeCode),
            base_url: "https://api.airelay.site".into(),
            default_model: Some("claude-sonnet-4-5".into()),
            extra_env: HashMap::new(),
            keys: Vec::new(),
            selected_key_id: None,
        });

        store.save_profiles(&profiles).unwrap();
        let path = store.profiles_path();
        assert!(path.exists());
        assert!(!dir.join("profiles.json.tmp").exists());

        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains('\n'));
        assert!(raw.contains("  \"profiles\""));
        let loaded: ProfilesStore = serde_json::from_str(&raw).unwrap();
        assert_eq!(loaded, profiles);

        // Overwrite should replace the previous file cleanly.
        profiles.profiles.clear();
        store.save_profiles(&profiles).unwrap();
        let loaded = store.load_profiles().unwrap();
        assert!(loaded.profiles.is_empty());
    }

    #[test]
    fn settings_roundtrip_and_auto_create_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("nested").join("data");
        let store = ConfigStore::with_dir(dir.clone());
        assert!(!dir.exists());

        let mut settings = AppSettings::default();
        let legacy: AppSettings = serde_json::from_str("{}").unwrap();
        assert!(!legacy.auto_update_check_disabled);
        settings.auto_update_check_disabled = true;
        settings.npm_registry = "https://registry.example.com".into();
        settings.download_proxy = Some("http://127.0.0.1:7890".into());
        store.save_settings(&settings).unwrap();
        assert!(dir.exists());

        let loaded = store.load_settings().unwrap();
        assert_eq!(loaded, settings);
    }

    #[test]
    fn corrupted_json_returns_error() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ConfigStore::with_dir(tmp.path().to_path_buf());
        fs::write(store.profiles_path(), "{ not valid json").unwrap();
        assert!(store.load_profiles().is_err());
    }

    #[test]
    fn empty_file_returns_default() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ConfigStore::with_dir(tmp.path().to_path_buf());
        fs::write(store.settings_path(), "   \n").unwrap();
        assert_eq!(store.load_settings().unwrap(), AppSettings::default());
    }
}
