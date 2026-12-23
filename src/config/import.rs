use crate::types::{
    ApiKeyEntry, ApiProfile, ImportKeyDraft, ImportMergeMode, ImportPayload, ImportProfileDraft,
    ProfilesStore, URL_SCHEME,
};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use std::collections::HashMap;
use url::Url;
use uuid::Uuid;

#[derive(Debug, Clone, Default)]
pub struct ImportApplyResult {
    pub added_profiles: usize,
    pub updated_profiles: usize,
    pub added_keys: usize,
    pub last_profile_id: Option<String>,
    pub last_key_id: Option<String>,
}

/// Parse an import payload from either:
/// 1. a `relaydock://import?v=1&data=...` URL (base64 or JSON `data` param), or
/// 2. raw JSON pasted by the user (`ImportPayload`, a single `ImportProfileDraft`,
///    or an array of profile drafts).
pub fn parse_import_input(raw: &str) -> Result<ImportPayload> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("导入内容为空");
    }

    let lower = trimmed.to_ascii_lowercase();
    let scheme_prefix = format!("{URL_SCHEME}://");
    let payload = if lower.starts_with(&scheme_prefix) {
        parse_import_url(trimmed)?
    } else if trimmed.starts_with('{') || trimmed.starts_with('[') {
        parse_json_payload(trimmed)?
    } else {
        bail!("无法识别的导入内容：请粘贴 RelayDock 导入链接或 JSON 数据");
    };

    validate_payload(&payload)?;
    Ok(payload)
}

fn parse_import_url(raw: &str) -> Result<ImportPayload> {
    let url = Url::parse(raw).with_context(|| format!("无效的导入链接: {raw}"))?;
    if url.scheme() != URL_SCHEME {
        bail!("不支持的 URL Scheme: {}", url.scheme());
    }

    let host = url.host_str().unwrap_or("");
    let path = url.path().trim_matches('/');
    // Accept `relaydock://import?...` and `relaydock:///import?...`.
    if host != "import" && path != "import" && host != "import/" {
        bail!("不支持的导入动作: {}", if host.is_empty() { path } else { host });
    }

    let params: HashMap<String, String> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    if let Some(v) = params.get("v") {
        if v != "1" {
            bail!("不支持的导入协议版本: v={v}");
        }
    }

    let data = params
        .get("data")
        .ok_or_else(|| anyhow!("导入链接缺少 data 参数"))?;
    let data = data.trim();
    if data.is_empty() {
        bail!("导入链接的 data 参数为空");
    }

    decode_data_param(data)
}

fn decode_data_param(data: &str) -> Result<ImportPayload> {
    // Some links may embed JSON directly (percent-decoded by the URL parser).
    if data.starts_with('{') || data.starts_with('[') {
        return parse_json_payload(data);
    }

    // Strip whitespace (e.g. wrapped base64) before decoding.
    let compact: String = data.chars().filter(|c| !c.is_whitespace()).collect();

    fn try_engine<E: base64::Engine>(engine: &E, compact: &str) -> Option<Result<ImportPayload>> {
        let bytes = match engine.decode(compact) {
            Ok(bytes) => bytes,
            Err(_) => return None,
        };
        match String::from_utf8(bytes) {
            Ok(text) => Some(parse_json_payload(text.trim())),
            Err(err) => Some(Err(anyhow!("导入数据不是有效的 UTF-8 文本: {err}"))),
        }
    }

    let mut last_err: Option<anyhow::Error> = None;
    for attempt in [
        try_engine(&URL_SAFE_NO_PAD, &compact),
        try_engine(&URL_SAFE, &compact),
        try_engine(&STANDARD, &compact),
        try_engine(&STANDARD_NO_PAD, &compact),
    ]
    .into_iter()
    .flatten()
    {
        match attempt {
            Ok(payload) => return Ok(payload),
            Err(err) => last_err = Some(err),
        }
    }

    // Last resort: maybe it was percent-encoded JSON or base64 with padding
    // handled differently. Try JSON directly.
    if let Ok(payload) = parse_json_payload(&compact) {
        return Ok(payload);
    }

    Err(last_err.unwrap_or_else(|| anyhow!("无法解码导入数据")))
}

