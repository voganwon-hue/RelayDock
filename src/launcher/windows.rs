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

/// A Store execution alias is not the path reported by the running process.
/// Match exact desktop paths in this session, never a CLI with the same name.
pub(crate) fn desktop_running(app_path: &Path, quit: bool) -> Result<bool> {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r#"
$ErrorActionPreference = 'Stop'
$target = $env:RELAYDOCK_DESKTOP_PATH
$paths = @($target)
$name = [IO.Path]::GetFileName($target)
if ($name -eq 'chatgpt-desktop.exe') {
    $package = Get-AppxPackage -Name OpenAI.Codex | Select-Object -First 1
    if (!$package.InstallLocation) { throw 'Cannot resolve OpenAI.Codex installation' }
    foreach ($relative in 'app\ChatGPT.exe','app\Codex.exe','ChatGPT.exe','Codex.exe') {
        $paths += [IO.Path]::Combine($package.InstallLocation, $relative)
    }
}
if ($name -eq 'Claude.exe') {
    $root = [regex]::Escape([IO.Path]::GetDirectoryName($target))
    $claudeVersion = '^' + $root + '\\app-[^\\]+\\Claude\.exe$'
}
$names = $paths | ForEach-Object { [IO.Path]::GetFileNameWithoutExtension($_) } | Select-Object -Unique
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
function Find-DesktopProcesses {
    foreach ($n in $names) {
        foreach ($p in [Diagnostics.Process]::GetProcessesByName($n)) {
            try {
                if ($p.HasExited -or $p.SessionId -ne $session) { continue }
                $path = $p.MainModule.FileName
                if (!$path) { throw 'Cannot determine executable path' }
            } catch {
                if ($p.HasExited) { continue }
                throw
            }
            if ($paths -contains $path -or ($claudeVersion -and $path -match $claudeVersion)) { $p }
        }
    }
}
$found = @(Find-DesktopProcesses)
if ($found.Count -and $env:RELAYDOCK_REQUEST_QUIT -eq '1') {
    $original = $found
    foreach ($p in $original) {
        try {
            # Hold the process handle so its PID cannot be reused during shutdown.
            [void]$p.Handle
            [void]$p.CloseMainWindow()
        }
        catch { if (!$p.HasExited) { throw } }
    }
    # An app may minimize to the tray or wait for an unsaved-work prompt.
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 250
        $found = @(Find-DesktopProcesses)
        if (!$found.Count -or !$original.Count -or $timer.Elapsed.TotalSeconds -lt 5) { continue }
        # Leave visible windows (including save prompts) and new instances alone.
        if ($found | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero }) { continue }
        foreach ($p in $original) {
            try {
                if (!$p.HasExited) { $p.Kill() }
            } catch {
                if (!$p.HasExited) { throw }
            }
        }
        $original = @()
    } while ($found.Count -and $timer.Elapsed.TotalSeconds -lt 10)
}
if ($found.Count) { 'running' } else { 'stopped' }
"#;
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("RELAYDOCK_DESKTOP_PATH", app_path)
        .env("RELAYDOCK_REQUEST_QUIT", if quit { "1" } else { "0" })
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("无法调用 PowerShell 检查桌面应用")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    match (output.status.success(), stdout.trim()) {
        (true, "running") => Ok(true),
        (true, "stopped") => Ok(false),
        _ => bail!("无法确认桌面应用运行状态，请检查 PowerShell 和应用安装路径"),
    }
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
    fn desktop_detection_requires_the_matching_executable_path() {
        let exe = std::env::current_exe().unwrap();
        assert!(desktop_running(&exe, false).unwrap());
        let other = exe
            .parent()
            .unwrap()
            .join("other")
            .join(exe.file_name().unwrap());
        assert!(!desktop_running(&other, false).unwrap());
    }

    #[test]
    fn confirmed_restart_stops_only_the_matching_background_app() {
        use std::os::windows::process::CommandExt;

        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("background.exe");
        let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("ping.exe");
        std::fs::copy(ping, &exe).unwrap();
        let mut child = Command::new(&exe)
            .args(["-n", "60", "127.0.0.1"])
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        let detected = desktop_running(&exe, false);
        let other = desktop_running(&dir.path().join("other/background.exe"), true);
        let survived = child.try_wait().unwrap().is_none();
        let remaining = desktop_running(&exe, true);
        let _ = child.kill();
        child.wait().unwrap();
        assert!(detected.unwrap());
        assert!(!other.unwrap());
        assert!(survived);
        assert!(!remaining.unwrap());
    }

    #[test]
    fn powershell_single_quote_is_doubled() {
        assert_eq!(ps_quote("C:\\Users\\O'Brien\\codex.exe"), "C:\\Users\\O''Brien\\codex.exe");
    }

    #[test]
    fn unsupported_terminal_is_rejected() {
        assert!(resolve_terminal(TerminalApp::MacTerminal).is_err());
    }
}
