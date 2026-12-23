use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use uuid::Uuid;

const IPC_FILE_NAME: &str = "ipc.json";
const CONNECT_TIMEOUT: Duration = Duration::from_millis(800);
const IO_TIMEOUT: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IpcInfo {
    port: u16,
    token: String,
    pid: u32,
}

pub enum InstanceCheck {
    Primary(SingleInstanceGuard),
    ForwardedToExisting,
}

pub struct SingleInstanceGuard {
    ipc_path: PathBuf,
    token: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        // Only remove the IPC file if it still belongs to this instance.
        if let Ok(raw) = fs::read_to_string(&self.ipc_path) {
            if let Ok(info) = serde_json::from_str::<IpcInfo>(raw.trim()) {
                if info.token == self.token {
                    let _ = fs::remove_file(&self.ipc_path);
                }
            }
        }
    }
}

/// Start (or connect to) the single-instance IPC listener.
///
/// Uses a loopback TCP socket described by `app_data_dir/ipc.json` so it works
/// identically on macOS and Windows without extra dependencies.
pub fn start_ipc_listener(
    app_data_dir: &Path,
    initial_url: Option<String>,
    tx: Sender<String>,
) -> Result<InstanceCheck> {
    fs::create_dir_all(app_data_dir)
        .with_context(|| format!("failed to create data directory {}", app_data_dir.display()))?;

    let ipc_path = app_data_dir.join(IPC_FILE_NAME);

    // Try to hand the URL off to an already running instance.
    if let Ok(raw) = fs::read_to_string(&ipc_path) {
        if let Ok(info) = serde_json::from_str::<IpcInfo>(raw.trim()) {
            if try_forward(&info, initial_url.as_deref()).is_some() {
                return Ok(InstanceCheck::ForwardedToExisting);
            }
        }
        // Stale or invalid IPC file: the previous process is gone.
        let _ = fs::remove_file(&ipc_path);
    }

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .context("failed to bind single-instance IPC listener on 127.0.0.1")?;
    let port = listener
        .local_addr()
        .context("failed to determine IPC listener address")?
        .port();
    let token = Uuid::new_v4().to_string();
    let info = IpcInfo {
        port,
        token: token.clone(),
        pid: std::process::id(),
    };
    write_ipc_info(&ipc_path, &info)?;

    listener
        .set_nonblocking(true)
        .context("failed to configure IPC listener")?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let token_thread = token.clone();
    let tx_thread = tx.clone();

    let thread = thread::Builder::new()
        .name("relaydock-ipc-listener".to_string())
        .spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        handle_connection(stream, &token_thread, &tx_thread);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(20)),
                }
            }
        })
        .context("failed to spawn IPC listener thread")?;

    if let Some(url) = initial_url {
        if !url.trim().is_empty() {
            let _ = tx.send(url);
        }
    }

    Ok(InstanceCheck::Primary(SingleInstanceGuard {
        ipc_path,
        token,
        stop,
        thread: Some(thread),
    }))
}

fn write_ipc_info(path: &Path, info: &IpcInfo) -> Result<()> {
    let json = serde_json::to_string_pretty(info).context("failed to serialize IPC info")?;
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp_path = PathBuf::from(tmp);
    fs::write(&tmp_path, json.as_bytes())
        .with_context(|| format!("failed to write {}", tmp_path.display()))?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("failed to write {}", path.display()));
    }
    Ok(())
}

fn try_forward(info: &IpcInfo, url: Option<&str>) -> Option<()> {
    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));

    let payload_url = url.unwrap_or("");
    let message = format!("{}\n{}\n", info.token, payload_url);
    stream.write_all(message.as_bytes()).ok()?;
    stream.flush().ok()?;
    let _ = stream.shutdown(Shutdown::Write);

    let mut reader = BufReader::new(stream);
    let mut ack = String::new();
    if reader.read_line(&mut ack).is_ok() && ack.trim() == "OK" {
        Some(())
    } else {
        None
    }
}

