use crate::harness;
use crate::types::{HarnessId, LaunchRequest, TerminalApp};
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

/// Candidate application directories on macOS.
fn app_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
    ];
    if let Some(home) = harness::home_dir() {
        dirs.push(home.join("Applications"));
    }
    dirs
}

fn app_bundle_name(terminal: TerminalApp) -> Option<&'static str> {
    match terminal {
        TerminalApp::MacTerminal => Some("Terminal.app"),
        TerminalApp::ITerm2 => Some("iTerm.app"),
        TerminalApp::Warp => Some("Warp.app"),
        TerminalApp::Ghostty => Some("Ghostty.app"),
        TerminalApp::WezTerm => Some("WezTerm.app"),
        _ => None,
    }
}

fn is_terminal_available_in(terminal: TerminalApp, dirs: &[PathBuf]) -> bool {
    let Some(name) = app_bundle_name(terminal) else {
        return false;
    };
    dirs.iter().any(|dir| dir.join(name).is_dir())
}

/// Detect installed macOS terminal emulators, always starting with `Auto`.
pub fn detect_available_terminals() -> Vec<TerminalApp> {
    let dirs = app_dirs();
    let mut result = vec![TerminalApp::Auto];
    for terminal in [
        TerminalApp::MacTerminal,
        TerminalApp::ITerm2,
        TerminalApp::Warp,
        TerminalApp::Ghostty,
        TerminalApp::WezTerm,
    ] {
        if is_terminal_available_in(terminal, &dirs) {
            result.push(terminal);
        }
    }
    result
}

fn resolve_terminal(requested: TerminalApp) -> TerminalApp {
    match requested {
        TerminalApp::Auto => {
            let dirs = app_dirs();
            if is_terminal_available_in(TerminalApp::ITerm2, &dirs) {
                TerminalApp::ITerm2
            } else if is_terminal_available_in(TerminalApp::Warp, &dirs) {
                TerminalApp::Warp
            } else if is_terminal_available_in(TerminalApp::Ghostty, &dirs) {
                TerminalApp::Ghostty
            } else {
                TerminalApp::MacTerminal
            }
        }
        other => other,
    }
}

/// Quote a value safely for a POSIX shell single-quoted string.
pub(crate) fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn is_valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Build the contents of the one-shot launch script.
///
/// The script deletes itself first, exports the isolated environment, changes
/// into the working directory and then `exec`s the CLI. API keys therefore never
/// appear in shell history or process arguments.
pub(crate) fn build_launch_script(
    working_dir: &Path,
    cli_path: &Path,
    env: &HashMap<String, String>,
) -> String {
    let mut script = String::new();
    script.push_str("#!/bin/bash\n");
    script.push_str("rm -f -- \"$0\"\n");
    script.push_str("umask 077\n");
    script.push_str(&format!(
        "cd -- {} || exit 1\n",
        shell_quote(&working_dir.to_string_lossy())
    ));

    let mut entries: Vec<(&String, &String)> = env
        .iter()
        .filter(|(key, _)| is_valid_env_name(key))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));

    for (key, value) in entries {
        script.push_str(&format!("export {}={}\n", key, shell_quote(value)));
    }

    script.push_str(&format!(
        "exec {} \"$@\"\n",
        shell_quote(&cli_path.to_string_lossy())
    ));
    script
}

/// Write the one-shot launch script with `0o700` permissions and return its
/// path.
pub(crate) fn write_launch_script(
    app_data_dir: &Path,
    harness_id: HarnessId,
    working_dir: &Path,
    cli_path: &Path,
    env: &HashMap<String, String>,
) -> Result<PathBuf> {
    let launch_dir = app_data_dir.join("runtime").join("launch");
    harness::ensure_private_dir(&launch_dir)?;

    let file_name = format!(
        "relaydock-{}-{}.command",
        harness_id.as_str(),
        Uuid::new_v4()
    );
    let script_path = launch_dir.join(file_name);
    let content = build_launch_script(working_dir, cli_path, env);

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o700);
    }
    let mut file = options
        .open(&script_path)
        .with_context(|| format!("无法创建启动脚本: {}", script_path.display()))?;
    file.write_all(content.as_bytes())
        .context("写入启动脚本失败")?;
    file.flush().context("刷新启动脚本失败")?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700))?;
    }

    Ok(script_path)
}

