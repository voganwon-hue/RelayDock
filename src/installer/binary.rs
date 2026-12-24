use super::{build_client, default_app_data_dir, download_to_file};
use crate::types::{AppSettings, HarnessId, InstallProgressEvent};
use anyhow::{bail, Context, Result};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

#[cfg(target_os = "macos")]
const CODEX_MACOS_BUNDLE_ID: &str = "com.openai.codex";

#[cfg(target_os = "macos")]
const CODEX_MACOS_APPCAST_ARM64: &str =
    "https://persistent.oaistatic.com/codex-app-prod/appcast.xml";
#[cfg(target_os = "macos")]
const CODEX_MACOS_APPCAST_X64: &str =
    "https://persistent.oaistatic.com/codex-app-prod/appcast-x64.xml";

/// Parse the primary `<enclosure url="...">` and optional `<sparkle:shortVersionString>`
/// from the first `<item>` in an OpenAI Sparkle appcast XML document.
///
/// Delta enclosures inside `<sparkle:deltas>` are ignored.
#[allow(dead_code)]
pub(crate) fn parse_sparkle_enclosure_url(xml: &str) -> Option<(String, Option<String>)> {
    let item_start = xml.find("<item>")?;
    let item_rest = &xml[item_start + "<item>".len()..];
    let item_end = item_rest.find("</item>").unwrap_or(item_rest.len());
    let item = &item_rest[..item_end];

    let version = extract_xml_tag_text(item, "sparkle:shortVersionString");

    // Strip `<sparkle:deltas>...</sparkle:deltas>` so we never match a delta enclosure.
    let before_deltas = match item.find("<sparkle:deltas") {
        Some(pos) => &item[..pos],
        None => item,
    };

    let enc_pos = before_deltas.find("<enclosure")?;
    let enc_rest = &before_deltas[enc_pos..];
    let enc_end = enc_rest.find('>')?;
    let enc_tag = &enc_rest[..enc_end];

    let url = extract_xml_attr(enc_tag, "url")?;
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return None;
    }
    Some((url, version))
}

fn extract_xml_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    let text = rest[..end].trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

