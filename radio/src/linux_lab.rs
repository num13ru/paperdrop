//! Explicit Linux lab transport. Radio state and TUN configuration belong to
//! the independent controller/watchdog, not this process.
use owly_awdl::{
    Action, Channel, Config, Input, Ipv6Packet, MacAddr, Node, PeerInfo, Presence,
    RadioConstraints, Time,
    driver::{self, Air, Netif, Received},
    frame::Frame,
};
use std::{
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::Ipv6Addr,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::fs::{FileTypeExt, OpenOptionsExt},
    },
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::unix::AsyncFd,
    sync::{mpsc, watch},
};

pub struct Options {
    pub source: MacAddr,
    pub channel: u8,
    pub seconds: u64,
    pub until_stopped: bool,
    pub budget: usize,
    pub wait_ack: bool,
    pub tx_only: bool,
    pub rx_check: bool,
    pub tun_check: bool,
    pub allow_ap_channel: bool,
    pub bootstrap_tx: bool,
    pub tun: Option<String>,
    /// An owned duplicate of the controller's attached single-queue TUN.
    /// Supplying it avoids a second TUNSETIFF attachment, which returns EBUSY.
    pub tun_fd: Option<File>,
    pub monitor: String,
    /// Set by the application to request an orderly transport stop.
    pub stop: Option<tokio::sync::oneshot::Receiver<()>>,
    /// Fired once Owly's driver and both receive producers are running.
    pub ready: Option<tokio::sync::oneshot::Sender<()>>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
fn register<T: AsRawFd>(fd: T) -> io::Result<AsyncFd<T>> {
    // SAFETY: the owned File/OwnedFd remains open and unchanged while AsyncFd owns it.
    unsafe { AsyncFd::register(fd) }.map_err(|e| io::Error::other(e.to_string()))
}
fn interface(name: &str) -> io::Result<u32> {
    if name.is_empty()
        || name.len() > 15
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
    {
        return Err(invalid("invalid interface name"));
    }
    let name = CString::new(name).map_err(|_| invalid("invalid interface name"))?;
    // SAFETY: valid NUL-terminated name, only queried for this call.
    let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
    if index == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(index)
    }
}
fn open_probe(path: &str, write: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options
        .read(!write)
        .write(write)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOFOLLOW);
    let file = options.open(path)?;
    if !file.metadata()?.file_type().is_char_device() {
        return Err(invalid("probe endpoint must be a character device"));
    }
    Ok(file)
}
fn verify_source(source: MacAddr) -> io::Result<()> {
    let actual: MacAddr = fs::read_to_string("/sys/class/net/wlan0/address")?
        .trim()
        .parse()
        .map_err(|_| invalid("could not parse wlan0 address"))?;
    if actual != source {
        return Err(invalid("source must match actual wlan0 address"));
    }
    Ok(())
}
fn module_bool(name: &str) -> io::Result<bool> {
    match fs::read_to_string(format!("/sys/module/kodrop_tx_probe/parameters/{name}"))?.trim() {
        "Y" | "1" => Ok(true),
        "N" | "0" => Ok(false),
        _ => Err(invalid("unknown probe boolean value")),
    }
}
fn verify_tx(options: &Options) -> io::Result<()> {
    if !module_bool("enable_tx")?
        || !module_bool("direct_msdu")?
        || module_bool("wait_ack")? != options.wait_ack
    {
        return Err(invalid(
            "TX helper enable/direct/ACK parameters do not match lab policy",
        ));
    }
    let budget: usize = fs::read_to_string("/sys/module/kodrop_tx_probe/parameters/tx_budget")?
        .trim()
        .parse()
        .map_err(|_| invalid("invalid module TX budget"))?;
    let mut status = String::new();
    open_probe("/dev/kodrop_tx_probe", false)?.read_to_string(&mut status)?;
    if options.until_stopped {
        return crate::lab_wire::validate_renewable_status(&status, options.budget as u64);
    }
    let attempted: usize = status
        .split_whitespace()
        .find_map(|field| field.strip_prefix("attempted="))
        .ok_or_else(|| invalid("TX helper status lacks attempted count"))?
        .parse()
        .map_err(|_| invalid("invalid attempted count"))?;
    if attempted.saturating_add(options.budget) > budget {
        return Err(invalid(
            "TX helper has insufficient unused budget; reload it explicitly",
        ));
    }
    if budget < options.budget {
        return Err(invalid(
            "module TX budget is lower than requested lab budget",
        ));
    }
    if let Ok(value) = fs::read_to_string("/sys/module/kodrop_tx_probe/parameters/tx_lifetime_ms") {
        let lifetime: u64 = value
            .trim()
            .parse()
            .map_err(|_| invalid("invalid helper lifetime"))?;
        crate::lab_wire::validate_helper_lifetime(lifetime, options.seconds)?;
    } else if options.budget > 16 {
        return Err(invalid(
            "stream budget requires the bounded-lifetime helper",
        ));
    }
    Ok(())
}
fn verify_rx_export(options: &Options) -> io::Result<()> {
    if fs::read_to_string("/sys/module/kodrop_rx_probe/parameters/ifname")?.trim() != "wlan0" {
        return Err(invalid("raw observer interface must match wlan0/source"));
    }
    let mut status = String::new();
    open_probe("/dev/kodrop_rx_probe", false)?.read_to_string(&mut status)?;
    for (key, expected) in [
        ("count_only", "0"),
        ("raw_payload_export", "1"),
        ("attached", "1"),
        ("active", "1"),
    ] {
        let prefix = format!("{key}=");
        if !status
            .split_whitespace()
            .any(|field| field.strip_prefix(&prefix) == Some(expected))
        {
            return Err(invalid(
                "bootstrap requires a live attached raw-export observer; count-only is insufficient",
            ));
        }
    }
    if options.until_stopped {
        return crate::lab_wire::validate_renewable_status(&status, 1);
    }
    let seconds: u64 = status
        .split_whitespace()
        .find_map(|field| field.strip_prefix("capture_seconds="))
        .ok_or_else(|| invalid("RX status lacks lease duration"))?
        .parse()
        .map_err(|_| invalid("invalid RX lease duration"))?;
    if seconds < options.seconds {
        return Err(invalid(
            "RX lease duration is shorter than requested lab session",
        ));
    }
    Ok(())
}
fn config(options: &Options) -> Config {
    let mut config = Config::new(
        options.source,
        "PaperDrop",
        RadioConstraints {
            channel: Channel(options.channel),
            presence: Presence::Fixed,
        },
    );
    config.no_ack = !options.wait_ack;
    config.amsdu = false;
    config.accept_addba = false;
    config.neighbour_echo = !options.tx_only && !options.rx_check;
    config.rssi_threshold = None;
    config
}

