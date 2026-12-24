use gpui::{AppContext as _, Focusable as _};
use relaydock::types::*;
use relaydock::update::install::{self, PreparedUpdate};
use relaydock::{
    config::{
        ConfigStore, apply_import_payload, ImportApplyResult, parse_import_input,
    },
    harness, installer, launcher, platform,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

const DEFAULT_BASE_URL: &str = "https://airelay.site/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Harness(HarnessId),
    Keys,
    Settings,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub is_error: bool,
    shown_at: Instant,
}

impl Toast {
    fn expired(&self, now: Instant) -> bool {
        !self.is_error && now.duration_since(self.shown_at) >= Duration::from_secs(3)
    }
}

pub struct ImportModalState {
    pub payload: ImportPayload,
    pub merge_mode: ImportMergeMode,
    pub error: Option<String>,
}

pub struct EditModalState {
    pub profile_id: Option<String>,
    pub harness: Option<HarnessId>,
    pub name_input: gpui::Entity<crate::ui::text_input::TextInput>,
    pub url_input: gpui::Entity<crate::ui::text_input::TextInput>,
    pub model_input: gpui::Entity<crate::ui::text_input::TextInput>,
    pub key_input: gpui::Entity<crate::ui::text_input::TextInput>,
    pub fetched_models: Vec<String>,
    pub fetching_models: bool,
    pub model_dropdown_open: bool,
    pub error: Option<String>,
}

pub enum UpdateDownload {
    Idle,
    Downloading(Receiver<anyhow::Result<PreparedUpdate>>),
    Ready(PreparedUpdate),
}

pub struct MainWindow {
    pub(crate) config: ConfigStore,
    pub(crate) profiles: ProfilesStore,
    pub(crate) settings: AppSettings,
    pub(crate) update_download: UpdateDownload,
    pub(crate) updates: relaydock::update::UpdateCache,
    pub(crate) update_rx: Option<Receiver<Option<String>>>,
    pub(crate) proxy_input: gpui::Entity<crate::ui::text_input::TextInput>,
    pub(crate) harnesses: Vec<HarnessInfo>,
    pub(crate) available_terminals: Vec<TerminalApp>,
    pub(crate) page: Page,
    pub(crate) selected_profile_id: Option<String>,
    pub(crate) reveal_keys: bool,
    pub(crate) logs: HashMap<HarnessId, Vec<String>>,
    pub(crate) launching_desktop: Option<HarnessId>,
    pub(crate) install_rx: Option<(HarnessId, Receiver<InstallProgressEvent>)>,
    pub(crate) detect_rx: Option<Receiver<Vec<HarnessInfo>>>,
    pub(crate) models_rx: Option<Receiver<Result<Vec<String>, String>>>,
    pub(crate) ipc_rx: Option<Receiver<String>>,
    pub(crate) import_modal: Option<ImportModalState>,
    pub(crate) edit_modal: Option<EditModalState>,
    pub(crate) focus_handle: gpui::FocusHandle,
    pub(crate) toast: Option<Toast>,
    pub(crate) url_scheme_registered: bool,
    pub(crate) _instance_guard: Option<platform::SingleInstanceGuard>,
}