fn handle_connection(mut stream: TcpStream, expected_token: &str, tx: &Sender<String>) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let reader_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut reader = BufReader::new(reader_stream);

    let mut token_line = String::new();
    if reader.read_line(&mut token_line).is_err() {
        return;
    }
    let mut url_line = String::new();
    if reader.read_line(&mut url_line).is_err() {
        return;
    }

    if token_line.trim() != expected_token {
        let _ = stream.write_all(b"ERR\n");
        let _ = stream.flush();
        return;
    }

    if stream.write_all(b"OK\n").is_err() {
        return;
    }
    let _ = stream.flush();

    let url = url_line.trim();
    if !url.is_empty() {
        let _ = tx.send(url.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener as StdTcpListener;
    use std::sync::mpsc;

    fn read_ipc(dir: &Path) -> IpcInfo {
        let raw = fs::read_to_string(dir.join(IPC_FILE_NAME)).unwrap();
        serde_json::from_str(raw.trim()).unwrap()
    }

    #[test]
    fn primary_writes_ipc_and_drop_cleans_up() {
        let tmp = tempfile::tempdir().unwrap();
        let (tx, _rx) = mpsc::channel();
        let guard = match start_ipc_listener(tmp.path(), None, tx).unwrap() {
            InstanceCheck::Primary(guard) => guard,
            InstanceCheck::ForwardedToExisting => panic!("expected primary"),
        };
        let info = read_ipc(tmp.path());
        assert_ne!(info.port, 0);
        assert!(!info.token.is_empty());
        assert_eq!(info.pid, std::process::id());
        assert!(tmp.path().join(IPC_FILE_NAME).exists());
        drop(guard);
        assert!(!tmp.path().join(IPC_FILE_NAME).exists());
    }

    #[test]
    fn initial_url_is_sent_to_channel() {
        let tmp = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::channel();
        let url = "relaydock://import?v=1&data=abc".to_string();
        let _guard = match start_ipc_listener(tmp.path(), Some(url.clone()), tx).unwrap() {
            InstanceCheck::Primary(guard) => guard,
            InstanceCheck::ForwardedToExisting => panic!("expected primary"),
        };
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), url);
    }

    #[test]
    fn second_instance_forwards_url_to_first() {
        let tmp = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::channel();
        let _guard = match start_ipc_listener(tmp.path(), None, tx).unwrap() {
            InstanceCheck::Primary(guard) => guard,
            InstanceCheck::ForwardedToExisting => panic!("expected primary"),
        };

        let url = "relaydock://import?v=1&data=hello".to_string();
        let (tx2, _rx2) = mpsc::channel();
        let second = start_ipc_listener(tmp.path(), Some(url.clone()), tx2).unwrap();
        assert!(matches!(second, InstanceCheck::ForwardedToExisting));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), url);

        // A second launch without a URL still forwards (brings app to front).
        let (tx3, _rx3) = mpsc::channel();
        let third = start_ipc_listener(tmp.path(), None, tx3).unwrap();
        assert!(matches!(third, InstanceCheck::ForwardedToExisting));
    }

    #[test]
    fn stale_ipc_file_is_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        // Pick a free port, then release it so connecting is guaranteed refused.
        let listener = StdTcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let stale = IpcInfo {
            port,
            token: "stale-token".into(),
            pid: 999999,
        };
        write_ipc_info(&tmp.path().join(IPC_FILE_NAME), &stale).unwrap();

        let (tx, _rx) = mpsc::channel();
        let guard = match start_ipc_listener(tmp.path(), None, tx).unwrap() {
            InstanceCheck::Primary(guard) => guard,
            InstanceCheck::ForwardedToExisting => panic!("stale file should not forward"),
        };
        let info = read_ipc(tmp.path());
        assert_ne!(info.token, "stale-token");
        assert_ne!(info.port, port);
        drop(guard);
    }

    #[test]
    fn invalid_ipc_json_is_treated_as_stale() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(IPC_FILE_NAME), "not json").unwrap();
        let (tx, _rx) = mpsc::channel();
        let guard = match start_ipc_listener(tmp.path(), None, tx).unwrap() {
            InstanceCheck::Primary(guard) => guard,
            InstanceCheck::ForwardedToExisting => panic!("invalid file should not forward"),
        };
        let info = read_ipc(tmp.path());
        assert!(!info.token.is_empty());
        drop(guard);
    }

    #[test]
    fn wrong_token_is_rejected_and_cannot_inject_url() {
        let tmp = tempfile::tempdir().unwrap();
        let listener = StdTcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();

        let (server_tx, server_rx) = mpsc::channel();
        let server = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut token = String::new();
                let mut url = String::new();
                let _ = reader.read_line(&mut token);
                let _ = reader.read_line(&mut url);
                let ok = token.trim() == "expected-token";
                if ok {
                    let _ = server_tx.send(url.trim().to_string());
                    let _ = stream.write_all(b"OK\n");
                } else {
                    let _ = stream.write_all(b"ERR\n");
                }
            }
        });

        let ipc = IpcInfo {
            port,
            token: "wrong-token".into(),
            pid: 1,
        };
        write_ipc_info(&tmp.path().join(IPC_FILE_NAME), &ipc).unwrap();

        let (tx, _rx) = mpsc::channel();
        let result = start_ipc_listener(tmp.path(), Some("relaydock://evil".into()), tx).unwrap();
        server.join().unwrap();
        assert!(!server_rx.try_recv().is_ok());
        match result {
            InstanceCheck::Primary(guard) => {
                // Token rejected, so we became primary and overwrote the IPC file.
                let info = read_ipc(tmp.path());
                assert_ne!(info.token, "wrong-token");
                drop(guard);
            }
            InstanceCheck::ForwardedToExisting => panic!("wrong token must not forward"),
        }
    }
}
