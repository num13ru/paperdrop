use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use owly_airdrop::driver::tls::{self, Identity};
use owly_airdrop::proto::messages::Offer;
use owly_airdrop::proto::receiver::{self, Connection, Event};

use crate::app::{CompletedTransfer, OfferedFile, TransferProgress};
use crate::config::Config;
use crate::storage::{Staging, validate_name};

pub fn tls_config(identity: &Identity) -> io::Result<Arc<rustls::ServerConfig>> {
    #[allow(
        deprecated,
        reason = "Use the same TLS provider as the pinned Owly CLI"
    )]
    let _ = rustls::crypto::ring::default_provider().install_default();
    tls::server_config(identity)
}

#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "Carry Owly events by value without allocating on each poll"
)]
pub enum TransferEvent {
    Protocol(Event),
    Receiving,
    Progress(TransferProgress),
    Finalizing,
    Completed(CompletedTransfer),
    Failed { published: usize, error: io::Error },
}

/// Adapts Owly's connection events to document staging. A caller owns the
/// stream, timer and user prompt. Dropping this session discards staged data.
pub struct Session {
    connection: Connection,
    destination: PathBuf,
    limit: u64,
    staging: Option<Staging>,
    pending: Option<bool>,
    offered: Vec<OfferedFile>,
    progress: TransferProgress,
    deferred: Option<TransferEvent>,
    closed: bool,
}

impl Session {
    pub fn new(config: &Config) -> io::Result<Self> {
        config.validate()?;
        let mut protocol = receiver::Config::new(&config.receiver_name);
        protocol.model_name = "Kindle".into();
        // The compressed encoding can exceed the uncompressed size for small files.
        protocol.limits.max_upload_body = config.max_transfer_bytes.saturating_add(1024 * 1024);
        protocol.limits.extract.max_total = config.max_transfer_bytes;
        Ok(Self {
            connection: Connection::new(Arc::new(protocol)),
            destination: config.destination.clone(),
            limit: config.max_transfer_bytes,
            staging: None,
            pending: None,
            offered: Vec::new(),
            progress: TransferProgress::default(),
            deferred: None,
            closed: false,
        })
    }

    pub fn receive(&mut self, bytes: &[u8]) {
        if !self.closed {
            self.connection.receive(bytes);
        }
    }

    pub fn eof(&mut self) {
        if !self.closed {
            self.connection.receive_eof();
        }
    }

    pub fn timeout(&mut self) {
        if !self.closed {
            self.pending = None;
            self.connection.timeout();
        }
    }

