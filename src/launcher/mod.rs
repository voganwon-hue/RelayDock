use crate::harness;
use crate::types::{HarnessKind, LaunchRequest, TerminalApp};
use anyhow::{bail, Result};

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

/// Launch a harness using an isolated environment. For CLIs this opens an
/// external terminal; for desktop apps it starts the application directly.
pub fn launch_harness(req: &LaunchRequest) -> Result<()> {
    if !req.working_dir.is_dir() {
        bail!(
            "工作目录不存在或不是目录: {}",
            req.working_dir.display()
        );
    }

    let env = harness::build_launch_env(
        req.harness,
        req.profile.as_ref(),
        req.key.as_ref(),
        &req.app_data_dir,
    );

    let installed_path = match harness::detect_harness(req.harness) {
        crate::types::InstallStatus::Installed { path, .. } => path,
        _ => bail!(
            "未检测到 {}，请先完成安装后再启动",
            req.harness.display_name()
        ),
    };

    match req.harness.kind() {
        HarnessKind::Cli => launch_cli(req, &installed_path, &env),
        HarnessKind::Desktop => launch_desktop(req, &installed_path, &env),
    }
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
