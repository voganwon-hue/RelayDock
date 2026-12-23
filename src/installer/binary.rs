use super::{build_client, default_app_data_dir, download_to_file};
use crate::types::{AppSettings, HarnessId, InstallProgressEvent};
use anyhow::{bail, Context, Result};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

/// Official download locations for the desktop apps. They can be overridden
/// through environment variables (useful for enterprise mirrors and tests).
pub(crate) fn download_url(id: HarnessId) -> Result<String> {
    let env_override = match id {
        HarnessId::ClaudeDesktop => env::var("RELAYDOCK_CLAUDE_DESKTOP_URL").ok(),
        HarnessId::CodexDesktop => env::var("RELAYDOCK_CODEX_DESKTOP_URL").ok(),
        other => bail!("{} 不是桌面端 Harness", other.display_name()),
    };
    if let Some(url) = env_override
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
    {
        return Ok(url);
    }

    #[cfg(target_os = "macos")]
    {
        let url = match id {
            HarnessId::ClaudeDesktop => concat!(
                "https://storage.googleapis.com/",
                "osprey-downloads-c02f6a0d-347c-492b-a752-3e0651722e97",
                "/nest/Claude.dmg"
            ),
            HarnessId::CodexDesktop => {
                "https://persistent.oaistatic.com/codex-app-prod/Codex.dmg"
            }
            _ => unreachable!(),
        };
        Ok(url.to_string())
    }

    #[cfg(target_os = "windows")]
    {
        let url = match id {
            HarnessId::ClaudeDesktop => concat!(
                "https://storage.googleapis.com/",
                "osprey-downloads-c02f6a0d-347c-492b-a752-3e0651722e97",
                "/nest-win-x64/Claude-Setup-x64.exe"
            ),
            HarnessId::CodexDesktop => {
                "https://persistent.oaistatic.com/codex-app-prod/ChatGPT-x64.msix"
            }
            _ => unreachable!(),
        };
        Ok(url.to_string())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = id;
        bail!("当前平台暂不支持自动下载桌面端安装包")
    }
}

/// Derive a safe filename from a download URL.
pub(crate) fn file_name_from_url(url: &str, id: HarnessId) -> String {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let without_query = without_fragment.split('?').next().unwrap_or(without_fragment);
    let path_part = if let Some(scheme_pos) = without_query.find("://") {
        let rest = &without_query[scheme_pos + 3..];
        match rest.find('/') {
            Some(slash) => &rest[slash + 1..],
            None => "",
        }
    } else {
        without_query
    };
    let candidate = path_part
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");

    let safe: String = candidate
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();

    if safe.is_empty() || safe == "." || safe == ".." {
        let ext = if cfg!(target_os = "windows") {
            "exe"
        } else {
            "dmg"
        };
        format!("{}-installer.{}", id.as_str(), ext)
    } else {
        safe
    }
}

