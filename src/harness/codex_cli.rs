use crate::types::{ApiKeyEntry, ApiProfile, InstallStatus};
use std::collections::HashMap;
use std::path::Path;

/// Detect the Codex CLI (`codex`) on PATH and in well-known global install
/// locations.
pub fn detect() -> InstallStatus {
    super::detect_cli("codex")
}

/// Build the isolated environment for launching Codex CLI.
///
/// When a profile is selected, an isolated `CODEX_HOME` directory is created
/// under `app_data_dir/runtime/codex/<profile_id>/` so we never modify the
/// user's `~/.codex/config.toml`.
pub fn launch_env(
    profile: Option<&ApiProfile>,
    key: Option<&ApiKeyEntry>,
    app_data_dir: &Path,
) -> HashMap<String, String> {
    launch_env_with_models(profile, key, app_data_dir, None).unwrap_or_default()
}

pub(crate) fn launch_env_with_models(
    profile: Option<&ApiProfile>,
    key: Option<&ApiKeyEntry>,
    app_data_dir: &Path,
    models: Option<&[String]>,
) -> anyhow::Result<HashMap<String, String>> {
    let mut env = HashMap::new();

    if let Some(profile) = profile {
        super::merge_profile_env(&mut env, Some(profile));

        let base_url = profile.base_url.trim();
        if !base_url.is_empty() {
            env.insert("OPENAI_BASE_URL".to_string(), base_url.to_string());
        }

        let home = super::prepare_codex_home(profile, app_data_dir, models)?;
        env.insert("CODEX_HOME".to_string(), home.to_string_lossy().into_owned());
    }

    if let Some(key) = key {
        let api_key = key.api_key.trim();
        if !api_key.is_empty() {
            env.insert("OPENAI_API_KEY".to_string(), api_key.to_string());
        }
    }

    Ok(env)
}