    pub fn answer(&mut self, accept: bool) -> io::Result<()> {
        let permitted = self
            .pending
            .take()
            .ok_or_else(|| io::Error::other("no pending transfer"))?;
        if accept && permitted {
            self.connection.accept();
            return Ok(());
        }
        self.connection.decline();
        if accept {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "offer is outside the configured file policy",
            ));
        }
        Ok(())
    }

    pub fn cancel(&mut self) {
        self.closed = true;
        self.pending = None;
        self.staging = None;
        self.deferred = None;
    }

    pub fn poll(&mut self) -> Option<TransferEvent> {
        if self.closed {
            return None;
        }
        if let Some(event) = self.deferred.take() {
            return Some(event);
        }
        while let Some(event) = self.connection.poll() {
            let result = match event {
                Event::Ask(ref ask) => {
                    self.offered = offered_files(&ask.offer);
                    self.pending = Some(offer_allowed(&ask.offer, self.limit));
                    return Some(TransferEvent::Protocol(event));
                }
                Event::AskWithdrawn => {
                    self.pending = None;
                    return Some(TransferEvent::Protocol(event));
                }
                Event::UploadStarted => match Staging::new(&self.destination, self.limit) {
                    Ok(staging) => {
                        self.staging = Some(staging);
                        self.progress = TransferProgress {
                            expected_bytes: expected_bytes(&self.offered),
                            file_count: self.offered.len(),
                            ..TransferProgress::default()
                        };
                        return Some(TransferEvent::Receiving);
                    }
                    Err(error) => Err(stage_error("staging", error)),
                },
                Event::CreateDir(_) => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "directory uploads are unsupported",
                )),
                Event::CreateFile(path) => {
                    let name = path.last().to_owned();
                    let result = self
                        .stage()
                        .and_then(|stage| stage.create(&path))
                        .map_err(|error| stage_error("create", error));
                    if result.is_ok() {
                        self.progress.file_index =
                            Some(self.progress.file_index.map_or(1, |index| index + 1));
                        self.progress.current_file = Some(name);
                        return Some(TransferEvent::Progress(self.progress.clone()));
                    }
                    result
                }
                Event::Data(bytes) => {
                    let written = bytes.len() as u64;
                    let result = self
                        .stage()
                        .and_then(|stage| stage.write(&bytes))
                        .map_err(|error| stage_error("write", error));
                    if result.is_ok() {
                        self.progress.received_bytes =
                            self.progress.received_bytes.saturating_add(written);
                        return Some(TransferEvent::Progress(self.progress.clone()));
                    }
                    result
                }
                Event::EndFile => self
                    .stage()
                    .and_then(Staging::end_file)
                    .map_err(|error| stage_error("end_file", error)),
                Event::UploadComplete => {
                    let result = self
                        .staging
                        .take()
                        .ok_or_else(|| (0, io::Error::other("no upload staging was opened")))
                        .and_then(Staging::publish);
                    self.connection.finish_upload(
                        result
                            .as_ref()
                            .map(|_| ())
                            .map_err(|_| "document publication failed".into()),
                    );
                    self.deferred = Some(match result {
                        Ok(files) => TransferEvent::Completed(CompletedTransfer {
                            total_bytes: self.progress.received_bytes,
                            files,
                        }),
                        Err((published, error)) => TransferEvent::Failed {
                            published,
                            error: stage_error("publish", error),
                        },
                    });
                    return Some(TransferEvent::Finalizing);
                }
                Event::UploadFailed(_) => {
                    self.staging = None;
                    return Some(TransferEvent::Failed {
                        published: 0,
                        error: io::Error::new(
                            io::ErrorKind::InvalidData,
                            "upstream rejected or interrupted the upload",
                        ),
                    });
                }
                Event::Close => {
                    self.cancel();
                    return Some(TransferEvent::Protocol(Event::Close));
                }
                _ => return Some(TransferEvent::Protocol(event)),
            };
            if let Err(error) = result {
                self.cancel();
                return Some(TransferEvent::Failed {
                    published: 0,
                    error,
                });
            }
        }
        None
    }

    fn stage(&mut self) -> io::Result<&mut Staging> {
        self.staging
            .as_mut()
            .ok_or_else(|| io::Error::other("no upload staging was opened"))
    }
}

fn stage_error(stage: &'static str, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{stage}: {error}"))
}

fn offered_files(offer: &Offer) -> Vec<OfferedFile> {
    match offer {
        Offer::Files(files) => files
            .iter()
            .map(|file| OfferedFile {
                name: file.name.clone(),
                size: file.size,
            })
            .collect(),
        Offer::Urls(_) => Vec::new(),
    }
}

fn expected_bytes(files: &[OfferedFile]) -> Option<u64> {
    files
        .iter()
        .try_fold(0_u64, |total, file| total.checked_add(file.size?))
}

fn offer_allowed(offer: &Offer, limit: u64) -> bool {
    let Offer::Files(files) = offer else {
        return false;
    };
    !files.is_empty()
        && files
            .iter()
            .try_fold(limit, |remaining, file| {
                let path =
                    owly_airdrop::proto::archive::extract::RelPath::parse(&file.bom_path).ok()?;
                if file.is_directory
                    || path.components().len() != 1
                    || validate_name(path.last()).is_err()
                    || validate_name(&file.name).is_err()
                {
                    return None;
                }
                remaining.checked_sub(file.size.unwrap_or(0))
            })
            .is_some()
}

use std::net::{Ipv6Addr, SocketAddrV6};
use std::time::{Duration, Instant};

