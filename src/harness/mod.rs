use crate::types::{ApiKeyEntry, ApiProfile, HarnessId, HarnessInfo, InstallStatus};
use anyhow::Result;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub mod claude_code;
pub mod claude_desktop;
pub mod codex_cli;
pub mod codex_desktop;
pub mod pi;

const VERSION_TIMEOUT: Duration = Duration::from_secs(3);

/// Detect the current installation status of a single harness.
pub fn detect_harness(id: HarnessId) -> InstallStatus {
    match id {
        HarnessId::ClaudeCode => claude_code::detect(),
        HarnessId::CodexCli => codex_cli::detect(),
        HarnessId::Pi => detect_cli("pi"),
        HarnessId::ClaudeDesktop => claude_desktop::detect(),
        HarnessId::CodexDesktop => codex_desktop::detect(),
    }
}

/// Detect every supported harness.
pub fn detect_all_harnesses() -> Vec<HarnessInfo> {
    HarnessId::all()
        .iter()
        .map(|&id| {
            let mut info = HarnessInfo::initial(id);
            info.status = detect_harness(id);
            info
        })
        .collect()
}

/// Build an isolated environment used when launching a harness.
///
/// The key principle is that configuration is injected exclusively through
/// environment variables: we never touch the user's global `~/.claude` or
/// `~/.codex` files.
pub fn build_launch_env(
    id: HarnessId,
    profile: Option<&ApiProfile>,
    key: Option<&ApiKeyEntry>,
    app_data_dir: &Path,
) -> HashMap<String, String> {
    match id {
        HarnessId::ClaudeCode => claude_code::launch_env(profile, key),
        HarnessId::CodexCli => codex_cli::launch_env(profile, key, app_data_dir),
        HarnessId::Pi => pi::launch_env(profile, key, app_data_dir).unwrap_or_default(),
        HarnessId::ClaudeDesktop => claude_desktop::launch_env(profile),
        HarnessId::CodexDesktop => codex_desktop::launch_env(profile, key, app_data_dir),
    }
}

// ---------------------------------------------------------------------------
// Shared helpers used by the harness implementations (and by the installer
// for locating `npm`/`node` on the machine).
// ---------------------------------------------------------------------------

/// Directories that commonly contain globally installed Node.js CLIs.
pub(crate) fn cli_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Some(path_var) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path_var));
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = home_dir() {
            dirs.push(home.join(".volta/bin"));
            dirs.push(home.join(".npm-global/bin"));
            dirs.extend(nvm_node_bin_dirs(&home.join(".nvm/versions/node")));
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".bun/bin"));
        }
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }

    // Portable Node.js runtimes installed by RelayDock itself.
    for root in app_data_roots() {
        dirs.extend(runtime_node_bin_dirs(&root.join("runtime").join("node")));
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = env_path("APPDATA") {
            dirs.push(appdata.join("npm"));
        }
        if let Some(local) = env_path("LOCALAPPDATA") {
            dirs.push(local.join("Volta").join("bin"));
        } else if let Some(home) = home_dir() {
            dirs.push(home.join("AppData/Roaming/npm"));
            dirs.push(home.join("AppData/Local/Volta/bin"));
        }
        if let Some(home) = home_dir() {
            dirs.push(home.join(".local/bin"));
        }
    }

    dedupe_paths(dirs)
}

#[cfg(target_os = "macos")]
fn nvm_node_bin_dirs(root: &Path) -> Vec<PathBuf> {
    let mut versions: Vec<PathBuf> = fs::read_dir(root)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path().join("bin"))
        .filter(|bin| bin.is_dir())
        .collect();
    // Prefer newer versions (lexicographic descending is a good approximation).
    versions.sort();
    versions.reverse();
    versions
}

fn app_data_roots() -> Vec<PathBuf> {
    if let Some(override_dir) = env::var_os("RELAYDOCK_APP_DATA_DIR") {
        if !override_dir.is_empty() {
            return vec![PathBuf::from(override_dir)];
        }
    }
    directories::BaseDirs::new()
        .map(|d| vec![d.data_local_dir().join(crate::types::APP_NAME)])
        .unwrap_or_default()
}