#[cfg(target_os = "macos")]
fn install_macos_dmg(
    dmg_path: &Path,
    tx: &Sender<InstallProgressEvent>,
) -> Result<PathBuf> {
    let mount_dir = env::temp_dir().join(format!("relaydock-dmg-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&mount_dir)
        .with_context(|| format!("无法创建临时挂载目录: {}", mount_dir.display()))?;

    let _ = tx.send(InstallProgressEvent::Stage {
        progress: 0.92,
        message: "正在挂载 DMG 镜像...".to_string(),
    });
    let attach = Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", "-mountpoint"])
        .arg(&mount_dir)
        .arg(dmg_path)
        .output()
        .context("无法调用 hdiutil 挂载 DMG")?;
    if !attach.status.success() {
        let _ = std::fs::remove_dir_all(&mount_dir);
        let stderr = String::from_utf8_lossy(&attach.stderr);
        bail!("挂载 DMG 失败: {}", stderr.trim());
    }

    let install_result = (|| -> Result<PathBuf> {
        // Locate the *.app bundle inside the mounted volume.
        let mut found_app: Option<PathBuf> = None;
        for entry in std::fs::read_dir(&mount_dir).context("无法读取 DMG 挂载内容")? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("app") && path.is_dir() {
                found_app = Some(path);
                break;
            }
        }
        let src_app = found_app.context("DMG 镜像中未找到 .app 应用包")?;
        let app_name = src_app
            .file_name()
            .context("无法读取 .app 文件名")?
            .to_os_string();

        let _ = tx.send(InstallProgressEvent::Stage {
            progress: 0.95,
            message: format!("正在安装 {} 到应用程序目录...", app_name.to_string_lossy()),
        });

        let system_target = PathBuf::from("/Applications").join(&app_name);
        let user_apps_dir = directories::BaseDirs::new()
            .map(|d| d.home_dir().join("Applications"))
            .unwrap_or_else(|| PathBuf::from("/Applications"));
        let user_target = user_apps_dir.join(&app_name);

        let try_ditto = |dest: &Path| -> Result<()> {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if dest.exists() {
                let _ = std::fs::remove_dir_all(dest);
            }
            let out = Command::new("ditto")
                .arg(&src_app)
                .arg(dest)
                .output()
                .context("无法调用 ditto 拷贝应用")?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                bail!("{}", stderr.trim());
            }
            // Clear quarantine attribute best-effort so macOS opens smoothly.
            let _ = Command::new("xattr")
                .args(["-dr", "com.apple.quarantine"])
                .arg(dest)
                .output();
            Ok(())
        };

        if try_ditto(&system_target).is_ok() {
            let _ = tx.send(InstallProgressEvent::Log(format!(
                "已安装到 {}",
                system_target.display()
            )));
            Ok(system_target)
        } else {
            try_ditto(&user_target).with_context(|| {
                format!(
                    "无法安装到 {} 或 {}",
                    system_target.display(),
                    user_target.display()
                )
            })?;
            let _ = tx.send(InstallProgressEvent::Log(format!(
                "已安装到 {}",
                user_target.display()
            )));
            Ok(user_target)
        }
    })();

    let _ = Command::new("hdiutil")
        .args(["detach", "-force"])
        .arg(&mount_dir)
        .output();
    let _ = std::fs::remove_dir_all(&mount_dir);

    install_result
}

#[cfg(not(target_os = "macos"))]
fn open_installer(path: &Path) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        Command::new(path)
            .spawn()
            .with_context(|| format!("无法启动安装程序: {}", path.display()))?;
        return Ok(());
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        bail!("当前平台暂不支持自动打开桌面端安装包");
    }
}