pub(crate) fn renew_helper(path: &str, milliseconds: u32, budget: u32) -> io::Result<()> {
    let mut status = String::new();
    open_probe(path, false)?.read_to_string(&mut status)?;
    let epoch = crate::lab_wire::renewable_epoch(&status, budget.into())?;
    let record = crate::lab_wire::renewal_record(milliseconds, budget, epoch);
    if open_probe(path, true)?.write(&record)? != record.len() {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "short radio lease write",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TxStats {
    pub queued: u64,
    pub attempted: u64,
    pub accepted: u64,
    pub write_calls: u64,
    pub rate_limited: u64,
    pub errors: u64,
}
#[derive(Clone, Copy, Debug, Default)]
struct IoStats {
    actions: u64,
    action_records_read: u64,
    action_rejected: u64,
    action_other_channel: u64,
    action_invalid_tlvs: u64,
    action_unsupported: u64,
    action_first_rejected: Option<crate::lab_wire::ActionRejection>,
    data: u64,
    tun_outbound: u64,
    tun_read_total: u64,
    tun_rejected_non_eui64: u64,
    tun_rejected_invalid: u64,
    tun_first_rejected: Option<(Ipv6Addr, Ipv6Addr)>,
    tun_delivered: u64,
    tun_dropped: u64,
}
type SharedIo = Arc<Mutex<IoStats>>;
struct TxPipe {
    queue: mpsc::Sender<Frame>,
    state: Arc<Mutex<TxStats>>,
    failure: watch::Sender<Option<String>>,
    source: MacAddr,
    wait_ack: bool,
    budget: Option<u64>,
}
struct TxWorker {
    state: Arc<Mutex<TxStats>>,
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}
impl TxPipe {
    fn start(
        options: &Options,
        failure: watch::Sender<Option<String>>,
    ) -> io::Result<(Self, TxWorker)> {
        verify_tx(options)?;
        let mut file = open_probe("/dev/kodrop_tx_probe", true)?;
        let (queue, mut jobs) = mpsc::channel::<Frame>(16);
        let state = Arc::new(Mutex::new(TxStats::default()));
        let worker_state = state.clone();
        let errors = failure.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let deadline =
            (!options.until_stopped).then(|| Instant::now() + Duration::from_secs(options.seconds));
        let thread = std::thread::Builder::new()
            .name("paperdrop-tx".into())
            .spawn(move || {
                while let Some(frame) = jobs.blocking_recv() {
                    if cancelled.load(Ordering::Relaxed)
                        || deadline.is_some_and(|limit| Instant::now() >= limit)
                    {
                        break;
                    }
                    let record = match crate::tx_record(&frame.bytes) {
                        Ok(record) => record,
                        Err(error) => {
                            errors.send_replace(Some(error.to_string()));
                            break;
                        }
                    };
                    let report = crate::lab_wire::write_record_bounded(
                        &mut file,
                        &record,
                        deadline.unwrap_or_else(|| Instant::now() + Duration::from_secs(2)),
                        &cancelled,
                    );
                    let mut stats = worker_state.lock().unwrap();
                    stats.write_calls += report.calls as u64;
                    stats.rate_limited += report.rate_limited as u64;
                    stats.attempted += (report.calls - report.rate_limited) as u64;
                    match report.result {
                        Ok(()) => stats.accepted += 1,
                        Err(error)
                            if cancelled.load(Ordering::Relaxed)
                                && error.kind() == io::ErrorKind::Interrupted =>
                        {
                            break;
                        }
                        Err(error) => {
                            stats.errors += 1;
                            errors.send_replace(Some(format!("bounded TX write failed: {error}")));
                            break;
                        }
                    }
                }
            })?;
        Ok((
            Self {
                queue,
                state: state.clone(),
                failure,
                source: options.source,
                wait_ack: options.wait_ack,
                budget: (!options.until_stopped).then_some(options.budget as u64),
            },
            TxWorker {
                state,
                stop,
                thread,
            },
        ))
    }
    fn send(&mut self, frame: Frame) -> Result<(), Frame> {
        if !crate::bounded_air::eligible(&frame, self.source, self.wait_ack) {
            self.failure
                .send_replace(Some("unsupported live Node TX metadata".into()));
            return Ok(());
        }
        let mut state = self.state.lock().unwrap();
        if self.budget.is_some_and(|budget| state.queued >= budget) {
            self.failure
                .send_replace(Some("bounded TX budget exhausted".into()));
            return Ok(());
        }
        match self.queue.try_send(frame) {
            Ok(()) => {
                state.queued += 1;
                Ok(())
            }
            Err(mpsc::error::TrySendError::Full(frame)) => Err(frame),
            Err(mpsc::error::TrySendError::Closed(_)) => {
                self.failure.send_replace(Some("TX worker stopped".into()));
                Ok(())
            }
        }
    }
}
impl TxWorker {
    fn finish(self, drain: bool) -> io::Result<TxStats> {
        if !drain {
            self.stop.store(true, Ordering::Relaxed);
        }
        self.thread
            .join()
            .map_err(|_| io::Error::other("TX worker panicked"))?;
        Ok(*self.state.lock().unwrap())
    }
}
struct LabAir {
    received: mpsc::Receiver<Received>,
    tx: TxPipe,
    failure: watch::Receiver<Option<String>>,
}
impl Air for LabAir {
    async fn recv(&mut self) -> io::Result<Received> {
        loop {
            if let Some(reason) = self.failure.borrow().clone() {
                return Err(io::Error::other(reason));
            }
            tokio::select! {
                frame = self.received.recv() => return frame.ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "raw RX producers stopped")),
                result = self.failure.changed() => { if result.is_err() { return Err(io::Error::other("lab status channel closed")); } },
            }
        }
    }
    fn send(&mut self, frame: Frame) -> Result<(), Frame> {
        self.tx.send(frame)
    }
}

