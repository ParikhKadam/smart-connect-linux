//! Phone audio on this PC over Bluetooth (A2DP): while a phone screen is streamed to the PC (app
//! streaming, Mobile desktop) the stream carries no audio, so the PC connects the phone's
//! Bluetooth audio instead and PipeWire plays it like any Bluetooth source.
//!
//! The phone must be paired with this PC once in the desktop's Bluetooth settings. Android routes
//! its media to a connected Bluetooth audio sink by itself. We only ever connect or disconnect the
//! phone's own audio profile: the adapter is never powered, scanned or paired from here, and a link
//! the user made themselves is left alone (we disconnect only what we connected).
//! `SMARTCONNECT_BT_AUDIO=0` turns the whole feature off.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use bluer::Uuid;
use tokio::time::timeout;
use tracing::{info, warn};

use crate::server::Daemon;

/// "Audio Source" (0x110A): a device that can play its audio on another one (a phone).
const AUDIO_SOURCE: Uuid = Uuid::from_u128(0x0000110a_0000_1000_8000_00805f9b34fb);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Set when this module made the Bluetooth connection, so only that one is dropped again.
static WE_CONNECTED: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    std::env::var("SMARTCONNECT_BT_AUDIO").map_or(true, |v| v != "0")
}

/// `true` when a Bluetooth device name is one of the paired phones' names (case-insensitive).
fn is_paired_name(names: &[String], candidate: &str) -> bool {
    let candidate = candidate.trim();
    !candidate.is_empty() && names.iter().any(|n| n.trim().eq_ignore_ascii_case(candidate))
}

/// Connects (`on`) or disconnects the phone's Bluetooth audio. Returns a status message.
pub async fn set(daemon: &Daemon, on: bool) -> Result<String> {
    if !enabled() {
        bail!("Bluetooth audio is off (SMARTCONNECT_BT_AUDIO=0)");
    }
    if !on && !WE_CONNECTED.load(Ordering::SeqCst) {
        return Ok("Bluetooth audio was not connected by Smart Connect; left as it is".into());
    }
    let names: Vec<String> = daemon
        .pairing
        .lock()
        .unwrap()
        .iter()
        .filter_map(|(_, p)| p.device_name.clone())
        .collect();
    let session = bluer::Session::new().await.context("opening BlueZ session (is bluetoothd running?)")?;
    let adapter = session.default_adapter().await.context("no Bluetooth adapter")?;
    // Never change adapter state (powering it on can make BlueZ reconnect other audio devices).
    if !adapter.is_powered().await.unwrap_or(false) {
        bail!("Bluetooth is off on this computer");
    }
    let mut phone = None;
    for addr in adapter.device_addresses().await? {
        let Ok(device) = adapter.device(addr) else { continue };
        if !device.is_paired().await.unwrap_or(false) {
            continue;
        }
        let is_source = device.uuids().await.ok().flatten().is_some_and(|u| u.contains(&AUDIO_SOURCE));
        let name = device.alias().await.unwrap_or_default();
        if is_source && is_paired_name(&names, &name) {
            phone = Some((device, name));
            break;
        }
    }
    let Some((device, name)) = phone else {
        bail!("the phone is not paired with this PC over Bluetooth (pair it once in the Bluetooth settings)");
    };
    let connected = device.is_connected().await.unwrap_or(false);
    if on {
        if connected {
            info!(%name, "bt audio: the phone is already connected over Bluetooth");
            return Ok("phone audio already connected over Bluetooth".into());
        }
        info!(%name, "bt audio: connecting the phone's Bluetooth audio");
        match timeout(CONNECT_TIMEOUT, device.connect()).await {
            Ok(Ok(())) => {
                WE_CONNECTED.store(true, Ordering::SeqCst);
                Ok("phone audio connected over Bluetooth".into())
            }
            Ok(Err(e)) => bail!("Bluetooth audio connect failed: {e}"),
            Err(_) => {
                let _ = device.disconnect().await; // a connect left pending would block the next one
                bail!("Bluetooth audio connect timed out (is Bluetooth on on the phone?)")
            }
        }
    } else {
        WE_CONNECTED.store(false, Ordering::SeqCst);
        if connected {
            info!(%name, "bt audio: disconnecting the phone's Bluetooth audio");
            if let Err(e) = device.disconnect().await {
                warn!("bt audio: disconnect failed: {e}");
                bail!("Bluetooth audio disconnect failed: {e}");
            }
        }
        Ok("phone audio disconnected".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_paired_phone_name_only() {
        let names = vec!["motorola edge 50 neo".to_owned()];
        assert!(is_paired_name(&names, "Motorola Edge 50 Neo "));
        assert!(!is_paired_name(&names, "Airdopes 131 Pro Buds"));
        assert!(!is_paired_name(&names, ""));
        assert!(!is_paired_name(&[], "motorola edge 50 neo"));
    }
}