fn extract_xml_attr(tag: &str, attr: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{attr}={quote}");
        if let Some(pos) = tag.find(&needle) {
            let rest = &tag[pos + needle.len()..];
            if let Some(end) = rest.find(quote) {
                let value = rest[..end].trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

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
                if cfg!(target_arch = "aarch64") {
                    "https://persistent.oaistatic.com/codex-app-prod/ChatGPT-arm64.msix"
                } else {
                    "https://persistent.oaistatic.com/codex-app-prod/ChatGPT-x64.msix"
                }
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

/// Resolve the live official download URL. On macOS, Codex Desktop is resolved
/// dynamically from OpenAI's official Sparkle appcast so both Apple Silicon and
/// Intel Macs track upstream rebrands (e.g. `ChatGPT-darwin-*.zip`) without 404s.
#[cfg(target_os = "macos")]
fn resolve_live_download_url(
    id: HarnessId,
    client: &reqwest::blocking::Client,
    tx: &Sender<InstallProgressEvent>,
) -> Result<String> {
    if id == HarnessId::CodexDesktop && env::var("RELAYDOCK_CODEX_DESKTOP_URL").is_err() {
        let appcast_url = if cfg!(target_arch = "x86_64") {
            CODEX_MACOS_APPCAST_X64
        } else {
            CODEX_MACOS_APPCAST_ARM64
        };
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "正在从官方 Appcast 解析最新 Codex 桌面端地址: {appcast_url}"
        )));
        if let Ok(resp) = client.get(appcast_url).send().and_then(|r| r.error_for_status()) {
            if let Ok(xml) = resp.text() {
                if let Some((enclosure_url, version)) = parse_sparkle_enclosure_url(&xml) {
                    if let Some(ver) = version {
                        let _ = tx.send(InstallProgressEvent::Log(format!(
                            "检测到官方最新版本: {ver}"
                        )));
                    }
                    return Ok(enclosure_url);
                }
            }
        }
        let _ = tx.send(InstallProgressEvent::Log(
            "Appcast 解析失败，回退到默认官方下载地址".to_string(),
        ));
    }
    download_url(id)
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
fn verify_macos_app_identity(id: HarnessId, app_path: &Path) -> Result<()> {
    if id != HarnessId::CodexDesktop {
        return Ok(());
    }
    let plist = app_path.join("Contents/Info.plist");
    let bundle_id = crate::harness::read_plist_string(&plist, "CFBundleIdentifier")
        .with_context(|| format!("无法读取应用 Bundle ID: {}", plist.display()))?;
    if bundle_id != CODEX_MACOS_BUNDLE_ID {
        bail!(
            "安装包应用身份不匹配（期望 {CODEX_MACOS_BUNDLE_ID}，实际 {bundle_id}），已拒绝安装"
        );
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn copy_macos_app_bundle(
    id: HarnessId,
    src_app: &Path,
    tx: &Sender<InstallProgressEvent>,
) -> Result<PathBuf> {
    verify_macos_app_identity(id, src_app)?;

    let app_name = if id == HarnessId::CodexDesktop {
        std::ffi::OsString::from("Codex.app")
    } else {
        src_app
            .file_name()
            .context("无法读取 .app 文件名")?
            .to_os_string()
    };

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
            .arg(src_app)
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
}

#[cfg(target_os = "macos")]
fn find_single_top_level_app(dir: &Path) -> Result<PathBuf> {
    let mut apps = Vec::new();
    for entry in std::fs::read_dir(dir).context("无法读取安装包目录内容")? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("app") && path.is_dir() {
            apps.push(path);
        }
    }
    match apps.len() {
        0 => bail!("安装包中未找到 .app 应用包"),
        1 => Ok(apps.remove(0)),
        n => bail!("安装包中包含 {n} 个顶层 .app，无法安全确定安装目标"),
    }
}

#[cfg(target_os = "macos")]
fn install_macos_archive(
    id: HarnessId,
    archive_path: &Path,
    tx: &Sender<InstallProgressEvent>,
) -> Result<PathBuf> {
    let is_zip = archive_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("zip"))
        .unwrap_or(false);

    if is_zip {
        let extract_dir =
            env::temp_dir().join(format!("relaydock-zip-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&extract_dir)
            .with_context(|| format!("无法创建临时解压目录: {}", extract_dir.display()))?;

        let _ = tx.send(InstallProgressEvent::Stage {
            progress: 0.92,
            message: "正在解压官方 ZIP 安装包...".to_string(),
        });
        let extract_res = (|| -> Result<PathBuf> {
            let out = Command::new("ditto")
                .args(["-x", "-k"])
                .arg(archive_path)
                .arg(&extract_dir)
                .output()
                .context("无法调用 ditto 解压 ZIP")?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                bail!("解压 ZIP 失败: {}", stderr.trim());
            }
            let src_app = find_single_top_level_app(&extract_dir)?;
            copy_macos_app_bundle(id, &src_app, tx)
        })();

        let _ = std::fs::remove_dir_all(&extract_dir);
        return extract_res;
    }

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
        .arg(archive_path)
        .output()
        .context("无法调用 hdiutil 挂载 DMG")?;
    if !attach.status.success() {
        let _ = std::fs::remove_dir_all(&mount_dir);
        let stderr = String::from_utf8_lossy(&attach.stderr);
        bail!("挂载 DMG 失败: {}", stderr.trim());
    }

    let install_result = (|| -> Result<PathBuf> {
        let src_app = find_single_top_level_app(&mount_dir)?;
        copy_macos_app_bundle(id, &src_app, tx)
    })();

    let _ = Command::new("hdiutil")
        .args(["detach", "-force"])
        .arg(&mount_dir)
        .output();
    let _ = std::fs::remove_dir_all(&mount_dir);

    install_result
}

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowsInstallerKind {
    AppxPackage,
    AppInstaller,
    Msi,
    Executable,
}

#[allow(dead_code)]
pub(crate) fn classify_windows_installer(path: &Path) -> WindowsInstallerKind {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("msix" | "msixbundle" | "appx" | "appxbundle") => WindowsInstallerKind::AppxPackage,
        Some("appinstaller") => WindowsInstallerKind::AppInstaller,
        Some("msi") => WindowsInstallerKind::Msi,
        _ => WindowsInstallerKind::Executable,
    }
}

#[allow(dead_code)]
pub(crate) fn ps_single_quote(value: &str) -> String {
    value.replace('\'', "''")
}

/// Extract the relative executable path below `app/` from an MSIX `AppxManifest.xml`.
/// Rejects path traversal and non-`.exe` targets.
#[allow(dead_code)]
pub(crate) fn parse_appx_manifest_executable(xml: &str) -> Option<String> {
    let mut rest = xml;
    while let Some(pos) = rest.find("<Application") {
        let after = &rest[pos..];
        let end = after.find('>')?;
        let tag = &after[..end];
        if let Some(raw_exec) = extract_xml_attr(tag, "Executable") {
            let normalized = raw_exec.replace('\\', "/");
            let parts: Vec<&str> = normalized.split('/').collect();
            if parts.len() >= 2
                && parts[0].eq_ignore_ascii_case("app")
                && parts[1..].iter().all(|p| !p.is_empty() && *p != "." && *p != "..")
            {
                let rel = parts[1..].join("/");
                if rel.to_ascii_lowercase().ends_with(".exe")
                    && !rel.chars().any(|c| matches!(c, '\r' | '\n' | '\t' | '"' | '%'))
                {
                    return Some(rel);
                }
            }
        }
        rest = &after[end + 1..];
    }
    None
}

#[cfg(any(target_os = "windows", test))]
enum WindowsInstallOutcome {
    Completed,
    LaunchedWizard,
}

#[cfg(target_os = "windows")]
fn start_windows_shell_open(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;

    let script = format!(
        "Start-Process -FilePath '{}'",
        ps_single_quote(&path.to_string_lossy())
    );
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .with_context(|| format!("无法调用系统安装向导打开: {}", path.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        if detail.is_empty() {
            bail!("无法启动安装程序: {}", path.display());
        }
        bail!("无法启动安装程序: {}: {}", path.display(), detail);
    }
    Ok(())
}

/// Portable fallback for Windows devices that block MSIX sideloading or lack App Installer:
/// extract `app/*` from the official MSIX ZIP into `%LOCALAPPDATA%\Programs\Codex` and
/// verify the entrypoint declared in `AppxManifest.xml`.
#[cfg(target_os = "windows")]
fn install_windows_msix_portable(
    msix_path: &Path,
    tx: &Sender<InstallProgressEvent>,
) -> Result<PathBuf> {
    use std::os::windows::process::CommandExt;

    let local = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| directories::BaseDirs::new().map(|d| d.data_local_dir().to_path_buf()))
        .context("无法定位 LOCALAPPDATA 目录")?;
    let target_dir = local.join("Programs").join("Codex");

    let _ = tx.send(InstallProgressEvent::Stage {
        progress: 0.95,
        message: "MSIX 注册受限，正在便携解压到用户目录...".to_string(),
    });

    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead('{msix}')
try {{
    $manifestEntry = $zip.Entries | Where-Object {{ $_.FullName -ieq 'AppxManifest.xml' }} | Select-Object -First 1
    if (-not $manifestEntry) {{ throw 'MSIX 中未找到 AppxManifest.xml' }}
    $reader = New-Object System.IO.StreamReader($manifestEntry.Open())
    try {{ $xml = $reader.ReadToEnd() }} finally {{ $reader.Dispose() }}
    [xml]$doc = $xml
    $ns = New-Object System.Xml.XmlNamespaceManager($doc.NameTable)
    $ns.AddNamespace('a', $doc.DocumentElement.NamespaceURI)
    $appNode = $doc.SelectSingleNode('//a:Applications/a:Application[@Executable]', $ns)
    if (-not $appNode) {{ throw 'AppxManifest.xml 中未找到 Application Executable' }}
    $execRel = ($appNode.GetAttribute('Executable') -replace '\\', '/')
    if (-not $execRel.ToLowerInvariant().StartsWith('app/')) {{ throw "不支持的入口路径: $execRel" }}
    $relExe = $execRel.Substring(4)
    $destRoot = '{target}'
    if (Test-Path -LiteralPath $destRoot) {{ Remove-Item -LiteralPath $destRoot -Recurse -Force }}
    New-Item -ItemType Directory -Force -Path $destRoot | Out-Null
    foreach ($entry in $zip.Entries) {{
        $norm = $entry.FullName -replace '\\', '/'
        if (-not $norm.ToLowerInvariant().StartsWith('app/')) {{ continue }}
        $sub = $norm.Substring(4)
        if ([string]::IsNullOrEmpty($sub) -or $sub.EndsWith('/')) {{ continue }}
        $outPath = Join-Path $destRoot ($sub -replace '/', '\')
        $outDir = Split-Path -Parent $outPath
        if (-not (Test-Path -LiteralPath $outDir)) {{ New-Item -ItemType Directory -Force -Path $outDir | Out-Null }}
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $outPath, $true)
    }}
    Write-Output "PORTABLE_EXE=$(Join-Path $destRoot ($relExe -replace '/', '\'))"
}} finally {{
    $zip.Dispose()
}}"#,
        msix = ps_single_quote(&msix_path.to_string_lossy()),
        target = ps_single_quote(&target_dir.to_string_lossy()),
    );

    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("无法调用 PowerShell 解压 MSIX")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("便携解压 MSIX 失败: {}", stderr.trim());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let exe_path = stdout
        .lines()
        .find_map(|line| line.trim().strip_prefix("PORTABLE_EXE="))
        .map(PathBuf::from)
        .context("便携解压完成但未返回可执行文件路径")?;
    if !exe_path.is_file() {
        bail!("便携解压后未找到入口程序: {}", exe_path.display());
    }
    let _ = tx.send(InstallProgressEvent::Log(format!(
        "已通过便携模式安装到 {}",
        exe_path.display()
    )));
    Ok(exe_path)
}

