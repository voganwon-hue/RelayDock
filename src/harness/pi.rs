use crate::config::store::{read_json_or_default, write_json_atomic};
use crate::types::{ApiKeyEntry, ApiProfile};
use anyhow::{Result, ensure};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::Path;

/// Leave Pi's own login, extensions and settings alone when no channel is bound.
pub fn launch_env(
    profile: Option<&ApiProfile>,
    key: Option<&ApiKeyEntry>,
    app_data_dir: &Path,
) -> Result<HashMap<String, String>> {
    let mut env = HashMap::new();
    let Some(profile) = profile else {
        return Ok(env);
    };
    super::merge_profile_env(&mut env, Some(profile));
    let dir = app_data_dir
        .join("runtime/pi")
        .join(super::sanitize_profile_id(&profile.id));
    let url = profile.base_url.trim().trim_end_matches('/');
    ensure!(!url.is_empty(), "请先填写 Pi 渠道的接口地址");
    let model = profile
        .default_model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty());
    // A custom provider needs a concrete model. Otherwise reuse Pi's OpenAI catalog.
    let provider = if model.is_some() {
        "relaydock"
    } else {
        "openai"
    };
    let mut config = json!({ "baseUrl": url, "api": "openai-completions" });
    if let Some(model) = model {
        config["models"] = json!([{ "id": model }]);
    }
    if let Some(value) = key.map(|k| k.api_key.trim()).filter(|s| !s.is_empty()) {
        env.insert("RELAYDOCK_PI_API_KEY".into(), value.into());
        config["apiKey"] = json!("$RELAYDOCK_PI_API_KEY");
    } else {
        config["apiKey"] = json!("local");
    }
    let path = dir.join("settings.json");
    let mut settings: Map<String, Value> = read_json_or_default(&path)?;
    settings.insert("defaultProvider".into(), json!(provider));
    if let Some(model) = model {
        settings.insert("defaultModel".into(), json!(model));
    } else {
        settings.remove("defaultModel");
    }
    write_json_atomic(
        &dir,
        &dir.join("models.json"),
        &json!({"providers": {(provider): config}}),
    )?;
    write_json_atomic(&dir, &path, &settings)?;
    env.insert(
        "PI_CODING_AGENT_DIR".into(),
        dir.to_string_lossy().into_owned(),
    );
    Ok(env)
}