fn parse_json_payload(text: &str) -> Result<ImportPayload> {
    let value: serde_json::Value = serde_json::from_str(text)
        .with_context(|| "导入数据不是有效的 JSON，或不是有效的 RelayDock 导入格式")?;

    match value {
        serde_json::Value::Object(_) => {
            // Try full payload first.
            if let Ok(payload) = serde_json::from_value::<ImportPayload>(value.clone()) {
                return Ok(payload);
            }
            // Then a single profile draft, auto-wrapped.
            if let Ok(draft) = serde_json::from_value::<ImportProfileDraft>(value.clone()) {
                return Ok(ImportPayload {
                    source: None,
                    profiles: vec![draft],
                });
            }
            // Maybe `{ "profile": {...} }` or `{ "data": ... }` style wrapper.
            serde_json::from_value::<ImportPayload>(value)
                .map_err(|e| anyhow!("JSON 缺少必要的导入字段: {e}"))
        }
        serde_json::Value::Array(items) => {
            let drafts: Vec<ImportProfileDraft> = serde_json::from_value(serde_json::Value::Array(items))
                .map_err(|e| anyhow!("JSON 数组不是有效的 Profile 列表: {e}"))?;
            Ok(ImportPayload {
                source: None,
                profiles: drafts,
            })
        }
        _ => bail!("导入 JSON 必须是对象或数组"),
    }
}

fn validate_payload(payload: &ImportPayload) -> Result<()> {
    if payload.profiles.is_empty() {
        bail!("导入数据中没有任何 Profile");
    }
    for (idx, profile) in payload.profiles.iter().enumerate() {
        let label = if profile.name.trim().is_empty() {
            format!("第 {} 个 Profile", idx + 1)
        } else {
            format!("Profile 「{}」", profile.name.trim())
        };
        if profile.name.trim().is_empty() {
            bail!("{label} 缺少名称");
        }
        if profile.base_url.trim().is_empty() {
            bail!("{label} 缺少 Base URL");
        }
        validate_base_url(profile.base_url.trim())
            .with_context(|| format!("{label} 的 Base URL 无效"))?;
    }
    Ok(())
}

