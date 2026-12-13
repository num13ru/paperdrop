//! Bounded nl80211 remain-on-channel controller derived from KODrop's
//! `hold-channel.lua`. It requests channel grants, never management-frame TX.
use std::{
    collections::BTreeMap,
    ffi::CString,
    io,
    mem::{size_of, zeroed},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const CTRL: u16 = 16;
const ROC_READY: u8 = 55;
const ROC_EXPIRED: u8 = 56;
const IFINDEX: u16 = 3;
const FREQUENCY: u16 = 38;
const DURATION: u16 = 87;
const COOKIE: u16 = 88;
const FREQUENCY_MHZ: u32 = 5220;
const MAX_REQUESTS: usize = 64;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
fn align4(value: usize) -> usize {
    value.div_ceil(4) * 4
}
fn u16_at(data: &[u8], at: usize) -> io::Result<u16> {
    Ok(u16::from_le_bytes(
        data.get(at..at + 2)
            .ok_or_else(|| invalid("short u16"))?
            .try_into()
            .unwrap(),
    ))
}
fn u32_at(data: &[u8], at: usize) -> io::Result<u32> {
    Ok(u32::from_le_bytes(
        data.get(at..at + 4)
            .ok_or_else(|| invalid("short u32"))?
            .try_into()
            .unwrap(),
    ))
}
fn attribute(kind: u16, value: &[u8]) -> Vec<u8> {
    let length = 4 + value.len();
    let mut out = Vec::with_capacity(align4(length));
    out.extend_from_slice(&(length as u16).to_le_bytes());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(value);
    out.resize(align4(length), 0);
    out
}
fn message(kind: u16, flags: u16, sequence: u32, port: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + payload.len());
    out.extend_from_slice(&((16 + payload.len()) as u32).to_le_bytes());
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&sequence.to_le_bytes());
    out.extend_from_slice(&port.to_le_bytes());
    out.extend_from_slice(payload);
    out
}
fn genl(command: u8, attributes: &[u8]) -> Vec<u8> {
    let mut out = vec![command, 1, 0, 0];
    out.extend_from_slice(attributes);
    out
}

