use crate::harness;
use crate::types::{LaunchRequest, TerminalApp};
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_in_path(base: &str) -> Option<PathBuf> {
    harness::find_cli_executable(base)
}

/// Detect installed Windows terminals, always starting with `Auto`.
pub fn detect_available_terminals() -> Vec<TerminalApp> {
    let mut result = vec![TerminalApp::Auto];
    if find_in_path("wt").is_some() {
        result.push(TerminalApp::WindowsTerminal);
    }
    if find_in_path("pwsh").is_some() {
        result.push(TerminalApp::PowerShell7);
    }
    if find_in_path("powershell").is_some() {
        result.push(TerminalApp::WindowsPowerShell);
    }
    result
}

fn resolve_terminal(requested: TerminalApp) -> Result<TerminalApp> {
    match requested {
        TerminalApp::Auto => {
            if find_in_path("wt").is_some() {
                Ok(TerminalApp::WindowsTerminal)
            } else if find_in_path("pwsh").is_some() {
                Ok(TerminalApp::PowerShell7)
            } else {
                Ok(TerminalApp::WindowsPowerShell)
            }
        }
        TerminalApp::WindowsTerminal
        | TerminalApp::PowerShell7
        | TerminalApp::WindowsPowerShell => Ok(requested),
        other => bail!("不支持的 Windows 终端: {}", other.display_name()),
    }
}

fn ps_quote(value: &str) -> String {
    value.replace('\'', "''")
}

pub(crate) fn launch_cli(
    req: &LaunchRequest,
    cli_path: &Path,
    env: &HashMap<String, String>,
) -> Result<()> {
    let terminal = resolve_terminal(req.terminal)?;
    let mut command = match terminal {
        TerminalApp::WindowsTerminal => {
            let wt = find_in_path("wt").unwrap_or_else(|| PathBuf::from("wt.exe"));
            let mut cmd = Command::new(wt);
            cmd.arg("new-tab")
                .arg("--startingDirectory")
                .arg(&req.working_dir)
                .arg(cli_path);
            cmd
        }
        TerminalApp::PowerShell7 => {
            let exe = find_in_path("pwsh").unwrap_or_else(|| PathBuf::from("pwsh.exe"));
            let mut cmd = Command::new(exe);
            cmd.args(["-NoExit", "-Command"])
                .arg(format!("& '{}'", ps_quote(&cli_path.to_string_lossy())));
            cmd
        }
        TerminalApp::WindowsPowerShell => {
            let exe = find_in_path("powershell")
                .unwrap_or_else(|| PathBuf::from("powershell.exe"));
            let mut cmd = Command::new(exe);
            cmd.args(["-NoExit", "-Command"])
                .arg(format!("& '{}'", ps_quote(&cli_path.to_string_lossy())));
            cmd
        }
        other => bail!("不支持的 Windows 终端: {}", other.display_name()),
    };

    command
        .current_dir(&req.working_dir)
        .envs(env)
        .spawn()
        .with_context(|| format!("无法启动 {} 终端", terminal.display_name()))?;
    Ok(())
}

pub(crate) fn launch_desktop(
    req: &LaunchRequest,
    app_path: &Path,
    env: &HashMap<String, String>,
) -> Result<()> {
    let mut cmd = Command::new(app_path);
    if req.working_dir.is_dir() {
        cmd.current_dir(&req.working_dir);
    }
    cmd.envs(env)
        .spawn()
        .with_context(|| format!("无法启动桌面应用: {}", app_path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_single_quote_is_doubled() {
        assert_eq!(ps_quote("C:\\Users\\O'Brien\\codex.exe"), "C:\\Users\\O''Brien\\codex.exe");
    }

    #[test]
    fn unsupported_terminal_is_rejected() {
        assert!(resolve_terminal(TerminalApp::MacTerminal).is_err());
    }
}