pub fn home_dir() -> PathBuf {
    directories::BaseDirs::new()
        .map(|d| d.home_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

impl MainWindow {
    pub fn new(
        cx: &mut gpui::Context<Self>,
        config: ConfigStore,
        profiles: ProfilesStore,
        settings: AppSettings,
        guard: Option<platform::SingleInstanceGuard>,
        ipc_rx: Option<Receiver<String>>,
        initial_deeplink: Option<String>,
    ) -> Self {
        let mut harnesses: Vec<HarnessInfo> = HarnessId::all()
            .iter()
            .map(|&id| HarnessInfo::initial(id))
            .collect();
        for h in &mut harnesses {
            h.status = InstallStatus::Checking;
        }

        let selected_profile_id = settings
            .bindings
            .values()
            .find_map(|b| b.profile_id.clone())
            .or_else(|| profiles.profiles.first().map(|p| p.id.clone()));

        let mut this = Self {
            updates: relaydock::update::UpdateCache::load(&config),
            update_rx: None,
            update_download: UpdateDownload::Idle,
            config,
            profiles,
            proxy_input: cx.new(|cx| {
                crate::ui::text_input::TextInput::new(
                    cx,
                    settings.download_proxy.clone().unwrap_or_default(),
                    "留空则直连",
                )
            }),
            settings,
            harnesses,
            available_terminals: launcher::detect_available_terminals(),
            page: Page::Harness(HarnessId::ClaudeCode),
            selected_profile_id,
            reveal_keys: false,
            logs: HashMap::new(),
            launching_desktop: None,
            install_rx: None,
            detect_rx: None,
            models_rx: None,
            ipc_rx,
            import_modal: None,
            edit_modal: None,
            focus_handle: cx.focus_handle(),
            toast: None,
            url_scheme_registered: false,
            _instance_guard: guard,
        };

        if let Some(url) = initial_deeplink {
            this.open_import_from_raw(&url);
        }

        // Start asynchronous harness detection on a background thread.
        let (dtx, drx) = mpsc::channel();
        this.detect_rx = Some(drx);
        std::thread::spawn(move || {
            let found = harness::detect_all_harnesses();
            let _ = dtx.send(found);
        });

        // Poll IPC messages, detection results and installer progress.
        cx.spawn(async move |weak, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(120))
                .await;
            let alive = weak
                .update(cx, |this, cx| {
                    if this.poll_background() {
                        cx.notify();
                    }
                })
                .is_ok();
            if !alive {
                break;
            }
        })
        .detach();

        this
    }

    pub fn set_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            message: message.into(),
            is_error,
            shown_at: Instant::now(),
        });
    }

    pub fn harness(&self, id: HarnessId) -> &HarnessInfo {
        self.harnesses
            .iter()
            .find(|h| h.id == id)
            .expect("harness info present")
    }

    pub fn harness_mut(&mut self, id: HarnessId) -> &mut HarnessInfo {
        self.harnesses
            .iter_mut()
            .find(|h| h.id == id)
            .expect("harness info present")
    }

    pub fn set_harness_status(&mut self, id: HarnessId, status: InstallStatus) {
        self.harness_mut(id).status = status;
    }

    pub fn set_auto_update_check(&mut self, enabled: bool) {
        let previous = std::mem::replace(&mut self.settings.auto_update_check_disabled, !enabled);
        if let Err(err) = self.config.save_settings(&self.settings) {
            self.settings.auto_update_check_disabled = previous;
            self.set_toast(format!("保存设置失败：{err}"), true);
        }
    }

    pub fn download_update(&mut self) {
        let Some(version) = self.updates.available().map(String::from) else {
            return;
        };
        if self.update_rx.is_some() || !matches!(self.update_download, UpdateDownload::Idle) {
            return;
        }
        let proxy = self.settings.download_proxy.clone();
        let (tx, rx) = mpsc::channel();
        self.update_download = UpdateDownload::Downloading(rx);
        std::thread::spawn(move || {
            let _ = tx.send(install::prepare(&version, proxy.as_deref()));
        });
    }

    pub fn install_update(&mut self, cx: &mut gpui::Context<Self>) {
        if self.install_rx.is_some() || self.launching_desktop.is_some() {
            return self.set_toast("请等待当前安装或启动任务完成", true);
        }
        match std::mem::replace(&mut self.update_download, UpdateDownload::Idle) {
            UpdateDownload::Ready(update) => match update.install() {
                Ok(()) => cx.quit(),
                Err(err) => self.set_toast(format!("更新失败：{err}"), true),
            },
            other => self.update_download = other,
        }
    }

    pub fn check_updates(&mut self) {
        if self.update_rx.is_some() || !matches!(self.update_download, UpdateDownload::Idle) {
            return;
        }
        let proxy = self.settings.download_proxy.clone();
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(relaydock::update::check(proxy.as_deref()).ok());
        });
    }

    fn poll_updates(&mut self) -> bool {
        match &self.update_download {
            UpdateDownload::Ready(_) => return false,
            UpdateDownload::Downloading(rx) => {
                let result = match rx.try_recv() {
                    Ok(result) => result,
                    Err(mpsc::TryRecvError::Empty) => return false,
                    Err(mpsc::TryRecvError::Disconnected) => Err(anyhow::anyhow!("下载中断")),
                };
                self.update_download = match result {
                    Ok(update) => UpdateDownload::Ready(update),
                    Err(err) => {
                        self.set_toast(format!("更新失败：{err}"), true);
                        UpdateDownload::Idle
                    }
                };
                return true;
            }
            UpdateDownload::Idle => {}
        }
        let now = chrono::Utc::now().timestamp();
        if let Some(rx) = &self.update_rx {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => None,
            };
            self.update_rx = None;
            if let Err(err) = self.updates.record(&self.config, now, result) {
                eprintln!("[RelayDock] 保存更新检查结果失败：{err}");
            }
            return true;
        }
        if !self.settings.auto_update_check_disabled && self.updates.due(now) {
            self.check_updates();
            return true;
        }
        false
    }

    pub fn poll_background(&mut self) -> bool {
        let mut changed = self.poll_updates();
        if self.toast.as_ref().is_some_and(|toast| toast.expired(Instant::now())) {
            self.toast = None;
            changed = true;
        }

        if let Some(rx) = &self.detect_rx {
            match rx.try_recv() {
                Ok(list) => {
                    for found in list {
                        if let Some(existing) = self.harnesses.iter_mut().find(|h| h.id == found.id) {
                            if !matches!(existing.status, InstallStatus::Installing { .. }) {
                                existing.status = found.status;
                            }
                        }
                    }
                    self.detect_rx = None;
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.detect_rx = None;
                    changed = true;
                }
            }
        }

        if let Some(rx) = &self.ipc_rx {
            let mut received = Vec::new();
            loop {
                match rx.try_recv() {
                    Ok(url) => received.push(url),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => break,
                }
            }
            for url in received {
                self.open_import_from_raw(&url);
                changed = true;
            }
        }

        if let Some((id, rx)) = self.install_rx.take() {
            let mut keep = true;
            loop {
                match rx.try_recv() {
                    Ok(event) => {
                        changed = true;
                        match event {
                            InstallProgressEvent::Stage { progress, message } => {
                                self.set_harness_status(
                                    id,
                                    InstallStatus::Installing {
                                        progress,
                                        stage: message.clone(),
                                    },
                                );
                                self.push_log(id, format!("[{}%] {}", (progress * 100.0).round(), message));
                            }
                            InstallProgressEvent::Log(line) => {
                                self.push_log(id, line);
                            }
                            InstallProgressEvent::Finished { version, path } => {
                                self.set_harness_status(
                                    id,
                                    InstallStatus::Installed {
                                        version: version.clone(),
                                        path: path.clone(),
                                    },
                                );
                                self.push_log(id, format!("安装完成：{}", path.display()));
                                self.set_toast(
                                    format!("{} 安装完成（{}）", id.display_name(), path.display()),
                                    false,
                                );
                                keep = false;
                            }
                            InstallProgressEvent::WizardOpened => {
                                self.set_harness_status(id, InstallStatus::AwaitingWizard);
                                self.push_log(id, "已打开系统安装向导".to_string());
                                self.set_toast(
                                    format!("{} 安装向导已打开，完成后请点击「重新检测」", id.display_name()),
                                    false,
                                );
                                keep = false;
                            }
                            InstallProgressEvent::Failed(err) => {
                                self.set_harness_status(id, InstallStatus::Error(err.clone()));
                                self.push_log(id, format!("安装失败：{err}"));
                                self.set_toast(format!("{} 安装失败：{err}", id.display_name()), true);
                                keep = false;
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        keep = false;
                        break;
                    }
                }
            }
            if keep {
                self.install_rx = Some((id, rx));
            }
        }

        if let Some(rx) = self.models_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    changed = true;
                    if let Some(modal) = &mut self.edit_modal {
                        modal.fetching_models = false;
                        match result {
                            Ok(models) => {
                                if models.is_empty() {
                                    modal.error = Some("接口返回成功，但模型列表为空".to_string());
                                    modal.model_dropdown_open = false;
                                } else {
                                    modal.fetched_models = models;
                                    modal.error = None;
                                }
                            }
                            Err(err) => {
                                modal.error = Some(format!("获取模型列表失败：{err}"));
                                modal.model_dropdown_open = false;
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.models_rx = Some(rx);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    if let Some(modal) = &mut self.edit_modal {
                        modal.fetching_models = false;
                        modal.model_dropdown_open = false;
                    }
                    changed = true;
                }
            }
        }

        changed
    }

    fn push_log(&mut self, id: HarnessId, line: String) {
        let entry = self.logs.entry(id).or_default();
        entry.push(line);
        if entry.len() > 400 {
            let overflow = entry.len() - 400;
            entry.drain(0..overflow);
        }
    }

    pub fn start_install(&mut self, id: HarnessId) {
        if matches!(self.harness(id).status, InstallStatus::Installing { .. }) {
            self.set_toast(format!("{} 正在安装中，请稍候…", id.display_name()), false);
            return;
        }
        self.logs.insert(id, vec![format!("准备安装 {}…", id.display_name())]);
        self.set_harness_status(
            id,
            InstallStatus::Installing {
                progress: 0.0,
                stage: "准备中".to_string(),
            },
        );
        let settings = self.settings.clone();
        let (tx, rx) = mpsc::channel();
        self.install_rx = Some((id, rx));
        std::thread::spawn(move || {
            installer::install_harness(id, &settings, tx);
        });
        self.set_toast(format!("已开始安装 {}（国内镜像优化）", id.display_name()), false);
    }

    pub fn redetect_harness(&mut self, id: HarnessId) {
        self.set_harness_status(id, InstallStatus::Checking);
        let status = harness::detect_harness(id);
        match &status {
            InstallStatus::Installed { .. } => {
                self.set_toast(format!("{} 已安装", id.display_name()), false);
            }
            InstallStatus::NotInstalled => {
                self.set_toast(format!("未检测到 {}", id.display_name()), false);
            }
            _ => {}
        }
        self.set_harness_status(id, status);
    }

    pub fn open_import_from_raw(&mut self, raw: &str) {
        let raw = raw.trim();
        if raw.is_empty() {
            self.set_toast("剪贴板内容为空，无法导入", true);
            return;
        }
        match parse_import_input(raw) {
            Ok(payload) => {
                self.open_import_modal(payload);
            }
            Err(err) => {
                self.set_toast(format!("无法解析导入内容：{err}"), true);
            }
        }
    }

    pub fn open_import_modal(&mut self, payload: ImportPayload) {
        self.import_modal = Some(ImportModalState {
            payload,
            merge_mode: ImportMergeMode::MergeKeys,
            error: None,
        });
    }

    pub fn close_import_modal(&mut self) {
        self.import_modal = None;
    }

    pub fn set_merge_mode(&mut self, mode: ImportMergeMode) {
        if let Some(modal) = &mut self.import_modal {
            modal.merge_mode = mode;
        }
    }

    pub fn confirm_import(&mut self) {
        let Some(modal) = self.import_modal.take() else {
            return;
        };
        let result: ImportApplyResult =
            apply_import_payload(&mut self.profiles, &modal.payload, modal.merge_mode);

        if let Err(err) = self.config.save_profiles(&self.profiles) {
            self.import_modal = Some(modal);
            self.set_toast(format!("保存配置失败：{err}"), true);
            return;
        }

        let mut target_harness: Option<HarnessId> = None;
        if let Some(pid) = &result.last_profile_id {
            let maybe_harness = self
                .profiles
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .and_then(|p| p.harness);
            let harness_to_bind = maybe_harness.or_else(|| {
                if modal.payload.profiles.len() <= 1 {
                    Some(match self.page {
                        Page::Harness(h) => h,
                        _ => self.current_selected_harness(),
                    })
                } else {
                    None
                }
            });
            if let Some(h) = harness_to_bind {
                let binding = self.settings.bindings.entry(h).or_default();
                binding.profile_id = Some(pid.clone());
                if let Some(kid) = &result.last_key_id {
                    binding.key_id = Some(kid.clone());
                }
                target_harness = Some(h);
            }
            self.selected_profile_id = Some(pid.clone());
        }

        if let Err(err) = self.config.save_settings(&self.settings) {
            self.set_toast(format!("保存设置失败：{err}"), true);
        }

        if let Some(h) = target_harness {
            self.page = Page::Harness(h);
        }

        self.set_toast(
            format!(
                "导入成功（来源：{}）：新增 {} 个配置，更新 {} 个配置，新增 {} 个 Key",
                modal
                    .payload
                    .source
                    .clone()
                    .unwrap_or_else(|| "未知来源".to_string()),
                result.added_profiles,
                result.updated_profiles,
                result.added_keys
            ),
            false,
        );
    }

    fn current_selected_harness(&self) -> HarnessId {
        match self.page {
            Page::Harness(h) => h,
            _ => HarnessId::ClaudeCode,
        }
    }

    pub fn select_profile(&mut self, id: String) {
        self.selected_profile_id = Some(id);
    }

    pub fn current_keys_profile(&self) -> Option<&ApiProfile> {
        if let Some(id) = &self.selected_profile_id {
            if let Some(p) = self.profiles.profiles.iter().find(|p| &p.id == id) {
                return Some(p);
            }
        }
        self.profiles.profiles.first()
    }

    pub fn delete_current_profile(&mut self) {
        let Some(profile) = self.current_keys_profile() else {
            self.set_toast("没有可删除的配置", true);
            return;
        };
        let id = profile.id.clone();
        let name = profile.name.clone();
        self.profiles.profiles.retain(|p| p.id != id);
        for binding in self.settings.bindings.values_mut() {
            if binding.profile_id.as_deref() == Some(id.as_str()) {
                binding.profile_id = None;
                binding.key_id = None;
            }
        }
        self.selected_profile_id = self.profiles.profiles.first().map(|p| p.id.clone());
        if let Err(err) = self.config.save_profiles(&self.profiles) {
            self.set_toast(format!("保存配置失败：{err}"), true);
            return;
        }
        let _ = self.config.save_settings(&self.settings);
        self.set_toast(format!("已删除配置：{name}"), false);
    }

    pub fn open_add_modal(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let name_input = cx.new(|cx| {
            crate::ui::text_input::TextInput::new(cx, "", "例如：AIRelay - Claude 专线")
        });
        let url_input = cx.new(|cx| {
            crate::ui::text_input::TextInput::new(cx, DEFAULT_BASE_URL, DEFAULT_BASE_URL)
        });
        let model_input = cx.new(|cx| {
            Self::model_input(cx, String::new())
        });
        let key_input = cx.new(|cx| {
            crate::ui::text_input::TextInput::new(cx, "", "sk-...")
        });
        let handle = name_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);

        self.edit_modal = Some(EditModalState {
            profile_id: None,
            harness: None,
            name_input,
            url_input,
            model_input,
            key_input,
            fetched_models: Vec::new(),
            fetching_models: false,
            model_dropdown_open: false,
            error: None,
        });
    }

    pub fn set_edit_harness(&mut self, harness: Option<HarnessId>) {
        if let Some(modal) = &mut self.edit_modal {
            modal.harness = harness;
        }
    }

    pub fn open_edit_modal(
        &mut self,
        profile_id: &str,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(profile) = self
            .profiles
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
        else {
            return;
        };
        let api_key = profile
            .active_key()
            .map(|k| k.api_key.clone())
            .unwrap_or_default();

        let name_input = cx.new(|cx| {
            crate::ui::text_input::TextInput::new(cx, profile.name.clone(), "例如：AIRelay - Claude 专线")
        });
        let url_input = cx.new(|cx| {
            crate::ui::text_input::TextInput::new(cx, profile.base_url.clone(), DEFAULT_BASE_URL)
        });
        let model_input = cx.new(|cx| {
            Self::model_input(cx, profile.default_model.clone().unwrap_or_default())
        });
        let key_input = cx.new(|cx| {
            crate::ui::text_input::TextInput::new(cx, api_key, "sk-...")
        });
        let handle = name_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);

        self.edit_modal = Some(EditModalState {
            profile_id: Some(profile.id),
            harness: profile.harness,
            name_input,
            url_input,
            model_input,
            key_input,
            fetched_models: Vec::new(),
            fetching_models: false,
            model_dropdown_open: false,
            error: None,
        });
    }

    pub fn fetch_edit_models(&mut self, cx: &gpui::App) {
        let Some(modal) = &mut self.edit_modal else {
            return;
        };
        if modal.fetching_models {
            return;
        }
        let base_url = modal.url_input.read(cx).text().trim().to_string();
        let api_key = modal.key_input.read(cx).text().trim().to_string();
        if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
            modal.error = Some("请先填写合法的接口地址（http:// 或 https://）".to_string());
            return;
        }
        if api_key.is_empty() {
            modal.error = Some(MISSING_MODEL_KEY.to_string());
            return;
        }
        modal.fetching_models = true;
        modal.model_dropdown_open = true;
        modal.error = None;
        let proxy = self.settings.download_proxy.clone();
        let (tx, rx) = mpsc::channel();
        self.models_rx = Some(rx);
        std::thread::spawn(move || {
            let res = fetch_models_from_endpoint(&base_url, &api_key, proxy.as_deref());
            let _ = tx.send(res);
        });
    }

    pub fn set_model_dropdown_open(&mut self, open: bool, cx: &gpui::App) {
        let Some(modal) = &mut self.edit_modal else {
            return;
        };
        if open && modal.fetched_models.is_empty() && !modal.fetching_models {
            self.fetch_edit_models(cx);
        } else {
            modal.model_dropdown_open = open;
        }
    }

    pub fn pick_edit_model(
        &mut self,
        model: String,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if let Some(modal) = &mut self.edit_modal {
            let input = modal.model_input.clone();
            modal.model_dropdown_open = false;
            modal.error = None;
            input.update(cx, |inp, cx| {
                inp.set_text(model, window, cx);
            });
        }
    }

    pub fn close_edit_modal(&mut self) {
        self.edit_modal = None;
        self.models_rx = None;
    }

    pub fn handle_edit_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(modal) = &self.edit_modal else {
            return;
        };
        match event.keystroke.key.as_str() {
            "escape" => {
                self.edit_modal = None;
                cx.notify();
            }
            "enter" => {
                self.save_edit_modal(cx);
                cx.notify();
            }
            "tab" => {
                let name_h = modal.name_input.read(cx).focus_handle(cx);
                let url_h = modal.url_input.read(cx).focus_handle(cx);
                let model_h = modal.model_input.read(cx).focus_handle(cx);
                let key_h = modal.key_input.read(cx).focus_handle(cx);
                if name_h.is_focused(window) {
                    window.focus(&url_h, cx);
                } else if url_h.is_focused(window) {
                    window.focus(&model_h, cx);
                } else if model_h.is_focused(window) {
                    window.focus(&key_h, cx);
                } else {
                    window.focus(&name_h, cx);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    pub fn save_edit_modal(&mut self, cx: &gpui::App) {
        let Some(modal) = self.edit_modal.as_ref() else {
            return;
        };
        let profile_id = modal.profile_id.clone();
        let harness = modal.harness;
        let name = modal.name_input.read(cx).text().trim().to_string();
        let base_url = modal.url_input.read(cx).text().trim().to_string();
        let default_model = {
            let m = modal.model_input.read(cx).text().trim().to_string();
            if m.is_empty() { None } else { Some(m) }
        };
        let api_key = modal.key_input.read(cx).text().trim().to_string();

        if name.is_empty() {
            if let Some(m) = &mut self.edit_modal {
                m.error = Some("名称不能为空".to_string());
            }
            return;
        }
        if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
            if let Some(m) = &mut self.edit_modal {
                m.error = Some("接口地址必须以 http:// 或 https:// 开头".to_string());
            }
            return;
        }

        let is_create = profile_id.is_none();
        if let Some(pid) = profile_id {
            let mut new_key_id: Option<String> = None;
            if let Some(profile) = self
                .profiles
                .profiles
                .iter_mut()
                .find(|p| p.id == pid)
            {
                profile.name = name.clone();
                profile.harness = harness;
                profile.base_url = base_url;
                profile.default_model = default_model;
                if api_key.is_empty() {
                    profile.keys.clear();
                    profile.selected_key_id = None;
                } else if let Some(mut existing) = profile.active_key().cloned() {
                    existing.api_key = api_key;
                    new_key_id = Some(existing.id.clone());
                    profile.selected_key_id = Some(existing.id.clone());
                    profile.keys = vec![existing];
                } else {
                    let kid = uuid::Uuid::new_v4().to_string();
                    let entry = ApiKeyEntry {
                        id: kid.clone(),
                        label: "API Key".to_string(),
                        api_key,
                        note: None,
                        created_at: chrono::Utc::now().to_rfc3339(),
                    };
                    new_key_id = Some(kid.clone());
                    profile.selected_key_id = Some(kid);
                    profile.keys = vec![entry];
                }
            }

            for binding in self.settings.bindings.values_mut() {
                if binding.profile_id.as_deref() == Some(pid.as_str()) {
                    binding.key_id = new_key_id.clone();
                }
            }
        } else {
            let pid = uuid::Uuid::new_v4().to_string();
            let (keys, selected_key_id) = if api_key.is_empty() {
                (Vec::new(), None)
            } else {
                let kid = uuid::Uuid::new_v4().to_string();
                let entry = ApiKeyEntry {
                    id: kid.clone(),
                    label: "API Key".to_string(),
                    api_key,
                    note: None,
                    created_at: chrono::Utc::now().to_rfc3339(),
                };
                (vec![entry], Some(kid))
            };
            self.profiles.profiles.push(ApiProfile {
                id: pid.clone(),
                name: name.clone(),
                source: Some("本地配置".to_string()),
                harness,
                base_url,
                default_model,
                extra_env: HashMap::new(),
                keys,
                selected_key_id,
            });
            self.selected_profile_id = Some(pid);
        }

        if let Err(err) = self.config.save_profiles(&self.profiles) {
            if let Some(m) = &mut self.edit_modal {
                m.error = Some(format!("保存失败：{err}"));
            }
            return;
        }
        let _ = self.config.save_settings(&self.settings);
        self.edit_modal = None;
        self.models_rx = None;
        if is_create {
            self.set_toast(format!("已添加配置「{name}」"), false);
        } else {
            self.set_toast(format!("已保存「{name}」"), false);
        }
    }

    pub fn clone_profile(&mut self, profile_id: &str) {
        let Some(idx) = self
            .profiles
            .profiles
            .iter()
            .position(|p| p.id == profile_id)
        else {
            return;
        };
        let mut cloned = self.profiles.profiles[idx].clone();
        cloned.id = uuid::Uuid::new_v4().to_string();
        cloned.name = format!("{} (副本)", cloned.name);
        if let Some(mut first_key) = cloned.active_key().cloned() {
            first_key.id = uuid::Uuid::new_v4().to_string();
            first_key.created_at = chrono::Utc::now().to_rfc3339();
            cloned.selected_key_id = Some(first_key.id.clone());
            cloned.keys = vec![first_key];
        } else {
            cloned.keys.clear();
            cloned.selected_key_id = None;
        }
        let cloned_id = cloned.id.clone();
        let cloned_name = cloned.name.clone();
        self.profiles.profiles.insert(idx + 1, cloned);
        self.selected_profile_id = Some(cloned_id);
        if let Err(err) = self.config.save_profiles(&self.profiles) {
            self.set_toast(format!("保存配置失败：{err}"), true);
            return;
        }
        self.set_toast(format!("已克隆配置：{cloned_name}"), false);
    }

    pub fn delete_profile_by_id(&mut self, profile_id: &str) {
        let Some(name) = self
            .profiles
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .map(|p| p.name.clone())
        else {
            return;
        };
        self.profiles.profiles.retain(|p| p.id != profile_id);
        for binding in self.settings.bindings.values_mut() {
            if binding.profile_id.as_deref() == Some(profile_id) {
                binding.profile_id = None;
                binding.key_id = None;
            }
        }
        self.selected_profile_id = self.profiles.profiles.first().map(|p| p.id.clone());
        if let Err(err) = self.config.save_profiles(&self.profiles) {
            self.set_toast(format!("保存配置失败：{err}"), true);
            return;
        }
        let _ = self.config.save_settings(&self.settings);
        self.set_toast(format!("已删除配置：{name}"), false);
    }

    pub fn replace_profile_key(&mut self, profile_id: &str, raw_key: &str) {
        let api_key = raw_key.trim().to_string();
        if api_key.is_empty() {
            self.set_toast("剪贴板内容为空，无法替换 Key", true);
            return;
        }
        let new_id = uuid::Uuid::new_v4().to_string();
        let entry = ApiKeyEntry {
            id: new_id.clone(),
            label: "API Key".to_string(),
            api_key,
            note: None,
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        let mut target_name = String::new();
        if let Some(profile) = self
            .profiles
            .profiles
            .iter_mut()
            .find(|p| p.id == profile_id)
        {
            target_name = profile.name.clone();
            profile.keys = vec![entry];
            profile.selected_key_id = Some(new_id.clone());
        }
        for binding in self.settings.bindings.values_mut() {
            if binding.profile_id.as_deref() == Some(profile_id) {
                binding.key_id = Some(new_id.clone());
            }
        }
        if let Err(err) = self.config.save_profiles(&self.profiles) {
            self.set_toast(format!("保存配置失败：{err}"), true);
            return;
        }
        let _ = self.config.save_settings(&self.settings);
        self.set_toast(format!("已更新「{target_name}」的 API Key"), false);
    }

    pub fn add_sample_profile(&mut self) {
        let payload = sample_import_payload();
        let result = apply_import_payload(&mut self.profiles, &payload, ImportMergeMode::MergeKeys);
        if let Err(err) = self.config.save_profiles(&self.profiles) {
            self.set_toast(format!("保存配置失败：{err}"), true);
            return;
        }
        if let Some(pid) = result.last_profile_id.clone() {
            self.selected_profile_id = Some(pid);
        }
        self.set_toast("已添加示例 AIRelay 配置（请替换为真实 Key）", false);
    }

    pub fn toggle_reveal_keys(&mut self) {
        self.reveal_keys = !self.reveal_keys;
    }

    pub fn set_selected_key(&mut self, profile_id: String, key_id: String) {
        if let Some(profile) = self
            .profiles
            .profiles
            .iter_mut()
            .find(|p| p.id == profile_id)
        {
            profile.selected_key_id = Some(key_id);
        }
        let _ = self.config.save_profiles(&self.profiles);
        // If this profile is bound to a harness, also update the binding key id.
        for binding in self.settings.bindings.values_mut() {
            if binding.profile_id.as_deref() == Some(profile_id.as_str()) {
                if let Some(profile) = self.profiles.profiles.iter().find(|p| p.id == profile_id) {
                    binding.key_id = profile.selected_key_id.clone();
                }
            }
        }
        let _ = self.config.save_settings(&self.settings);
    }

    pub fn add_key_to_current_profile(&mut self, raw_key: &str) {
        let api_key = raw_key.trim().to_string();
        if api_key.is_empty() {
            self.set_toast("剪贴板内容为空，无法添加 Key", true);
            return;
        }
        let Some(profile_id) = self.current_keys_profile().map(|p| p.id.clone()) else {
            self.set_toast("请先添加或选择一个 API 配置", true);
            return;
        };
        let entry = make_key_entry(&format!("剪贴板 Key"), &api_key, None);
        let new_id = entry.id.clone();
        if let Some(profile) = self
            .profiles
            .profiles
            .iter_mut()
            .find(|p| p.id == profile_id)
        {
            let label = format!("剪贴板 Key {}", profile.keys.len() + 1);
            let mut entry = entry;
            entry.label = label;
            profile.keys.push(entry);
            if profile.selected_key_id.is_none() {
                profile.selected_key_id = Some(new_id);
            }
        }
        if let Err(err) = self.config.save_profiles(&self.profiles) {
            self.set_toast(format!("保存配置失败：{err}"), true);
            return;
        }
        self.set_toast("已从剪贴板新增 Key", false);
    }

    pub fn delete_key_from_profile(&mut self, profile_id: &str, key_id: &str) {
        if let Some(profile) = self
            .profiles
            .profiles
            .iter_mut()
            .find(|p| p.id == profile_id)
        {
            profile.keys.retain(|k| k.id != key_id);
            if profile.selected_key_id.as_deref() == Some(key_id) {
                profile.selected_key_id = profile.keys.first().map(|k| k.id.clone());
            }
        }
        for binding in self.settings.bindings.values_mut() {
            if binding.key_id.as_deref() == Some(key_id) {
                binding.key_id = None;
            }
        }
        let _ = self.config.save_profiles(&self.profiles);
        let _ = self.config.save_settings(&self.settings);
        self.set_toast("已删除 Key", false);
    }

    pub fn applicable_profiles(&self, id: HarnessId) -> Vec<&ApiProfile> {
        self.profiles
            .profiles
            .iter()
            .filter(|p| p.harness.is_none() || p.harness == Some(id))
            .collect()
    }

    pub fn selected_binding_profile(&self, id: HarnessId) -> Option<&ApiProfile> {
        let options = self.applicable_profiles(id);
        if let Some(binding) = self.settings.bindings.get(&id) {
            if let Some(pid) = &binding.profile_id {
                if let Some(found) = options.iter().find(|p| &p.id == pid) {
                    return Some(*found);
                }
            }
        }
        options.first().copied()
    }

    pub fn selected_key_for<'a>(&'a self, id: HarnessId, profile: &'a ApiProfile) -> Option<&'a ApiKeyEntry> {
        if let Some(binding) = self.settings.bindings.get(&id) {
            if binding.profile_id.as_deref() == Some(profile.id.as_str()) {
                if let Some(kid) = &binding.key_id {
                    if let Some(found) = profile.keys.iter().find(|k| &k.id == kid) {
                        return Some(found);
                    }
                }
            }
        }
        profile.active_key()
    }

    pub fn select_harness_profile(&mut self, id: HarnessId, profile_id: String) {
        let key_id = self
            .profiles
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .and_then(|p| p.selected_key_id.clone().or_else(|| p.keys.first().map(|k| k.id.clone())));
        let binding = self.settings.bindings.entry(id).or_default();
        binding.profile_id = Some(profile_id);
        binding.key_id = key_id;
        if let Err(err) = self.config.save_settings(&self.settings) {
            self.set_toast(format!("保存设置失败：{err}"), true);
        } else {
            self.set_toast("已切换 API 渠道并保存", false);
        }
    }

    pub fn select_harness_key(&mut self, id: HarnessId, profile_id: String, key_id: String) {
        let binding = self.settings.bindings.entry(id).or_default();
        binding.profile_id = Some(profile_id.clone());
        binding.key_id = Some(key_id.clone());
        if let Some(profile) = self.profiles.profiles.iter_mut().find(|p| p.id == profile_id) {
            profile.selected_key_id = Some(key_id);
        }
        let _ = self.config.save_profiles(&self.profiles);
        if let Err(err) = self.config.save_settings(&self.settings) {
            self.set_toast(format!("保存设置失败：{err}"), true);
        } else {
            self.set_toast("已切换 API Key 并保存", false);
        }
    }

    pub fn working_dir_for(&self, id: HarnessId) -> PathBuf {
        self.settings
            .bindings
            .get(&id)
            .and_then(|b| b.working_dir.clone())
            .unwrap_or_else(home_dir)
    }

    pub fn set_working_dir(&mut self, id: HarnessId, dir: PathBuf) {
        let dir = if dir.as_os_str().is_empty() {
            home_dir()
        } else {
            dir
        };
        let binding = self.settings.bindings.entry(id).or_default();
        binding.working_dir = Some(dir.clone());
        self.settings.recent_dirs.retain(|d| d != &dir);
        self.settings.recent_dirs.insert(0, dir);
        self.settings.recent_dirs.truncate(8);
        if let Err(err) = self.config.save_settings(&self.settings) {
            self.set_toast(format!("保存设置失败：{err}"), true);
        } else {
            self.set_toast("已更新工作目录", false);
        }
    }

    pub fn launch_current(
        &mut self,
        id: HarnessId,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let info = self.harness(id).clone();
        let supported = info.supports_api_config && id.supports_api_key_injection();
        let working_dir = self.working_dir_for(id);
        let profile = if supported {
            self.selected_binding_profile(id).cloned()
        } else {
            None
        };
        let key = if supported {
            profile
                .as_ref()
                .and_then(|p| self.selected_key_for(id, p).cloned())
        } else {
            None
        };
        let req = LaunchRequest {
            harness: id,
            working_dir,
            profile,
            key,
            terminal: self.settings.preferred_terminal,
            app_data_dir: self.config.data_dir().clone(),
        };
        if id.kind() == HarnessKind::Cli {
            match launcher::launch_harness(&req) {
                Ok(()) => self.set_toast(format!("已启动 {}", info.name), false),
                Err(err) => self.set_toast(format!("启动 {} 失败：{err}", info.name), true),
            }
            return;
        }
        if let Some(active) = self.launching_desktop {
            self.set_toast(format!("正在处理 {} 的启动请求", active.display_name()), false);
            return;
        }
        let proxy = self.settings.download_proxy.clone();
        self.launching_desktop = Some(id);
        cx.spawn_in(window, async move |weak, cx| {
            let mut confirmed = false;
            let result = loop {
                let request = req.clone();
                let proxy = proxy.clone();
                let (result, warning) = cx.background_executor().spawn(async move {
                    let mut warning = None;
                    let result = launcher::try_launch_with_models(&request, confirmed, || {
                        let Some(profile) = &request.profile else { return Vec::new() };
                        let url = profile.base_url.trim();
                        if url.is_empty() {
                            return Vec::new();
                        }
                        let key = request.key.as_ref().map_or("", |k| k.api_key.trim());
                        let models = fetch_models_from_endpoint(url, key, proxy.as_deref())
                            .unwrap_or_default();
                        if models.is_empty() {
                            warning = Some(if profile.default_model.as_ref().is_some_and(|m| !m.trim().is_empty()) {
                                "未获取到模型列表，仅使用默认模型"
                            } else {
                                "未获取到模型列表，使用 Codex 内置列表"
                            });
                        }
                        models
                    });
                    (result, warning)
                }).await;
                match result {
                    Ok(launcher::LaunchOutcome::Started) => break Some(Ok(warning)),
                    Err(err) => break Some(Err(err)),
                    Ok(launcher::LaunchOutcome::NeedsConfirmation) => {
                        let name = if id == HarnessId::CodexDesktop {
                            "ChatGPT（Codex App）"
                        } else {
                            id.display_name()
                        };
                        let Ok(answer) = cx.update(|window, cx| {
                            window.prompt(
                                gpui::PromptLevel::Warning,
                                &format!("{name} 正在运行"),
                                Some(if cfg!(windows) {
                                    "请先保存工作。关闭窗口后，如果应用仍在后台运行，启动器会强制结束其后台进程再重启，未保存的内容可能丢失。"
                                } else {
                                    "需要退出当前应用并重新启动，才能应用本次启动设置。请先保存未完成的工作。"
                                }),
                                &[
                                    gpui::PromptButton::cancel("取消"),
                                    gpui::PromptButton::new("关闭并重新启动"),
                                ],
                                cx,
                            )
                        }) else { return };
                        if !matches!(answer.await, Ok(1)) {
                            break None;
                        }
                        confirmed = true;
                    }
                }
            };
            let _ = weak.update(cx, |this, cx| {
                this.launching_desktop = None;
                match result {
                    Some(Ok(Some(warning))) => this.set_toast(format!("已启动 {}，{warning}", info.name), true),
                    Some(Ok(None)) => this.set_toast(format!("已启动 {}", info.name), false),
                    Some(Err(err)) => this.set_toast(format!("启动 {} 失败：{err}", info.name), true),
                    None => {}
                }
                cx.notify();
            });
        }).detach();
    }

    pub fn set_terminal(&mut self, terminal: TerminalApp) {
        self.settings.preferred_terminal = terminal;
        match self.config.save_settings(&self.settings) {
            Ok(()) => self.set_toast(format!("首选终端已设置为 {}", terminal.display_name()), false),
            Err(err) => self.set_toast(format!("保存设置失败：{err}"), true),
        }
    }

    pub fn set_npm_registry(&mut self, registry: &str) {
        self.settings.npm_registry = registry.to_string();
        match self.config.save_settings(&self.settings) {
            Ok(()) => self.set_toast("npm 镜像源已更新", false),
            Err(err) => self.set_toast(format!("保存设置失败：{err}"), true),
        }
    }

    pub fn set_node_mirror(&mut self, mirror: &str) {
        self.settings.node_mirror = mirror.to_string();
        match self.config.save_settings(&self.settings) {
            Ok(()) => self.set_toast("Node.js 镜像源已更新", false),
            Err(err) => self.set_toast(format!("保存设置失败：{err}"), true),
        }
    }

    pub fn save_download_proxy(&mut self, raw: &str, window: &mut gpui::Window, cx: &mut gpui::App) {
        let proxy = match parse_download_proxy(raw) {
            Ok(value) => value,
            Err(message) => return self.set_toast(message, true),
        };
        let previous = std::mem::replace(&mut self.settings.download_proxy, proxy);
        if let Err(err) = self.config.save_settings(&self.settings) {
            self.settings.download_proxy = previous;
            self.set_toast(format!("保存设置失败：{err}"), true);
            return;
        }
        self.proxy_input.update(cx, |input, cx| {
            input.set_text(raw.trim().to_string(), window, cx);
        });
        self.set_toast(if raw.trim().is_empty() { "已清除下载代理" } else { "已保存下载代理" }, false);
    }

    pub fn register_url_scheme(&mut self) {
        match platform::register_url_scheme_if_needed() {
            Ok(()) => {
                self.url_scheme_registered = true;
                self.set_toast("relaydock:// URL Scheme 已注册", false);
            }
            Err(err) => {
                self.url_scheme_registered = false;
                self.set_toast(format!("注册 URL Scheme 失败：{err}"), true);
            }
        }
    }

    pub fn rescan(&mut self, cx: &mut gpui::Context<Self>) {
        self.set_toast("正在重新扫描本地 Harness…", false);
        let (dtx, drx) = mpsc::channel();
        self.detect_rx = Some(drx);
        std::thread::spawn(move || {
            let found = harness::detect_all_harnesses();
            let _ = dtx.send(found);
        });
        cx.notify();
    }
}

pub fn make_key_entry(label: &str, api_key: &str, note: Option<String>) -> ApiKeyEntry {
    ApiKeyEntry {
        id: uuid::Uuid::new_v4().to_string(),
        label: label.to_string(),
        api_key: api_key.to_string(),
        note,
        created_at: chrono::Utc::now().to_rfc3339(),
    }
}

pub fn sample_import_payload() -> ImportPayload {
    ImportPayload {
        source: Some("AIRelay.site".to_string()),
        profiles: vec![ImportProfileDraft {
            name: "AIRelay 示例配置".to_string(),
            harness: None,
            base_url: "https://api.airelay.site/v1".to_string(),
            default_model: Some("claude-sonnet-4-5".to_string()),
            extra_env: HashMap::new(),
            keys: vec![ImportKeyDraft {
                label: "示例 Key".to_string(),
                api_key: "sk-example-relaydock-000000000000".to_string(),
                note: Some("示例数据，请替换为真实 API Key".to_string()),
            }],
        }],
    }
}

const MISSING_MODEL_KEY: &str = "请先填写 API Key";

fn fetch_models_from_endpoint(
    base_url: &str,
    api_key: &str,
    proxy: Option<&str>,
) -> Result<Vec<String>, String> {
    let api_key = api_key.trim();
    if api_key.is_empty() {
        return Err(MISSING_MODEL_KEY.to_string());
    }
    let mut builder = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(12));
    if let Some(p) = proxy.map(str::trim).filter(|s| !s.is_empty()) {
        let proxy_obj = reqwest::Proxy::all(p).map_err(|e| format!("代理配置无效：{e}"))?;
        builder = builder.proxy(proxy_obj);
    }
    let client = builder.build().map_err(|e| format!("创建 HTTP 客户端失败：{e}"))?;

    let trimmed = base_url.trim_end_matches('/');
    let mut candidates = Vec::new();
    if trimmed.ends_with("/v1") {
        candidates.push(format!("{trimmed}/models"));
    } else {
        candidates.push(format!("{trimmed}/v1/models"));
        candidates.push(format!("{trimmed}/models"));
    }

    let mut last_err = "未能获取模型列表".to_string();
    for url in candidates {
        let req = client
            .get(&url)
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {api_key}"))
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01");
        match req.send() {
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().unwrap_or_default();
                if !status.is_success() {
                    last_err = format!("HTTP {} ({})", status.as_u16(), url);
                    continue;
                }
                let json: serde_json::Value = match serde_json::from_str(&body) {
                    Ok(v) => v,
                    Err(e) => {
                        last_err = format!("响应不是有效 JSON：{e}");
                        continue;
                    }
                };
                let mut ids: Vec<String> = Vec::new();
                let arr = json
                    .get("data")
                    .and_then(|v| v.as_array())
                    .or_else(|| json.get("models").and_then(|v| v.as_array()))
                    .or_else(|| json.as_array());
                if let Some(items) = arr {
                    for item in items {
                        if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                            ids.push(id.to_string());
                        } else if let Some(id) = item.get("name").and_then(|v| v.as_str()) {
                            ids.push(id.to_string());
                        } else if let Some(id) = item.as_str() {
                            ids.push(id.to_string());
                        }
                    }
                }
                ids.sort();
                ids.dedup();
                return Ok(ids);
            }
            Err(err) => {
                last_err = format!("请求失败：{err}");
            }
        }
    }
    Err(last_err)
}

