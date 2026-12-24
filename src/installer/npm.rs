use super::{
    build_client, default_app_data_dir, download_to_file,
};
use crate::harness;
use crate::types::{
    AppSettings, HarnessId, InstallProgressEvent,
};
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::thread;

/// Package names installed through npm.
pub(crate) fn package_for(id: HarnessId) -> Result<&'static str> {
    match id {
        HarnessId::ClaudeCode => Ok("@anthropic-ai/claude-code"),
        HarnessId::CodexCli => Ok("@openai/codex"),
        HarnessId::Pi => Ok("@earendil-works/pi-coding-agent"),
        other => bail!("{} 不是 CLI Harness，无法通过 npm 安装", other.display_name()),
    }
}

/// Arguments passed to `npm`. Kept pure for unit-testing.
pub(crate) fn build_npm_install_args(package: &str, registry: &str) -> Vec<String> {
    let registry = registry.trim();
    let registry = if registry.is_empty() {
        crate::types::DEFAULT_NPM_REGISTRY
    } else {
        registry
    };
    vec![
        "install".to_string(),
        "-g".to_string(),
        package.to_string(),
        format!("--registry={registry}"),
    ]
}

/// Build the PATH value that ensures `npm` and a portable Node.js runtime are
/// found first.
pub(crate) fn prepend_path_entries(entries: &[PathBuf], existing: Option<OsString>) -> OsString {
    let mut all: Vec<PathBuf> = Vec::new();
    for entry in entries {
        if !entry.as_os_str().is_empty() && !all.contains(entry) {
            all.push(entry.clone());
        }
    }
    if let Some(existing) = existing {
        for part in env::split_paths(&existing) {
            if !part.as_os_str().is_empty() && !all.contains(&part) {
                all.push(part);
            }
        }
    }
    env::join_paths(all).unwrap_or_default()
}

/// Locate `npm` in an explicit directory list.
pub(crate) fn find_npm_in_dirs(dirs: &[PathBuf]) -> Option<PathBuf> {
    harness::find_executable_in_dirs("npm", dirs)
}

fn find_system_npm() -> Option<PathBuf> {
    find_npm_in_dirs(&harness::cli_search_dirs())
}

struct NpmEnv {
    npm_path: PathBuf,
    node_bin_dir: PathBuf,
}

fn npm_command(npm_path: &Path) -> Command {
    #[cfg(target_os = "windows")]
    {
        let ext = npm_path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        if matches!(ext.as_deref(), Some("cmd") | Some("bat")) {
            let mut cmd = Command::new("cmd");
            cmd.arg("/C").arg(npm_path);
            return cmd;
        }
    }
    Command::new(npm_path)
}

