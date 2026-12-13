use std::fs::{self, File};
use std::io;
use std::path::Path;

#[cfg(target_os = "linux")]
use owly_awdl::MacAddr;
#[cfg(target_os = "linux")]
use paperdrop_radio::linux_lab;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::config::Config;

#[cfg(target_os = "linux")]
pub use paperdrop_radio::session::NativeSession;
#[cfg(not(target_os = "linux"))]
pub struct NativeSession;

#[cfg(target_os = "linux")]
pub fn prepare_native(config: &Config) -> io::Result<Option<NativeSession>> {
    if config.native_radio_enabled {
        NativeSession::prepare(config.receive_seconds).map(Some)
    } else {
        Ok(None)
    }
}

#[cfg(not(target_os = "linux"))]
pub fn prepare_native(config: &Config) -> io::Result<Option<NativeSession>> {
    if config.native_radio_enabled {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "native radio requires Linux",
        ))
    } else {
        Ok(None)
    }
}

#[cfg(not(target_os = "linux"))]
impl NativeSession {
    pub fn check(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn cleanup(self) -> io::Result<()> {
        Ok(())
    }
}
use rustix::fs::{Access, AtFlags, CWD, accessat, statvfs};
use serde::Serialize;
use sha2::{Digest, Sha256};

const FIRMWARE: &str = "Kindle 5.17.1.0.4";
const KERNEL: &str = "5.15.41-lab126";
const DRIVER: &str = "wlan_drv_gen4m";
const SRCVERSION: &str = "FBF9B00D95DAD064F175DA4";
const MODULE: &str = "/lib/modules/5.15.41-lab126/extra/wlan_drv_gen4m.ko";
const SHA256: &str = "bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb";
const RECOVERY_MARKERS: [&str; 2] = [
    "/mnt/us/paperdrop/recovery.required",
    "/mnt/us/paperdrop-probe/vendor-recovery.required",
];

pub const OWLY_REVISION: &str = "b611c3024924cf9fa20a048dfeaaafd3ce1e39c2";

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    Verified,
    PartiallyVerified,
    ImplementationCandidate,
    UnsupportedInTestedPath,
    Unresolved,
    NotRequired,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unavailable {
    UnsupportedOperation,
    UnverifiedOperation,
    MissingImplementation,
    DriverRejection,
    Timeout,
    InvalidDeviceState,
    RecoveryRequired,
}

#[derive(Debug, Serialize)]
pub struct Capability {
    pub operation: &'static str,
    pub pw6_evidence: Evidence,
    pub paperdrop_unavailable: Option<Unavailable>,
}

pub const CAPABILITIES: &[Capability] = &{
    use Evidence::*;
    use Unavailable::*;
    [
        Capability {
            operation: "vendor_monitor_start",
            pw6_evidence: Verified,
            paperdrop_unavailable: Some(MissingImplementation),
        },
        Capability {
            operation: "vendor_monitor_stop_and_restore",
            pw6_evidence: Verified,
            paperdrop_unavailable: Some(MissingImplementation),
        },
        Capability {
            operation: "nl80211_monitor_create",
            pw6_evidence: UnsupportedInTestedPath,
            paperdrop_unavailable: Some(UnsupportedOperation),
        },
        Capability {
            operation: "monitor_action_rx",
            pw6_evidence: UnsupportedInTestedPath,
            paperdrop_unavailable: Some(UnsupportedOperation),
        },
        Capability {
            operation: "alternative_action_rx",
            pw6_evidence: ImplementationCandidate,
            paperdrop_unavailable: Some(UnverifiedOperation),
        },
        Capability {
            operation: "action_tx",
            pw6_evidence: ImplementationCandidate,
            paperdrop_unavailable: Some(UnverifiedOperation),
        },
        Capability {
            operation: "awdl_data_rx",
            pw6_evidence: PartiallyVerified,
            paperdrop_unavailable: Some(UnverifiedOperation),
        },
        Capability {
            operation: "raw_data_tx",
            pw6_evidence: Unresolved,
            paperdrop_unavailable: Some(UnverifiedOperation),
        },
        Capability {
            operation: "fixed_channel_control",
            pw6_evidence: Unresolved,
            paperdrop_unavailable: Some(UnverifiedOperation),
        },
        Capability {
            operation: "radiotap_tsft_accuracy",
            pw6_evidence: PartiallyVerified,
            paperdrop_unavailable: Some(UnverifiedOperation),
        },
        Capability {
            operation: "scoped_ipv6_link",
            pw6_evidence: PartiallyVerified,
            paperdrop_unavailable: Some(UnverifiedOperation),
        },
        Capability {
            operation: "sender_discovery",
            pw6_evidence: Unresolved,
            paperdrop_unavailable: Some(UnverifiedOperation),
        },
        Capability {
            operation: "bluez_wake_advertising",
            pw6_evidence: NotRequired,
            paperdrop_unavailable: None,
        },
    ]
};

#[derive(Debug, Serialize)]
pub struct Blocked {
    pub reason: Unavailable,
    pub detail: String,
}

/// A running native transport. Stopping it closes packet/device descriptors;
/// the session controller remains responsible for radio and module restoration.
pub struct RadioSession {
    stop: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<io::Result<()>>>,
}

impl RadioSession {
    pub async fn wait(&mut self) -> io::Result<()> {
        let Some(task) = self.task.as_mut() else {
            return Ok(());
        };
        // Awaiting by mutable reference keeps the handle in self if select!
        // cancels this future. Otherwise stop() could detach a live transport
        // and let radio cleanup race its still-open descriptors.
        let result = match task.await {
            Ok(result) => result,
            Err(error) => Err(io::Error::other(format!("radio task failed: {error}"))),
        };
        self.task = None;
        result
    }

