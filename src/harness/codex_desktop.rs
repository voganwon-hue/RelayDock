use crate::types::{ApiKeyEntry, ApiProfile, InstallStatus};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
const CODEX_MACOS_BUNDLE_ID: &str = "com.openai.codex";

/// Detect the Codex desktop application.
pub fn detect() -> InstallStatus {
    #[cfg(target_os = "macos")]
    {
        for app in app_candidates_macos() {
            if app.is_dir() {
                let plist = app.join("Contents/Info.plist");
                // Identity gate: only accept `com.openai.codex` so ChatGPT Classic
                // (`com.openai.chat`) is never misidentified as Codex Desktop.
                let bundle_id = super::read_plist_string(&plist, "CFBundleIdentifier");
                if bundle_id.as_deref() != Some(CODEX_MACOS_BUNDLE_ID) {
                    continue;
                }
                let version = super::read_plist_string(&plist, "CFBundleShortVersionString");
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
        if let Some(alias) = msix_execution_alias_windows() {
            if std::fs::symlink_metadata(&alias).is_ok() {
                return InstallStatus::Installed {
                    version: None,
                    path: alias,
                };
            }
        }
        if let Some(installed) = detect_msix_package_windows() {
            return installed;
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
        // Portable MSIX extraction installs under `%LOCALAPPDATA%\Programs\Codex`
        // with the rebranded `ChatGPT.exe` (or legacy `Codex.exe`) entrypoint.
        candidates.push(local.join("Programs").join("Codex").join("ChatGPT.exe"));
        candidates.push(local.join("Programs").join("Codex").join("Codex.exe"));
        candidates.push(local.join("Codex").join("ChatGPT.exe"));
        candidates.push(local.join("Codex").join("Codex.exe"));
        candidates.push(local.join("Programs").join("ChatGPT").join("ChatGPT.exe"));
        candidates.push(local.join("ChatGPT").join("ChatGPT.exe"));
    }
    candidates
}

#[cfg(target_os = "windows")]
fn msix_execution_alias_windows() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| super::home_dir().map(|h| h.join("AppData").join("Local")))?;
    Some(
        local
            .join("Microsoft")
            .join("WindowsApps")
            .join("chatgpt-desktop.exe"),
    )
}

#[allow(dead_code)]
fn parse_appx_query_output(stdout: &str) -> Option<(Option<String>, PathBuf)> {
    let mut version: Option<String> = None;
    let mut location: Option<PathBuf> = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("VERSION=") {
            let v = rest.trim();
            if !v.is_empty() {
                version = Some(v.to_string());
            }
        } else if let Some(rest) = trimmed.strip_prefix("LOCATION=") {
            let loc = rest.trim();
            if !loc.is_empty() {
                location = Some(PathBuf::from(loc));
            }
        }
    }
    location.map(|loc| (version, loc))
}

#[cfg(target_os = "windows")]
fn detect_msix_package_windows() -> Option<InstallStatus> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let script = "$p = Get-AppxPackage -Name 'OpenAI.Codex' -ErrorAction SilentlyContinue | Select-Object -First 1; if ($p) { Write-Output ('VERSION=' + $p.Version); Write-Output ('LOCATION=' + $p.InstallLocation) }";
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let (version, install_location) = parse_appx_query_output(&stdout)?;

    if let Some(alias) = msix_execution_alias_windows() {
        if std::fs::symlink_metadata(&alias).is_ok() {
            return Some(InstallStatus::Installed {
                version,
                path: alias,
            });
        }
    }

    // Read `AppxManifest.xml` inside the installed package to resolve the
    // exact declared entrypoint (e.g. `app/ChatGPT.exe`) rather than guessing.
    if let Ok(manifest_xml) = std::fs::read_to_string(install_location.join("AppxManifest.xml")) {
        if let Some(rel) = crate::installer::binary::parse_appx_manifest_executable(&manifest_xml) {
            let exe = install_location.join("app").join(rel.replace('/', "\\"));
            if exe.is_file() {
                return Some(InstallStatus::Installed { version, path: exe });
            }
        }
    }

    for rel in [
        Path::new("app").join("ChatGPT.exe"),
        Path::new("app").join("Codex.exe"),
        PathBuf::from("ChatGPT.exe"),
        PathBuf::from("Codex.exe"),
    ] {
        let exe = install_location.join(rel);
        if exe.is_file() {
            return Some(InstallStatus::Installed { version, path: exe });
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_appx_query_output() {
        let out = "VERSION=26.1218.6710.0\r\nLOCATION=C:\\Program Files\\WindowsApps\\OpenAI.Codex_26.1218.6710.0_x64__abc\r\n";
        let parsed = parse_appx_query_output(out).expect("should parse");
        assert_eq!(parsed.0.as_deref(), Some("26.1218.6710.0"));
        assert_eq!(
            parsed.1,
            PathBuf::from("C:\\Program Files\\WindowsApps\\OpenAI.Codex_26.1218.6710.0_x64__abc")
        );
    }

    #[test]
    fn empty_appx_query_output_returns_none() {
        assert!(parse_appx_query_output("").is_none());
        assert!(parse_appx_query_output("VERSION=1.0.0\n").is_none());
    }
}