fn extract_archive(archive: &Path, runtime_root: &Path) -> Result<()> {
    fs::create_dir_all(runtime_root)
        .with_context(|| format!("无法创建 Node 运行时目录: {}", runtime_root.display()))?;

    #[cfg(target_os = "macos")]
    {
        let status = Command::new("tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(runtime_root)
            .status()
            .context("无法调用系统 tar 解压 Node.js")?;
        if !status.success() {
            bail!("tar 解压 Node.js 失败（状态: {status}）");
        }
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        let tar_status = Command::new("tar")
            .arg("-xf")
            .arg(archive)
            .arg("-C")
            .arg(runtime_root)
            .status();
        if let Ok(status) = tar_status {
            if status.success() {
                return Ok(());
            }
        }
        // Fallback to PowerShell's Expand-Archive on older Windows builds.
        let escaped_archive = archive.to_string_lossy().replace('\'', "''");
        let escaped_root = runtime_root.to_string_lossy().replace('\'', "''");
        let ps = format!(
            "Expand-Archive -LiteralPath '{escaped_archive}' -DestinationPath '{escaped_root}' -Force"
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .status()
            .context("无法调用 PowerShell 解压 Node.js")?;
        if !status.success() {
            bail!("解压 Node.js 压缩包失败（状态: {status}）");
        }
        return Ok(());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (archive, runtime_root);
        bail!("当前平台暂不支持自动解压 Node.js 运行时");
    }
}

fn find_runtime_npm(runtime_root: &Path) -> Option<(PathBuf, PathBuf)> {
    let entries = fs::read_dir(runtime_root).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        #[cfg(target_os = "windows")]
        let bin_dir = dir.clone();
        #[cfg(not(target_os = "windows"))]
        let bin_dir = dir.join("bin");

        if let Some(npm) = find_npm_in_dirs(&[bin_dir.clone()]) {
            return Some((npm, bin_dir));
        }
    }
    None
}

fn ensure_npm(
    settings: &AppSettings,
    app_data_dir: &Path,
    tx: &Sender<InstallProgressEvent>,
) -> Result<NpmEnv> {
    if let Some(npm_path) = find_system_npm() {
        let node_bin_dir = npm_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "检测到系统 npm: {}",
            npm_path.display()
        )));
        return Ok(NpmEnv {
            npm_path,
            node_bin_dir,
        });
    }

    let runtime_root = app_data_dir.join("runtime").join("node");
    if let Some((npm_path, node_bin_dir)) = find_runtime_npm(&runtime_root) {
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "检测到便携版 Node.js: {}",
            node_bin_dir.display()
        )));
        return Ok(NpmEnv {
            npm_path,
            node_bin_dir,
        });
    }

    let _ = tx.send(InstallProgressEvent::Stage {
        progress: 0.18,
        message: "未检测到 npm，正在从国内镜像获取便携版 Node.js...".to_string(),
    });

    let target = harness::current_node_target().context(
        "当前平台暂不支持自动下载便携版 Node.js，请手动安装 Node.js 18+ 后重试",
    )?;
    let client = build_client(settings.download_proxy.as_deref())?;

    let mirror = settings.node_mirror.trim().trim_end_matches('/');
    let mirror = if mirror.is_empty() {
        crate::types::DEFAULT_NODE_MIRROR
    } else {
        mirror
    };
    let index_url = format!("{mirror}/index.json");
    let _ = tx.send(InstallProgressEvent::Log(format!(
        "获取 Node.js 版本索引: {index_url}"
    )));
    let index_text = client
        .get(&index_url)
        .send()
        .with_context(|| format!("无法访问 Node.js 镜像索引: {index_url}"))?
        .error_for_status()
        .with_context(|| format!("Node.js 镜像索引返回错误: {index_url}"))?
        .text()
        .context("读取 Node.js 版本索引失败")?;

    let release = harness::select_latest_lts_node(&index_text, target.file_key)
        .with_context(|| format!("未能从索引中找到包含 {} 的 LTS 版本", target.file_key))?;

    let archive_name = format!(
        "node-{}-{}.{}",
        release.version, target.platform, target.archive_ext
    );
    let archive_url = format!("{mirror}/{}/{}", release.version, archive_name);
    let archive_path = runtime_root.join(&archive_name);
    let _ = tx.send(InstallProgressEvent::Log(format!(
        "下载便携版 Node.js {}: {archive_url}",
        release.version
    )));

    download_to_file(
        &client,
        &archive_url,
        &archive_path,
        tx,
        0.2,
        0.36,
        &format!("下载 Node.js {}", release.version),
    )?;

    let _ = tx.send(InstallProgressEvent::Stage {
        progress: 0.38,
        message: "解压便携版 Node.js...".to_string(),
    });
    extract_archive(&archive_path, &runtime_root)?;
    let _ = fs::remove_file(&archive_path);

    if let Some(found) = find_runtime_npm(&runtime_root) {
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "便携版 Node.js 已就绪: {}",
            found.0.display()
        )));
        return Ok(NpmEnv {
            npm_path: found.0,
            node_bin_dir: found.1,
        });
    }

    bail!(
        "便携版 Node.js 下载完成但未找到 npm，可手动安装 Node.js 后重试，或检查镜像 {}",
        settings.node_mirror
    )
}

/// Install one of the CLI harnesses through npm using the configured Chinese
/// mainland registry mirror.
pub(crate) fn install_cli(
    id: HarnessId,
    settings: &AppSettings,
    tx: &Sender<InstallProgressEvent>,
) -> Result<()> {
    let package = package_for(id)?;
    let app_data_dir = default_app_data_dir();
    let npm_env = ensure_npm(settings, &app_data_dir, tx)?;

    let registry = if settings.npm_registry.trim().is_empty() {
        crate::types::DEFAULT_NPM_REGISTRY
    } else {
        settings.npm_registry.trim()
    };
    let args = build_npm_install_args(package, registry);

    let _ = tx.send(InstallProgressEvent::Stage {
        progress: 0.45,
        message: format!("正在通过 npm 安装 {package}..."),
    });
    let _ = tx.send(InstallProgressEvent::Log(format!(
        "执行: {} {}",
        npm_env.npm_path.display(),
        args.join(" ")
    )));

    let mut command = npm_command(&npm_env.npm_path);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut path_entries = vec![npm_env.node_bin_dir.clone()];
    if let Some(parent) = npm_env.npm_path.parent() {
        path_entries.push(parent.to_path_buf());
    }
    let path_value = prepend_path_entries(&path_entries, env::var_os("PATH"));
    command.env("PATH", path_value);

    if let Some(proxy) = settings
        .download_proxy
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        command.env("HTTP_PROXY", proxy);
        command.env("HTTPS_PROXY", proxy);
        command.env("http_proxy", proxy);
        command.env("https_proxy", proxy);
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "使用下载代理: {proxy}"
        )));
    }

    let mut child = command
        .spawn()
        .with_context(|| format!("无法启动 npm: {}", npm_env.npm_path.display()))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (line_tx, line_rx) = mpsc::channel::<String>();

    let stdout_handle = {
        let line_tx = line_tx.clone();
        thread::spawn(move || {
            if let Some(stdout) = stdout {
                for line in BufReader::new(stdout).lines().flatten() {
                    let _ = line_tx.send(format!("npm: {line}"));
                }
            }
        })
    };
    let stderr_handle = {
        let line_tx = line_tx.clone();
        thread::spawn(move || {
            if let Some(stderr) = stderr {
                for line in BufReader::new(stderr).lines().flatten() {
                    let _ = line_tx.send(format!("npm(stderr): {line}"));
                }
            }
        })
    };
    drop(line_tx);

    let mut log_count = 0usize;
    for line in line_rx {
        log_count += 1;
        let _ = tx.send(InstallProgressEvent::Log(line));
        if log_count % 2 == 1 {
            let progress = 0.48 + (log_count.min(30) as f32 / 30.0) * 0.42;
            let _ = tx.send(InstallProgressEvent::Stage {
                progress: progress.min(0.9),
                message: format!("正在安装 {package}（已输出 {log_count} 行日志）..."),
            });
        }
    }

    let _ = stdout_handle.join();
    let _ = stderr_handle.join();
    let status = child.wait().context("等待 npm 安装进程失败")?;

    if !status.success() {
        bail!("npm 安装失败（退出码: {:?}），请检查网络或镜像配置", status.code());
    }

    let _ = tx.send(InstallProgressEvent::Stage {
        progress: 0.95,
        message: "安装完成，正在验证可执行文件...".to_string(),
    });

    match harness::detect_harness(id) {
        crate::types::InstallStatus::Installed { version, path } => {
            let _ = tx.send(InstallProgressEvent::Finished { version, path });
        }
        _ => {
            let _ = tx.send(InstallProgressEvent::Failed(format!(
                "{package} 安装命令已成功，但未在 PATH 或常见全局目录中检测到 {}。请重启终端后重试检测。",
                id.display_name()
            )));
        }
    }
    Ok(())
}