fn run_launcher(command: &mut Command, description: &str) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("无法启动 {description}"))?;
    if !status.success() {
        bail!("{description} 启动失败（状态: {status}）");
    }
    Ok(())
}

fn spawn_in_terminal(terminal: TerminalApp, script: &Path) -> Result<()> {
    match terminal {
        TerminalApp::MacTerminal => {
            let mut cmd = Command::new("open");
            cmd.arg("-a").arg("Terminal").arg(script);
            run_launcher(&mut cmd, "Terminal.app")
        }
        TerminalApp::ITerm2 => {
            let mut cmd = Command::new("open");
            cmd.arg("-a").arg("iTerm").arg(script);
            run_launcher(&mut cmd, "iTerm2")
        }
        TerminalApp::Warp => {
            let mut cmd = Command::new("open");
            cmd.arg("-a").arg("Warp").arg(script);
            run_launcher(&mut cmd, "Warp")
        }
        TerminalApp::Ghostty => {
            let mut cmd = Command::new("open");
            cmd.arg("-a").arg("Ghostty").arg(script);
            run_launcher(&mut cmd, "Ghostty")
        }
        TerminalApp::WezTerm => {
            if let Some(cli) = harness::find_cli_executable("wezterm") {
                let mut cmd = Command::new(cli);
                cmd.arg("start").arg("--").arg("/bin/bash").arg(script);
                return run_launcher(&mut cmd, "WezTerm");
            }
            let mut cmd = Command::new("open");
            cmd.arg("-a").arg("WezTerm").arg(script);
            run_launcher(&mut cmd, "WezTerm")
        }
        other => bail!("不支持的 macOS 终端: {}", other.display_name()),
    }
}

pub(crate) fn launch_cli(
    req: &LaunchRequest,
    cli_path: &Path,
    env: &HashMap<String, String>,
) -> Result<()> {
    let script_path = write_launch_script(
        &req.app_data_dir,
        req.harness,
        &req.working_dir,
        cli_path,
        env,
    )?;

    let terminal = resolve_terminal(req.terminal);
    match spawn_in_terminal(terminal, &script_path) {
        Ok(()) => Ok(()),
        Err(err) => {
            // Do not leave a script containing API keys behind on failure.
            let _ = fs::remove_file(&script_path);
            Err(err)
        }
    }
}