fn validate_base_url(base_url: &str) -> Result<()> {
    let parsed = Url::parse(base_url).map_err(|e| anyhow!("{e}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => bail!("仅支持 http:// 或 https://，当前为 {other}://"),
    }
    if parsed.host_str().is_none() || parsed.host_str() == Some("") {
        bail!("缺少主机名");
    }
    Ok(())
}

/// Build a standard `relaydock://import?v=1&data=<base64url>` link.
pub fn build_import_url(payload: &ImportPayload) -> Result<String> {
    let json = serde_json::to_vec(payload).context("序列化导入数据失败")?;
    let encoded = URL_SAFE_NO_PAD.encode(json);
    Ok(format!("{URL_SCHEME}://import?v=1&data={encoded}"))
}

/// Merge imported profiles/keys into the store.
pub fn apply_import_payload(
    store: &mut ProfilesStore,
    payload: &ImportPayload,
    mode: ImportMergeMode,
) -> ImportApplyResult {
    let mut result = ImportApplyResult::default();

    for draft in &payload.profiles {
        let name = draft.name.trim().to_string();
        let base_url = draft.base_url.trim().to_string();
        let harness = draft.harness;
        let source = payload.source.clone();

        match mode {
            ImportMergeMode::MergeKeys => {
                let existing_idx = find_profile_index(store, &name, harness);
                if let Some(idx) = existing_idx {
                    let profile = &mut store.profiles[idx];
                    profile.base_url = base_url;
                    if draft.default_model.is_some() {
                        profile.default_model = draft.default_model.clone();
                    }
                    profile.extra_env = draft.extra_env.clone();
                    if source.is_some() {
                        profile.source = source;
                    }
                    let (_added, last_key) =
                        append_new_keys(profile, &draft.keys, &mut result);
                    if let Some(key_id) = last_key {
                        result.last_key_id = Some(key_id);
                    } else if let Some(key_id) = matched_existing_key_id(profile, &draft.keys) {
                        // No new key was added; still record the matching existing
                        // key so the UI can select it right away.
                        result.last_key_id = Some(key_id);
                    }
                    result.updated_profiles += 1;
                    result.last_profile_id = Some(profile.id.clone());
                } else {
                    let (profile, last_key) = new_profile(
                        unique_profile_name(store, &name),
                        harness,
                        base_url,
                        draft.default_model.clone(),
                        draft.extra_env.clone(),
                        source,
                        &draft.keys,
                        &mut result,
                    );
                    let profile_id = profile.id.clone();
                    store.profiles.push(profile);
                    result.added_profiles += 1;
                    result.last_profile_id = Some(profile_id);
                    if let Some(key_id) = last_key {
                        result.last_key_id = Some(key_id);
                    }
                }
            }
            ImportMergeMode::CreateNew => {
                let unique = unique_profile_name(store, &name);
                let (profile, last_key) = new_profile(
                    unique,
                    harness,
                    base_url,
                    draft.default_model.clone(),
                    draft.extra_env.clone(),
                    source,
                    &draft.keys,
                    &mut result,
                );
                let profile_id = profile.id.clone();
                store.profiles.push(profile);
                result.added_profiles += 1;
                result.last_profile_id = Some(profile_id);
                if let Some(key_id) = last_key {
                    result.last_key_id = Some(key_id);
                }
            }
            ImportMergeMode::Overwrite => {
                let existing_idx = find_profile_index(store, &name, harness);
                if let Some(idx) = existing_idx {
                    let old_id = store.profiles[idx].id.clone();
                    let (mut profile, last_key) = new_profile(
                        name,
                        harness,
                        base_url,
                        draft.default_model.clone(),
                        draft.extra_env.clone(),
                        source,
                        &draft.keys,
                        &mut result,
                    );
                    profile.id = old_id.clone();
                    store.profiles[idx] = profile;
                    result.updated_profiles += 1;
                    result.last_profile_id = Some(old_id);
                    if let Some(key_id) = last_key {
                        result.last_key_id = Some(key_id);
                    }
                } else {
                    let (profile, last_key) = new_profile(
                        name,
                        harness,
                        base_url,
                        draft.default_model.clone(),
                        draft.extra_env.clone(),
                        source,
                        &draft.keys,
                        &mut result,
                    );
                    let profile_id = profile.id.clone();
                    store.profiles.push(profile);
                    result.added_profiles += 1;
                    result.last_profile_id = Some(profile_id);
                    if let Some(key_id) = last_key {
                        result.last_key_id = Some(key_id);
                    }
                }
            }
        }
    }

    result
}

fn find_profile_index(
    store: &ProfilesStore,
    name: &str,
    harness: Option<crate::types::HarnessId>,
) -> Option<usize> {
    store
        .profiles
        .iter()
        .position(|p| p.name.trim() == name && p.harness == harness)
}

fn unique_profile_name(store: &ProfilesStore, base: &str) -> String {
    let base = base.trim();
    if !store.profiles.iter().any(|p| p.name == base) {
        return base.to_string();
    }
    let mut counter = 2usize;
    loop {
        let candidate = format!("{base} ({counter})");
        if !store.profiles.iter().any(|p| p.name == candidate) {
            return candidate;
        }
        counter += 1;
    }
}

fn new_key_entry(draft: &ImportKeyDraft) -> Option<ApiKeyEntry> {
    let api_key = draft.api_key.trim().to_string();
    if api_key.is_empty() {
        return None;
    }
    Some(ApiKeyEntry {
        id: Uuid::new_v4().to_string(),
        label: draft.label.trim().to_string(),
        api_key,
        note: draft.note.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

#[allow(clippy::too_many_arguments)]
fn new_profile(
    name: String,
    harness: Option<crate::types::HarnessId>,
    base_url: String,
    default_model: Option<String>,
    extra_env: HashMap<String, String>,
    source: Option<String>,
    keys: &[ImportKeyDraft],
    result: &mut ImportApplyResult,
) -> (ApiProfile, Option<String>) {
    let mut profile = ApiProfile {
        id: Uuid::new_v4().to_string(),
        name,
        source,
        harness,
        base_url,
        default_model,
        extra_env,
        keys: Vec::new(),
        selected_key_id: None,
    };
    let (_added, last_key) = append_new_keys(&mut profile, keys, result);
    (profile, last_key)
}

fn append_new_keys(
    profile: &mut ApiProfile,
    drafts: &[ImportKeyDraft],
    result: &mut ImportApplyResult,
) -> (usize, Option<String>) {
    let mut added = 0usize;
    let mut last_key_id: Option<String> = None;

    for draft in drafts {
        let api_key = draft.api_key.trim();
        if api_key.is_empty() {
            continue;
        }
        if profile.keys.iter().any(|k| k.api_key.trim() == api_key) {
            continue;
        }
        if let Some(entry) = new_key_entry(draft) {
            last_key_id = Some(entry.id.clone());
            if profile.selected_key_id.is_none() {
                profile.selected_key_id = Some(entry.id.clone());
            }
            profile.keys.push(entry);
            added += 1;
            result.added_keys += 1;
        }
    }

    if let Some(ref key_id) = last_key_id {
        result.last_key_id = Some(key_id.clone());
    }

    (added, last_key_id)
}

fn matched_existing_key_id(profile: &ApiProfile, drafts: &[ImportKeyDraft]) -> Option<String> {
    for draft in drafts {
        let api_key = draft.api_key.trim();
        if api_key.is_empty() {
            continue;
        }
        if let Some(existing) = profile.keys.iter().find(|k| k.api_key.trim() == api_key) {
            return Some(existing.id.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::HarnessId;

    fn sample_payload() -> ImportPayload {
        let mut extra_env = HashMap::new();
        extra_env.insert("FOO".into(), "bar".into());
        ImportPayload {
            source: Some("AIRelay.site".into()),
            profiles: vec![ImportProfileDraft {
                name: "RelayDock 官方".into(),
                harness: Some(HarnessId::ClaudeCode),
                base_url: "https://api.airelay.site".into(),
                default_model: Some("claude-sonnet-4-5".into()),
                extra_env,
                keys: vec![
                    ImportKeyDraft {
                        label: "主 Key".into(),
                        api_key: "sk-test-1234567890".into(),
                        note: Some("默认".into()),
                    },
                    ImportKeyDraft {
                        label: "备用 Key".into(),
                        api_key: "sk-test-0987654321".into(),
                        note: None,
                    },
                ],
            }],
        }
    }

    #[test]
    fn build_url_roundtrips_urlsafe_no_pad() {
        let payload = sample_payload();
        let url = build_import_url(&payload).unwrap();
        assert!(url.starts_with("relaydock://import?v=1&data="));
        let data = url.split("data=").nth(1).unwrap();
        assert!(!data.contains('+'));
        assert!(!data.contains('/'));
        assert!(!data.contains('='));

        let parsed = parse_import_input(&url).unwrap();
        assert_eq!(parsed, payload);
    }

    #[test]
    fn parse_supports_standard_and_padded_base64_and_percent_encoding() {
        let payload = sample_payload();
        let json = serde_json::to_vec(&payload).unwrap();

        let std_b64 = STANDARD.encode(&json);
        let url = format!("relaydock://import?v=1&data={}", percent_encode(&std_b64));
        assert_eq!(parse_import_input(&url).unwrap(), payload);

        let urlsafe_padded = URL_SAFE.encode(&json);
        let url = format!("relaydock://import?v=1&data={urlsafe_padded}");
        assert_eq!(parse_import_input(&url).unwrap(), payload);
    }

    fn percent_encode(input: &str) -> String {
        let mut out = String::new();
        for b in input.bytes() {
            match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(b as char);
                }
                _ => out.push_str(&format!("%{:02X}", b)),
            }
        }
        out
    }

    #[test]
    fn parse_accepts_data_that_is_percent_encoded_json() {
        let payload = sample_payload();
        let json = serde_json::to_string(&payload).unwrap();
        let url = format!("relaydock://import?v=1&data={}", percent_encode(&json));
        assert_eq!(parse_import_input(&url).unwrap(), payload);
    }

    #[test]
    fn parse_accepts_raw_json_payload_and_single_draft() {
        let payload = sample_payload();
        let json = serde_json::to_string(&payload).unwrap();
        assert_eq!(parse_import_input(&json).unwrap(), payload);

        let draft_json = serde_json::to_string(&payload.profiles[0]).unwrap();
        let parsed = parse_import_input(&draft_json).unwrap();
        assert_eq!(parsed.profiles.len(), 1);
        assert_eq!(parsed.profiles[0].name, payload.profiles[0].name);
        assert!(parsed.source.is_none());

        let drafts_json = serde_json::to_string(&payload.profiles).unwrap();
        let parsed = parse_import_input(&drafts_json).unwrap();
        assert_eq!(parsed.profiles.len(), 1);
    }

    #[test]
    fn parse_rejects_invalid_inputs() {
        assert!(parse_import_input("").is_err());
        assert!(parse_import_input("not a link").is_err());
        assert!(parse_import_input("relaydock://import?v=1").is_err());
        assert!(parse_import_input("relaydock://import?v=1&data=!!!").is_err());
        assert!(parse_import_input("relaydock://other?v=1&data=e30").is_err());

        let empty_profiles = r#"{"source":"x","profiles":[]}"#;
        assert!(parse_import_input(empty_profiles).is_err());

        let bad_name = r#"{"profiles":[{"name":" ","base_url":"https://a.com"}]}"#;
        assert!(parse_import_input(bad_name).is_err());

        let bad_url = r#"{"profiles":[{"name":"x","base_url":"ftp://a.com"}]}"#;
        assert!(parse_import_input(bad_url).is_err());

        let missing_scheme = r#"{"profiles":[{"name":"x","base_url":"api.a.com"}]}"#;
        assert!(parse_import_input(missing_scheme).is_err());
    }

    #[test]
    fn merge_keys_updates_profile_and_dedupes_keys() {
        let mut store = ProfilesStore::default();
        let payload = sample_payload();
        let r1 = apply_import_payload(&mut store, &payload, ImportMergeMode::MergeKeys);
        assert_eq!(r1.added_profiles, 1);
        assert_eq!(r1.updated_profiles, 0);
        assert_eq!(r1.added_keys, 2);
        assert!(r1.last_profile_id.is_some());
        assert!(r1.last_key_id.is_some());
        assert_eq!(store.profiles[0].keys.len(), 2);
        assert_eq!(store.profiles[0].source.as_deref(), Some("AIRelay.site"));

        // Merge the same payload plus one new key and updated fields.
        let mut payload2 = payload.clone();
        payload2.source = Some("AIRelay.site v2".into());
        payload2.profiles[0].base_url = "https://api2.airelay.site".into();
        payload2.profiles[0].default_model = Some("gpt-5".into());
        payload2.profiles[0].extra_env.insert("BAR".into(), "baz".into());
        payload2.profiles[0].keys.push(ImportKeyDraft {
            label: "第三个".into(),
            api_key: "sk-test-1111111111".into(),
            note: None,
        });

        let r2 = apply_import_payload(&mut store, &payload2, ImportMergeMode::MergeKeys);
        assert_eq!(r2.added_profiles, 0);
        assert_eq!(r2.updated_profiles, 1);
        assert_eq!(r2.added_keys, 1);
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(store.profiles[0].keys.len(), 3);
        assert_eq!(store.profiles[0].base_url, "https://api2.airelay.site");
        assert_eq!(store.profiles[0].default_model.as_deref(), Some("gpt-5"));
        assert_eq!(store.profiles[0].source.as_deref(), Some("AIRelay.site v2"));
        assert_eq!(
            store.profiles[0].extra_env.get("BAR").map(String::as_str),
            Some("baz")
        );
        let last_key = store.profiles[0]
            .keys
            .iter()
            .find(|k| k.id == r2.last_key_id.clone().unwrap())
            .unwrap();
        assert_eq!(last_key.api_key, "sk-test-1111111111");

        // Merging again adds nothing.
        let r3 = apply_import_payload(&mut store, &payload2, ImportMergeMode::MergeKeys);
        assert_eq!(r3.added_keys, 0);
        assert_eq!(store.profiles[0].keys.len(), 3);
    }

    #[test]
    fn merge_keys_respects_harness_difference() {
        let mut store = ProfilesStore::default();
        let mut p1 = sample_payload();
        apply_import_payload(&mut store, &p1, ImportMergeMode::MergeKeys);
        p1.profiles[0].harness = Some(HarnessId::CodexCli);
        let r = apply_import_payload(&mut store, &p1, ImportMergeMode::MergeKeys);
        assert_eq!(r.added_profiles, 1);
        assert_eq!(store.profiles.len(), 2);

        // None vs Some also distinct.
        let mut p2 = sample_payload();
        p2.profiles[0].harness = None;
        let r = apply_import_payload(&mut store, &p2, ImportMergeMode::MergeKeys);
        assert_eq!(r.added_profiles, 1);
        assert_eq!(store.profiles.len(), 3);
    }

    #[test]
    fn create_new_always_adds_with_unique_suffix() {
        let mut store = ProfilesStore::default();
        let payload = sample_payload();

        let r1 = apply_import_payload(&mut store, &payload, ImportMergeMode::CreateNew);
        let r2 = apply_import_payload(&mut store, &payload, ImportMergeMode::CreateNew);
        let r3 = apply_import_payload(&mut store, &payload, ImportMergeMode::CreateNew);

        assert_eq!(r1.added_profiles, 1);
        assert_eq!(r2.added_profiles, 1);
        assert_eq!(r3.added_profiles, 1);
        assert_eq!(r1.added_keys, 2);
        assert_eq!(r2.added_keys, 2);
        assert_eq!(store.profiles.len(), 3);
        assert_eq!(store.profiles[0].name, "RelayDock 官方");
        assert_eq!(store.profiles[1].name, "RelayDock 官方 (2)");
        assert_eq!(store.profiles[2].name, "RelayDock 官方 (3)");
        assert_ne!(store.profiles[0].id, store.profiles[1].id);
        // Keys get fresh UUIDs per profile.
        assert_ne!(store.profiles[0].keys[0].id, store.profiles[1].keys[0].id);
        assert_eq!(r3.last_profile_id.as_deref(), Some(store.profiles[2].id.as_str()));
        assert!(store.profiles[2]
            .keys
            .iter()
            .any(|k| Some(k.id.as_str()) == r3.last_key_id.as_deref()));
    }

    #[test]
    fn overwrite_replaces_existing_or_creates() {
        let mut store = ProfilesStore::default();
        let payload = sample_payload();
        let r1 = apply_import_payload(&mut store, &payload, ImportMergeMode::MergeKeys);
        let old_profile_id = store.profiles[0].id.clone();
        let old_key_id = store.profiles[0].keys[0].id.clone();

        let mut payload2 = payload.clone();
        payload2.profiles[0].base_url = "https://new.example.com".into();
        payload2.profiles[0].keys = vec![ImportKeyDraft {
            label: "新的".into(),
            api_key: "sk-new-key".into(),
            note: None,
        }];

        let r2 = apply_import_payload(&mut store, &payload2, ImportMergeMode::Overwrite);
        assert_eq!(r2.updated_profiles, 1);
        assert_eq!(r2.added_profiles, 0);
        assert_eq!(r2.added_keys, 1);
        assert_eq!(store.profiles.len(), 1);
        assert_eq!(store.profiles[0].id, old_profile_id);
        assert_eq!(store.profiles[0].base_url, "https://new.example.com");
        assert_eq!(store.profiles[0].keys.len(), 1);
        assert_ne!(store.profiles[0].keys[0].id, old_key_id);
        assert_eq!(r2.last_key_id.as_deref(), Some(store.profiles[0].keys[0].id.as_str()));
        assert_eq!(
            r2.last_profile_id.as_deref(),
            Some(store.profiles[0].id.as_str())
        );

        // Overwrite with a different name creates a new profile.
        let mut payload3 = payload.clone();
        payload3.profiles[0].name = "另一个".into();
        let r3 = apply_import_payload(&mut store, &payload3, ImportMergeMode::Overwrite);
        assert_eq!(r3.added_profiles, 1);
        assert_eq!(store.profiles.len(), 2);
        assert_ne!(r1.last_profile_id.unwrap(), r3.last_profile_id.unwrap());
    }

    #[test]
    fn generated_keys_have_uuid_and_rfc3339_timestamp() {
        let mut store = ProfilesStore::default();
        let payload = sample_payload();
        apply_import_payload(&mut store, &payload, ImportMergeMode::MergeKeys);
        for key in &store.profiles[0].keys {
            assert!(Uuid::parse_str(&key.id).is_ok());
            assert!(chrono::DateTime::parse_from_rfc3339(&key.created_at).is_ok());
        }
        assert!(Uuid::parse_str(&store.profiles[0].id).is_ok());
        assert_eq!(store.profiles[0].keys[0].label, "主 Key");
        assert_eq!(store.profiles[0].keys[0].note.as_deref(), Some("默认"));
    }

    #[test]
    fn merge_keys_with_no_new_keys_selects_existing_key() {
        let mut store = ProfilesStore::default();
        let payload = sample_payload();
        apply_import_payload(&mut store, &payload, ImportMergeMode::MergeKeys);
        let existing_key_id = store.profiles[0].keys[0].id.clone();
        let mut result = ImportApplyResult::default();
        append_new_keys(&mut store.profiles[0], &payload.profiles[0].keys, &mut result);
        assert_eq!(result.added_keys, 0);
        let r = apply_import_payload(&mut store, &payload, ImportMergeMode::MergeKeys);
        assert_eq!(r.added_keys, 0);
        assert_eq!(r.last_key_id.as_deref(), Some(existing_key_id.as_str()));
    }
}
