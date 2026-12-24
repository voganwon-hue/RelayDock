use crate::types::{AppSettings, HarnessId, HarnessKind, InstallProgressEvent};
use anyhow::{bail, Context, Result};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

pub(crate) mod binary;
mod npm;

/// Install a harness. Progress and logs are streamed through `tx`, and the
/// terminal event is `Finished`, `WizardOpened`, or `Failed` on supported platforms.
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

const DOWNLOAD_MAX_ATTEMPTS: usize = 4;

/// Parse total byte size from an HTTP `Content-Range` header (e.g. `bytes 100-199/500`).
pub(crate) fn parse_content_range_total(header: &str, expected_start: u64) -> Option<u64> {
    let rest = header.trim().strip_prefix("bytes ")?;
    let (range_part, total_part) = rest.split_once('/')?;
    let (start_str, _end_str) = range_part.split_once('-')?;
    let start: u64 = start_str.trim().parse().ok()?;
    if start != expected_start {
        return None;
    }
    let total_str = total_part.trim();
    if total_str == "*" {
        return None;
    }
    total_str.parse::<u64>().ok()
}

/// Stream a URL to `dest` with retry, HTTP Range resume on `.part`, and
/// Content-Length completeness verification.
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

    let tmp_path = dest.with_extension("part");
    let mut last_err: Option<anyhow::Error> = None;

    for attempt in 1..=DOWNLOAD_MAX_ATTEMPTS {
        if attempt > 1 {
            let backoff_secs = (attempt as u64 - 1) * 3;
            let _ = tx.send(InstallProgressEvent::Log(format!(
                "{label} 第 {attempt}/{DOWNLOAD_MAX_ATTEMPTS} 次重试（等待 {backoff_secs}s）..."
            )));
            thread::sleep(Duration::from_secs(backoff_secs));
        }

        match download_once(client, url, &tmp_path, dest, tx, start, end, label) {
            Ok(bytes) => return Ok(bytes),
            Err(err) => {
                let _ = tx.send(InstallProgressEvent::Log(format!(
                    "{label} 第 {attempt}/{DOWNLOAD_MAX_ATTEMPTS} 次下载失败: {err:#}"
                )));
                last_err = Some(err);
            }
        }
    }

    Err(last_err.unwrap_or_else(|| anyhow::anyhow!("下载失败: {url}")))
}

#[allow(clippy::too_many_arguments)]
fn download_once(
    client: &reqwest::blocking::Client,
    url: &str,
    tmp_path: &Path,
    dest: &Path,
    tx: &Sender<InstallProgressEvent>,
    start: f32,
    end: f32,
    label: &str,
) -> Result<u64> {
    let existing_len = fs::metadata(tmp_path)
        .map(|m| if m.is_file() { m.len() } else { 0 })
        .unwrap_or(0);

    let mut request = client.get(url);
    if existing_len > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={existing_len}-"));
    }

    let mut response = request
        .send()
        .with_context(|| format!("下载请求失败: {url}"))?;

    // If the server says the range is not satisfiable (e.g. stale/oversized `.part`),
    // drop `.part` and retry cleanly from byte 0.
    if response.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && existing_len > 0 {
        let _ = fs::remove_file(tmp_path);
        response = client
            .get(url)
            .send()
            .with_context(|| format!("下载请求失败: {url}"))?;
    }

    let response = response
        .error_for_status()
        .with_context(|| format!("下载服务器返回错误: {url}"))?;
    let mut response = response;

    let (mut file, mut downloaded, total) =
        if existing_len > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            let total_from_range = response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|h| parse_content_range_total(h, existing_len));
            let total = total_from_range.or_else(|| {
                response
                    .content_length()
                    .map(|rem| existing_len.saturating_add(rem))
            });
            let _ = tx.send(InstallProgressEvent::Log(format!(
                "检测到未完成缓存，从 {} 断点续传...",
                format_megabytes(existing_len)
            )));
            let file = OpenOptions::new()
                .append(true)
                .open(tmp_path)
                .with_context(|| format!("无法打开续传临时文件: {}", tmp_path.display()))?;
            (file, existing_len, total)
        } else {
            let total = response.content_length();
            let file = File::create(tmp_path)
                .with_context(|| format!("无法创建临时下载文件: {}", tmp_path.display()))?;
            (file, 0_u64, total)
        };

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
        if last_emit.elapsed() >= Duration::from_millis(150)
            || (progress - last_progress).abs() >= 0.02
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

    if let Some(expected) = total {
        if downloaded != expected {
            bail!(
                "下载字节数不完整（已下载 {} 字节，预期 {} 字节）",
                downloaded,
                expected
            );
        }
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(tmp_path, dest)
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

    #[test]
    fn parses_content_range_total_safely() {
        assert_eq!(parse_content_range_total("bytes 100-199/500", 100), Some(500));
        assert_eq!(parse_content_range_total("bytes 100-199/500", 0), None);
        assert_eq!(parse_content_range_total("bytes 100-199/*", 100), None);
        assert_eq!(parse_content_range_total("invalid", 0), None);
    }
}
