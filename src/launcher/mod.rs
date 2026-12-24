use crate::harness;
use crate::types::{HarnessId, HarnessKind, LaunchRequest, TerminalApp};
use anyhow::{Result, bail};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// Detect the terminal apps installed on the current platform.
pub fn detect_available_terminals() -> Vec<TerminalApp> {
    #[cfg(target_os = "macos")]
    {
        macos::detect_available_terminals()
    }
    #[cfg(target_os = "windows")]
    {
        windows::detect_available_terminals()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        TerminalApp::platform_choices().to_vec()
    }
}

#[cfg(target_os = "macos")]
use macos::desktop_running;
#[cfg(target_os = "windows")]
use windows::desktop_running;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn desktop_running(_: &std::path::Path, _: bool) -> Result<bool> {
    bail!("当前平台暂不支持桌面端启动")
}

#[derive(Debug, PartialEq, Eq)]
pub enum LaunchOutcome {
    NeedsConfirmation,
    Started,
}

pub fn launch_harness(req: &LaunchRequest) -> Result<()> {
    match try_launch(req, false)? {
        LaunchOutcome::Started => Ok(()),
        LaunchOutcome::NeedsConfirmation => bail!("应用正在运行，请先退出"),
    }
}

pub fn try_launch(req: &LaunchRequest, restart_confirmed: bool) -> Result<LaunchOutcome> {
    try_launch_with_models(req, restart_confirmed, Vec::new)
}

pub fn try_launch_with_models(
    req: &LaunchRequest,
    restart_confirmed: bool,
    load_models: impl FnOnce() -> Vec<String>,
) -> Result<LaunchOutcome> {
    if !req.working_dir.is_dir() {
        bail!("工作目录不存在或不是目录: {}", req.working_dir.display());
    }

    let installed_path = match harness::detect_harness(req.harness) {
        crate::types::InstallStatus::Installed { path, .. } => path,
        _ => bail!(
            "未检测到 {}，请先完成安装后再启动",
            req.harness.display_name()
        ),
    };

    // Preparing CODEX_HOME writes configuration. Defer it until the old app exits.
    let environment = || {
        let profile = req.profile.as_ref();
        let key = req.key.as_ref();
        match req.harness {
            HarnessId::Pi => harness::pi::launch_env(profile, key, &req.app_data_dir),
            HarnessId::CodexDesktop | HarnessId::CodexCli => {
                let models = (req.harness == HarnessId::CodexDesktop).then(load_models);
                harness::codex_cli::launch_env_with_models(
                    profile, key, &req.app_data_dir, models.as_deref(),
                )
            }
            _ => Ok(harness::build_launch_env(req.harness, profile, key, &req.app_data_dir)),
        }
    };
    if req.harness.kind() == HarnessKind::Desktop {
        return start_desktop(
            restart_confirmed,
            |quit| desktop_running(&installed_path, quit),
            || launch_desktop(req, &installed_path, &environment()?),
        );
    }
    launch_cli(req, &installed_path, &environment()?)?;
    Ok(LaunchOutcome::Started)
}

fn start_desktop(
    restart_confirmed: bool,
    running: impl Fn(bool) -> Result<bool>,
    launch: impl FnOnce() -> Result<()>,
) -> Result<LaunchOutcome> {
    if running(restart_confirmed)? {
        if !restart_confirmed {
            return Ok(LaunchOutcome::NeedsConfirmation);
        }
        bail!("应用仍在运行，请保存工作并从应用菜单或系统托盘退出后重试");
    }
    launch()?;
    for _ in 0..5 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if running(false)? {
            return Ok(LaunchOutcome::Started);
        }
    }
    bail!("已发送启动请求，但未检测到应用进程，请检查应用是否正常打开");
}

#[cfg(target_os = "macos")]
fn launch_cli(
    req: &LaunchRequest,
    cli_path: &std::path::Path,
    env: &std::collections::HashMap<String, String>,
) -> Result<()> {
    macos::launch_cli(req, cli_path, env)
}

#[cfg(target_os = "windows")]
fn launch_cli(
    req: &LaunchRequest,
    cli_path: &std::path::Path,
    env: &std::collections::HashMap<String, String>,
) -> Result<()> {
    windows::launch_cli(req, cli_path, env)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn launch_cli(
    _req: &LaunchRequest,
    _cli_path: &std::path::Path,
    _env: &std::collections::HashMap<String, String>,
) -> Result<()> {
    bail!("当前平台暂不支持外部终端启动")
}

#[cfg(target_os = "macos")]
fn launch_desktop(
    req: &LaunchRequest,
    app_path: &std::path::Path,
    env: &std::collections::HashMap<String, String>,
) -> Result<()> {
    macos::launch_desktop(req, app_path, env)
}

#[cfg(target_os = "windows")]
fn launch_desktop(
    req: &LaunchRequest,
    app_path: &std::path::Path,
    env: &std::collections::HashMap<String, String>,
) -> Result<()> {
    windows::launch_desktop(req, app_path, env)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn launch_desktop(
    _req: &LaunchRequest,
    _app_path: &std::path::Path,
    _env: &std::collections::HashMap<String, String>,
) -> Result<()> {
    bail!("当前平台暂不支持桌面端启动")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_app_requires_confirmation_before_quit_or_launch() {
        let result = start_desktop(
            false,
            |quit| {
                assert!(!quit);
                Ok(true)
            },
            || panic!("unexpected launch"),
        );
        assert_eq!(result.unwrap(), LaunchOutcome::NeedsConfirmation);
    }

    #[test]
    fn app_still_running_after_quit_blocks_relaunch() {
        let result = start_desktop(
            true,
            |quit| {
                assert!(quit);
                Ok(true)
            },
            || panic!("unexpected launch"),
        );
        assert!(result.is_err());
    }

    #[test]
    fn restart_waits_for_exit_then_verifies_new_process() {
        let launched = std::cell::Cell::new(false);
        let result = start_desktop(
            true,
            |quit| {
                assert_eq!(quit, !launched.get());
                Ok(launched.get())
            },
            || {
                launched.set(true);
                Ok(())
            },
        );
        assert_eq!(result.unwrap(), LaunchOutcome::Started);
    }
}