/// Attach only an existing TUN configured by the controller, without setting
/// any addresses, MTU, routes, sysctls, radio modes, or persistence.
struct Tun {
    fd: AsyncFd<File>,
    buffer: Vec<u8>,
    stats: SharedIo,
}
struct TunRead {
    packet: Option<Ipv6Packet>,
    addresses: Option<(Ipv6Addr, Ipv6Addr)>,
}
impl Tun {
    fn attach_existing(
        name: &str,
        source: MacAddr,
        stats: SharedIo,
        attached: Option<File>,
    ) -> io::Result<Self> {
        interface(name)?;
        let flags = fs::read_to_string(format!("/sys/class/net/{name}/tun_flags"))?;
        let flags = u32::from_str_radix(flags.trim().trim_start_matches("0x"), 16)
            .map_err(|_| invalid("invalid TUN flags"))?;
        if flags & 0x1001 != 0x1001 {
            return Err(invalid("existing interface must be TUN with IFF_NO_PI"));
        }
        let link_flags = fs::read_to_string(format!("/sys/class/net/{name}/flags"))?;
        let link_flags = u32::from_str_radix(link_flags.trim().trim_start_matches("0x"), 16)
            .map_err(|_| invalid("invalid TUN link flags"))?;
        if link_flags & 1 == 0 || link_flags & 0x1000 == 0 {
            return Err(invalid("TUN must already be up with multicast enabled"));
        }
        let expected = source
            .link_local()
            .octets()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        if !fs::read_to_string("/proc/net/if_inet6")?
            .lines()
            .any(|line| {
                let fields: Vec<_> = line.split_whitespace().collect();
                fields.len() == 6 && fields[0] == expected && fields[5] == name
            })
        {
            return Err(invalid("TUN lacks the expected EUI-64 link-local address"));
        }
        let file = match attached {
            Some(file) => file,
            None => {
                let file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                    .open("/dev/net/tun")?;
                // SAFETY: ifreq is initialized, its name is bounded and NUL-terminated;
                // TUNSETIFF reads/writes exactly this kernel-defined request structure.
                let mut request: libc::ifreq = unsafe { std::mem::zeroed() };
                for (out, byte) in request.ifr_name.iter_mut().zip(name.bytes()) {
                    *out = byte as libc::c_char;
                }
                request.ifr_ifru.ifru_flags = (libc::IFF_TUN | libc::IFF_NO_PI) as libc::c_short;
                // SAFETY: the initialized ifreq remains valid and writable for TUNSETIFF.
                if unsafe { libc::ioctl(file.as_raw_fd(), 0x400454ca as _, &mut request) } < 0 {
                    return Err(io::Error::last_os_error());
                }
                file
            }
        };
        Ok(Self {
            fd: register(file)?,
            buffer: vec![0; 65536],
            stats,
        })
    }
    async fn read_packet(&mut self) -> io::Result<TunRead> {
        loop {
            let mut ready = self.fd.readable().await?;
            match ready.try_io(|fd| fd.get_ref().read(&mut self.buffer)) {
                Ok(Ok(0)) => {
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "TUN closed"));
                }
                Ok(Ok(size)) => {
                    let bytes = &self.buffer[..size];
                    let addresses = if bytes.len() >= 40 && bytes[0] >> 4 == 6 {
                        Some((
                            Ipv6Addr::from(<[u8; 16]>::try_from(&bytes[8..24]).unwrap()),
                            Ipv6Addr::from(<[u8; 16]>::try_from(&bytes[24..40]).unwrap()),
                        ))
                    } else {
                        None
                    };
                    let packet = Ipv6Packet::from_ip(bytes.to_vec());
                    let mut stats = self.stats.lock().unwrap();
                    stats.tun_read_total += 1;
                    if packet.is_some() {
                        stats.tun_outbound += 1;
                    } else if let Some(addresses) = addresses {
                        stats.tun_rejected_non_eui64 += 1;
                        stats.tun_first_rejected.get_or_insert(addresses);
                    } else {
                        stats.tun_rejected_invalid += 1;
                    }
                    return Ok(TunRead { packet, addresses });
                }
                Ok(Err(error)) => return Err(error),
                Err(_) => {}
            }
        }
    }
}
impl Netif for Tun {
    async fn recv(&mut self) -> io::Result<Ipv6Packet> {
        loop {
            if let Some(packet) = self.read_packet().await?.packet {
                return Ok(packet);
            }
        }
    }
    fn deliver(&mut self, packet: Ipv6Packet) {
        let result = self.fd.get_ref().write(&packet.data);
        let mut stats = self.stats.lock().unwrap();
        if matches!(result, Ok(size) if size == packet.data.len()) {
            stats.tun_delivered += 1;
        } else {
            stats.tun_dropped += 1;
        }
    }
}