/// Download a desktop app installer with progress reporting and install it.
pub(crate) fn install_desktop(
    id: HarnessId,
    settings: &AppSettings,
    tx: &Sender<InstallProgressEvent>,
) -> Result<()> {
    let url = download_url(id)?;
    let app_data_dir = default_app_data_dir();
    let file_name = file_name_from_url(&url, id);
    let dest = app_data_dir.join("downloads").join(file_name);

    let _ = tx.send(InstallProgressEvent::Log(format!(
        "{} 下载地址: {url}",
        id.display_name()
    )));
    if let Some(proxy) = settings
        .download_proxy
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "使用下载代理: {proxy}"
        )));
    }

    let has_cached = std::fs::metadata(&dest)
        .map(|m| m.is_file() && m.len() > 1_000_000)
        .unwrap_or(false);

    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    if id == HarnessId::CodexDesktop {
        bail!("OpenAI 官方 Codex 桌面端仅支持 Apple Silicon (M 系列) Mac，不支持 Intel (x86_64) Mac，请使用 Codex CLI");
    }

    #[cfg(target_os = "macos")]
    if has_cached {
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "检测到已下载的安装包缓存，跳过下载直接安装: {}",
            dest.display()
        )));
        match install_macos_dmg(&dest, tx) {
            Ok(installed_app) => {
                let _ = tx.send(InstallProgressEvent::Stage {
                    progress: 0.98,
                    message: "正在验证安装结果...".to_string(),
                });
                match crate::harness::detect_harness(id) {
                    crate::types::InstallStatus::Installed { version, path } => {
                        let _ = tx.send(InstallProgressEvent::Finished { version, path });
                    }
                    _ => {
                        let _ = tx.send(InstallProgressEvent::Finished {
                            version: None,
                            path: installed_app,
                        });
                    }
                }
                return Ok(());
            }
            Err(err) => {
                let _ = tx.send(InstallProgressEvent::Log(format!(
                    "本地缓存安装失败（{err}），将重新下载..."
                )));
                let _ = std::fs::remove_file(&dest);
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    let need_download = !has_cached;
    #[cfg(target_os = "macos")]
    let need_download = true;

    if need_download {
        let client = build_client(settings.download_proxy.as_deref())?;
        let _ = tx.send(InstallProgressEvent::Stage {
            progress: 0.08,
            message: format!("正在下载 {} 安装包...", id.display_name()),
        });

        download_to_file(
            &client,
            &url,
            &dest,
            tx,
            0.08,
            0.90,
            &format!("下载 {}", id.display_name()),
        )?;
    } else {
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "复用已下载的安装包缓存: {}",
            dest.display()
        )));
    }

    #[cfg(target_os = "macos")]
    {
        let installed_app = install_macos_dmg(&dest, tx)?;
        let _ = tx.send(InstallProgressEvent::Stage {
            progress: 0.98,
            message: "正在验证安装结果...".to_string(),
        });
        match crate::harness::detect_harness(id) {
            crate::types::InstallStatus::Installed { version, path } => {
                let _ = tx.send(InstallProgressEvent::Finished { version, path });
            }
            _ => {
                let _ = tx.send(InstallProgressEvent::Finished {
                    version: None,
                    path: installed_app,
                });
            }
        }
        return Ok(());
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = tx.send(InstallProgressEvent::Stage {
            progress: 0.96,
            message: "下载完成，正在启动安装程序...".to_string(),
        });
        open_installer(&dest)?;
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "已启动安装程序，请按向导完成安装后点击「重新检测」: {}",
            dest.display()
        )));
        match crate::harness::detect_harness(id) {
            crate::types::InstallStatus::Installed { version, path } => {
                let _ = tx.send(InstallProgressEvent::Finished { version, path });
            }
            _ => {
                bail!("安装程序已打开，请在向导中完成安装后点击「重新检测」");
            }
        }
        Ok(())
    }
}

/// Prepare a destination path under `downloads/` (kept for testability).
#[allow(dead_code)]
pub(crate) fn download_destination(app_data_dir: &Path, url: &str, id: HarnessId) -> PathBuf {
    app_data_dir
        .join("downloads")
        .join(file_name_from_url(url, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_extraction_handles_queries_and_unsafe_chars() {
        assert_eq!(
            file_name_from_url("https://example.com/path/Claude.dmg?token=abc#x", HarnessId::ClaudeDesktop),
            "Claude.dmg"
        );
        assert_eq!(
            file_name_from_url("https://example.com/a/My Installer.exe", HarnessId::CodexDesktop),
            "My_Installer.exe"
        );
        assert_eq!(
            file_name_from_url("https://example.com/", HarnessId::ClaudeDesktop),
            if cfg!(target_os = "windows") {
                "claude_desktop-installer.exe"
            } else {
                "claude_desktop-installer.dmg"
            }
        );
        assert_eq!(
            file_name_from_url("https://example.com/..", HarnessId::CodexDesktop),
            if cfg!(target_os = "windows") {
                "codex_desktop-installer.exe"
            } else {
                "codex_desktop-installer.dmg"
            }
        );
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn download_urls_exist_for_desktop_apps() {
        let claude = download_url(HarnessId::ClaudeDesktop).unwrap();
        let codex = download_url(HarnessId::CodexDesktop).unwrap();
        assert!(claude.starts_with("https://"));
        assert!(codex.starts_with("https://"));
        assert!(download_url(HarnessId::ClaudeCode).is_err());
    }

    #[test]
    fn download_destination_joins_downloads_dir() {
        let dest = download_destination(
            Path::new("/tmp/relaydock"),
            "https://example.com/Claude.dmg",
            HarnessId::ClaudeDesktop,
        );
        assert_eq!(dest, Path::new("/tmp/relaydock/downloads/Claude.dmg"));
    }
}
