use crate::types::{ApiProfile, InstallStatus};
use std::collections::HashMap;
use std::path::PathBuf;

/// Detect the Claude Desktop application.
pub fn detect() -> InstallStatus {
    #[cfg(target_os = "macos")]
    {
        let candidates = app_candidates_macos();
        for app in candidates {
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
                let version = read_windows_file_version_optional(&path);
                return InstallStatus::Installed {
                    version,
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

/// Claude Desktop mainly uses OAuth login; only merge user-provided extra env.
pub fn launch_env(profile: Option<&ApiProfile>) -> HashMap<String, String> {
    let mut env = HashMap::new();
    super::merge_profile_env(&mut env, profile);
    env
}

#[cfg(target_os = "macos")]
fn app_candidates_macos() -> Vec<PathBuf> {
    let mut candidates = vec![
        PathBuf::from("/Applications/Claude.app"),
        PathBuf::from("/Applications/Utilities/Claude.app"),
    ];
    if let Some(home) = super::home_dir() {
        candidates.push(home.join("Applications/Claude.app"));
    }
    candidates
}

#[cfg(target_os = "windows")]
fn app_candidates_windows() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        candidates.push(local.join("AnthropicClaude").join("claude.exe"));
        candidates.push(
            local
                .join("Programs")
                .join("Claude")
                .join("Claude.exe"),
        );
    } else if let Some(home) = super::home_dir() {
        let local = home.join("AppData").join("Local");
        candidates.push(local.join("AnthropicClaude").join("claude.exe"));
        candidates.push(local.join("Programs").join("Claude").join("Claude.exe"));
    }
    candidates
}

#[cfg(target_os = "windows")]
fn read_windows_file_version_optional(_path: &std::path::Path) -> Option<String> {
    // Reading PE version resources requires platform APIs not available in this
    // crate's dependency set; the app is still reported as installed.
    None
}