#[test]
fn model_fetch_rejects_blank_keys_before_network_setup() {
    for key in ["", " \t "] {
        assert_eq!(
            fetch_models_from_endpoint("invalid-url", key, None),
            Err("请先填写 API Key".to_string())
        );
    }
}

#[test]
fn only_success_toasts_expire_after_three_seconds() {
    let shown_at = Instant::now();
    let mut toast = Toast {
        message: String::new(),
        is_error: false,
        shown_at,
    };
    assert!(!toast.expired(shown_at + Duration::from_millis(2999)));
    assert!(toast.expired(shown_at + Duration::from_secs(3)));
    toast.is_error = true;
    assert!(!toast.expired(shown_at + Duration::from_secs(60)));
}

fn parse_download_proxy(raw: &str) -> Result<Option<String>, &'static str> {
    let value = raw.trim();
    if value.is_empty() {
        return Ok(None);
    }
    reqwest::Proxy::all(value).map_err(|_| "代理地址无效，请检查格式")?;
    Ok(Some(value.to_string()))
}

#[test]
fn download_proxy_accepts_trimmed_input_and_blank_for_direct_connection() {
    assert_eq!(parse_download_proxy("  "), Ok(None));
    assert_eq!(
        parse_download_proxy(" http://127.0.0.1:7890 "),
        Ok(Some("http://127.0.0.1:7890".into()))
    );
    assert!(parse_download_proxy("http://[invalid").is_err());
}
