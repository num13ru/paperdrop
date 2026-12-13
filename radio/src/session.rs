//! Explicit timed native-radio session and independent recovery process.
//! Nothing in this module runs during `doctor`, `capabilities`, or tests.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use owly_awdl::MacAddr;

use crate::{channel::ChannelHolder, tun::Tun};

const BASE: &str = "/dev/shm/paperdrop";
const LOCK: &str = "/dev/shm/paperdrop/session-lock";
const RECOVERY: &str = "/mnt/us/paperdrop/recovery.required";
const RX_MODULE: &str = "kodrop_rx_probe.ko";
const TX_MODULE: &str = "kodrop_tx_probe.ko";
pub const INTERACTIVE_LEASE_SECONDS: u64 = 30;
pub const INTERACTIVE_TX_BUDGET: u32 = 8192;
const INTERACTIVE_RX_BUDGET: u32 = 131_072;
const LEASE_RENEW_INTERVAL: Duration = Duration::from_secs(10);
const DRIVER: &str = "/lib/modules/5.15.41-lab126/extra/wlan_drv_gen4m.ko";
const DRIVER_SHA256: &str = "bf1fac240009ac90057377642331791079f07dee0ef48844bdae5766cb9044eb";
const RX_SHA256: &str = "ab4ce79ee6d5a000dbe4098a6064eeb6a66f594cc6aac2caf6121373856cbc5c";
const TX_SHA256: &str = "1004b520cef8884503bf855f832724821df06cb40b02ca9fe65ea7f11fa193c3";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Snapshot {
    parent_pid: u32,
    parent_start: u64,
    deadline: u64,
    power: Option<u8>,
    wifi_cmd: Option<u8>,
    wifi_enable: Option<u8>,
    wifid_pid: Option<u32>,
    wifid_start: Option<u64>,
    original_channel: u8,
    power_saved: bool,
    wifi_saved: bool,
    manager_may_be_paused: bool,
    radio_armed: bool,
    tun_may_exist: bool,
    rx_may_be_loaded: bool,
    tx_may_be_loaded: bool,
}
impl Snapshot {
    fn encode(&self) -> String {
        format!(
            "parent_pid={}\nparent_start={}\ndeadline={}\npower={}\nwifi_cmd={}\nwifi_enable={}\nwifid_pid={}\nwifid_start={}\noriginal_channel={}\npower_saved={}\nwifi_saved={}\nmanager_may_be_paused={}\nradio_armed={}\ntun_may_exist={}\nrx_may_be_loaded={}\ntx_may_be_loaded={}\n",
            self.parent_pid,
            self.parent_start,
            self.deadline,
            number(self.power),
            number(self.wifi_cmd),
            number(self.wifi_enable),
            number(self.wifid_pid),
            number(self.wifid_start),
            self.original_channel,
            self.power_saved as u8,
            self.wifi_saved as u8,
            self.manager_may_be_paused as u8,
            self.radio_armed as u8,
            self.tun_may_exist as u8,
            self.rx_may_be_loaded as u8,
            self.tx_may_be_loaded as u8,
        )
    }
    fn decode(text: &str) -> io::Result<Self> {
        let mut value = Self::default();
        let mut seen = std::collections::BTreeSet::new();
        for line in text.lines() {
            let (key, item) = line
                .split_once('=')
                .ok_or_else(|| invalid("invalid snapshot field"))?;
            if !seen.insert(key) {
                return Err(invalid("duplicate snapshot field"));
            }
            let boolean = || match item {
                "0" => Ok(false),
                "1" => Ok(true),
                _ => Err(invalid("invalid snapshot boolean")),
            };
            match key {
                "parent_pid" => value.parent_pid = parse(item)?,
                "parent_start" => value.parent_start = parse(item)?,
                "deadline" => value.deadline = parse(item)?,
                "power" => value.power = optional(item)?,
                "wifi_cmd" => value.wifi_cmd = optional(item)?,
                "wifi_enable" => value.wifi_enable = optional(item)?,
                "wifid_pid" => value.wifid_pid = optional(item)?,
                "wifid_start" => value.wifid_start = optional(item)?,
                "original_channel" => value.original_channel = parse(item)?,
                "power_saved" => value.power_saved = boolean()?,
                "wifi_saved" => value.wifi_saved = boolean()?,
                "manager_may_be_paused" => value.manager_may_be_paused = boolean()?,
                "radio_armed" => value.radio_armed = boolean()?,
                "tun_may_exist" => value.tun_may_exist = boolean()?,
                "rx_may_be_loaded" => value.rx_may_be_loaded = boolean()?,
                "tx_may_be_loaded" => value.tx_may_be_loaded = boolean()?,
                _ => return Err(invalid("unknown snapshot field")),
            }
        }
        if seen.len() != 16 || value.parent_pid <= 1 || value.parent_start == 0 {
            return Err(invalid("incomplete snapshot"));
        }
        Ok(value)
    }
}
fn number<T: Copy + Into<u64>>(value: Option<T>) -> u64 {
    value.map(Into::into).unwrap_or(u64::MAX)
}
fn parse<T: std::str::FromStr>(value: &str) -> io::Result<T> {
    value
        .parse()
        .map_err(|_| invalid("invalid snapshot number"))
}
fn optional<T: std::str::FromStr>(value: &str) -> io::Result<Option<T>> {
    if value == u64::MAX.to_string() {
        Ok(None)
    } else {
        parse(value).map(Some)
    }
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub struct NativeSession {
    state: PathBuf,
    snapshot: Snapshot,
    tun: Option<Tun>,
    channel: Option<ChannelHolder>,
    renew_at: Option<Instant>,
    watchdog: Option<Child>,
    cleaned: bool,
}
impl NativeSession {
    /// Perform the explicitly approved radio mutations for one finite window.
    /// Every command is bounded, and the independent watcher starts first.
    pub fn prepare(seconds: u64) -> io::Result<Self> {
        if !(1..=300).contains(&seconds) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "receive window must be 1..=300 seconds",
            ));
        }
        Self::prepare_inner(seconds, false)
    }

    pub fn prepare_interactive() -> io::Result<Self> {
        Self::prepare_inner(INTERACTIVE_LEASE_SECONDS, true)
    }

    fn prepare_inner(seconds: u64, renewable: bool) -> io::Result<Self> {
        require_root()?;
        if Path::new(RECOVERY).exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "radio recovery marker is present",
            ));
        }
        preflight()?;
        prepare_base()?;
        fs::create_dir(LOCK).map_err(|_| {
            io::Error::new(
                io::ErrorKind::AlreadyExists,
                "another PaperDrop radio session is active or restoring",
            )
        })?;
        let pid = std::process::id();
        let start = process_start(pid)?;
        let state = PathBuf::from(BASE).join(format!("session-{pid}-{start}"));
        fs::DirBuilder::new().mode(0o700).create(&state)?;
        fs::write(
            Path::new(LOCK).join("state"),
            state.to_string_lossy().as_bytes(),
        )?;
        let snapshot = Snapshot {
            parent_pid: pid,
            parent_start: start,
            deadline: uptime()? + seconds + 30,
            original_channel: 44,
            ..Snapshot::default()
        };
        let mut session = Self {
            state,
            snapshot,
            tun: None,
            channel: None,
            renew_at: renewable.then(Instant::now),
            watchdog: None,
            cleaned: false,
        };
        session.save()?;
        session.spawn_watchdog()?;
        session.setup(seconds, renewable)?;
        Ok(session)
    }

    fn setup(&mut self, seconds: u64, renewable: bool) -> io::Result<()> {
        self.snapshot.power = Some(property("com.lab126.powerd", "preventScreenSaver")?);
        self.snapshot.power_saved = true;
        self.snapshot.wifi_cmd = Some(property("com.lab126.cmd", "wirelessEnable")?);
        self.snapshot.wifi_enable = Some(property("com.lab126.wifid", "enable")?);
        self.snapshot.wifi_saved = true;
        self.save()?;
        set_property("com.lab126.powerd", "preventScreenSaver", 1)?;
        set_property("com.lab126.cmd", "wirelessEnable", 1)?;
        set_property("com.lab126.wifid", "enable", 1)?;
        self.guard()?;
        let mut up = false;
        for _ in 0..8 {
            let flags = fs::read_to_string("/sys/class/net/wlan0/flags").unwrap_or_default();
            if u32::from_str_radix(flags.trim().trim_start_matches("0x"), 16)
                .is_ok_and(|value| value & 1 != 0)
            {
                up = true;
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
        if !up {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Wi-Fi did not become available",
            ));
        }
        let link = command_output("iw", &["dev", "wlan0", "link"])?;
        self.snapshot.original_channel = original_channel(&link)?;
        let pid = find_wifid()?;
        if process_state(pid)? == 'T' {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "wifid is already paused",
            ));
        }
        self.snapshot.wifid_pid = Some(pid);
        self.snapshot.wifid_start = Some(process_start(pid)?);
        self.snapshot.manager_may_be_paused = true;
        self.save()?;
        signal(pid, libc::SIGSTOP)?;
        wait_for_wifid_stop(pid, self.snapshot.wifid_start.unwrap())?;
        self.snapshot.radio_armed = true;
        self.save()?;
        run("wpa_cli", &["-i", "wlan0", "disconnect"])?;
        let began = uptime()?;
        loop {
            self.guard()?;
            if command_output("iw", &["dev", "wlan0", "link"])?
                .lines()
                .any(|line| line.starts_with("Not connected"))
            {
                break;
            }
            if uptime()? > began + 2 {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "wlan0 did not disconnect",
                ));
            }
            thread::sleep(Duration::from_millis(50));
        }
        thread::sleep(Duration::from_secs(2));
        self.guard()?;
        let source: MacAddr = fs::read_to_string("/sys/class/net/wlan0/address")?
            .trim()
            .parse()
            .map_err(|_| invalid("invalid wlan0 MAC"))?;
        self.snapshot.tun_may_exist = true;
        self.save()?;
        let tun = Tun::create()?;
        tun.configure_address(source.link_local())?;
        self.tun = Some(tun);
        run("iwpriv", &["wlan0", "driver", "MONITOR 1 44 20 0"])?;
        thread::sleep(Duration::from_secs(1));
        run("ifconfig", &["radiotap0", "up"])?;
        self.guard()?;
        let tx_address = management_tx_address()?;
        self.snapshot.rx_may_be_loaded = true;
        self.save()?;
        let rx_module = module_path(RX_MODULE)?;
        let tx_module = module_path(TX_MODULE)?;
        let (lease_seconds, rx_budget, tx_budget, allow_renew) = if renewable {
            (
                INTERACTIVE_LEASE_SECONDS,
                u64::from(INTERACTIVE_RX_BUDGET),
                u64::from(INTERACTIVE_TX_BUDGET),
                "allow_renew=1",
            )
        } else {
            (
                seconds + 10,
                (65_536 + seconds * 1024).min(262_144),
                10_752 + seconds * 128,
                "allow_renew=0",
            )
        };
        run(
            "insmod",
            &[
                rx_module
                    .to_str()
                    .ok_or_else(|| invalid("invalid RX module path"))?,
                "enable_capture=1",
                "export_actions=1",
                &format!("capture_seconds={lease_seconds}"),
                &format!("max_inspections={rx_budget}"),
                allow_renew,
            ],
        )?;
        self.snapshot.tx_may_be_loaded = true;
        self.save()?;
        run(
            "insmod",
            &[
                tx_module
                    .to_str()
                    .ok_or_else(|| invalid("invalid TX module path"))?,
                "enable_tx=1",
                "direct_msdu=1",
                "force_ofdm12=1",
                "wait_ack=0",
                &format!("tx_budget={tx_budget}"),
                &format!("tx_lifetime_ms={}", lease_seconds * 1000),
                "tx_rate=100",
                &format!("tx_address=0x{tx_address}"),
                allow_renew,
            ],
        )?;
        self.guard()?;
        let mut channel = ChannelHolder::start(lease_seconds, renewable)?;
        channel.wait_ready()?;
        self.channel = Some(channel);
        Ok(())
    }

    pub fn transport_tun(&self) -> io::Result<std::fs::File> {
        self.tun
            .as_ref()
            .ok_or_else(|| io::Error::other("native session has no TUN"))?
            .duplicate()
    }

    pub fn check(&self) -> io::Result<()> {
        self.guard()?;
        if let Some(channel) = &self.channel {
            channel.check()?;
        }
        Ok(())
    }
    fn guard(&self) -> io::Result<()> {
        if self.state.join("stop").exists() {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "radio session stop requested",
            ))
        } else {
            Ok(())
        }
    }
    fn save(&self) -> io::Result<()> {
        atomic_write(
            &self.state.join("snapshot"),
            self.snapshot.encode().as_bytes(),
        )
    }
    fn spawn_watchdog(&mut self) -> io::Result<()> {
        let child = Command::new(std::env::current_exe()?)
            .arg("__paperdrop-radio-watch")
            .arg(&self.state)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        self.watchdog = Some(child);
        Ok(())
    }

    pub fn is_interactive(&self) -> bool {
        self.renew_at.is_some()
    }

    pub fn maintain_interactive(&mut self) -> io::Result<()> {
        self.check()?;
        let now = Instant::now();
        if self.renew_at.is_none_or(|deadline| now < deadline) {
            return Ok(());
        }
        let uptime_seconds = uptime()?;
        if uptime_seconds >= self.snapshot.deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "radio watchdog expired",
            ));
        }
        let milliseconds = INTERACTIVE_LEASE_SECONDS as u32 * 1000;
        crate::linux_lab::renew_helper(
            "/dev/kodrop_rx_probe",
            milliseconds,
            INTERACTIVE_RX_BUDGET,
        )?;
        crate::linux_lab::renew_helper(
            "/dev/kodrop_tx_probe",
            milliseconds,
            INTERACTIVE_TX_BUDGET,
        )?;
        self.channel
            .as_ref()
            .ok_or_else(|| io::Error::other("native session has no channel holder"))?
            .renew(Duration::from_secs(INTERACTIVE_LEASE_SECONDS))?;
        self.snapshot.deadline = uptime_seconds + INTERACTIVE_LEASE_SECONDS;
        self.save()?;
        self.renew_at = Some(now + LEASE_RENEW_INTERVAL);
        Ok(())
    }

    pub fn cleanup(mut self) -> io::Result<()> {
        let result = self.clean();
        if !self.cleaned {
            // Do not strand active radio state if local recovery was interrupted
            // or serialized behind a stuck recovery. The detached same-binary
            // watcher remains responsible after this process exits.
            mark_incomplete_recovery();
            self.watchdog.take();
            self.cleaned = true;
            return result;
        }
        if let Some(mut watchdog) = self.watchdog.take() {
            let mut exited = false;
            for _ in 0..10 {
                match watchdog.try_wait() {
                    Ok(Some(_)) => {
                        exited = true;
                        break;
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(100)),
                    Err(_) => break,
                }
            }
            if !exited {
                let _ = watchdog.kill();
            }
            let _ = watchdog.wait();
        }
        result
    }
    fn clean(&mut self) -> io::Result<()> {
        if self.cleaned {
            return Ok(());
        }
        let recovery_lock = match RecoveryLock::claim(&self.state) {
            Ok(lock) => lock,
            Err(_) => {
                for _ in 0..300 {
                    if self.state.join("cleaned").exists() {
                        self.cleaned = true;
                        let status = fs::read_to_string(self.state.join("recovery_errors"))?;
                        return if status.trim() == "count=0" {
                            Ok(())
                        } else {
                            Err(io::Error::other(
                                "the independent recovery reported a failure",
                            ))
                        };
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "another recovery is still running",
                ));
            }
        };
        let _ = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(self.state.join("stop"));
        let mut errors = Vec::new();
        if let Some(channel) = self.channel.take()
            && let Err(error) = channel.stop()
        {
            errors.push(format!("channel_stop: {error}"));
        }
        errors.extend(restore(&self.state, &mut self.snapshot, self.tun.take()));
        drop(recovery_lock);
        self.cleaned = true;
        if errors.is_empty() {
            let _ = fs::remove_file(RECOVERY);
            Ok(())
        } else {
            let message = format!(
                "radio recovery had {} failed step(s); marker retained",
                errors.len()
            );
            for error in &errors {
                eprintln!("radio recovery: {error}");
            }
            let _ = fs::write(RECOVERY, format!("{message}\n{}\n", errors.join("\n")));
            Err(io::Error::other(message))
        }
    }
}
impl Drop for NativeSession {
    fn drop(&mut self) {
        if !self.cleaned {
            let _ = self.clean();
        }
        if !self.cleaned {
            mark_incomplete_recovery();
            self.watchdog.take();
            return;
        }
        if let Some(watchdog) = &mut self.watchdog {
            let _ = watchdog.kill();
            let _ = watchdog.wait();
        }
    }
}