struct ActionRx {
    fd: AsyncFd<File>,
    buffer: Vec<u8>,
    channel: u8,
    stats: SharedIo,
}
impl ActionRx {
    fn open(channel: u8, stats: SharedIo) -> io::Result<Self> {
        Ok(Self {
            fd: register(open_probe("/dev/kodrop_rx_frames", false)?)?,
            buffer: vec![0; crate::MAX_FRAME + 8],
            channel,
            stats,
        })
    }
    async fn read_record(&mut self) -> io::Result<usize> {
        loop {
            let mut ready = self.fd.readable().await?;
            match ready.try_io(|fd| fd.get_ref().read(&mut self.buffer)) {
                Ok(Ok(0)) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "action export deadline ended or detached",
                    ));
                }
                Ok(Ok(size)) => {
                    self.stats.lock().unwrap().action_records_read += 1;
                    return Ok(size);
                }
                Ok(Err(error)) => return Err(error),
                Err(_) => {}
            }
        }
    }
    async fn recv_strict(&mut self) -> io::Result<Received> {
        let size = self.read_record().await?;
        Ok(Received {
            bytes: crate::lab_wire::action_record(&self.buffer[..size], self.channel)?.to_vec(),
            rssi: None,
        })
    }
    async fn recv_runtime(&mut self) -> io::Result<Received> {
        loop {
            let size = self.read_record().await?;
            match crate::lab_wire::runtime_action_record(&self.buffer[..size], self.channel)? {
                Ok(frame) => {
                    return Ok(Received {
                        bytes: frame.to_vec(),
                        rssi: None,
                    });
                }
                Err(rejected) => {
                    let mut stats = self.stats.lock().unwrap();
                    stats.action_rejected += 1;
                    stats.action_first_rejected.get_or_insert(rejected);
                    match rejected.reason {
                        "other_channel" => stats.action_other_channel += 1,
                        "invalid_tlvs" => stats.action_invalid_tlvs += 1,
                        _ => stats.action_unsupported += 1,
                    }
                    if stats.action_rejected.is_power_of_two() {
                        println!(
                            "event=action_rejected count={} channel={} frame_len={} reason={}",
                            stats.action_rejected,
                            rejected.channel,
                            rejected.frame_len,
                            rejected.reason
                        );
                    }
                }
            }
        }
    }
}
struct DataRx {
    fd: AsyncFd<OwnedFd>,
    buffer: Vec<u8>,
    index: i32,
}
impl DataRx {
    fn open(name: &str) -> io::Result<Self> {
        let index = interface(name)? as i32;
        if fs::read_to_string(format!("/sys/class/net/{name}/type"))?.trim() != "803" {
            return Err(invalid("data interface must be existing radiotap type803"));
        }
        // SAFETY: successful socket returns a new owned descriptor; protocol0
        // avoids receiving anything until the explicit interface bind.
        let raw = unsafe {
            libc::socket(
                libc::AF_PACKET,
                libc::SOCK_RAW | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                0,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: raw is a newly returned socket with unique ownership.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: all-zero is a valid base for sockaddr_ll; fields are set below.
        let mut address: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
        address.sll_family = libc::AF_PACKET as u16;
        address.sll_protocol = (libc::ETH_P_ALL as u16).to_be();
        address.sll_ifindex = index;
        // SAFETY: valid initialized sockaddr_ll of its exact size.
        if unsafe {
            libc::bind(
                fd.as_raw_fd(),
                (&address as *const libc::sockaddr_ll).cast(),
                std::mem::size_of_val(&address) as libc::socklen_t,
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            fd: register(fd)?,
            buffer: vec![0; 16384],
            index,
        })
    }
    async fn recv(&mut self) -> io::Result<Received> {
        loop {
            let mut ready = self.fd.readable().await?;
            let packet = ready.try_io(|fd| {
                // SAFETY: all-zero is a valid base for the recvfrom output address.
                let mut source: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
                let mut length = std::mem::size_of_val(&source) as libc::socklen_t;
                // SAFETY: mutable buffers cover their stated lengths and source
                // remains valid for the synchronous recvfrom call.
                let size = unsafe {
                    libc::recvfrom(
                        fd.as_raw_fd(),
                        self.buffer.as_mut_ptr().cast(),
                        self.buffer.len(),
                        libc::MSG_TRUNC,
                        (&mut source as *mut libc::sockaddr_ll).cast(),
                        &mut length,
                    )
                };
                if size < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok((size as usize, source.sll_ifindex, source.sll_pkttype))
                }
            });
            match packet {
                Ok(Ok((size, index, kind)))
                    if size <= self.buffer.len() && index == self.index && kind != 4 =>
                {
                    if let Some(frame) = crate::lab_wire::radiotap_frame(&self.buffer[..size])
                        && matches!(
                            owly_awdl::frame::parse(frame),
                            Ok(owly_awdl::frame::Received::Data { .. })
                        )
                    {
                        return Ok(Received {
                            bytes: frame.to_vec(),
                            rssi: None,
                        });
                    }
                }
                Ok(Ok(_)) => {}
                Ok(Err(error)) => return Err(error),
                Err(_) => {}
            }
        }
    }
}

pub async fn run(mut options: Options) -> io::Result<()> {
    crate::lab_wire::validate_mode_limits(
        options.seconds,
        options.budget,
        options.until_stopped,
        !options.tx_only && !options.rx_check && !options.tun_check,
    )?;
    verify_source(options.source)?;
    if options.tun_check {
        return check_tun(options).await;
    }
    let valid_channel = [6, 44, 149].contains(&options.channel)
        || (options.channel == 36 && (options.rx_check || options.allow_ap_channel));
    if !valid_channel {
        return Err(invalid("invalid bounded lab settings"));
    }
    if options.tx_only {
        return burst(options).await;
    }
    let io_stats: SharedIo = Arc::new(Mutex::new(IoStats::default()));
    let mut actions = ActionRx::open(options.channel, io_stats.clone())?;
    let first = if options.bootstrap_tx {
        verify_rx_export(&options)?;
        println!("event=raw_export_preflight attached=true active=true peer_verified=false");
        None
    } else {
        let first = tokio::time::timeout(
            Duration::from_secs(options.seconds.min(5)),
            actions.recv_strict(),
        )
        .await
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                "no validated raw AWDL action received",
            )
        })??;
        println!(
            "event=raw_action_verified bytes={} channel={}",
            first.bytes.len(),
            options.channel
        );
        Some(first)
    };
    if options.rx_check {
        return Ok(());
    }
    let tun = options
        .tun
        .as_deref()
        .ok_or_else(|| invalid("full lab requires --tun EXISTING_TUN"))?
        .to_owned();
    let data = DataRx::open(&options.monitor)
        .map_err(|error| io::Error::new(error.kind(), format!("data RX open: {error}")))?;
    let (failure_tx, mut failure_rx) = watch::channel(None);
    let (tx, worker) = TxPipe::start(&options, failure_tx.clone())
        .map_err(|error| io::Error::new(error.kind(), format!("TX pipe open: {error}")))?;
    let (frames_tx, frames_rx) = mpsc::channel(32);
    if let Some(first) = first {
        io_stats.lock().unwrap().actions += 1;
        frames_tx
            .try_send(first)
            .map_err(|_| io::Error::other("initial RX queue failed"))?;
    }
    let action_failure = failure_tx.clone();
    let action_frames = frames_tx.clone();
    let action_stats = io_stats.clone();
    let action_task = tokio::spawn(async move {
        loop {
            match actions.recv_runtime().await {
                Ok(frame) => {
                    action_stats.lock().unwrap().actions += 1;
                    if action_frames.send(frame).await.is_err() {
                        break;
                    }
                }
                Err(error) => {
                    action_failure.send_replace(Some(error.to_string()));
                    break;
                }
            }
        }
    });
    let data_failure = failure_tx.clone();
    let mut data = data;
    let data_stats = io_stats.clone();
    let data_task = tokio::spawn(async move {
        loop {
            match data.recv().await {
                Ok(frame) => {
                    data_stats.lock().unwrap().data += 1;
                    if frames_tx.send(frame).await.is_err() {
                        break;
                    }
                }
                Err(error) => {
                    data_failure.send_replace(Some(error.to_string()));
                    break;
                }
            }
        }
    });
    let (peers, mut peer_events) = watch::channel(Vec::<PeerInfo>::new());
    let cfg = config(&options);
    let source = options.source;
    let air_failure = failure_rx.clone();
    let tun_stats = io_stats.clone();
    let tun_fd = options.tun_fd.take();
    let running = match driver::spawn(
        cfg,
        move || {
            Ok((
                LabAir {
                    received: frames_rx,
                    tx,
                    failure: air_failure,
                },
                Tun::attach_existing(&tun, source, tun_stats, tun_fd)?,
            ))
        },
        peers,
    ) {
        Ok(running) => running,
        Err(error) => {
            action_task.abort();
            data_task.abort();
            let _ = action_task.await;
            let _ = data_task.await;
            let _ = worker.finish(false);
            return Err(io::Error::new(
                error.kind(),
                format!("AWDL/TUN startup: {error}"),
            ));
        }
    };
    let mut node_failed = running.failed();
    if let Some(ready) = options.ready.take() {
        let _ = ready.send(());
    }
    println!(
        "event=lab_started mode=awdl_tun tx_epoch_budget={} seconds={} until_stopped={} ap_channel_bootstrap={} router_independence_proven=false peer_verified=false bootstrap_tx={} air_drop_ready=false",
        options.budget,
        options.seconds,
        options.until_stopped,
        options.channel == 36,
        options.bootstrap_tx
    );
    let deadline = async {
        if options.until_stopped {
            std::future::pending::<()>().await;
        } else {
            tokio::time::sleep(Duration::from_secs(options.seconds)).await;
        }
    };
    tokio::pin!(deadline);
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut failure = None;
    loop {
        tokio::select! {
            _ = &mut deadline => { println!("event=lab_deadline"); break; },
            _ = async {
                match &mut options.stop {
                    Some(stop) => { let _ = stop.await; },
                    None => std::future::pending::<()>().await,
                }
            } => { println!("event=lab_stop_requested"); break; },
            result = tokio::signal::ctrl_c() => { result?; break; },
            _ = terminate.recv() => break,
            _ = failure_rx.changed() => { if let Some(reason) = failure_rx.borrow().clone() { println!("event=lab_stopped reason={reason:?}"); failure = Some(reason); break; } },
            _ = node_failed.changed() => { if let Some(reason) = node_failed.borrow().clone() { println!("event=node_stopped reason={reason:?}"); failure = Some(reason); break; } },
            result = peer_events.changed() => { if result.is_err() { break; } let count = peer_events.borrow().len(); println!("event=peers count={count} peer_verified={}", count > 0); },
        }
    }
    running.stop();
    action_task.abort();
    data_task.abort();
    let _ = action_task.await;
    let _ = data_task.await;
    let stats = worker.finish(false)?;
    println!("event=tx_summary stats={stats:?} queue_acceptance_only=true");
    println!("event=io_summary stats={:?}", *io_stats.lock().unwrap());
    match failure {
        Some(reason) => Err(io::Error::other(reason)),
        None => Ok(()),
    }
}