#[derive(Debug)]
struct Message {
    kind: u16,
    sequence: u32,
    command: Option<u8>,
    attributes: BTreeMap<u16, Vec<u8>>,
    error: Option<i32>,
}
fn attributes(mut data: &[u8]) -> io::Result<BTreeMap<u16, Vec<u8>>> {
    let mut result = BTreeMap::new();
    while !data.is_empty() {
        if data.len() < 4 {
            return Err(invalid("short attribute header"));
        }
        let length = u16_at(data, 0)? as usize;
        if length < 4 || length > data.len() {
            return Err(invalid("invalid attribute length"));
        }
        let raw = u16_at(data, 2)?;
        if raw & 0x4000 != 0 {
            return Err(invalid("network-byte-order attribute"));
        }
        let kind = raw & 0x3fff;
        // Nested attributes (229) are deliberately retained only by the
        // family resolver, which parses each value independently.
        if result.insert(kind, data[4..length].to_vec()).is_some() {
            return Err(invalid("duplicate attribute"));
        }
        let next = align4(length);
        if next > data.len() && length != data.len() {
            return Err(invalid("short attribute padding"));
        }
        data = data.get(next..).unwrap_or_default();
    }
    Ok(result)
}
fn messages(mut data: &[u8]) -> io::Result<Vec<Message>> {
    let mut result = Vec::new();
    while !data.is_empty() {
        if data.len() < 16 {
            return Err(invalid("short netlink header"));
        }
        let length = u32_at(data, 0)? as usize;
        if length < 16 || length > data.len() {
            return Err(invalid("invalid netlink length"));
        }
        let payload = &data[16..length];
        let mut item = Message {
            kind: u16_at(data, 4)?,
            sequence: u32_at(data, 8)?,
            command: None,
            attributes: BTreeMap::new(),
            error: None,
        };
        if item.kind == 2 {
            if payload.len() < 20 {
                return Err(invalid("short netlink error"));
            }
            item.error = Some(i32::from_le_bytes(payload[..4].try_into().unwrap()));
        } else if item.kind >= 16 {
            if payload.len() < 4 {
                return Err(invalid("short generic header"));
            }
            item.command = Some(payload[0]);
            item.attributes = attributes(&payload[4..])?;
        }
        result.push(item);
        let next = align4(length);
        if next > data.len() && length != data.len() {
            return Err(invalid("short netlink padding"));
        }
        data = data.get(next..).unwrap_or_default();
    }
    Ok(result)
}
fn trim_nuls(mut value: &[u8]) -> &[u8] {
    while value.last() == Some(&0) {
        value = &value[..value.len() - 1];
    }
    value
}
fn find_family(item: &Message) -> Option<(u16, u32)> {
    if item.kind != CTRL {
        return None;
    }
    let family = u16_at(item.attributes.get(&1)?, 0).ok()?;
    if family < 16 || trim_nuls(item.attributes.get(&2)?) != b"nl80211" {
        return None;
    }
    let groups = attributes(item.attributes.get(&7)?).ok()?;
    for encoded in groups.into_values() {
        let group = attributes(&encoded).ok()?;
        if trim_nuls(group.get(&1)?) == b"mlme" {
            return Some((family, u32_at(group.get(&2)?, 0).ok()?));
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Event {
    ready: bool,
    frequency: u32,
    cookie: u64,
    duration: Option<u32>,
}
fn decode_event(item: &Message, family: u16, ifindex: u32) -> io::Result<Option<Event>> {
    if item.kind != family || !matches!(item.command, Some(ROC_READY | ROC_EXPIRED)) {
        return Ok(None);
    }
    let attrs = &item.attributes;
    if !attrs.contains_key(&IFINDEX) {
        return Ok(None);
    }
    let encoded_ifindex = attrs.get(&IFINDEX).unwrap();
    if encoded_ifindex.len() != 4 {
        return Err(invalid("malformed ROC ifindex"));
    }
    if u32_at(encoded_ifindex, 0)? != ifindex {
        return Ok(None);
    }
    let cookie = attrs
        .get(&COOKIE)
        .ok_or_else(|| invalid("missing cookie"))?;
    if cookie.len() != 8
        || attrs.get(&FREQUENCY).is_none_or(|value| value.len() != 4)
        || attrs.get(&DURATION).is_some_and(|value| value.len() != 4)
    {
        return Err(invalid("malformed ROC event"));
    }
    let duration = attrs
        .get(&DURATION)
        .map(|value| u32_at(value, 0))
        .transpose()?;
    let ready = item.command == Some(ROC_READY);
    if ready && duration.is_none() {
        return Err(invalid("READY lacks duration"));
    }
    Ok(Some(Event {
        ready,
        frequency: u32_at(attrs.get(&FREQUENCY).unwrap(), 0)?,
        cookie: u64::from_le_bytes(cookie.as_slice().try_into().unwrap()),
        duration,
    }))
}
fn decode_reply(item: &Message, family: u16, sequence: u32) -> io::Result<Option<u64>> {
    if item.kind != family || item.command != Some(ROC_READY) || item.sequence != sequence {
        return Ok(None);
    }
    if item.attributes.contains_key(&IFINDEX)
        || item.attributes.contains_key(&FREQUENCY)
        || item.attributes.contains_key(&DURATION)
    {
        return Ok(None);
    }
    item.attributes
        .get(&COOKIE)
        .map(|cookie| {
            if cookie.len() != 8 {
                return Err(invalid("short reply cookie"));
            }
            Ok(u64::from_le_bytes(cookie.as_slice().try_into().unwrap()))
        })
        .transpose()
}

#[derive(Debug)]
struct Active {
    sequence: u32,
    requested: u32,
    sent_at: Instant,
    granted_at: Option<Instant>,
    granted_duration: Option<u32>,
    cookie: Option<u64>,
    acked: bool,
    ready: bool,
    expired: bool,
    early: Vec<Event>,
}
impl Active {
    fn apply(&mut self, event: Event) -> io::Result<bool> {
        if event.ready && event.frequency != FREQUENCY_MHZ {
            return Ok(false);
        }
        let Some(cookie) = self.cookie else {
            if self.early.len() >= 16 {
                return Err(invalid("too many events before cookie reply"));
            }
            self.early.push(event);
            return Ok(true);
        };
        if event.cookie != cookie {
            return Ok(false);
        }
        if event.ready {
            let duration = event.duration.ok_or_else(|| invalid("missing duration"))?;
            if !(10..=self.requested).contains(&duration) {
                return Err(invalid("unexpected READY duration"));
            }
            self.ready = true;
            self.granted_at.get_or_insert_with(Instant::now);
            self.granted_duration = Some(duration);
        } else {
            if !self.ready {
                return Err(invalid("EXPIRED arrived before READY"));
            }
            self.expired = true;
        }
        Ok(true)
    }
    fn complete(&self) -> bool {
        self.expired && self.acked && self.cookie.is_some()
    }
}

struct Socket {
    fd: OwnedFd,
    family: u16,
    port: u32,
    ifindex: u32,
}
impl Socket {
    fn send(&self, command: u8, sequence: u32, attrs: &[u8]) -> io::Result<()> {
        let request = message(self.family, 5, sequence, self.port, &genl(command, attrs));
        // SAFETY: request and kernel address remain valid for the synchronous call.
        let sent = unsafe {
            libc::sendto(
                self.fd.as_raw_fd(),
                request.as_ptr().cast(),
                request.len(),
                0,
                (&self.kernel_address() as *const libc::sockaddr_nl).cast(),
                size_of::<libc::sockaddr_nl>() as libc::socklen_t,
            )
        };
        if sent != request.len() as isize {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn kernel_address(&self) -> libc::sockaddr_nl {
        // SAFETY: all-zero is a valid base for sockaddr_nl; fields are set below.
        let mut address: libc::sockaddr_nl = unsafe { zeroed() };
        address.nl_family = libc::AF_NETLINK as u16;
        address
    }
    fn receive(&self, stop: &AtomicBool) -> io::Result<Vec<Message>> {
        if stop.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let mut poll = libc::pollfd {
            fd: self.fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: poll points to one initialized descriptor for at most 100 ms.
        let ready = unsafe { libc::poll(&mut poll, 1, 100) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                return Ok(Vec::new());
            }
            return Err(error);
        }
        if ready == 0 {
            return Ok(Vec::new());
        }
        if poll.revents & (libc::POLLERR | libc::POLLHUP) != 0 {
            return Err(io::Error::other("netlink socket became unavailable"));
        }
        if poll.revents & libc::POLLIN == 0 {
            return Ok(Vec::new());
        }
        let mut bytes = vec![0_u8; 65536];
        let mut source = self.kernel_address();
        let mut length = size_of::<libc::sockaddr_nl>() as libc::socklen_t;
        // SAFETY: buffers have the stated capacities and remain alive throughout.
        let size = unsafe {
            libc::recvfrom(
                self.fd.as_raw_fd(),
                bytes.as_mut_ptr().cast(),
                bytes.len(),
                libc::MSG_TRUNC,
                (&mut source as *mut libc::sockaddr_nl).cast(),
                &mut length,
            )
        };
        if size < 0 {
            let error = io::Error::last_os_error();
            if matches!(
                error.raw_os_error(),
                Some(libc::EINTR | libc::EAGAIN | libc::ENOBUFS)
            ) {
                return Ok(Vec::new());
            }
            return Err(error);
        }
        if source.nl_pid != 0 || length < size_of::<libc::sockaddr_nl>() as u32 {
            return Ok(Vec::new());
        }
        if size as usize > bytes.len() {
            return Ok(Vec::new());
        }
        messages(&bytes[..size as usize])
    }
}

fn open_socket(stop: &AtomicBool) -> io::Result<Socket> {
    let interface = CString::new("wlan0").unwrap();
    // SAFETY: CString is terminated and only queried by this call.
    let ifindex = unsafe { libc::if_nametoindex(interface.as_ptr()) };
    if ifindex == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful socket returns a newly owned descriptor.
    let raw = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            libc::NETLINK_GENERIC,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: raw was just returned by socket and ownership is unique.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    // SAFETY: zero is a valid base for the netlink address.
    let mut address: libc::sockaddr_nl = unsafe { zeroed() };
    address.nl_family = libc::AF_NETLINK as u16;
    // SAFETY: address points to its exact initialized size.
    if unsafe {
        libc::bind(
            fd.as_raw_fd(),
            (&address as *const libc::sockaddr_nl).cast(),
            size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut length = size_of::<libc::sockaddr_nl>() as libc::socklen_t;
    // SAFETY: address and length are valid writable outputs.
    if unsafe {
        libc::getsockname(
            fd.as_raw_fd(),
            (&mut address as *mut libc::sockaddr_nl).cast(),
            &mut length,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut socket = Socket {
        fd,
        family: CTRL,
        port: address.nl_pid,
        ifindex,
    };
    let request = message(
        CTRL,
        5,
        1,
        socket.port,
        &genl(3, &attribute(2, b"nl80211\0")),
    );
    // SAFETY: request and destination are valid for this synchronous send.
    let sent = unsafe {
        libc::sendto(
            socket.fd.as_raw_fd(),
            request.as_ptr().cast(),
            request.len(),
            0,
            (&socket.kernel_address() as *const libc::sockaddr_nl).cast(),
            size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if sent != request.len() as isize {
        return Err(io::Error::last_os_error());
    }
    let began = Instant::now();
    let mut family = None;
    let mut group = None;
    let mut acked = false;
    while began.elapsed() < Duration::from_secs(2) && (family.is_none() || !acked) {
        for item in socket.receive(stop)? {
            if item.sequence != 1 {
                continue;
            }
            if item.kind == 2 {
                if item.error != Some(0) {
                    return Err(invalid(format!(
                        "kernel rejected family lookup: {:?}",
                        item.error
                    )));
                }
                acked = true;
            } else if item.kind == CTRL
                && let Some(found) = find_family(&item)
            {
                family = Some(found.0);
                group = Some(found.1);
            }
        }
    }
    let (Some(family), Some(group), true) = (family, group, acked) else {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "no nl80211 family, MLME group or ACK",
        ));
    };
    socket.family = family;
    // SAFETY: membership is a valid u32 for NETLINK_ADD_MEMBERSHIP.
    if unsafe {
        libc::setsockopt(
            socket.fd.as_raw_fd(),
            270,
            1,
            (&group as *const u32).cast(),
            size_of::<u32>() as libc::socklen_t,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(socket)
}

/// A serialized sequence of owned grants. The worker must be joined before
/// monitor mode is torn down. Grants expire autonomously if the process dies.
pub struct ChannelHolder {
    stop: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
    deadline: Arc<Mutex<Instant>>,
    thread: Option<thread::JoinHandle<()>>,
    ready: Option<mpsc::Receiver<io::Result<()>>>,
}
impl ChannelHolder {
    pub fn start(seconds: u64, renewable: bool) -> io::Result<Self> {
        if !(1..=315).contains(&seconds) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ROC duration must be 1..=315",
            ));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let failure = Arc::new(Mutex::new(None));
        let (ready_tx, ready_rx) = mpsc::channel();
        let worker_stop = stop.clone();
        let worker_failure = failure.clone();
        let deadline = Arc::new(Mutex::new(Instant::now() + Duration::from_secs(seconds)));
        let worker_deadline = deadline.clone();
        let maximum = (!renewable).then_some(MAX_REQUESTS.min(seconds.div_ceil(5) as usize + 1));
        let thread = thread::Builder::new()
            .name("paperdrop-roc".into())
            .spawn(move || {
                let result = run(&worker_deadline, maximum, &worker_stop, ready_tx);
                if let Err(error) = result {
                    *worker_failure.lock().unwrap() = Some(error.to_string());
                }
            })?;
        Ok(Self {
            stop,
            failure,
            deadline,
            thread: Some(thread),
            ready: Some(ready_rx),
        })
    }
    pub fn wait_ready(&mut self) -> io::Result<()> {
        match self
            .ready
            .take()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
        {
            Ok(result) => result,
            Err(_) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "no channel 44 grant within five seconds",
            )),
        }
    }
    pub fn check(&self) -> io::Result<()> {
        match self.failure.lock().unwrap().clone() {
            Some(error) => Err(io::Error::other(error)),
            None => Ok(()),
        }
    }
    pub(crate) fn renew(&self, duration: Duration) -> io::Result<()> {
        self.check()?;
        let mut deadline = self.deadline.lock().unwrap();
        let now = Instant::now();
        if now >= *deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "ROC lease expired"));
        }
        *deadline = now + duration;
        Ok(())
    }

    pub fn stop(mut self) -> io::Result<()> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| io::Error::other("ROC worker panicked"))?;
        }
        self.check()
    }
}
impl Drop for ChannelHolder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
    deadline: &Mutex<Instant>,
    maximum: Option<usize>,
    stop: &AtomicBool,
    ready: mpsc::Sender<io::Result<()>>,
) -> io::Result<()> {
    let socket = open_socket(stop)?;
    let mut requests = 0;
    let mut active: Option<Active> = None;
    let mut ready_sent = false;
    let result = (|| {
        while !stop.load(Ordering::Relaxed) {
            let remaining = deadline
                .lock()
                .unwrap()
                .saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                if maximum.is_none() {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "ROC lease expired"));
                }
                break;
            }
            if active.is_none() {
                let milliseconds = remaining.as_millis().min(5000) as u32;
                if maximum.is_some_and(|maximum| milliseconds < 10 || requests >= maximum) {
                    break;
                }
                if milliseconds < 10 {
                    thread::sleep(remaining);
                    continue;
                }
                requests += 1;
                let sequence = u32::try_from(requests)
                    .ok()
                    .and_then(|requests| requests.checked_add(100))
                    .ok_or_else(|| io::Error::other("ROC sequence exhausted"))?;
                let mut attrs = attribute(IFINDEX, &socket.ifindex.to_le_bytes());
                attrs.extend_from_slice(&attribute(FREQUENCY, &FREQUENCY_MHZ.to_le_bytes()));
                attrs.extend_from_slice(&attribute(DURATION, &milliseconds.to_le_bytes()));
                socket.send(ROC_READY, sequence, &attrs)?;
                active = Some(Active {
                    sequence,
                    requested: milliseconds,
                    sent_at: Instant::now(),
                    granted_at: None,
                    granted_duration: None,
                    cookie: None,
                    acked: false,
                    ready: false,
                    expired: false,
                    early: Vec::new(),
                });
            }
            for item in socket.receive(stop)? {
                let current = active.as_mut().unwrap();
                if item.kind == 2 && item.sequence == current.sequence {
                    if item.error != Some(0) {
                        return Err(invalid(format!("kernel rejected ROC: {:?}", item.error)));
                    }
                    current.acked = true;
                    continue;
                }
                if let Some(cookie) = decode_reply(&item, socket.family, current.sequence)? {
                    if current.cookie.is_some_and(|old| old != cookie) {
                        return Err(invalid("cookie changed within one ROC request"));
                    }
                    current.cookie = Some(cookie);
                    for event in std::mem::take(&mut current.early) {
                        current.apply(event)?;
                    }
                } else if item.sequence == 0
                    && let Some(event) = decode_event(&item, socket.family, socket.ifindex)?
                {
                    current.apply(event)?;
                }
            }
            let current = active.as_ref().unwrap();
            if !ready_sent && current.acked && current.cookie.is_some() && current.ready {
                let _ = ready.send(Ok(()));
                ready_sent = true;
            }
            if current.complete() {
                active = None;
                continue;
            }
            if let (Some(granted), Some(duration)) = (current.granted_at, current.granted_duration)
                && !current.expired
                && granted.elapsed() > Duration::from_millis(duration as u64 + 750)
            {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "missing matching ROC expiry",
                ));
            }
            if current.sent_at.elapsed() > Duration::from_secs(2)
                && (!current.acked || current.cookie.is_none() || !current.ready)
            {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "incomplete ROC grant",
                ));
            }
        }
        Ok(())
    })();
    if let Some(current) = active.filter(|current| current.cookie.is_some() && !current.expired) {
        let mut attrs = attribute(IFINDEX, &socket.ifindex.to_le_bytes());
        attrs.extend_from_slice(&attribute(COOKIE, &current.cookie.unwrap().to_le_bytes()));
        let _ = socket.send(ROC_EXPIRED, 1000, &attrs);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_dynamic_family_and_parses_owned_events() {
        let groups = attribute(1 | 0x8000, &attribute(1, b"scan\0"))
            .into_iter()
            .chain(attribute(2 | 0x8000, &{
                let mut nested = attribute(1, b"mlme\0");
                nested.extend_from_slice(&attribute(2, &42_u32.to_le_bytes()));
                nested
            }))
            .collect::<Vec<_>>();
        let mut attrs = attribute(1, &31_u16.to_le_bytes());
        attrs.extend_from_slice(&attribute(2, b"nl80211\0"));
        attrs.extend_from_slice(&attribute(7 | 0x8000, &groups));
        let encoded = message(CTRL, 0, 1, 10, &genl(1, &attrs));
        let parsed = messages(&encoded).unwrap();
        assert_eq!(find_family(&parsed[0]), Some((31, 42)));
        let mut attrs = attribute(IFINDEX, &130_u32.to_le_bytes());
        attrs.extend_from_slice(&attribute(FREQUENCY, &FREQUENCY_MHZ.to_le_bytes()));
        attrs.extend_from_slice(&attribute(COOKIE, &9_u64.to_le_bytes()));
        attrs.extend_from_slice(&attribute(DURATION, &5000_u32.to_le_bytes()));
        let ready = message(31, 0, 0, 0, &genl(ROC_READY, &attrs));
        let event = decode_event(&messages(&ready).unwrap()[0], 31, 130)
            .unwrap()
            .unwrap();
        assert!(event.ready);
        assert_eq!(event.cookie, 9);
        let mut active = Active {
            sequence: 100,
            requested: 5000,
            sent_at: Instant::now(),
            granted_at: None,
            granted_duration: None,
            cookie: Some(9),
            acked: true,
            ready: false,
            expired: false,
            early: Vec::new(),
        };
        assert!(active.apply(event).unwrap());
        assert!(active.ready);
        let expired = message(31, 0, 0, 0, &genl(ROC_EXPIRED, &attrs));
        let event = decode_event(&messages(&expired).unwrap()[0], 31, 130)
            .unwrap()
            .unwrap();
        active.apply(event).unwrap();
        assert!(active.complete());
    }
    #[test]
    fn rejects_truncation_duplicates_and_wrong_cookie() {
        let attrs = attribute(IFINDEX, &1_u32.to_le_bytes());
        let encoded = message(31, 0, 0, 0, &genl(ROC_EXPIRED, &attrs));
        for length in 1..encoded.len() {
            assert!(messages(&encoded[..length]).is_err());
        }
        let mut duplicate = attribute(IFINDEX, &1_u32.to_le_bytes());
        duplicate.extend_from_slice(&attribute(IFINDEX, &2_u32.to_le_bytes()));
        assert!(attributes(&duplicate).is_err());
        let mut active = Active {
            sequence: 1,
            requested: 5000,
            sent_at: Instant::now(),
            granted_at: None,
            granted_duration: None,
            cookie: Some(1),
            acked: false,
            ready: true,
            expired: false,
            early: Vec::new(),
        };
        assert!(
            !active
                .apply(Event {
                    ready: false,
                    frequency: 0,
                    cookie: 2,
                    duration: None
                })
                .unwrap()
        );
        assert!(!active.expired);
    }
}