fn mark_incomplete_recovery() {
    if let Err(error) = fs::write(
        RECOVERY,
        "local radio cleanup is incomplete; independent recovery retained\n",
    ) {
        eprintln!("paperdrop radio recovery marker: {error}");
    }
}

fn preflight() -> io::Result<()> {
    verify_payload_identity()?;
    for path in [
        "/sys/class/net/paperdrop0",
        "/sys/class/net/radiotap0",
        "/sys/module/kodrop_rx_probe",
        "/sys/module/kodrop_tx_probe",
    ] {
        if Path::new(path).exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "native radio resource is already active",
            ));
        }
    }
    Ok(())
}

/// Remove helpers left by an interrupted session after verifying that all
/// interfaces and manager/radio state have already been restored.
pub fn recover_leftover() -> io::Result<()> {
    require_root()?;
    if !Path::new(RECOVERY).is_file() {
        return Err(invalid("radio recovery marker is absent"));
    }
    verify_payload_identity()?;
    let rx_loaded = Path::new("/sys/module/kodrop_rx_probe").exists();
    let unexpected = [
        "/sys/class/net/paperdrop0",
        "/sys/class/net/radiotap0",
        LOCK,
    ]
    .into_iter()
    .any(|path| Path::new(path).exists());
    if !rx_loaded || unexpected {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "leftover state does not match the helper-only recovery case",
        ));
    }
    let wifid = find_wifid()?;
    if process_state(wifid)? == 'T' {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "wifid is paused; refusing helper-only recovery",
        ));
    }
    if Path::new("/sys/module/kodrop_tx_probe").exists() {
        unload_module("kodrop_tx_probe")?;
    }
    unload_module("kodrop_rx_probe")?;
    fs::remove_file(RECOVERY)
}

