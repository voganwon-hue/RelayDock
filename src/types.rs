use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub const APP_NAME: &str = "RelayDock";
pub const APP_BUNDLE_ID: &str = "site.airelay.relaydock";
pub const URL_SCHEME: &str = "relaydock";
pub const DEFAULT_NPM_REGISTRY: &str = "https://registry.npmmirror.com";
pub const DEFAULT_NODE_MIRROR: &str = "https://npmmirror.com/mirrors/node";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarnessKind {
    Cli,
    Desktop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarnessId {
    ClaudeCode,
    CodexCli,
    Pi,
    ClaudeDesktop,
    CodexDesktop,
}

impl HarnessId {
    pub fn all() -> &'static [HarnessId] {
        &[
            HarnessId::ClaudeCode,
            HarnessId::CodexCli,
            HarnessId::Pi,
            HarnessId::ClaudeDesktop,
            HarnessId::CodexDesktop,
        ]
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            HarnessId::ClaudeCode => "claude_code",
            HarnessId::CodexCli => "codex_cli",
            HarnessId::Pi => "pi",
            HarnessId::ClaudeDesktop => "claude_desktop",
            HarnessId::CodexDesktop => "codex_desktop",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            HarnessId::ClaudeCode => "Claude Code",
            HarnessId::CodexCli => "Codex CLI",
            HarnessId::Pi => "Pi",
            HarnessId::ClaudeDesktop => "Claude Desktop",
            HarnessId::CodexDesktop => "Codex App",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            HarnessId::ClaudeCode => "Anthropic 官方终端 AI 编程助手（CLI）",
            HarnessId::CodexCli => "OpenAI 官方终端 AI 编程助手（CLI）",
            HarnessId::Pi => "Pi 终端 AI 编程助手（CLI）",
            HarnessId::ClaudeDesktop => "Anthropic 官方桌面端应用",
            HarnessId::CodexDesktop => "OpenAI 官方 Codex 桌面端应用",
        }
    }

    pub fn kind(&self) -> HarnessKind {
        match self {
            HarnessId::ClaudeCode | HarnessId::CodexCli | HarnessId::Pi => HarnessKind::Cli,
            HarnessId::ClaudeDesktop | HarnessId::CodexDesktop => HarnessKind::Desktop,
        }
    }

    pub fn supports_api_key_injection(&self) -> bool {
        match self {
            HarnessId::ClaudeCode | HarnessId::CodexCli | HarnessId::Pi | HarnessId::CodexDesktop => true,
            HarnessId::ClaudeDesktop => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum InstallStatus {
    Checking,
    AwaitingWizard,
    NotInstalled,
    Installed {
        version: Option<String>,
        path: PathBuf,
    },
    Installing {
        progress: f32,
        stage: String,
    },
    Error(String),
}

#[derive(Debug, Clone)]
pub struct HarnessInfo {
    pub id: HarnessId,
    pub name: String,
    pub description: String,
    pub kind: HarnessKind,
    pub status: InstallStatus,
    pub supports_api_config: bool,
}

impl HarnessInfo {
    pub fn initial(id: HarnessId) -> Self {
        Self {
            id,
            name: id.display_name().to_string(),
            description: id.description().to_string(),
            kind: id.kind(),
            status: InstallStatus::Checking,
            supports_api_config: id.supports_api_key_injection(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiKeyEntry {
    pub id: String,
    pub label: String,
    pub api_key: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

impl ApiKeyEntry {
    pub fn masked(&self) -> String {
        let chars: Vec<char> = self.api_key.chars().collect();
        if chars.len() <= 8 {
            return "****".to_string();
        }
        let prefix: String = chars.iter().take(6).collect();
        let suffix: String = chars.iter().rev().take(4).rev().collect();
        format!("{prefix}••••{suffix}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub harness: Option<HarnessId>,
    pub base_url: String,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub extra_env: HashMap<String, String>,
    #[serde(default)]
    pub keys: Vec<ApiKeyEntry>,
    #[serde(default)]
    pub selected_key_id: Option<String>,
}

impl ApiProfile {
    pub fn active_key(&self) -> Option<&ApiKeyEntry> {
        if let Some(ref key_id) = self.selected_key_id {
            if let Some(found) = self.keys.iter().find(|k| &k.id == key_id) {
                return Some(found);
            }
        }
        self.keys.first()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfilesStore {
    #[serde(default = "default_schema_version")]
    pub version: u32,
    #[serde(default)]
    pub profiles: Vec<ApiProfile>,
}

impl Default for ProfilesStore {
    fn default() -> Self {
        Self {
            version: default_schema_version(),
            profiles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TerminalApp {
    #[default]
    Auto,
    MacTerminal,
    ITerm2,
    Warp,
    Ghostty,
    WezTerm,
    WindowsTerminal,
    PowerShell7,
    WindowsPowerShell,
}

impl TerminalApp {
    pub fn display_name(&self) -> &'static str {
        match self {
            TerminalApp::Auto => "自动检测（推荐）",
            TerminalApp::MacTerminal => "macOS Terminal",
            TerminalApp::ITerm2 => "iTerm2",
            TerminalApp::Warp => "Warp",
            TerminalApp::Ghostty => "Ghostty",
            TerminalApp::WezTerm => "WezTerm",
            TerminalApp::WindowsTerminal => "Windows Terminal",
            TerminalApp::PowerShell7 => "PowerShell 7 (pwsh)",
            TerminalApp::WindowsPowerShell => "Windows PowerShell",
        }
    }

    pub fn platform_choices() -> &'static [TerminalApp] {
        #[cfg(target_os = "macos")]
        {
            &[
                TerminalApp::Auto,
                TerminalApp::MacTerminal,
                TerminalApp::ITerm2,
                TerminalApp::Warp,
                TerminalApp::Ghostty,
                TerminalApp::WezTerm,
            ]
        }
        #[cfg(target_os = "windows")]
        {
            &[
                TerminalApp::Auto,
                TerminalApp::WindowsTerminal,
                TerminalApp::PowerShell7,
                TerminalApp::WindowsPowerShell,
            ]
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            &[TerminalApp::Auto]
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HarnessBinding {
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub key_id: Option<String>,
    #[serde(default)]
    pub working_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_schema_version")]
    pub version: u32,
    #[serde(default)]
    pub preferred_terminal: TerminalApp,
    #[serde(default = "default_npm_registry")]
    pub npm_registry: String,
    #[serde(default = "default_node_mirror")]
    pub node_mirror: String,
    #[serde(default)]
    pub download_proxy: Option<String>,
    #[serde(default)]
    pub auto_update_check_disabled: bool,
    #[serde(default)]
    pub recent_dirs: Vec<PathBuf>,
    #[serde(default)]
    pub bindings: HashMap<HarnessId, HarnessBinding>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: default_schema_version(),
            preferred_terminal: TerminalApp::Auto,
            npm_registry: default_npm_registry(),
            node_mirror: default_node_mirror(),
            download_proxy: None,
            auto_update_check_disabled: false,
            recent_dirs: Vec::new(),
            bindings: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportKeyDraft {
    pub label: String,
    pub api_key: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportProfileDraft {
    pub name: String,
    #[serde(default)]
    pub harness: Option<HarnessId>,
    pub base_url: String,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub extra_env: HashMap<String, String>,
    #[serde(default)]
    pub keys: Vec<ImportKeyDraft>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPayload {
    #[serde(default)]
    pub source: Option<String>,
    pub profiles: Vec<ImportProfileDraft>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMergeMode {
    MergeKeys,
    CreateNew,
    Overwrite,
}

#[derive(Debug, Clone)]
pub struct LaunchRequest {
    pub harness: HarnessId,
    pub working_dir: PathBuf,
    pub profile: Option<ApiProfile>,
    pub key: Option<ApiKeyEntry>,
    pub terminal: TerminalApp,
    pub app_data_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub enum InstallProgressEvent {
    Stage { progress: f32, message: String },
    Log(String),
    WizardOpened,
    Finished { version: Option<String>, path: PathBuf },
    Failed(String),
}

fn default_schema_version() -> u32 {
    1
}

fn default_npm_registry() -> String {
    DEFAULT_NPM_REGISTRY.to_string()
}

fn default_node_mirror() -> String {
    DEFAULT_NODE_MIRROR.to_string()
}
