use crate::types::{ApiKeyEntry, ApiProfile, InstallStatus};
use std::collections::HashMap;

/// Detect the Claude Code CLI (`claude`) on PATH and in well-known global
/// install locations.
pub fn detect() -> InstallStatus {
    super::detect_cli("claude")
}

/// Build the isolated environment for launching Claude Code.
pub fn launch_env(
    profile: Option<&ApiProfile>,
    key: Option<&ApiKeyEntry>,
) -> HashMap<String, String> {
    let mut env = HashMap::new();

    if let Some(profile) = profile {
        super::merge_profile_env(&mut env, Some(profile));

        let base_url = profile.base_url.trim();
        if !base_url.is_empty() {
            env.insert("ANTHROPIC_BASE_URL".to_string(), base_url.to_string());
        }

        if let Some(model) = profile
            .default_model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
        {
            env.insert("ANTHROPIC_MODEL".to_string(), model.to_string());
        }
    }

    if let Some(key) = key {
        let api_key = key.api_key.trim();
        if !api_key.is_empty() {
            env.insert("ANTHROPIC_AUTH_TOKEN".to_string(), api_key.to_string());
            env.insert("ANTHROPIC_API_KEY".to_string(), api_key.to_string());
        }
    }

    env
}