use owly_airdrop::driver::mdns::Mdns;
use owly_airdrop::proto::mdns::{
    self, Burst, RECEIVER_FLAGS, SUPPORTS_DVZIP, SUPPORTS_URL, Service,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;

const AIRDROP_PORT: u16 = 8771;
const MAX_CONNECTIONS: usize = 16;
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const MIN_UPLOAD_BYTES: u64 = 32 << 10;
const RATE_WINDOW: Duration = Duration::from_secs(30);

/// Run the AirDrop protocol on the native transport's configured TUN. File
/// acceptance remains bounded by `Session`: URLs, directories, invalid names,
/// traversal, excess sizes and overwrites are refused before publication.
pub async fn serve(config: &Config, interface: &str, seconds: u64) -> io::Result<()> {
    config.validate()?;
    let scope = interface_index(interface)?;
    let address = fs_address(interface, config)?;
    let identity_directory = PathBuf::from("/mnt/us/paperdrop/identity");
    std::fs::create_dir_all(&identity_directory)?;
    let identity = Identity::load_or_generate(&identity_directory)?;
    let service_id = persistent_service_id(&identity_directory)?;
    let listener = TcpListener::bind(SocketAddrV6::new(address, AIRDROP_PORT, 0, scope)).await?;
    let acceptor = TlsAcceptor::from(tls_config(&identity)?);
    let registration = Mdns::new(scope)
        .with_burst(Some(Burst {
            count: 64,
            interval: Duration::from_micros(16_400),
            pause: Duration::from_secs(3),
        }))
        .register(Service {
            instance: service_id.clone(),
            host: format!("paperdrop-{service_id}"),
            port: AIRDROP_PORT,
            addr: address,
            flags: (RECEIVER_FLAGS | SUPPORTS_DVZIP) & !SUPPORTS_URL,
        })
        .await?;
    println!(
        "{}",
        json!({"event":"listening", "interface":interface, "address":address.to_string(),
            "port":AIRDROP_PORT, "seconds":seconds, "accept_files":true})
    );
    let (events, mut event_rx) = mpsc::unbounded_channel();
    let mut connections = JoinSet::new();
    let deadline = tokio::time::sleep(Duration::from_secs(seconds));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            result = tokio::signal::ctrl_c() => { result?; break; },
            accepted = listener.accept() => {
                match accepted {
                    Ok((stream, _)) if connections.len() < MAX_CONNECTIONS => {
                        let acceptor = acceptor.clone();
                        let events = events.clone();
                        let config = config.clone();
                        connections.spawn(async move {
                            if let Err(error) = connection(stream, acceptor, config, events.clone()).await {
                                let _ = events.send(json!({"event":"connection_failed", "kind":error.kind().to_string(), "error":error.to_string()}));
                            }
                        });
                    }
                    Ok(_) => {
                        let _ = events.send(json!({"event":"connection_refused", "reason":"capacity"}));
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
            Some(event) = event_rx.recv() => println!("{event}"),
            Some(_) = connections.join_next(), if !connections.is_empty() => {},
        }
    }
    drop(events);
    while let Ok(event) = event_rx.try_recv() {
        println!("{event}");
    }
    connections.abort_all();
    while connections.join_next().await.is_some() {}
    match tokio::time::timeout(Duration::from_secs(2), registration.withdraw()).await {
        Ok(result) => result?,
        Err(_) => {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "mDNS withdrawal timed out",
            ));
        }
    }
    Ok(())
}

fn interface_index(interface: &str) -> io::Result<u32> {
    if interface.is_empty()
        || interface.len() > 15
        || !interface
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid interface name",
        ));
    }
    std::fs::read_to_string(format!("/sys/class/net/{interface}/ifindex"))?
        .trim()
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid interface index"))
}

fn fs_address(interface: &str, config: &Config) -> io::Result<Ipv6Addr> {
    let source: owly_awdl::MacAddr = std::fs::read_to_string("/sys/class/net/wlan0/address")?
        .trim()
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid wlan0 MAC"))?;
    let expected = source.link_local();
    let found = std::fs::read_to_string("/proc/net/if_inet6")?
        .lines()
        .any(|line| {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.len() != 6 || fields[5] != interface {
                return false;
            }
            let Ok(bytes) = hex_address(fields[0]) else {
                return false;
            };
            Ipv6Addr::from(bytes) == expected
        });
    if !found || !config.destination.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "TUN lacks the source MAC's EUI-64 link-local address",
        ));
    }
    Ok(expected)
}