/// Read an explicitly owned/configured TUN only. No raw RX/TX endpoint, packet
/// socket, radio command, module, or protocol Node is opened or started.
async fn check_tun(options: Options) -> io::Result<()> {
    let name = options
        .tun
        .as_deref()
        .ok_or_else(|| invalid("TUN check requires --tun EXISTING_TUN"))?;
    let stats: SharedIo = Arc::new(Mutex::new(IoStats::default()));
    let mut tun = Tun::attach_existing(name, options.source, stats.clone(), None)?;
    let deadline = tokio::time::sleep(Duration::from_secs(options.seconds));
    tokio::pin!(deadline);
    println!(
        "event=tun_check_started interface={name:?} seconds={} tx_opened=false raw_rx_opened=false radio_managed=false",
        options.seconds
    );
    let mut printed = 0;
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            result = tun.read_packet() => {
                let read = result?;
                if printed < 8 {
                    println!("event=tun_check_packet addresses={:?} eui64_eligible={}", read.addresses, read.packet.is_some());
                    printed += 1;
                }
            },
            result = tokio::signal::ctrl_c() => { result?; break; },
        }
    }
    println!(
        "event=tun_check_summary stats={:?} tx_opened=false raw_rx_opened=false",
        *stats.lock().unwrap()
    );
    Ok(())
}

