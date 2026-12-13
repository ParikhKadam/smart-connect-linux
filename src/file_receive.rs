//! Files the phone sends to this PC from Smart Connect's **File share** (service 2, `cmd 2`).
//!
//! The phone zips what the user picked, starts a short-lived HTTPS server and announces its `port`
//! and certificate `fingerprint` in a `FileExSendData`: the same offer as a clipboard image, with
//! another `serviceId` (the clipboard's is 9, see [`crate::clipboard`]; the File share button's was
//! observed as 0). Any file type, any size, one or many: the zip is streamed to disk and unpacked
//! into the receive folder ([`smartconnect_fex::client::pull_to_dir`]), never held in memory.
//!
//! Files land in `<Downloads>/Smart Connect/` (the XDG download folder; `SMARTCONNECT_RECEIVE_DIR`
//! overrides it). Nothing is overwritten, nothing is opened or made executable.

use std::ffi::OsString;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use smartconnect_fex::client::Offer;
use tracing::{info, warn};

use crate::notifications::Notifier;

/// The largest transfer accepted unless `SMARTCONNECT_RECEIVE_MAX_BYTES` says otherwise.
const DEFAULT_MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;

/// A service 2 message from the phone. Acts on a `cmd 2` offer that is not a clipboard image;
/// anything else is ignored.
pub fn on_file_ex(phone: IpAddr, data: &Value, notifier: Option<Arc<Notifier>>) {
    if data.get("cmd").and_then(Value::as_i64) != Some(2) || data.get("serviceId").and_then(Value::as_i64) == Some(crate::clipboard::SERVICE_CLIPBOARD) {
        return;
    }
    let port = data.get("port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0);
    let fingerprint = data.get("fingerprint").and_then(Value::as_str).filter(|f| !f.is_empty());
    let (Some(port), Some(fingerprint)) = (port, fingerprint) else {
        warn!("file receive: the phone's offer has no port or fingerprint");
        return;
    };
    let offer = Offer {
        host: phone,
        port,
        fingerprint: fingerprint.to_owned(),
        token: data.get("token").and_then(Value::as_str).unwrap_or_default().to_owned(),
    };
    tokio::spawn(async move {
        let dir = receive_dir();
        let limit = max_bytes(&dir);
        match smartconnect_fex::client::pull_to_dir(&offer, &dir, limit).await {
            Ok(got) => {
                let total: u64 = got.files.iter().map(|f| f.size).sum();
                info!(files = got.files.len(), bytes = total, "file receive: saved the phone's files");
                if let Some(n) = notifier {
                    let body = match got.files.as_slice() {
                        [one] => format!("{} ({}) saved to {}", file_name(&one.path), human_size(one.size), dir.display()),
                        many => format!("{} files ({}) saved to {}", many.len(), human_size(total), dir.display()),
                    };
                    n.notify_local("Received from your phone", &body).await;
                }
            }
            Err(e) => {
                warn!("file receive: {e:#}");
                if let Some(n) = notifier {
                    n.notify_local("Couldn't receive the file from your phone", &format!("{e:#}")).await;
                }
            }
        }
    });
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The folder received files go to.
pub fn receive_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SMARTCONNECT_RECEIVE_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    let user_dirs = std::fs::read_to_string(config.join("user-dirs.dirs")).ok();
    download_dir_from(std::env::var_os("XDG_DOWNLOAD_DIR"), &home, user_dirs.as_deref()).join("Smart Connect")
}

/// The XDG download folder: `$XDG_DOWNLOAD_DIR`, else the `XDG_DOWNLOAD_DIR` line of
/// `user-dirs.dirs`, else `~/Downloads`.
fn download_dir_from(env: Option<OsString>, home: &Path, user_dirs: Option<&str>) -> PathBuf {
    if let Some(d) = env.map(PathBuf::from).filter(|d| d.is_absolute()) {
        return d;
    }
    let from_file = user_dirs.and_then(|text| {
        text.lines().find_map(|line| {
            let value = line.trim().strip_prefix("XDG_DOWNLOAD_DIR=")?.trim().trim_matches('"');
            let path = match value.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(value),
            };
            path.is_absolute().then_some(path)
        })
    });
    from_file.unwrap_or_else(|| home.join("Downloads"))
}

/// The most this transfer may be: the configured cap, and what the disk has free.
fn max_bytes(dir: &Path) -> u64 {
    let cap = std::env::var("SMARTCONNECT_RECEIVE_MAX_BYTES").ok().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_MAX_BYTES);
    match free_bytes(dir) {
        // The zip is on disk next to the files it holds, so a transfer needs about twice its size.
        Some(free) => cap.min(free / 2),
        None => cap,
    }
}

/// Free space on the filesystem holding `dir` (or its nearest existing parent).
fn free_bytes(dir: &Path) -> Option<u64> {
    let mut at = dir;
    while !at.exists() {
        at = at.parent()?;
    }
    let c = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(at.as_os_str())).ok()?;
    // SAFETY: statvfs is plain old data; all-zero bytes are a valid value.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a valid NUL-terminated path and `st` is a properly sized, writable statvfs.
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    Some(st.f_bavail as u64 * st.f_frsize as u64)
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_folder_lookup() {
        let home = Path::new("/home/u");
        assert_eq!(download_dir_from(None, home, None), PathBuf::from("/home/u/Downloads"));
        let file = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n";
        assert_eq!(download_dir_from(None, home, Some(file)), PathBuf::from("/home/u/Téléchargements"));
        assert_eq!(download_dir_from(None, home, Some("XDG_DOWNLOAD_DIR=\"/data/dl\"")), PathBuf::from("/data/dl"));
        // A relative value is ignored; the environment wins over the file.
        assert_eq!(download_dir_from(None, home, Some("XDG_DOWNLOAD_DIR=\"dl\"")), PathBuf::from("/home/u/Downloads"));
        assert_eq!(download_dir_from(Some("/x/dl".into()), home, Some(file)), PathBuf::from("/x/dl"));
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn only_non_clipboard_cmd_2_offers_are_taken() {
        // Not a runtime test of the transfer: the filter must ignore clipboard offers and other commands
        // without needing a tokio runtime (it returns before spawning).
        let ip: IpAddr = "192.168.1.35".parse().unwrap();
        on_file_ex(ip, &serde_json::json!({ "cmd": 2, "serviceId": 9, "port": 5, "fingerprint": "ab" }), None);
        on_file_ex(ip, &serde_json::json!({ "cmd": 1, "serviceId": 0, "port": 5, "fingerprint": "ab" }), None);
        on_file_ex(ip, &serde_json::json!({ "cmd": 2, "serviceId": 0 }), None);
    }
}