fn hex_address(text: &str) -> io::Result<[u8; 16]> {
    if text.len() != 32 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid IPv6 proc field",
        ));
    }
    let mut bytes = [0; 16];
    for (index, output) in bytes.iter_mut().enumerate() {
        *output = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid IPv6 proc field"))?;
    }
    Ok(bytes)
}

async fn connection(
    stream: TcpStream,
    acceptor: TlsAcceptor,
    config: Config,
    events: mpsc::UnboundedSender<serde_json::Value>,
) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let mut tls = tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream))
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    let mut session = Session::new(&config)?;
    let mut buffer = vec![0; 64 << 10];
    let mut timer: Option<Instant> = None;
    let mut idle = Instant::now() + IDLE_TIMEOUT;
    let mut receiving = false;
    let mut eof = false;
    let mut window = (0_u64, Instant::now() + RATE_WINDOW);
    loop {
        while let Some(event) = session.poll() {
            match event {
                TransferEvent::Protocol(Event::Transmit(bytes)) => {
                    tls.write_all(&bytes).await?;
                    tls.flush().await?;
                }
                TransferEvent::Protocol(Event::SetTimer(after)) => {
                    timer = after.map(|duration| Instant::now() + duration);
                }
                TransferEvent::Protocol(Event::Ask(_)) => {
                    let accepted = session.answer(true).is_ok();
                    let _ = events.send(json!({"event":"request", "accepted":accepted}));
                }
                TransferEvent::Protocol(Event::Close) => {
                    let _ = tls.shutdown().await;
                    return Ok(());
                }
                TransferEvent::Protocol(_) => {}
                TransferEvent::Receiving => {
                    receiving = true;
                    window = (0, Instant::now() + RATE_WINDOW);
                    let _ = events.send(json!({"event":"upload_started"}));
                }
                TransferEvent::Progress(progress) => {
                    let _ = events.send(json!({"event":"progress",
                        "received_bytes":progress.received_bytes,
                        "expected_bytes":progress.expected_bytes,
                        "current_file":progress.current_file,
                        "file_index":progress.file_index,
                        "file_count":progress.file_count}));
                }
                TransferEvent::Finalizing => {
                    let _ = events.send(json!({"event":"finalizing"}));
                }
                TransferEvent::Completed(completed) => {
                    receiving = false;
                    let _ = events.send(json!({"event":"received", "files":completed.files.len(),
                        "names":completed.files, "total_bytes":completed.total_bytes}));
                }
                TransferEvent::Failed { published, error } => {
                    let _ = events.send(json!({"event":"transfer_failed", "published":published,
                        "kind":error.kind().to_string(), "error":error.to_string()}));
                    let _ = tls.shutdown().await;
                    return Err(error);
                }
            }
        }
        tokio::select! {
            read = tls.read(&mut buffer), if !eof => {
                match read {
                    Ok(0) => { eof = true; session.eof(); },
                    Ok(size) => {
                        let now = Instant::now();
                        idle = now + IDLE_TIMEOUT;
                        if receiving {
                            window.0 += size as u64;
                            if now >= window.1 {
                                if window.0 < MIN_UPLOAD_BYTES {
                                    return Err(io::Error::new(io::ErrorKind::TimedOut, "upload too slow"));
                                }
                                window = (0, now + RATE_WINDOW);
                            }
                        }
                        session.receive(&buffer[..size]);
                    }
                    Err(error) => { session.cancel(); return Err(error); },
                }
            }
            _ = tokio::time::sleep_until(tokio::time::Instant::from_std(timer.unwrap_or(idle))), if timer.is_some() => {
                timer = None;
                session.timeout();
            }
            _ = tokio::time::sleep_until(tokio::time::Instant::from_std(idle)), if timer.is_none() => {
                session.cancel();
                return Err(io::Error::new(io::ErrorKind::TimedOut, "connection idle"));
            }
        }
    }
}