fn runtime_node_bin_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(root)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .map(|path| {
            #[cfg(target_os = "windows")]
            {
                path
            }
            #[cfg(not(target_os = "windows"))]
            {
                path.join("bin")
            }
        })
        .collect();
    dirs.sort();
    dirs
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(p) = env_path("USERPROFILE") {
            return Some(p);
        }
    }
    env_path("HOME").or_else(|| env_path("USERPROFILE"))
}

fn env_path(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn dedupe_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for path in paths {
        if path.as_os_str().is_empty() {
            continue;
        }
        if !out.iter().any(|existing| existing == &path) {
            out.push(path);
        }
    }
    out
}

/// Candidate executable names for a CLI on the current platform.
pub(crate) fn executable_names(base: &str) -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        vec![
            format!("{base}.cmd"),
            format!("{base}.exe"),
            format!("{base}.bat"),
            base.to_string(),
        ]
    }
    #[cfg(not(target_os = "windows"))]
    {
        vec![base.to_string()]
    }
}

/// Find an executable file inside an explicit list of directories.
pub(crate) fn find_executable_in_dirs(base: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let names = executable_names(base);
    for dir in dirs {
        for name in &names {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Locate a CLI executable on PATH and in the well-known global install dirs.
pub(crate) fn find_cli_executable(base: &str) -> Option<PathBuf> {
    let mut dirs = cli_search_dirs();
    if base == "pi" {
        if let Some(home) = home_dir() {
            dirs.push(home.join(".pi/agent/bin"));
        }
    }
    find_executable_in_dirs(base, &dirs)
}

/// Run `<bin> --version` with a short timeout and return the parsed version.
pub(crate) fn detect_cli(base: &str) -> InstallStatus {
    match find_cli_executable(base) {
        Some(path) => {
            let version = run_version_command(&path);
            InstallStatus::Installed { version, path }
        }
        None => InstallStatus::NotInstalled,
    }
}

fn version_command(executable: &Path) -> Command {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        let ext = executable
            .extension()
            .and_then(OsStr::to_str)
            .map(|s| s.to_ascii_lowercase());
        if matches!(ext.as_deref(), Some("cmd") | Some("bat")) {
            let mut cmd = Command::new("cmd");
            cmd.arg("/C").arg(executable);
            return cmd;
        }
    }
    Command::new(executable)
}

pub(crate) fn run_version_command(executable: &Path) -> Option<String> {
    let mut cmd = version_command(executable);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stdout_handle = thread::spawn(move || read_all(stdout));
    let stderr_handle = thread::spawn(move || read_all(stderr));

    let started = Instant::now();
    let succeeded = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) => {
                if started.elapsed() >= VERSION_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();
    if !succeeded && stdout.trim().is_empty() {
        // Some tools print their version to stderr or return non-zero on
        // unusual flags; still try to extract a version from stderr.
        return parse_version_output(&stderr);
    }
    parse_version_output(&stdout).or_else(|| parse_version_output(&stderr))
}

fn read_all<R: Read>(reader: Option<R>) -> String {
    let Some(mut reader) = reader else {
        return String::new();
    };
    let mut buf = String::new();
    let _ = reader.read_to_string(&mut buf);
    buf
}

pub(crate) fn parse_version_output(output: &str) -> Option<String> {
    let line = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let cleaned = line.chars().take(120).collect::<String>();
    Some(cleaned)
}

// ---------------------------------------------------------------------------
// macOS app bundles / Info.plist helpers
// ---------------------------------------------------------------------------

pub(crate) fn read_plist_string(plist_path: &Path, key: &str) -> Option<String> {
    let content = fs::read_to_string(plist_path).ok()?;
    parse_plist_string(&content, key)
}

/// Minimal parser for the `<key>...</key><string>...</string>` pattern in an
/// XML Info.plist. Good enough for our two desktop apps without adding a plist
/// dependency.
pub(crate) fn parse_plist_string(content: &str, key: &str) -> Option<String> {
    let key_tag = format!("<key>{key}</key>");
    let key_pos = content.find(&key_tag)?;
    let rest = &content[key_pos + key_tag.len()..];
    let string_start = rest.find("<string>")?;
    let after_start = &rest[string_start + "<string>".len()..];
    let string_end = after_start.find("</string>")?;
    let value = after_start[..string_end].trim();
    if value.is_empty() {
        None
    } else {
        Some(decode_xml_entities(value))
    }
}

pub(crate) fn decode_xml_entities(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Read the executable name from a `.app` bundle's Info.plist.
pub(crate) fn app_bundle_executable_name(app_path: &Path) -> Option<String> {
    read_plist_string(&app_path.join("Contents/Info.plist"), "CFBundleExecutable")
}

// ---------------------------------------------------------------------------
// Codex runtime config generation
// ---------------------------------------------------------------------------

/// Create an isolated `CODEX_HOME` under `app_data_dir` containing a temporary
/// `config.toml` for the selected profile. Returns the directory path.
pub(crate) fn prepare_codex_home(
    profile: &ApiProfile,
    app_data_dir: &Path,
    models: Option<&[String]>,
) -> Result<PathBuf> {
    let id = sanitize_profile_id(&profile.id);
    let home = app_data_dir.join("runtime").join("codex").join(id);
    fs::create_dir_all(&home)?;

    let mut config = String::new();
    config.push_str("model_provider = \"relaydock\"\n");
    let mut ids = Vec::new();
    if let Some(model) = profile
        .default_model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
    {
        if models.is_some() {
            ids.push(model);
        }
        config.push_str(&format!("model = \"{}\"\n", toml_escape(model)));
    }
    let mut seen = std::collections::HashSet::new();
    ids.extend(models.unwrap_or_default().iter().map(|id| id.trim()).filter(|id| !id.is_empty()));
    ids.retain(|id| seen.insert(*id));
    if !ids.is_empty() {
        // Codex expects ModelInfo records, while /models only supplies IDs.
        let entries: Vec<_> = ids.iter().enumerate().map(|(priority, id)| {
            serde_json::json!({
                "slug": id, "display_name": id, "description": id,
                "visibility": "list", "supported_in_api": true, "priority": priority,
                "shell_type": "shell_command", "supported_reasoning_levels": [],
                "supports_reasoning_summaries": false, "support_verbosity": false,
                "base_instructions": "You are a coding assistant.",
                "truncation_policy": {"mode": "tokens", "limit": 10000},
                "experimental_supported_tools": []
            })
        }).collect();
        let path = home.join("models.json");
        fs::write(&path, serde_json::to_vec(&serde_json::json!({"models": entries}))?)?;
        config.push_str(&format!(
            "model_catalog_json = \"{}\"\n",
            toml_escape(&path.to_string_lossy())
        ));
    }
    config.push('\n');
    config.push_str("[model_providers.relaydock]\n");
    config.push_str("name = \"RelayDock\"\n");
    if !profile.base_url.trim().is_empty() {
        config.push_str(&format!(
            "base_url = \"{}\"\n",
            toml_escape(profile.base_url.trim())
        ));
    }
    config.push_str("env_key = \"OPENAI_API_KEY\"\n");
    config.push_str("wire_api = \"responses\"\n");

    fs::write(home.join("config.toml"), config)?;
    Ok(home)
}

fn sanitize_profile_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else if cleaned == "." || cleaned == ".." {
        "default".to_string()
    } else {
        cleaned
    }
}

pub(crate) fn toml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Merge `profile.extra_env` into an environment map, applying managed values
/// afterwards so that RelayDock's core configuration cannot be silently broken
/// by stale extra env entries.
pub(crate) fn merge_profile_env(
    env: &mut HashMap<String, String>,
    profile: Option<&ApiProfile>,
) {
    if let Some(profile) = profile {
        for (key, value) in &profile.extra_env {
            if !key.trim().is_empty() {
                env.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Parse the JSON index published by Node mirrors and select the newest LTS
/// release that provides the requested file key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NodeRelease {
    pub version: String,
    pub files: Vec<String>,
}

pub(crate) fn select_latest_lts_node(index_json: &str, required_file_key: &str) -> Option<NodeRelease> {
    let parsed: serde_json::Value = serde_json::from_str(index_json).ok()?;
    let entries = parsed.as_array()?;
    let mut best: Option<(Vec<u32>, NodeRelease)> = None;
    for entry in entries {
        let version = entry.get("version")?.as_str()?.to_string();
        let is_lts = entry
            .get("lts")
            .map(|v| !matches!(v, serde_json::Value::Bool(false)) && !v.is_null())
            .unwrap_or(false);
        if !is_lts {
            continue;
        }
        let files: Vec<String> = entry
            .get("files")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|f| f.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if !files.iter().any(|f| f == required_file_key) {
            continue;
        }
        let semver = parse_semver(&version);
        let replace = match &best {
            None => true,
            Some((best_ver, _)) => semver > *best_ver,
        };
        if replace {
            best = Some((semver, NodeRelease { version, files }));
        }
    }
    best.map(|(_, release)| release)
}

fn parse_semver(version: &str) -> Vec<u32> {
    version
        .trim_start_matches('v')
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u32>()
                .unwrap_or(0)
        })
        .collect()
}

/// Return the Node mirror file key and archive naming information for the
/// current platform.
pub(crate) fn current_node_target() -> Option<NodeTarget> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return Some(NodeTarget {
            file_key: "osx-arm64-tar",
            platform: "darwin-arm64",
            archive_ext: "tar.gz",
        });
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        return Some(NodeTarget {
            file_key: "osx-x64-tar",
            platform: "darwin-x64",
            archive_ext: "tar.gz",
        });
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        return Some(NodeTarget {
            file_key: "win-x64-zip",
            platform: "win-x64",
            archive_ext: "zip",
        });
    }
    #[allow(unreachable_code)]
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NodeTarget {
    pub file_key: &'static str,
    pub platform: &'static str,
    pub archive_ext: &'static str,
}

/// Helper for `ensure_app_data_dir` style paths used by installer/launcher.
pub(crate) fn ensure_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{HarnessId, HarnessKind};

    fn profile_with_env() -> ApiProfile {
        let mut extra_env = HashMap::new();
        extra_env.insert("CUSTOM_FLAG".to_string(), "1".to_string());
        ApiProfile {
            id: "p1".to_string(),
            name: "Test".to_string(),
            source: None,
            harness: None,
            base_url: "https://api.example.com".to_string(),
            default_model: Some("demo-model".to_string()),
            extra_env,
            keys: Vec::new(),
            selected_key_id: None,
        }
    }

    fn key() -> ApiKeyEntry {
        ApiKeyEntry {
            id: "k1".to_string(),
            label: "Key".to_string(),
            api_key: "sk-test".to_string(),
            note: None,
            created_at: String::new(),
        }
    }

    #[test]
    fn harness_ids_and_kinds_are_stable() {
        assert_eq!(HarnessId::all().len(), 5);
        assert_eq!(HarnessId::ClaudeCode.kind(), HarnessKind::Cli);
        assert_eq!(HarnessId::ClaudeDesktop.kind(), HarnessKind::Desktop);
        assert!(!HarnessId::ClaudeDesktop.supports_api_key_injection());
    }

    #[test]
    fn detect_harness_and_detect_all_return_well_formed_statuses() {
        let all = detect_all_harnesses();
        assert_eq!(all.len(), HarnessId::all().len());
        for info in &all {
            assert!(!info.name.is_empty());
            assert!(matches!(
                info.status,
                InstallStatus::Installed { .. } | InstallStatus::NotInstalled
            ));
        }
        for id in HarnessId::all() {
            assert!(matches!(
                detect_harness(*id),
                InstallStatus::Installed { .. } | InstallStatus::NotInstalled
            ));
        }
    }

    #[test]
    fn claude_code_env_contains_expected_variables() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = profile_with_env();
        let key = key();
        let env = build_launch_env(
            HarnessId::ClaudeCode,
            Some(&profile),
            Some(&key),
            tmp.path(),
        );
        assert_eq!(
            env.get("ANTHROPIC_BASE_URL").map(String::as_str),
            Some("https://api.example.com")
        );
        assert_eq!(env.get("ANTHROPIC_AUTH_TOKEN").map(String::as_str), Some("sk-test"));
        assert_eq!(env.get("ANTHROPIC_API_KEY").map(String::as_str), Some("sk-test"));
        assert_eq!(env.get("ANTHROPIC_MODEL").map(String::as_str), Some("demo-model"));
        assert_eq!(env.get("CUSTOM_FLAG").map(String::as_str), Some("1"));
    }

    #[test]
    fn claude_code_env_skips_empty_profile_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let mut profile = profile_with_env();
        profile.base_url = "   ".to_string();
        profile.default_model = None;
        let env = build_launch_env(HarnessId::ClaudeCode, Some(&profile), None, tmp.path());
        assert!(!env.contains_key("ANTHROPIC_BASE_URL"));
        assert!(!env.contains_key("ANTHROPIC_AUTH_TOKEN"));
        assert!(!env.contains_key("ANTHROPIC_API_KEY"));
        assert!(!env.contains_key("ANTHROPIC_MODEL"));
        assert_eq!(env.get("CUSTOM_FLAG").map(String::as_str), Some("1"));
    }

    #[test]
    fn pi_uses_isolated_channel_settings_and_an_env_key() {
        let tmp = tempfile::tempdir().unwrap();
        let mut profile = profile_with_env();
        profile.id = "../p1".into();
        let env = pi::launch_env(Some(&profile), Some(&key()), tmp.path()).unwrap();
        assert_eq!(env["RELAYDOCK_PI_API_KEY"], "sk-test");
        assert_eq!(env["CUSTOM_FLAG"], "1");
        let dir = Path::new(&env["PI_CODING_AGENT_DIR"]);
        assert_eq!(dir.parent().unwrap(), tmp.path().join("runtime/pi"));
        let read = |file: &str| {
            let raw = fs::read_to_string(dir.join(file)).unwrap();
            assert!(!raw.contains("sk-test"));
            serde_json::from_str::<serde_json::Value>(&raw).unwrap()
        };
        let models = read("models.json");
        let provider = &models["providers"]["relaydock"];
        assert_eq!(provider["apiKey"], "$RELAYDOCK_PI_API_KEY");
        assert_eq!(provider["baseUrl"], profile.base_url);
        assert_eq!(provider["models"][0]["id"], "demo-model");
        let mut settings = read("settings.json");
        assert_eq!(settings["defaultProvider"], "relaydock");
        assert_eq!(settings["defaultModel"], "demo-model");
        settings["theme"] = serde_json::json!("light");
        fs::write(dir.join("settings.json"), settings.to_string()).unwrap();

        profile.default_model = None;
        pi::launch_env(Some(&profile), None, tmp.path()).unwrap();
        let settings = read("settings.json");
        assert_eq!(settings["theme"], "light");
        assert!(settings.get("defaultModel").is_none());
        assert_eq!(settings["defaultProvider"], "openai");
        assert_eq!(read("models.json")["providers"]["openai"]["baseUrl"], profile.base_url);
    }

    #[test]
    fn codex_cli_env_and_isolated_codex_home() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = profile_with_env();
        let key = key();
        let env = build_launch_env(
            HarnessId::CodexCli,
            Some(&profile),
            Some(&key),
            tmp.path(),
        );
        assert_eq!(env.get("OPENAI_API_KEY").map(String::as_str), Some("sk-test"));
        assert_eq!(
            env.get("OPENAI_BASE_URL").map(String::as_str),
            Some("https://api.example.com")
        );
        assert_eq!(env.get("CUSTOM_FLAG").map(String::as_str), Some("1"));

        let codex_home = env.get("CODEX_HOME").expect("CODEX_HOME should be set");
        let home_path = PathBuf::from(codex_home);
        assert!(home_path.starts_with(tmp.path().join("runtime/codex")));
        let config = fs::read_to_string(home_path.join("config.toml")).unwrap();
        assert!(config.contains("model_provider = \"relaydock\""));
        assert!(config.contains("base_url = \"https://api.example.com\""));
        assert!(config.contains("model = \"demo-model\""));
        assert!(!config.contains("model_catalog_json"));
    }

    #[test]
    fn codex_catalog_prioritizes_default_and_replaces_previous_list() {
        let tmp = tempfile::tempdir().unwrap();
        let mut profile = profile_with_env();
        let models = ["other", "demo-model", " other ", ""].map(String::from);
        let home = prepare_codex_home(&profile, tmp.path(), Some(&models)).unwrap();
        let catalog: serde_json::Value = serde_json::from_slice(
            &fs::read(home.join("models.json")).unwrap(),
        ).unwrap();
        let entries = catalog["models"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["slug"], "demo-model");
        assert_eq!(entries[1]["slug"], "other");
        assert_eq!(entries[1]["visibility"], "list");
        assert_eq!(entries[1]["supported_in_api"], true);

        prepare_codex_home(&profile, tmp.path(), Some(&[])).unwrap();
        let config = fs::read_to_string(home.join("config.toml")).unwrap();
        assert!(config.contains("model_catalog_json = "));
        let fallback: serde_json::Value = serde_json::from_slice(
            &fs::read(home.join("models.json")).unwrap(),
        ).unwrap();
        assert_eq!(fallback["models"].as_array().unwrap().len(), 1);
        assert_eq!(fallback["models"][0]["slug"], "demo-model");

        profile.default_model = None;
        prepare_codex_home(&profile, tmp.path(), Some(&[])).unwrap();
        let config = fs::read_to_string(home.join("config.toml")).unwrap();
        assert!(!config.contains("model_catalog_json"));
    }

    #[test]
    fn codex_desktop_uses_same_isolated_env() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = profile_with_env();
        let env = build_launch_env(
            HarnessId::CodexDesktop,
            Some(&profile),
            Some(&key()),
            tmp.path(),
        );
        assert!(env.contains_key("CODEX_HOME"));
        assert_eq!(env.get("OPENAI_API_KEY").map(String::as_str), Some("sk-test"));
    }

    #[test]
    fn claude_desktop_only_merges_extra_env() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = profile_with_env();
        let env = build_launch_env(
            HarnessId::ClaudeDesktop,
            Some(&profile),
            Some(&key()),
            tmp.path(),
        );
        assert_eq!(env.len(), 1);
        assert_eq!(env.get("CUSTOM_FLAG").map(String::as_str), Some("1"));
    }

    #[test]
    fn empty_env_when_no_profile_or_key() {
        let tmp = tempfile::tempdir().unwrap();
        for &id in HarnessId::all() {
            let env = build_launch_env(id, None, None, tmp.path());
            assert!(env.is_empty(), "expected empty env for {id:?}");
        }
    }

    #[test]
    fn profile_id_is_sanitized_for_codex_home() {
        let tmp = tempfile::tempdir().unwrap();
        let mut profile = profile_with_env();
        profile.id = "../evil/id".to_string();
        let home = prepare_codex_home(&profile, tmp.path(), None).unwrap();
        assert!(home.starts_with(tmp.path().join("runtime/codex")));
        assert_eq!(home.file_name().unwrap(), "___evil_id");
    }

    #[test]
    fn toml_escape_handles_special_characters() {
        assert_eq!(toml_escape("a\"b\\c\n"), "a\\\"b\\\\c\\n");
    }

    #[test]
    fn parse_plist_extracts_version() {
        let plist = r#"<?xml version="1.0"?>
<plist><dict>
<key>CFBundleShortVersionString</key>
<string>1.2.3</string>
<key>CFBundleExecutable</key>
<string>Claude</string>
</dict></plist>"#;
        assert_eq!(
            parse_plist_string(plist, "CFBundleShortVersionString").as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            parse_plist_string(plist, "CFBundleExecutable").as_deref(),
            Some("Claude")
        );
        assert_eq!(parse_plist_string(plist, "Missing"), None);
    }

    #[test]
    fn parse_version_output_uses_first_non_empty_line() {
        assert_eq!(
            parse_version_output("\n  2.1.0 (Claude Code)\nmore").as_deref(),
            Some("2.1.0 (Claude Code)")
        );
        assert_eq!(parse_version_output("   \n"), None);
    }

    #[test]
    fn find_executable_respects_names_and_executable_bit() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path();
        let fake = bin.join("mycli");
        fs::write(&fake, "#!/bin/sh\necho 1.0.0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(
            find_executable_in_dirs("mycli", &[bin.to_path_buf()]),
            Some(fake)
        );
        assert_eq!(
            find_executable_in_dirs("missing", &[bin.to_path_buf()]),
            None
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn run_version_command_reports_fake_cli_version() {
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join("fakecli");
        fs::write(&script, "#!/bin/sh\necho 9.8.7\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(run_version_command(&script).as_deref(), Some("9.8.7"));
    }

    #[test]
    fn select_latest_lts_node_picks_newest_matching_file() {
        let index = r#"[
            {"version":"v20.10.0","lts":"Iron","files":["osx-arm64-tar"]},
            {"version":"v22.11.0","lts":"Jod","files":["osx-arm64-tar","win-x64-zip"]},
            {"version":"v23.0.0","lts":false,"files":["osx-arm64-tar"]},
            {"version":"v21.0.0","lts":"Foo","files":["linux-x64"]}
        ]"#;
        let release = select_latest_lts_node(index, "osx-arm64-tar").unwrap();
        assert_eq!(release.version, "v22.11.0");
        assert!(select_latest_lts_node(index, "no-such-file").is_none());
    }
}
