use super::CURRENT;
use anyhow::{Context, Result, ensure};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tempfile::TempDir;

pub struct PreparedUpdate {
    staging: TempDir,
    target: PathBuf,
}

fn target_path() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    if cfg!(target_os = "macos") {
        ensure!(
            exe.ends_with("Contents/MacOS/RelayDock"),
            "请从已安装的 RelayDock.app 中更新"
        );
        let bundle = exe.ancestors().nth(3).context("找不到应用目录")?;
        ensure!(
            bundle.extension().is_some_and(|s| s == "app"),
            "无法识别应用目录"
        );
        Ok(bundle.to_owned())
    } else {
        ensure!(
            cfg!(all(windows, target_arch = "x86_64")),
            "当前平台不支持应用内更新"
        );
        Ok(exe)
    }
}

fn asset(version: &str) -> Result<String> {
    let next = Version::parse(version)?;
    ensure!(
        next.pre.is_empty() && next.cmp_precedence(&Version::parse(CURRENT)?).is_gt(),
        "更新版本无效"
    );
    let (platform, ext) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => ("macos-arm64", "dmg"),
        ("macos", "x86_64") => ("macos-x86_64", "dmg"),
        ("windows", "x86_64") => ("windows-x86_64", "zip"),
        _ => anyhow::bail!("当前平台不支持应用内更新"),
    };
    Ok(format!("RelayDock-{platform}-v{next}.{ext}"))
}