async fn burst(options: Options) -> io::Result<()> {
    let (failure, failed) = watch::channel(None);
    let (mut tx, worker) = TxPipe::start(&options, failure)?;
    let mut node = Node::new(config(&options), Time(1));
    let epoch = Instant::now();
    let mut next = Time(1);
    println!(
        "event=lab_started mode=tx_only evolving_node=true receive_enabled=false tun_enabled=false router_independence_proven=false air_drop_ready=false"
    );
    let result = async {
        loop {
            if epoch.elapsed() >= Duration::from_secs(options.seconds)
                || tx.state.lock().unwrap().queued >= options.budget as u64
            {
                break;
            }
            if let Some(reason) = failed.borrow().clone() {
                return Err(io::Error::other(reason));
            }
            tokio::time::sleep_until(tokio::time::Instant::from_std(
                epoch + Duration::from_micros(next.0.saturating_sub(1)),
            ))
            .await;
            let now = Time(epoch.elapsed().as_micros() as u64 + 1);
            for action in node.handle(Input::Timer(now)) {
                match action {
                    Action::Transmit { frame, .. } => {
                        if tx.state.lock().unwrap().queued < options.budget as u64
                            && tx.send(frame).is_err()
                        {
                            return Err(io::Error::new(
                                io::ErrorKind::WouldBlock,
                                "bounded TX worker queue full",
                            ));
                        }
                    }
                    Action::ArmTimer(timer) => next = timer,
                    _ => {}
                }
            }
        }
        Ok(())
    }
    .await;
    drop(tx);
    let stats = worker.finish(true)?;
    println!("event=tx_summary stats={stats:?} queue_acceptance_only=true");
    result
}