#[cfg(target_os = "windows")]
fn install_windows_package(
    id: HarnessId,
    path: &Path,
    tx: &Sender<InstallProgressEvent>,
) -> Result<WindowsInstallOutcome> {
    use std::os::windows::process::CommandExt;

    match classify_windows_installer(path) {
        WindowsInstallerKind::AppxPackage => {
            let _ = tx.send(InstallProgressEvent::Stage {
                progress: 0.94,
                message: "正在安装 MSIX 应用包...".to_string(),
            });
            let script = format!(
                "Add-AppxPackage -Path '{}'",
                ps_single_quote(&path.to_string_lossy())
            );
            let output = Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    &script,
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();

            match output {
                Ok(out) if out.status.success() => {
                    let _ = tx.send(InstallProgressEvent::Log(format!(
                        "MSIX 应用包安装完成: {}",
                        path.display()
                    )));
                    Ok(WindowsInstallOutcome::Completed)
                }
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    let _ = tx.send(InstallProgressEvent::Log(format!(
                        "Add-AppxPackage 未直接完成（{}），尝试打开系统 App Installer 向导...",
                        if stderr.is_empty() {
                            format!("退出码 {:?}", out.status.code())
                        } else {
                            stderr.clone()
                        }
                    )));
                    if start_windows_shell_open(path).is_ok() {
                        return Ok(WindowsInstallOutcome::LaunchedWizard);
                    }
                    if id == HarnessId::CodexDesktop {
                        let _ = tx.send(InstallProgressEvent::Log(
                            "无法打开系统 App Installer，自动切换便携模式解压安装..."
                                .to_string(),
                        ));
                        install_windows_msix_portable(path, tx)?;
                        return Ok(WindowsInstallOutcome::Completed);
                    }
                    bail!(
                        "MSIX 安装失败（{}），且无法打开系统安装向导",
                        if stderr.is_empty() {
                            "未知错误"
                        } else {
                            &stderr
                        }
                    );
                }
                Err(err) => {
                    let _ = tx.send(InstallProgressEvent::Log(format!(
                        "无法调用 PowerShell 执行 Add-AppxPackage（{err}），尝试打开系统安装向导..."
                    )));
                    start_windows_shell_open(path)?;
                    Ok(WindowsInstallOutcome::LaunchedWizard)
                }
            }
        }
        WindowsInstallerKind::AppInstaller => {
            start_windows_shell_open(path)?;
            Ok(WindowsInstallOutcome::LaunchedWizard)
        }
        WindowsInstallerKind::Msi => {
            Command::new("msiexec")
                .arg("/i")
                .arg(path)
                .spawn()
                .with_context(|| format!("无法启动 MSI 安装程序: {}", path.display()))?;
            Ok(WindowsInstallOutcome::LaunchedWizard)
        }
        WindowsInstallerKind::Executable => {
            Command::new(path)
                .spawn()
                .with_context(|| format!("无法启动安装程序: {}", path.display()))?;
            Ok(WindowsInstallOutcome::LaunchedWizard)
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn open_installer(path: &Path) -> Result<()> {
    let _ = path;
    bail!("当前平台暂不支持自动打开桌面端安装包");
}

#[cfg(any(target_os = "windows", test))]
fn report_windows_install(
    outcome: WindowsInstallOutcome,
    tx: &Sender<InstallProgressEvent>,
    detect: impl FnOnce() -> crate::types::InstallStatus,
) -> Result<()> {
    match outcome {
        WindowsInstallOutcome::Completed => {
            let _ = tx.send(InstallProgressEvent::Stage {
                progress: 0.98,
                message: "正在验证安装结果...".to_string(),
            });
            match detect() {
                crate::types::InstallStatus::Installed { version, path } => {
                    let _ = tx.send(InstallProgressEvent::Finished { version, path });
                    Ok(())
                }
                _ => {
                    bail!("安装包已执行完成，但暂未检测到应用，请点击「重新检测」");
                }
            }
        }
        WindowsInstallOutcome::LaunchedWizard => {
            // The wizard runs independently and may still be waiting for consent.
            let _ = tx.send(InstallProgressEvent::WizardOpened);
            Ok(())
        }
    }
}

/// Download a desktop app installer with progress reporting and install it.
pub(crate) fn install_desktop(
    id: HarnessId,
    settings: &AppSettings,
    tx: &Sender<InstallProgressEvent>,
) -> Result<()> {
    let client = build_client(settings.download_proxy.as_deref())?;

    #[cfg(target_os = "macos")]
    let url = resolve_live_download_url(id, &client, tx)?;
    #[cfg(not(target_os = "macos"))]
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

    #[cfg(target_os = "macos")]
    if has_cached {
        let _ = tx.send(InstallProgressEvent::Log(format!(
            "检测到已下载的安装包缓存，跳过下载直接安装: {}",
            dest.display()
        )));
        match install_macos_archive(id, &dest, tx) {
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
        let installed_app = install_macos_archive(id, &dest, tx)?;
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

    #[cfg(target_os = "windows")]
    {
        let _ = tx.send(InstallProgressEvent::Stage {
            progress: 0.94,
            message: "下载完成，正在启动安装程序...".to_string(),
        });
        let outcome = install_windows_package(id, &dest, tx)?;
        report_windows_install(outcome, tx, || crate::harness::detect_harness(id))
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        open_installer(&dest)?;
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
    fn launched_wizard_does_not_require_an_installed_app() {
        let (tx, rx) = std::sync::mpsc::channel();
        report_windows_install(
            WindowsInstallOutcome::LaunchedWizard,
            &tx,
            || panic!("must not check before the wizard completes"),
        )
        .unwrap();
        assert!(matches!(rx.try_recv(), Ok(InstallProgressEvent::WizardOpened)));
    }

    #[test]
    fn completed_package_still_requires_detection() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let result = report_windows_install(WindowsInstallOutcome::Completed, &tx, || {
            crate::types::InstallStatus::NotInstalled
        });
        assert!(result.is_err());
    }

    #[test]
    fn file_name_extraction_handles_queries_and_unsafe_chars() {
        assert_eq!(
            file_name_from_url(
                "https://example.com/path/Claude.dmg?token=abc#x",
                HarnessId::ClaudeDesktop
            ),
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

    #[test]
    fn classifies_windows_installer_extensions() {
        assert_eq!(
            classify_windows_installer(Path::new("C:\\downloads\\ChatGPT-x64.msix")),
            WindowsInstallerKind::AppxPackage
        );
        assert_eq!(
            classify_windows_installer(Path::new("C:\\downloads\\Bundle.MSIXBUNDLE")),
            WindowsInstallerKind::AppxPackage
        );
        assert_eq!(
            classify_windows_installer(Path::new("C:\\downloads\\Codex.appinstaller")),
            WindowsInstallerKind::AppInstaller
        );
        assert_eq!(
            classify_windows_installer(Path::new("C:\\downloads\\Setup.msi")),
            WindowsInstallerKind::Msi
        );
        assert_eq!(
            classify_windows_installer(Path::new("C:\\downloads\\Claude-Setup-x64.exe")),
            WindowsInstallerKind::Executable
        );
    }

    #[test]
    fn escapes_powershell_single_quotes() {
        assert_eq!(
            ps_single_quote("C:\\Users\\O'Brien\\ChatGPT-x64.msix"),
            "C:\\Users\\O''Brien\\ChatGPT-x64.msix"
        );
    }

    #[test]
    fn parses_sparkle_appcast_primary_enclosure_and_ignores_deltas() {
        let xml = r#"<?xml version='1.0' encoding='utf-8'?>
<rss xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle" version="2.0">
  <channel>
    <item>
      <sparkle:shortVersionString>26.1218.51550</sparkle:shortVersionString>
      <enclosure url="https://persistent.oaistatic.com/codex-app-prod/ChatGPT-darwin-arm64-26.1218.51550.zip" length="746947955" />
      <sparkle:deltas>
        <enclosure url="https://persistent.oaistatic.com/codex-app-prod/ChatGPT48034-47485-arm64.delta" />
      </sparkle:deltas>
    </item>
  </channel>
</rss>"#;
        let (url, version) = parse_sparkle_enclosure_url(xml).expect("should parse");
        assert_eq!(
            url,
            "https://persistent.oaistatic.com/codex-app-prod/ChatGPT-darwin-arm64-26.1218.51550.zip"
        );
        assert_eq!(version.as_deref(), Some("26.1218.51550"));
    }

    #[test]
    fn parses_appx_manifest_executable_safely() {
        let xml = r#"<Package><Applications><Application Id="App" Executable="app/ChatGPT.exe" EntryPoint="Windows.FullTrustApplication" /></Applications></Package>"#;
        assert_eq!(
            parse_appx_manifest_executable(xml).as_deref(),
            Some("ChatGPT.exe")
        );

        let unsafe_xml = r#"<Package><Applications><Application Id="App" Executable="app/../evil.exe" /></Applications></Package>"#;
        assert!(parse_appx_manifest_executable(unsafe_xml).is_none());
    }
}