fn verified_copy(
    mut reader: impl Read,
    mut output: impl Write,
    sums: &str,
    name: &str,
) -> Result<()> {
    let expected = sums
        .lines()
        .find_map(|line| {
            let (hash, file) = line.split_once("  ")?;
            (file == name && hash.len() == 64).then_some(hash)
        })
        .context("找不到此安装包的校验值")?;
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    let mut total = 0;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n;
        ensure!(total <= 512 * 1024 * 1024, "安装包过大");
        hash.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
    ensure!(
        total > 0
            && hash.finalize().iter().enumerate().all(|(i, b)| expected
                .get(i * 2..i * 2 + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                == Some(*b)),
        "安装包校验失败"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn unpack(package: &Path, stage: &Path) -> Result<()> {
    let mount = tempfile::tempdir()?;
    ensure!(
        Command::new("/usr/bin/hdiutil")
            .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
            .arg(mount.path())
            .arg(package)
            .output()?
            .status
            .success(),
        "无法挂载更新包"
    );
    let app = stage.join("RelayDock.app");
    let copy = Command::new("/usr/bin/ditto")
        .arg(mount.path().join("RelayDock.app"))
        .arg(&app)
        .output();
    let detached = Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(mount.path())
        .output();
    if !detached.is_ok_and(|out| out.status.success()) {
        let _ = mount.keep();
        anyhow::bail!("无法卸载更新镜像");
    }
    ensure!(
        copy?.status.success() && app.join("Contents/MacOS/RelayDock").is_file(),
        "无法解包更新"
    );
    ensure!(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(app)
            .output()?
            .status
            .success(),
        "应用签名校验失败"
    );
    Ok(())
}

#[cfg(windows)]
fn powershell(script: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut cmd =
        Command::new(PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    cmd.creation_flags(0x08000000)
        .args(["-NoProfile", "-NonInteractive", "-Command", script]);
    cmd
}

#[cfg(windows)]
fn unpack(package: &Path, stage: &Path) -> Result<()> {
    let out = powershell(
        r#"
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [IO.Compression.ZipFile]::OpenRead($env:RD_PACKAGE)
        try {
            $entry = $zip.GetEntry('RelayDock.exe')
            if (!$entry -or $entry.Length -gt 512MB) { throw 'Invalid archive' }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $env:RD_NEW)
        } finally { $zip.Dispose() }
    "#,
    )
    .env("RD_PACKAGE", package)
    .env("RD_NEW", stage.join("RelayDock.exe"))
    .output()?;
    ensure!(out.status.success(), "无法解压更新包");
    Ok(())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn unpack(_: &Path, _: &Path) -> Result<()> {
    anyhow::bail!("不支持此平台")
}

pub fn prepare(version: &str, proxy: Option<&str>) -> Result<PreparedUpdate> {
    let target = target_path()?;
    let name = asset(version)?;
    let staging = tempfile::Builder::new()
        .prefix(".relaydock-update-")
        .tempdir_in(target.parent().context("找不到安装目录")?)
        .context("安装目录不可写，请将应用移至可写目录")?;
    let mut builder = reqwest::blocking::Client::builder()
        .https_only(true)
        .user_agent(format!("RelayDock/{CURRENT}"))
        .timeout(Duration::from_secs(600));
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    let client = builder.build()?;
    let base = format!("{}/download/v{version}", super::RELEASES);
    let get = |file: &str| {
        client
            .get(format!("{base}/{file}"))
            .send()?
            .error_for_status()
    };
    let mut sums = String::new();
    get("SHA256SUMS.txt")
        .context("无法下载校验清单")?
        .take(65536)
        .read_to_string(&mut sums)?;
    let temp = tempfile::tempdir()?;
    let package = temp.path().join(&name);
    verified_copy(
        get(&name).context("无法下载更新包")?,
        fs::File::create(&package)?,
        &sums,
        &name,
    )?;
    unpack(&package, staging.path())?;
    Ok(PreparedUpdate { staging, target })
}

impl PreparedUpdate {
    pub fn install(self) -> Result<()> {
        let new = self.staging.path().join(if cfg!(windows) {
            "RelayDock.exe"
        } else {
            "RelayDock.app"
        });
        let backup = self
            .target
            .with_file_name(format!(".relaydock-old-{}", uuid::Uuid::new_v4()));
        let pid = std::process::id().to_string();
        #[cfg(windows)]
        let mut restart = powershell(
            r#"
            Wait-Process -Id $env:RD_PID -ErrorAction SilentlyContinue
            try {
                Start-Process -FilePath $env:RD_TARGET -ErrorAction Stop
                Remove-Item -LiteralPath $env:RD_BACKUP -Force
            } catch {
                [IO.File]::Replace($env:RD_BACKUP, $env:RD_TARGET, $null)
                Start-Process -FilePath $env:RD_TARGET
            }
        "#,
        );
        #[cfg(windows)]
        restart
            .env("RD_PID", pid)
            .env("RD_TARGET", &self.target)
            .env("RD_BACKUP", &backup);
        #[cfg(not(windows))]
        let mut restart = Command::new("/bin/sh");
        #[cfg(not(windows))]
        restart
            .args([
                "-c",
                r#"
                while kill -0 "$1" 2>/dev/null; do /bin/sleep 0.2; done
                if /usr/bin/open "$2"; then
                    /bin/rm -rf "$3"
                else
                    /bin/mv "$2" "$3.failed" && /bin/mv "$3" "$2" && /usr/bin/open "$2"
                fi
                "#,
                "relaydock",
                &pid,
            ])
            .arg(&self.target)
            .arg(&backup);
        replace(&self.target, &new, &backup, &mut restart)
    }
}

fn replace(target: &Path, new: &Path, backup: &Path, restart: &mut Command) -> Result<()> {
    fs::rename(target, backup).context("无法移动旧版，请检查安装目录权限")?;
    let result = fs::rename(new, target).and_then(|_| restart.spawn());
    if let Err(err) = result {
        if target.exists() {
            fs::rename(target, new)
                .with_context(|| format!("旧版已保留在 {}", backup.display()))?;
        }
        fs::rename(backup, target)
            .with_context(|| format!("请从 {} 恢复旧版", backup.display()))?;
        return Err(err).context("安装失败，已恢复旧版");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a local release bundle and disk image mounting"]
    fn unpack_local_bundle() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("test.dmg");
        let source = temp.path().join("source");
        fs::create_dir(&source).unwrap();
        assert!(
            Command::new("/usr/bin/ditto")
                .arg("target/release/RelayDock.app")
                .arg(source.join("RelayDock.app"))
                .status()
                .unwrap()
                .success()
        );
        // Match the ad-hoc signing step in packaging/macos/bundle.sh.
        assert!(
            Command::new("/usr/bin/codesign")
                .args(["--force", "--deep", "--sign", "-"])
                .arg(source.join("RelayDock.app"))
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("/usr/bin/hdiutil")
                .args(["create", "-srcfolder"])
                .arg(source)
                .arg(&package)
                .status()
                .unwrap()
                .success()
        );
        unpack(&package, temp.path()).unwrap();
    }

    #[test]
    fn checks_exact_asset_and_contents() {
        let sums = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  package";
        let mut out = vec![];
        verified_copy(&b"abc"[..], &mut out, sums, "package").unwrap();
        assert_eq!(out, b"abc");
        assert!(verified_copy(&b"abd"[..], vec![], sums, "package").is_err());
        assert!(verified_copy(&b"abc"[..], vec![], sums, "other").is_err());
        assert!(asset(CURRENT).is_err());
        assert!(asset("999.0.0-beta.1").is_err());
    }

    #[test]
    fn restart_spawn_failure_restores_existing_app() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("installed");
        let new = dir.path().join("new");
        let backup = dir.path().join("backup");
        fs::write(&target, "old").unwrap();
        fs::write(&new, "new").unwrap();
        assert!(
            replace(
                &target,
                &new,
                &backup,
                &mut Command::new(dir.path().join("absent"))
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(target).unwrap(), "old");
        assert!(!backup.exists());
    }
}