fn verify_payload_identity() -> io::Result<()> {
    if fs::read_to_string("/proc/sys/kernel/osrelease")?.trim() != "5.15.41-lab126" {
        return Err(invalid("unsupported running kernel"));
    }
    for (path, expected) in [
        (DRIVER, DRIVER_SHA256),
        (RX_MODULE, RX_SHA256),
        (TX_MODULE, TX_SHA256),
    ] {
        let path = if path.starts_with('/') {
            PathBuf::from(path)
        } else {
            module_path(path)?
        };
        let actual = Command::new("sha256sum").arg(path).output()?;
        let digest = String::from_utf8_lossy(&actual.stdout);
        if !actual.status.success() || digest.split_whitespace().next() != Some(expected) {
            return Err(invalid("native radio payload hash mismatch"));
        }
    }
    Ok(())
}
fn module_path(name: &str) -> io::Result<PathBuf> {
    let binary = std::env::current_exe()?;
    let parent = binary
        .parent()
        .ok_or_else(|| invalid("installed binary has no parent"))?;
    let path = parent.join(name);
    if path.components().count() < 3 {
        return Err(invalid("unexpected module path"));
    }
    Ok(path)
}
fn prepare_base() -> io::Result<()> {
    let path = Path::new(BASE);
    if !path.exists() {
        fs::DirBuilder::new().mode(0o700).create(path)?;
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir()
        || metadata.uid() != 0
        || metadata.gid() != 0
        || metadata.mode() & 0o777 != 0o700
    {
        return Err(invalid("unsafe PaperDrop state directory"));
    }
    require_root()
}
fn require_root() -> io::Result<()> {
    // SAFETY: geteuid has no arguments or memory-safety preconditions.
    if unsafe { libc::geteuid() } == 0 {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "native radio requires root",
        ))
    }
}
fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(temporary, path)
}
fn property(service: &str, key: &str) -> io::Result<u8> {
    let output = command_output("lipc-get-prop", &["-i", service, key])?;
    match output.trim() {
        "0" => Ok(0),
        "1" => Ok(1),
        _ => Err(invalid("unexpected LIPC property")),
    }
}
fn set_property(service: &str, key: &str, value: u8) -> io::Result<()> {
    run(
        "lipc-set-prop",
        &["-i", service, key, if value == 0 { "0" } else { "1" }],
    )
}
fn run(program: &str, arguments: &[&str]) -> io::Result<()> {
    let status = Command::new("timeout")
        .arg("8")
        .arg(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{program} exited with {status}")))
    }
}
fn unload_module(name: &str) -> io::Result<()> {
    let path = Path::new("/sys/module").join(name);
    let mut last_error = None;
    for attempt in 0..4 {
        if !path.exists() {
            return Ok(());
        }
        if let Err(error) = run("rmmod", &[name]) {
            last_error = Some(error);
        }
        if !path.exists() {
            return Ok(());
        }
        if attempt != 3 {
            thread::sleep(Duration::from_millis(250));
        }
    }
    Err(last_error.unwrap_or_else(|| io::Error::other(format!("{name} remains loaded"))))
}
fn command_output(program: &str, arguments: &[&str]) -> io::Result<String> {
    let output = Command::new("timeout")
        .arg("8")
        .arg(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !output.status.success() || output.stdout.len() > 4096 {
        return Err(io::Error::other(format!(
            "{program} failed or returned excess output"
        )));
    }
    String::from_utf8(output.stdout).map_err(|_| invalid("command returned non-UTF-8 output"))
}
fn management_tx_address() -> io::Result<String> {
    let symbols = fs::read_to_string("/proc/kallsyms")?;
    let address = symbols
        .lines()
        .find_map(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            (fields.len() >= 4
                && fields[2] == "mtk_cfg80211_mgmt_tx"
                && fields[3] == "[wlan_drv_gen4m]")
                .then(|| fields[0].to_owned())
        })
        .ok_or_else(|| invalid("management TX symbol unavailable"))?;
    if address.len() > 16
        || address.bytes().any(|b| !b.is_ascii_hexdigit())
        || u64::from_str_radix(&address, 16).unwrap_or(0) == 0
    {
        return Err(invalid("invalid management TX symbol"));
    }
    Ok(address)
}
fn original_channel(link: &str) -> io::Result<u8> {
    for line in link.lines() {
        let mut fields = line.split_whitespace();
        if fields.next() == Some("freq:") {
            return match fields.next() {
                Some("2437") => Ok(6),
                Some("2462") => Ok(11),
                Some("5180") => Ok(36),
                Some("5220") => Ok(44),
                Some("5745") => Ok(149),
                _ => Err(invalid("unsupported original Wi-Fi channel")),
            };
        }
    }
    if link.lines().any(|line| line.starts_with("Not connected")) {
        Ok(44)
    } else {
        Err(invalid("could not determine original Wi-Fi channel"))
    }
}
fn find_wifid() -> io::Result<u32> {
    let mut found = None;
    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if pid > 1
            && fs::read_to_string(entry.path().join("comm"))
                .is_ok_and(|name| name.trim() == "wifid")
        {
            if found.is_some() {
                return Err(invalid("multiple wifid processes"));
            }
            found = Some(pid);
        }
    }
    found.ok_or_else(|| invalid("wifid not found"))
}
fn process_start(pid: u32) -> io::Result<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let end = stat
        .rfind(')')
        .ok_or_else(|| invalid("invalid process stat"))?;
    let fields: Vec<_> = stat[end + 1..].split_whitespace().collect();
    fields
        .get(19)
        .ok_or_else(|| invalid("short process stat"))?
        .parse()
        .map_err(|_| invalid("invalid process start"))
}
fn process_state(pid: u32) -> io::Result<char> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let end = stat
        .rfind(')')
        .ok_or_else(|| invalid("invalid process stat"))?;
    stat[end + 1..]
        .split_whitespace()
        .next()
        .and_then(|value| value.chars().next())
        .ok_or_else(|| invalid("process state unavailable"))
}
fn process_matches(pid: u32, start: u64) -> bool {
    process_start(pid).is_ok_and(|actual| actual == start)
}
fn wait_for_wifid_stop(pid: u32, start: u64) -> io::Result<()> {
    let mut observed = '?';
    for _ in 0..40 {
        if !process_matches(pid, start) {
            return Err(io::Error::other("wifid identity changed while pausing"));
        }
        observed = process_state(pid)?;
        if observed == 'T' {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
    Err(io::Error::other(format!(
        "could not pause wifid within one second (state {observed})"
    )))
}
fn signal(pid: u32, number: i32) -> io::Result<()> {
    // SAFETY: kill does not access Rust memory; callers validate process identity.
    if unsafe { libc::kill(pid as i32, number) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
fn uptime() -> io::Result<u64> {
    let value = fs::read_to_string("/proc/uptime")?;
    value
        .split_whitespace()
        .next()
        .and_then(|number| number.split('.').next())
        .ok_or_else(|| invalid("invalid uptime"))?
        .parse()
        .map_err(|_| invalid("invalid uptime"))
}

fn restore(state: &Path, snapshot: &mut Snapshot, tun: Option<Tun>) -> Vec<String> {
    let mut errors = Vec::new();
    fn attempt(errors: &mut Vec<String>, name: &str, result: io::Result<()>) -> bool {
        match result {
            Ok(()) => true,
            Err(error) => {
                errors.push(format!("{name}: {error}"));
                false
            }
        }
    }
    // Close the controller's descriptor before unloading either helper. The
    // device can release TUN and character-device owners just after close(2).
    if let Some(tun) = tun {
        attempt(&mut errors, "tun_close", tun.close());
    } else if snapshot.tun_may_exist && Path::new("/sys/class/net/paperdrop0").exists() {
        let owned = fs::read_to_string("/sys/class/net/paperdrop0/ifalias")
            .is_ok_and(|alias| alias.trim_end() == "paperdrop:session-tun-v1");
        if owned {
            attempt(
                &mut errors,
                "tun_remove",
                run("ip", &["link", "del", "paperdrop0"]),
            );
        } else {
            errors.push("tun_remove: ownership marker mismatch".into());
        }
    }
    snapshot.tun_may_exist = Path::new("/sys/class/net/paperdrop0").exists();
    if snapshot.tx_may_be_loaded {
        if Path::new("/sys/module/kodrop_tx_probe").exists() {
            attempt(&mut errors, "tx_unload", unload_module("kodrop_tx_probe"));
        }
        snapshot.tx_may_be_loaded = Path::new("/sys/module/kodrop_tx_probe").exists();
    }
    if snapshot.rx_may_be_loaded {
        if Path::new("/sys/module/kodrop_rx_probe").exists() {
            attempt(&mut errors, "rx_unload", unload_module("kodrop_rx_probe"));
        }
        snapshot.rx_may_be_loaded = Path::new("/sys/module/kodrop_rx_probe").exists();
    }
    if snapshot.radio_armed {
        let channel = snapshot.original_channel.to_string();
        let monitor_off = attempt(
            &mut errors,
            "monitor_off",
            run(
                "iwpriv",
                &["wlan0", "driver", &format!("MONITOR 0 {channel} 20 0")],
            ),
        );
        let radio_up = attempt(&mut errors, "radio_up", run("ifconfig", &["wlan0", "up"]));
        snapshot.radio_armed = !(monitor_off && radio_up);
    }
    if snapshot.manager_may_be_paused {
        if let (Some(pid), Some(start)) = (snapshot.wifid_pid, snapshot.wifid_start) {
            if process_matches(pid, start) {
                attempt(&mut errors, "wifid_resume", signal(pid, libc::SIGCONT));
            } else if Path::new(&format!("/proc/{pid}")).exists() {
                errors.push("wifid_resume: process identity changed".into());
            }
        }
        snapshot.manager_may_be_paused = false;
    }
    if snapshot.wifi_saved {
        if let (Some(cmd), Some(enable)) = (snapshot.wifi_cmd, snapshot.wifi_enable) {
            if enable == 1 {
                attempt(
                    &mut errors,
                    "wirelessEnable_restore",
                    set_property("com.lab126.cmd", "wirelessEnable", cmd),
                );
                attempt(
                    &mut errors,
                    "wifid_enable_restore",
                    set_property("com.lab126.wifid", "enable", enable),
                );
                attempt(
                    &mut errors,
                    "reassociate",
                    run("wpa_cli", &["-i", "wlan0", "reassociate"]),
                );
            } else {
                attempt(
                    &mut errors,
                    "wifid_enable_restore",
                    set_property("com.lab126.wifid", "enable", enable),
                );
                attempt(
                    &mut errors,
                    "wirelessEnable_restore",
                    set_property("com.lab126.cmd", "wirelessEnable", cmd),
                );
            }
        } else {
            errors.push("wifi_restore: incomplete snapshot".into());
        }
    }
    if snapshot.power_saved {
        if let Some(power) = snapshot.power {
            attempt(
                &mut errors,
                "power_restore",
                set_property("com.lab126.powerd", "preventScreenSaver", power),
            );
        } else {
            errors.push("power_restore: missing snapshot".into());
        }
    }
    let _ = atomic_write(&state.join("snapshot"), snapshot.encode().as_bytes());
    let lock = Path::new(LOCK);
    if fs::read_to_string(lock.join("state")).is_ok_and(|owner| owner == state.to_string_lossy()) {
        let _ = fs::remove_file(lock.join("state"));
        if let Err(error) = fs::remove_dir(lock) {
            errors.push(format!("session_lock: {error}"));
        }
    }
    let _ = atomic_write(
        &state.join("recovery_errors"),
        format!("count={}\n", errors.len()).as_bytes(),
    );
    // Publish completion last: waiters may immediately read recovery_errors.
    let _ = atomic_write(&state.join("cleaned"), b"recovery_attempted=1\n");
    errors
}

/// Entry point used only by the detached child of the same verified binary.
pub fn watch(state: &Path) -> io::Result<()> {
    require_root()?;
    let metadata = fs::symlink_metadata(state)?;
    if state.parent() != Some(Path::new(BASE))
        || !metadata.is_dir()
        || metadata.uid() != 0
        || metadata.mode() & 0o777 != 0o700
    {
        return Err(invalid("unsafe radio session path"));
    }
    loop {
        if state.join("cleaned").exists() {
            return Ok(());
        }
        let snapshot = Snapshot::decode(&fs::read_to_string(state.join("snapshot"))?)?;
        let now = uptime()?;
        let alive = process_matches(snapshot.parent_pid, snapshot.parent_start);
        let stopped = alive && process_state(snapshot.parent_pid).is_ok_and(|state| state == 'T');
        let stop_age = state.join("stop").exists().then_some(now);
        if now > snapshot.deadline || !alive || stopped {
            return recover_detached(state, snapshot);
        }
        if stop_age.is_some() {
            thread::sleep(Duration::from_secs(5));
            if !state.join("cleaned").exists() {
                let snapshot = Snapshot::decode(&fs::read_to_string(state.join("snapshot"))?)?;
                return recover_detached(state, snapshot);
            }
            return Ok(());
        }
        thread::sleep(Duration::from_secs(1));
    }
}
struct RecoveryLock(PathBuf);
impl RecoveryLock {
    fn claim(state: &Path) -> io::Result<Self> {
        let path = state.join("recovery-lock");
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for RecoveryLock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}
fn recover_detached(state: &Path, snapshot: Snapshot) -> io::Result<()> {
    let _lock = RecoveryLock::claim(state)
        .map_err(|_| io::Error::new(io::ErrorKind::AlreadyExists, "recovery already running"))?;
    if state.join("cleaned").exists() {
        return Ok(());
    }
    if process_matches(snapshot.parent_pid, snapshot.parent_start) {
        let _ = signal(snapshot.parent_pid, libc::SIGCONT);
        let _ = signal(snapshot.parent_pid, libc::SIGTERM);
        thread::sleep(Duration::from_secs(2));
        if process_matches(snapshot.parent_pid, snapshot.parent_start) {
            let _ = signal(snapshot.parent_pid, libc::SIGKILL);
        }
    }
    let mut snapshot = snapshot;
    let errors = restore(state, &mut snapshot, None);
    if errors.is_empty() {
        let _ = fs::remove_file(RECOVERY);
        Ok(())
    } else {
        for error in &errors {
            eprintln!("detached radio recovery: {error}");
        }
        let _ = fs::write(
            RECOVERY,
            format!(
                "detached recovery errors={}\n{}\n",
                errors.len(),
                errors.join("\n")
            ),
        );
        Err(io::Error::other(format!(
            "detached recovery had {} errors",
            errors.len()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_round_trip_and_rejects_ambiguous_state() {
        let snapshot = Snapshot {
            parent_pid: 123,
            parent_start: 456,
            deadline: 999,
            power: Some(1),
            wifi_cmd: Some(0),
            wifi_enable: Some(1),
            wifid_pid: Some(42),
            wifid_start: Some(43),
            original_channel: 44,
            power_saved: true,
            wifi_saved: true,
            manager_may_be_paused: true,
            radio_armed: true,
            tun_may_exist: true,
            rx_may_be_loaded: true,
            tx_may_be_loaded: true,
        };
        let encoded = snapshot.encode();
        assert_eq!(Snapshot::decode(&encoded).unwrap(), snapshot);
        assert!(Snapshot::decode(&(encoded.clone() + "deadline=999\n")).is_err());
        assert!(Snapshot::decode(&encoded.replace("parent_pid=123", "parent_pid=0")).is_err());
        assert!(Snapshot::decode(&encoded.replace("deadline=999", "other=999")).is_err());
    }
    #[test]
    fn original_channel_is_explicit_and_bounded() {
        assert_eq!(original_channel("Not connected.").unwrap(), 44);
        assert_eq!(original_channel("    freq: 2437\n").unwrap(), 6);
        assert_eq!(original_channel("    freq: 5220\n").unwrap(), 44);
        assert!(original_channel("    freq: 2412\n").is_err());
        assert!(original_channel("    connected without a frequency\n").is_err());
    }
    #[test]
    fn process_stat_start_is_not_confused_by_spaces_in_comm() {
        // Field 22 is 20 fields after the closing parenthesis (field 3 is index 0).
        let stat = "123 (a process) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 456 20";
        let end = stat.rfind(')').unwrap();
        let fields: Vec<_> = stat[end + 1..].split_whitespace().collect();
        assert_eq!(fields.get(19).unwrap(), &"456");
    }
    #[test]
    fn stop_wait_observes_a_real_child_transition() {
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        let pid = child.id();
        let result = (|| {
            let start = process_start(pid)?;
            signal(pid, libc::SIGSTOP)?;
            wait_for_wifid_stop(pid, start)
        })();
        let _ = signal(pid, libc::SIGCONT);
        let _ = child.kill();
        let _ = child.wait();
        result.unwrap();
    }
}
