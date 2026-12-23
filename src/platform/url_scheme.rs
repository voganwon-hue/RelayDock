use anyhow::Result;

/// Extract the first `relaydock://...` deep link from process arguments.
pub fn extract_deeplink_from_args<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let prefix = format!("{}://", crate::types::URL_SCHEME);
    for arg in args {
        let raw = arg.as_ref();
        let trimmed = raw.trim().trim_matches('"').trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(idx) = lower.find(&prefix) {
            return Some(trimmed[idx..].to_string());
        }
    }
    None
}

/// Register the `relaydock://` URL scheme for the current user if needed.
///
/// - Windows: writes per-user registry entries under
///   `HKCU\Software\Classes\relaydock` pointing at the current executable.
/// - macOS: handled by the app bundle's `Info.plist`; this is a no-op that
///   still succeeds when running from a `.app` bundle (and when running from
///   a dev build, so local testing keeps working).
pub fn register_url_scheme_if_needed() -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        register_windows_scheme()
    }

    #[cfg(target_os = "macos")]
    {
        // Nothing to do: LaunchServices reads CFBundleURLTypes from Info.plist.
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn register_windows_scheme() -> Result<()> {
    use anyhow::{Context, bail};
    use std::process::Command;

    let exe = std::env::current_exe().context("failed to locate current executable")?;
    let exe_str = exe.to_string_lossy();
    let command_value = format!("\"{exe_str}\" \"%1\"");

    let base_key = format!(
        "HKCU\\Software\\Classes\\{}",
        crate::types::URL_SCHEME
    );
    let command_key = format!("{base_key}\\shell\\open\\command");

    let run_reg = |args: &[&str]| -> Result<()> {
        let status = Command::new("reg")
            .args(args)
            .status()
            .context("failed to run reg.exe")?;
        if !status.success() {
            bail!("reg.exe failed with status {status}: {args:?}");
        }
        Ok(())
    };

    // Query first to avoid unnecessary writes on every launch.
    let already_registered = Command::new("reg")
        .args(["query", &command_key, "/ve"])
        .output()
        .map(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).contains(&command_value)
        })
        .unwrap_or(false);
    if already_registered {
        return Ok(());
    }

    run_reg(&[
        "add",
        &base_key,
        "/ve",
        "/d",
        "URL:RelayDock Protocol",
        "/f",
    ])?;
    run_reg(&["add", &base_key, "/v", "URL Protocol", "/d", "", "/f"])?;
    run_reg(&[
        "add",
        &command_key,
        "/ve",
        "/d",
        &command_value,
        "/f",
    ])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_deeplink_basic() {
        let args = vec![
            "/Applications/RelayDock.app/Contents/MacOS/RelayDock",
            "relaydock://import?v=1&data=abc",
        ];
        assert_eq!(
            extract_deeplink_from_args(args).as_deref(),
            Some("relaydock://import?v=1&data=abc")
        );
    }

    #[test]
    fn extracts_deeplink_with_quotes_and_prefix_args() {
        let args = vec![
            "RelayDock.exe".to_string(),
            "\"relaydock://import?v=1&data=xyz\"".to_string(),
        ];
        assert_eq!(
            extract_deeplink_from_args(args).as_deref(),
            Some("relaydock://import?v=1&data=xyz")
        );

        let args = ["--url=relaydock://import?v=1&data=xyz"];
        assert_eq!(
            extract_deeplink_from_args(args).as_deref(),
            Some("relaydock://import?v=1&data=xyz")
        );
    }

    #[test]
    fn scheme_match_is_case_insensitive() {
        let args = ["RelayDock://import?v=1&data=abc"];
        assert_eq!(
            extract_deeplink_from_args(args).as_deref(),
            Some("RelayDock://import?v=1&data=abc")
        );
    }

    #[test]
    fn returns_none_for_unrelated_args() {
        let args = vec!["RelayDock", "--debug", "https://example.com"];
        assert_eq!(extract_deeplink_from_args(args), None);
        assert_eq!(extract_deeplink_from_args(Vec::<String>::new()), None);
    }

    #[test]
    fn register_url_scheme_succeeds() {
        assert!(register_url_scheme_if_needed().is_ok());
    }
}
