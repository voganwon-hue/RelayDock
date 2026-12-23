use crate::types::{ApiKeyEntry, ApiProfile, InstallStatus};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Detect the Codex desktop application.
pub fn detect() -> InstallStatus {
    #[cfg(target_os = "macos")]
    {
        for app in app_candidates_macos() {
            if app.is_dir() {
                let version = super::read_plist_string(
                    &app.join("Contents/Info.plist"),
                    "CFBundleShortVersionString",
                );
                return InstallStatus::Installed {
                    version,
                    path: app,
                };
            }
        }
        InstallStatus::NotInstalled
    }

    #[cfg(target_os = "windows")]
    {
        for path in app_candidates_windows() {
            if path.is_file() {
                return InstallStatus::Installed {
                    version: None,
                    path,
                };
            }
        }
        InstallStatus::NotInstalled
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        InstallStatus::NotInstalled
    }
}

/// Build the isolated environment for launching the Codex desktop app. Desktop
/// builds share the Codex configuration format, so we provide the same isolated
/// `CODEX_HOME` plus API variables.
pub fn launch_env(
    profile: Option<&ApiProfile>,
    key: Option<&ApiKeyEntry>,
    app_data_dir: &Path,
) -> HashMap<String, String> {
    let mut env = HashMap::new();

    if let Some(profile) = profile {
        super::merge_profile_env(&mut env, Some(profile));

        let base_url = profile.base_url.trim();
        if !base_url.is_empty() {
            env.insert("OPENAI_BASE_URL".to_string(), base_url.to_string());
        }

        if let Some(codex_home) = super::prepare_codex_home(profile, app_data_dir) {
            env.insert(
                "CODEX_HOME".to_string(),
                codex_home.to_string_lossy().into_owned(),
            );
        }
    }

    if let Some(key) = key {
        let api_key = key.api_key.trim();
        if !api_key.is_empty() {
            env.insert("OPENAI_API_KEY".to_string(), api_key.to_string());
        }
    }

    env
}

#[cfg(target_os = "macos")]
fn app_candidates_macos() -> Vec<std::path::PathBuf> {
    let mut candidates = vec![
        PathBuf::from("/Applications/Codex.app"),
        PathBuf::from("/Applications/ChatGPT.app"),
    ];
    if let Some(home) = super::home_dir() {
        candidates.push(home.join("Applications/Codex.app"));
        candidates.push(home.join("Applications/ChatGPT.app"));
    }
    candidates
}

#[cfg(target_os = "windows")]
fn app_candidates_windows() -> Vec<std::path::PathBuf> {
    let mut candidates = Vec::new();
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| super::home_dir().map(|h| h.join("AppData").join("Local")));
    if let Some(local) = local {
        candidates.push(local.join("Programs").join("Codex").join("Codex.exe"));
        candidates.push(local.join("Codex").join("Codex.exe"));
        candidates.push(local.join("Programs").join("ChatGPT").join("ChatGPT.exe"));
        candidates.push(local.join("ChatGPT").join("ChatGPT.exe"));
    }
    candidates
}