/// Stable random service identity, reused without replacing malformed state.
fn persistent_service_id(directory: &std::path::Path) -> io::Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = directory.join("mdns-instance");
    let read_existing = || -> io::Result<String> {
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
            .open(&path)?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "mDNS identity is not a file",
            ));
        }
        let mut bytes = Vec::new();
        (&mut file).take(14).read_to_end(&mut bytes)?;
        if bytes.len() != 13
            || bytes[12] != b'\n'
            || !bytes[..12]
                .iter()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid mDNS identity",
            ));
        }
        Ok(String::from_utf8(bytes[..12].to_vec()).expect("validated ASCII"))
    };
    match read_existing() {
        Ok(value) => return Ok(value),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut random = [0; 6];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    let id = mdns::service_id(random);
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(&path)
    {
        Ok(mut file) => {
            file.write_all(format!("{id}\n").as_bytes())?;
            file.sync_all()?;
            Ok(id)
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => read_existing(),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod network_tests {
    use super::*;

    #[test]
    fn decodes_only_full_proc_ipv6_addresses() {
        assert_eq!(
            hex_address("fe800000000000000000000000000001").unwrap()[0],
            0xfe
        );
        for value in ["", "fe80", "gg800000000000000000000000000001"] {
            assert!(hex_address(value).is_err());
        }
    }

    #[test]
    fn persistent_identity_is_stable_and_symlinks_are_refused() {
        let directory = tempfile::tempdir().unwrap();
        let first = persistent_service_id(directory.path()).unwrap();
        assert_eq!(first.len(), 12);
        assert_eq!(persistent_service_id(directory.path()).unwrap(), first);
        std::fs::remove_file(directory.path().join("mdns-instance")).unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("identity");
        std::fs::write(&target, b"012345abcdef\n").unwrap();
        std::os::unix::fs::symlink(&target, directory.path().join("mdns-instance")).unwrap();
        assert!(persistent_service_id(directory.path()).is_err());
        assert_eq!(std::fs::read(target).unwrap(), b"012345abcdef\n");
    }
}

#[cfg(test)]
mod tcp_tests {
    use super::*;
    use owly_airdrop::driver::sender::prepare;
    use owly_airdrop::driver::tls;
    use owly_airdrop::proto::archive::compress::Compressor;
    use owly_airdrop::proto::sender::{self, ask_request, upload_head};

    async fn response(stream: &mut (impl AsyncReadExt + Unpin)) -> io::Result<Vec<u8>> {
        let mut received = Vec::new();
        let mut buffer = [0; 4096];
        tokio::time::timeout(Duration::from_secs(5), async {
            while !received.windows(4).any(|window| window == b"\r\n\r\n") {
                let size = stream.read(&mut buffer).await?;
                if size == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "short HTTP response",
                    ));
                }
                received.extend_from_slice(&buffer[..size]);
            }
            Ok(received)
        })
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "HTTP response timeout"))?
    }

    #[tokio::test(flavor = "current_thread")]
    async fn tcp_tls_upload_uses_paperdrop_storage() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let file = source.path().join("book.epub");
        std::fs::write(&file, b"native network loop fixture").unwrap();
        let (offer, mut archive, _) = prepare(&[file], Compressor::Gzip).unwrap();
        let mut body = Vec::new();
        archive.read_to_end(&mut body).unwrap();
        let identity = Identity::generate().unwrap();
        let acceptor = TlsAcceptor::from(tls_config(&identity).unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let config = Config {
            destination: destination.path().into(),
            max_transfer_bytes: 1024,
            ..Config::default()
        };
        let (events, _) = mpsc::unbounded_channel();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            connection(stream, acceptor, config, events).await
        });
        let stream = TcpStream::connect(address).await.unwrap();
        let connector = tokio_rustls::TlsConnector::from(tls::client_config(None).unwrap());
        let mut stream = connector.connect(tls::server_name(), stream).await.unwrap();
        let sender = sender::Config::new("fixture", "abcdef123456");
        stream
            .write_all(&ask_request(&sender, "fixture", &offer))
            .await
            .unwrap();
        let answer = response(&mut stream).await.unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 200"), "{answer:?}");
        stream
            .write_all(&upload_head("fixture", Compressor::Gzip, body.len() as u64))
            .await
            .unwrap();
        stream.write_all(&body).await.unwrap();
        let answer = response(&mut stream).await.unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 200"), "{answer:?}");
        assert_eq!(
            std::fs::read(destination.path().join("book.epub")).unwrap(),
            b"native network loop fixture"
        );
        server.abort();
    }
}