/// Apply proxy environment variables for commands that do not use reqwest.
#[allow(dead_code)]
pub(crate) fn proxy_env_vars(proxy: Option<&str>) -> HashMap<String, String> {
    let mut vars = HashMap::new();
    if let Some(proxy) = proxy.map(str::trim).filter(|p| !p.is_empty()) {
        for key in ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"] {
            vars.insert(key.to_string(), proxy.to_string());
        }
    }
    vars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_correct() {
        assert_eq!(
            package_for(HarnessId::ClaudeCode).unwrap(),
            "@anthropic-ai/claude-code"
        );
        assert_eq!(package_for(HarnessId::Pi).unwrap(), "@earendil-works/pi-coding-agent");
        assert_eq!(package_for(HarnessId::CodexCli).unwrap(), "@openai/codex");
        assert!(package_for(HarnessId::ClaudeDesktop).is_err());
        assert!(package_for(HarnessId::CodexDesktop).is_err());
    }

    #[test]
    fn npm_install_args_use_registry_flag() {
        let args = build_npm_install_args("@openai/codex", "https://registry.npmmirror.com");
        assert_eq!(
            args,
            vec![
                "install",
                "-g",
                "@openai/codex",
                "--registry=https://registry.npmmirror.com"
            ]
        );
    }

    #[test]
    fn npm_install_args_fallback_to_default_registry() {
        let args = build_npm_install_args("@openai/codex", "  ");
        assert_eq!(
            args.last().unwrap(),
            &format!("--registry={}", crate::types::DEFAULT_NPM_REGISTRY)
        );
    }

    #[test]
    fn prepend_path_places_runtime_first_and_removes_duplicates() {
        let runtime = PathBuf::from("/opt/node/bin");
        let system = PathBuf::from("/usr/bin");
        let existing = env::join_paths([&system, &runtime]).unwrap();
        let combined = prepend_path_entries(&[runtime.clone()], Some(existing));
        let parts: Vec<PathBuf> = env::split_paths(&combined).collect();
        assert_eq!(parts[0], runtime);
        assert_eq!(parts[1], system);
        assert_eq!(parts.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn find_npm_in_dirs_finds_executable() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let npm = dir.join("npm");
        fs::write(&npm, "#!/bin/sh\necho npm 10.0.0\n").unwrap();
        fs::set_permissions(&npm, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(find_npm_in_dirs(&[dir.clone()]), Some(npm));

        let empty = tempfile::tempdir().unwrap();
        assert_eq!(find_npm_in_dirs(&[empty.path().to_path_buf()]), None);
    }

    #[test]
    fn proxy_env_vars_only_set_when_proxy_present() {
        assert!(proxy_env_vars(None).is_empty());
        assert!(proxy_env_vars(Some("  ")).is_empty());
        let vars = proxy_env_vars(Some("http://127.0.0.1:7890"));
        assert_eq!(vars.get("HTTPS_PROXY").unwrap(), "http://127.0.0.1:7890");
        assert_eq!(vars.get("http_proxy").unwrap(), "http://127.0.0.1:7890");
    }
}
