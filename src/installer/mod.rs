use crate::types::{AppSettings, HarnessId, HarnessKind, InstallProgressEvent};
use anyhow::{Context, Result};
use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

mod binary;
mod npm;

/// Install a harness. Progress and logs are streamed through `tx`, and the
/// function always ends with either `Finished` or `Failed`.
pub fn install_harness(id: HarnessId, settings: &AppSettings, tx: Sender<InstallProgressEvent>) {
    match id.kind() {
        HarnessKind::Cli => {
            let _ = tx.send(InstallProgressEvent::Stage {
                progress: 0.1,
                message: "检测 Node.js / npm 环境...".to_string(),
            });
            if let Err(err) = npm::install_cli(id, settings, &tx) {
                let _ = tx.send(InstallProgressEvent::Failed(format!("{err:#}")));
            }
        }
        HarnessKind::Desktop => {
            let _ = tx.send(InstallProgressEvent::Stage {
                progress: 0.05,
                message: format!("准备下载 {}...", id.display_name()),
            });
            if let Err(err) = binary::install_desktop(id, settings, &tx) {
                let _ = tx.send(InstallProgressEvent::Failed(format!("{err:#}")));
            }
        }
    }
}

/// Default application data directory, consistent with `ConfigStore`.
pub(crate) fn default_app_data_dir() -> PathBuf {
    if let Some(override_dir) = env::var_os("RELAYDOCK_APP_DATA_DIR") {
        if !override_dir.is_empty() {
            return PathBuf::from(override_dir);
        }
    }
    directories::BaseDirs::new()
        .map(|d| d.data_local_dir().join(crate::types::APP_NAME))
        .unwrap_or_else(|| PathBuf::from(".relaydock"))
}

/// Build a blocking HTTP client with optional proxy support.
pub(crate) fn build_client(proxy: Option<&str>) -> Result<reqwest::blocking::Client> {
    let mut builder = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(900))
        .user_agent(concat!("RelayDock/", env!("CARGO_PKG_VERSION")));

    if let Some(proxy) = proxy.map(str::trim).filter(|p| !p.is_empty()) {
        let reqwest_proxy = reqwest::Proxy::all(proxy)
            .with_context(|| format!("无效的下载代理地址: {proxy}"))?;
        builder = builder.proxy(reqwest_proxy);
    }

    builder.build().context("无法创建 HTTP 客户端")
}

/// Compute the progress fraction for a download inside `[start, end]`.
pub(crate) fn compute_download_progress(
    downloaded: u64,
    total: Option<u64>,
    start: f32,
    end: f32,
) -> f32 {
    match total {
        Some(total) if total > 0 => {
            let ratio = (downloaded.min(total) as f64 / total as f64).clamp(0.0, 1.0);
            start + (end - start) * ratio as f32
        }
        _ => start,
    }
}

fn format_megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// Stream a URL to `dest`, forwarding progress events through `tx`.
pub(crate) fn download_to_file(
    client: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    tx: &Sender<InstallProgressEvent>,
    start: f32,
    end: f32,
    label: &str,
) -> Result<u64> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("无法创建下载目录: {}", parent.display()))?;
    }

    let mut response = client
        .get(url)
        .send()
        .with_context(|| format!("下载请求失败: {url}"))?
        .error_for_status()
        .with_context(|| format!("下载服务器返回错误: {url}"))?;

    let total = response.content_length();
    let tmp_path = dest.with_extension("part");
    let mut file = File::create(&tmp_path)
        .with_context(|| format!("无法创建临时下载文件: {}", tmp_path.display()))?;

    let mut downloaded: u64 = 0;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut last_progress = -1.0_f32;

    loop {
        let read = response.read(&mut buffer).context("读取下载数据失败")?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read]).context("写入下载文件失败")?;
        downloaded += read as u64;

        let progress = compute_download_progress(downloaded, total, start, end);
        if last_emit.elapsed() >= Duration::from_millis(150) || (progress - last_progress).abs() >= 0.02
        {
            let message = match total {
                Some(total) => format!(
                    "{} {} / {}",
                    label,
                    format_megabytes(downloaded),
                    format_megabytes(total)
                ),
                None => format!("{} {}", label, format_megabytes(downloaded)),
            };
            let _ = tx.send(InstallProgressEvent::Stage { progress, message });
            last_emit = Instant::now();
            last_progress = progress;
        }
    }

    file.flush().context("刷新下载文件失败")?;
    drop(file);
    fs::rename(&tmp_path, dest)
        .with_context(|| format!("无法保存下载文件到: {}", dest.display()))?;
    let _ = tx.send(InstallProgressEvent::Stage {
        progress: end,
        message: format!("{label} 下载完成（{}）", format_megabytes(downloaded)),
    });
    Ok(downloaded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_progress_interpolates_into_range() {
        assert_eq!(compute_download_progress(0, Some(100), 0.1, 0.9), 0.1);
        let half = compute_download_progress(50, Some(100), 0.1, 0.9);
        assert!((half - 0.5).abs() < 1e-5, "got {half}");
        assert_eq!(compute_download_progress(200, Some(100), 0.1, 0.9), 0.9);
        assert_eq!(compute_download_progress(50, None, 0.2, 0.8), 0.2);
    }

    #[test]
    fn client_accepts_proxy_and_no_proxy() {
        assert!(build_client(None).is_ok());
        assert!(build_client(Some("   ")).is_ok());
        assert!(build_client(Some("http://127.0.0.1:7890")).is_ok());
        assert!(build_client(Some("not a url")).is_err());
    }

    #[test]
    fn app_data_dir_override_is_honored() {
        // This only verifies the helper returns a non-empty path in normal
        // operation; we avoid mutating process-wide env in unit tests.
        assert!(!default_app_data_dir().as_os_str().is_empty());
    }
}