    pub async fn stop(mut self) -> io::Result<()> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        self.wait().await
    }
}

/// Attach the KODrop-derived transport to resources prepared by the explicit
/// native session controller. This function itself performs no module loading,
/// monitor-mode change, channel request, or radio restoration.
#[cfg(target_os = "linux")]
pub async fn start_pw6(
    config: &Config,
    native: Option<&NativeSession>,
) -> Result<RadioSession, Blocked> {
    match recovery_pending() {
        Ok(true) => {
            return Err(Blocked {
                reason: Unavailable::RecoveryRequired,
                detail: "a radio recovery marker is present".into(),
            });
        }
        Err(error) => {
            return Err(Blocked {
                reason: Unavailable::InvalidDeviceState,
                detail: format!("the radio recovery state could not be read: {error}"),
            });
        }
        Ok(false) => {}
    }
    if !config.native_radio_enabled {
        return Err(Blocked {
            reason: Unavailable::UnverifiedOperation,
            detail: "native radio is disabled; set native_radio_enabled only for an approved test"
                .into(),
        });
    }
    let source = fs::read_to_string("/sys/class/net/wlan0/address")
        .ok()
        .and_then(|value| value.trim().parse::<MacAddr>().ok())
        .ok_or_else(|| Blocked {
            reason: Unavailable::InvalidDeviceState,
            detail: "could not read a valid wlan0 MAC address".into(),
        })?;
    let tun_fd = native
        .ok_or_else(|| Blocked {
            reason: Unavailable::InvalidDeviceState,
            detail: "native transport has no prepared session".into(),
        })?
        .transport_tun()
        .map_err(|error| Blocked {
            reason: Unavailable::InvalidDeviceState,
            detail: format!("could not duplicate the owned TUN descriptor: {error}"),
        })?;
    let (stop, stopped) = oneshot::channel();
    let (ready, readiness) = oneshot::channel();
    let renewable = native.is_some_and(NativeSession::is_interactive);
    let (seconds, budget) = if renewable {
        (
            paperdrop_radio::session::INTERACTIVE_LEASE_SECONDS,
            paperdrop_radio::session::INTERACTIVE_TX_BUDGET as usize,
        )
    } else {
        (
            config.receive_seconds + 5,
            10_752 + config.receive_seconds as usize * 128,
        )
    };
    let task = tokio::spawn(linux_lab::run(linux_lab::Options {
        source,
        channel: 44,
        seconds,
        until_stopped: renewable,
        budget,
        wait_ack: false,
        tx_only: false,
        rx_check: false,
        tun_check: false,
        allow_ap_channel: false,
        bootstrap_tx: true,
        tun: Some("paperdrop0".into()),
        tun_fd: Some(tun_fd),
        monitor: "radiotap0".into(),
        stop: Some(stopped),
        ready: Some(ready),
    }));
    let mut session = RadioSession {
        stop: Some(stop),
        task: Some(task),
    };
    match tokio::time::timeout(std::time::Duration::from_secs(10), readiness).await {
        Ok(Ok(())) => Ok(session),
        Ok(Err(_)) => {
            let detail = match session.wait().await {
                Ok(()) => "radio stopped before becoming ready".into(),
                Err(error) => error.to_string(),
            };
            Err(Blocked {
                reason: Unavailable::UnverifiedOperation,
                detail,
            })
        }
        Err(_) => {
            let detail = match session.stop().await {
                Ok(()) => "radio did not become ready in ten seconds".into(),
                Err(error) => format!("radio did not become ready in ten seconds: {error}"),
            };
            Err(Blocked {
                reason: Unavailable::UnverifiedOperation,
                detail,
            })
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub async fn start_pw6(
    _config: &Config,
    _native: Option<&NativeSession>,
) -> Result<RadioSession, Blocked> {
    Err(Blocked {
        reason: Unavailable::UnsupportedOperation,
        detail: "the native radio backend requires Linux".into(),
    })
}

fn recovery_pending() -> io::Result<bool> {
    for path in RECOVERY_MARKERS {
        match fs::symlink_metadata(path) {
            Ok(_) => return Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

#[derive(Serialize)]
pub struct Doctor {
    pub target_matches: bool,
    pub firmware_matches: bool,
    pub model_matches: bool,
    pub kernel_matches: bool,
    pub armv7_build: bool,
    pub root: bool,
    pub bound_driver_matches: bool,
    pub driver_srcversion_matches: bool,
    pub driver_sha256: Option<String>,
    pub driver_read_error: Option<String>,
    pub driver_sha256_matches: bool,
    pub af_packet_proc_entry: bool,
    pub netlink_proc_entry: bool,
    pub ipv6_proc_entry: bool,
    pub tun_node_present: bool,
    pub destination_accessible: bool,
    pub destination_available_bytes: Option<u64>,
    pub recovery_required: Option<bool>,
    pub recovery_check_error: Option<String>,
    pub paperdrop_tun_present: bool,
    pub radiotap_present: bool,
    pub rx_helper_loaded: bool,
    pub tx_helper_loaded: bool,
    pub radio_session_lock_present: bool,
}

pub fn doctor(destination: &Path) -> Doctor {
    let firmware_matches = fs::read_to_string("/etc/prettyversion.txt").is_ok_and(|value| {
        value.lines().any(|line| {
            line.trim() == FIRMWARE
                || line
                    .strip_prefix(FIRMWARE)
                    .is_some_and(|tail| tail.starts_with([' ', '(']))
        })
    });
    let model_matches = fs::read("/proc/device-tree/model")
        .or_else(|_| fs::read("/sys/firmware/devicetree/base/model"))
        .is_ok_and(|value| {
            value.strip_suffix(&[0]).unwrap_or(&value) == b"MT8113 Bellatrix device"
        });
    let matches_file =
        |path, text| fs::read_to_string(path).is_ok_and(|value| value.trim() == text);
    let kernel_matches = matches_file("/proc/sys/kernel/osrelease", KERNEL);
    let armv7_build = cfg!(all(
        target_arch = "arm",
        target_os = "linux",
        target_env = "musl"
    ));
    let module_digest = (|| -> io::Result<String> {
        let mut hash = Sha256::new();
        io::copy(&mut File::open(MODULE)?, &mut hash)?;
        Ok(format!("{:x}", hash.finalize()))
    })();
    let driver_sha256_matches = module_digest.as_deref().is_ok_and(|hash| hash == SHA256);
    let driver_read_error = module_digest.as_ref().err().map(ToString::to_string);
    let recovery = recovery_pending();
    let recovery_check_error = recovery.as_ref().err().map(ToString::to_string);
    let destination_accessible = destination.is_dir()
        && accessat(
            CWD,
            destination,
            Access::READ_OK | Access::WRITE_OK | Access::EXEC_OK,
            AtFlags::EACCESS,
        )
        .is_ok();

    Doctor {
        target_matches: firmware_matches && model_matches && kernel_matches && armv7_build,
        firmware_matches,
        model_matches,
        kernel_matches,
        armv7_build,
        root: rustix::process::geteuid().is_root(),
        bound_driver_matches: fs::read_link("/sys/class/net/wlan0/device/driver/module")
            .is_ok_and(|path| path.ends_with(DRIVER)),
        driver_srcversion_matches: matches_file(
            "/sys/module/wlan_drv_gen4m/srcversion",
            SRCVERSION,
        ),
        driver_sha256: module_digest.ok(),
        driver_read_error,
        driver_sha256_matches,
        af_packet_proc_entry: Path::new("/proc/net/packet").exists(),
        netlink_proc_entry: Path::new("/proc/net/netlink").exists(),
        ipv6_proc_entry: Path::new("/proc/net/if_inet6").exists(),
        tun_node_present: fs::metadata("/dev/net/tun").is_ok_and(|info| {
            use std::os::unix::fs::FileTypeExt;
            info.file_type().is_char_device()
        }),
        destination_accessible,
        destination_available_bytes: free_bytes(destination).ok(),
        recovery_required: recovery.ok(),
        recovery_check_error,
        paperdrop_tun_present: Path::new("/sys/class/net/paperdrop0").exists(),
        radiotap_present: Path::new("/sys/class/net/radiotap0").exists(),
        rx_helper_loaded: Path::new("/sys/module/kodrop_rx_probe").exists(),
        tx_helper_loaded: Path::new("/sys/module/kodrop_tx_probe").exists(),
        radio_session_lock_present: Path::new("/dev/shm/paperdrop/session-lock").exists(),
    }
}

pub(crate) fn free_bytes(path: &Path) -> io::Result<u64> {
    let info = statvfs(path)?;
    Ok(info.f_bavail.saturating_mul(info.f_frsize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancelled_wait_retains_the_transport_for_stop() {
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            let _ = stopped.await;
            Ok(())
        });
        let mut session = RadioSession {
            stop: Some(stop),
            task: Some(task),
        };
        tokio::select! {
            biased;
            result = session.wait() => panic!("transport stopped before requested: {result:?}"),
            _ = tokio::task::yield_now() => {}
        }
        assert!(session.task.is_some());
        session.stop().await.unwrap();
    }
}