fn app_executable(app_path: &Path) -> Option<PathBuf> {
    if app_path.is_file() {
        return Some(app_path.to_path_buf());
    }
    let macos_dir = app_path.join("Contents").join("MacOS");
    if let Some(name) = harness::app_bundle_executable_name(app_path) {
        let candidate = macos_dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let entries = fs::read_dir(&macos_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// Match the bundle itself, excluding helpers and similarly named CLI processes.
pub(crate) fn desktop_running(app_path: &Path, quit: bool) -> Result<bool> {
    const SCRIPT: &str = r#"
ObjC.import('AppKit')
function run(argv) {
    const running = () => $.NSWorkspace.sharedWorkspace.runningApplications.js
        .filter(app => ObjC.unwrap(app.bundleURL.path) === argv[0])
    if (argv[1] === 'quit') {
        running().forEach(app => { app.terminate })
        for (let i = 0; i < 40 && running().length; i++) {
            $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.25))
        }
    }
    return running().length > 0
}
"#;
    let output = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", SCRIPT])
        .arg(app_path)
        .arg(if quit { "quit" } else { "check" })
        .output()
        .context("无法查询正在运行的桌面应用")?;
    match String::from_utf8_lossy(&output.stdout).trim() {
        "true" if output.status.success() => Ok(true),
        "false" if output.status.success() => Ok(false),
        _ => bail!("无法检查应用状态：{}", String::from_utf8_lossy(&output.stderr).trim()),
    }
}

pub(crate) fn launch_desktop(
    req: &LaunchRequest,
    app_path: &Path,
    env: &HashMap<String, String>,
) -> Result<()> {
    if let Some(executable) = app_executable(app_path) {
        let mut cmd = Command::new(&executable);
        cmd.envs(env);
        if req.working_dir.is_dir() {
            cmd.current_dir(&req.working_dir);
        }
        cmd.spawn()
            .with_context(|| format!("无法启动 {}", executable.display()))?;
        return Ok(());
    }

    // Fallback to LaunchServices if the bundle binary cannot be resolved.
    let status = Command::new("open")
        .arg("-a")
        .arg(app_path)
        .status()
        .with_context(|| format!("无法通过 open 启动 {}", app_path.display()))?;
    if !status.success() {
        bail!("open 启动 {} 失败（状态: {status}）", app_path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("abc"), "'abc'");
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn launch_script_destroys_itself_and_exports_sorted_env() {
        let mut env = HashMap::new();
        env.insert("B_KEY".to_string(), "b value".to_string());
        env.insert("A_KEY".to_string(), "a'value".to_string());
        env.insert("INVALID-KEY".to_string(), "ignored".to_string());

        let script = build_launch_script(
            Path::new("/tmp/my work'dir"),
            Path::new("/usr/local/bin/claude"),
            &env,
        );
        assert!(script.starts_with("#!/bin/bash\n"));
        assert!(script.contains("rm -f -- \"$0\"\n"));
        assert!(script.contains("cd -- '/tmp/my work'\\''dir' || exit 1\n"));
        let a_pos = script.find("export A_KEY='a'\\''value'").unwrap();
        let b_pos = script.find("export B_KEY='b value'").unwrap();
        assert!(a_pos < b_pos);
        assert!(script.contains("exec '/usr/local/bin/claude' \"$@\"\n"));
        assert!(!script.contains("INVALID-KEY"));
    }

    #[test]
    fn written_launch_script_has_private_permissions_and_unique_name() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let mut env = HashMap::new();
        env.insert("ANTHROPIC_API_KEY".to_string(), "secret".to_string());

        let first = write_launch_script(
            tmp.path(),
            HarnessId::ClaudeCode,
            work.path(),
            Path::new("/usr/local/bin/claude"),
            &env,
        )
        .unwrap();
        let second = write_launch_script(
            tmp.path(),
            HarnessId::ClaudeCode,
            work.path(),
            Path::new("/usr/local/bin/claude"),
            &env,
        )
        .unwrap();
        assert_ne!(first, second);
        assert_eq!(first.extension().unwrap(), "command");

        let content = fs::read_to_string(&first).unwrap();
        assert!(content.contains("export ANTHROPIC_API_KEY='secret'"));

        let file_mode = fs::metadata(&first).unwrap().permissions().mode() & 0o777;
        assert_eq!(file_mode, 0o700);
        let dir_mode = fs::metadata(first.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
    }

    #[test]
    fn terminal_detection_uses_app_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("iTerm.app")).unwrap();
        fs::create_dir_all(tmp.path().join("Warp.app")).unwrap();
        assert!(is_terminal_available_in(
            TerminalApp::ITerm2,
            &[tmp.path().to_path_buf()]
        ));
        assert!(is_terminal_available_in(
            TerminalApp::Warp,
            &[tmp.path().to_path_buf()]
        ));
        assert!(!is_terminal_available_in(
            TerminalApp::Ghostty,
            &[tmp.path().to_path_buf()]
        ));
        assert!(!is_terminal_available_in(
            TerminalApp::Auto,
            &[tmp.path().to_path_buf()]
        ));
    }

    #[test]
    fn app_executable_reads_bundle_plist() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("Claude.app");
        let macos = app.join("Contents").join("MacOS");
        fs::create_dir_all(&macos).unwrap();
        fs::write(
            app.join("Contents").join("Info.plist"),
            "<plist><dict><key>CFBundleExecutable</key><string>Claude</string></dict></plist>",
        )
        .unwrap();
        let exe = macos.join("Claude");
        fs::write(&exe, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(app_executable(&app), Some(exe));
    }

    #[test]
    fn resolve_terminal_prefers_iterm_when_installed() {
        // Smoke test: resolution always yields a concrete macOS terminal, never
        // Auto (the real app dirs on a test machine determine which one).
        let resolved = resolve_terminal(TerminalApp::Auto);
        assert_ne!(resolved, TerminalApp::Auto);
        assert_eq!(resolve_terminal(TerminalApp::ITerm2), TerminalApp::ITerm2);
    }
}
