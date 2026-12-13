use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use owly_airdrop::driver::tls::{self, Identity};
use owly_airdrop::proto::archive::extract::{Limits, RelPath};
use owly_airdrop::proto::messages::{AskRequest, Offer};
use owly_airdrop::proto::receiver::{self, Connection, Event};

use crate::app::{
    AppEvent, CompletedTransfer, ConflictPolicy, IncomingTransfer, OfferedFile, TransferProgress,
    UiAction,
};
use crate::config::Config;
use crate::storage::{PublicationPlan, Staging, validate_name};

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
    pending: Option<PendingOffer>,
    accepted: Option<(PublicationPlan, ConflictPolicy)>,
    offered: Vec<OfferedFile>,
    progress: TransferProgress,
    deferred: Option<TransferEvent>,
    closed: bool,
}

struct PendingOffer {
    incoming: IncomingTransfer,
    plan: Option<PublicationPlan>,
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
            accepted: None,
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
        self.answer_with_policy(accept.then_some(ConflictPolicy::KeepBoth))
    }

    pub fn pending_offer(&self, id: u64) -> Option<IncomingTransfer> {
        let mut incoming = self.pending.as_ref()?.incoming.clone();
        incoming.id = id;
        Some(incoming)
    }

    pub fn answer_with_policy(&mut self, policy: Option<ConflictPolicy>) -> io::Result<()> {
        let pending = self
            .pending
            .take()
            .ok_or_else(|| io::Error::other("no pending transfer"))?;
        if let Some(policy) = policy
            && let Some(plan) = pending.plan
            && (policy == ConflictPolicy::KeepBoth || pending.incoming.can_replace())
        {
            self.offered = pending.incoming.files;
            self.accepted = Some((plan, policy));
            if policy == ConflictPolicy::ReplaceExisting {
                self.connection.accept_validated_upload();
            } else {
                self.connection.accept();
            }
            return Ok(());
        }
        self.connection.decline();
        if policy.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                pending
                    .incoming
                    .rejection_reason
                    .unwrap_or_else(|| "the offer has no eligible replacement".into()),
            ));
        }
        Ok(())
    }

    pub fn cancel(&mut self) {
        self.closed = true;
        self.pending = None;
        self.accepted = None;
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
                    self.pending = Some(inspect_ask(ask, &self.destination, self.limit));
                    return Some(TransferEvent::Protocol(event));
                }
                Event::AskWithdrawn => {
                    self.pending = None;
                    return Some(TransferEvent::Protocol(event));
                }
                Event::UploadStarted => match self.start_staging() {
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

    fn start_staging(&mut self) -> io::Result<Staging> {
        let (plan, policy) = self
            .accepted
            .take()
            .ok_or_else(|| io::Error::other("no accepted transfer plan"))?;
        Staging::new(&self.destination, self.limit, plan, policy)
    }
}

fn stage_error(stage: &'static str, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{stage}: {error}"))
}

fn expected_bytes(files: &[OfferedFile]) -> Option<u64> {
    files
        .iter()
        .try_fold(0_u64, |total, file| total.checked_add(file.size?))
}

fn inspect_ask(ask: &AskRequest, destination: &std::path::Path, limit: u64) -> PendingOffer {
    let mut incoming = IncomingTransfer {
        id: 0,
        sender: ask.sender_computer_name.clone(),
        total_bytes: None,
        files: Vec::new(),
        acceptable: false,
        rejection_reason: None,
        conflicts: Vec::new(),
    };
    let plan = match validate_offer(&ask.offer, limit) {
        Ok(files) => {
            incoming.total_bytes = expected_bytes(&files);
            incoming.files = files;
            match PublicationPlan::inspect(destination, &incoming.files) {
                Ok((plan, conflicts)) => {
                    incoming.conflicts = conflicts;
                    incoming.acceptable = true;
                    Some(plan)
                }
                Err(error) => {
                    incoming.rejection_reason = Some(format!("Cannot check destination: {error}"));
                    None
                }
            }
        }
        Err(reason) => {
            incoming.rejection_reason = Some(reason.into());
            None
        }
    };
    PendingOffer { incoming, plan }
}

fn validate_offer(offer: &Offer, limit: u64) -> Result<Vec<OfferedFile>, &'static str> {
    const INVALID_NAME: &str = "Only flat files with valid document names are supported";
    let Offer::Files(files) = offer else {
        return Err("Only document files can be received");
    };
    if files.is_empty() {
        return Err("The transfer contains no files");
    }
    if files.len() > Limits::default().max_entries as usize {
        return Err("The transfer contains too many files");
    }
    let mut remaining = limit;
    let mut seen = HashSet::new();
    files
        .iter()
        .map(|file| {
            let path = RelPath::parse(&file.bom_path).map_err(|_| INVALID_NAME)?;
            if file.is_directory
                || path.components().len() != 1
                || validate_name(path.last()).is_err()
                || validate_name(&file.name).is_err()
            {
                return Err(INVALID_NAME);
            }
            if !seen.insert(path.last().to_owned()) {
                return Err("The transfer lists the same archive filename more than once");
            }
            remaining = remaining
                .checked_sub(file.size.unwrap_or(0))
                .ok_or("The transfer exceeds the configured size limit")?;
            Ok(OfferedFile {
                name: path.last().into(),
                size: file.size,
            })
        })
        .collect()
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TransferStage {
    Prompt,
    Accepted,
    Receiving,
    Finalizing,
}

struct ReceiveWindow {
    deadline: Option<tokio::time::Instant>,
    remaining: Duration,
}

impl ReceiveWindow {
    fn new(now: tokio::time::Instant, duration: Duration) -> Self {
        Self {
            deadline: Some(now + duration),
            remaining: duration,
        }
    }

    fn set_paused(&mut self, now: tokio::time::Instant, paused: bool) {
        match (self.deadline, paused) {
            (Some(deadline), true) => {
                self.remaining = deadline.saturating_duration_since(now);
                self.deadline = None;
            }
            (None, false) => self.deadline = Some(now + self.remaining),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ActiveTransfer {
    id: u64,
    stage: TransferStage,
}

enum ServerMode {
    Automatic,
    Controlled {
        actions: Option<mpsc::UnboundedReceiver<UiAction>>,
        events: mpsc::UnboundedSender<AppEvent>,
    },
}

enum ConnectionPolicy {
    Automatic,
    Controlled {
        commands: mpsc::UnboundedReceiver<ConnectionCommand>,
    },
}

#[derive(Debug)]
enum ConnectionCommand {
    Answer(
        Option<ConflictPolicy>,
        Option<tokio::sync::oneshot::Sender<()>>,
    ),
    Cancel(Option<tokio::sync::oneshot::Sender<()>>),
}

#[derive(Debug)]
struct ConnectionEvent {
    id: u64,
    kind: ConnectionEventKind,
}

#[derive(Debug)]
enum ConnectionEventKind {
    Request {
        incoming: IncomingTransfer,
        accepted: bool,
    },
    Declined,
    Withdrawn,
    Receiving,
    Progress(TransferProgress),
    Finalizing,
    Completed(CompletedTransfer),
    Failed {
        published: usize,
        error: io::Error,
    },
    Closed,
    ConnectionFailed {
        error: io::Error,
    },
    Refused,
}

impl ConnectionEvent {
    fn into_json(self) -> Option<serde_json::Value> {
        let value = match self.kind {
            ConnectionEventKind::Request { accepted, .. } => {
                json!({"event":"request", "accepted":accepted})
            }
            ConnectionEventKind::Receiving => json!({"event":"upload_started"}),
            ConnectionEventKind::Progress(progress) => {
                json!({"event":"progress", "received_bytes":progress.received_bytes,
                    "expected_bytes":progress.expected_bytes,
                    "current_file":progress.current_file, "file_index":progress.file_index,
                    "file_count":progress.file_count})
            }
            ConnectionEventKind::Finalizing => json!({"event":"finalizing"}),
            ConnectionEventKind::Completed(completed) => {
                json!({"event":"received", "files":completed.files.len(),
                    "names":completed.files, "total_bytes":completed.total_bytes})
            }
            ConnectionEventKind::Failed { published, error } => {
                json!({"event":"transfer_failed", "published":published,
                    "kind":error.kind().to_string(), "error":error.to_string()})
            }
            ConnectionEventKind::ConnectionFailed { error } => {
                json!({"event":"connection_failed", "kind":error.kind().to_string(),
                    "error":error.to_string()})
            }
            ConnectionEventKind::Refused => {
                json!({"event":"connection_refused", "reason":"capacity"})
            }
            ConnectionEventKind::Declined
            | ConnectionEventKind::Withdrawn
            | ConnectionEventKind::Closed => return None,
        };
        Some(value)
    }
}

/// Run the AirDrop protocol with the diagnostic command's automatic acceptance.
/// File policy, staging and cleanup are identical in both server modes.
pub async fn serve(config: &Config, interface: &str, seconds: u64) -> io::Result<()> {
    serve_inner(config, interface, seconds, ServerMode::Automatic).await
}

/// Run one touch-controlled transfer at a time. Additional requests are
/// declined explicitly; request identifiers are scoped to their connection.
pub async fn serve_controlled(
    config: &Config,
    interface: &str,
    seconds: u64,
    actions: mpsc::UnboundedReceiver<UiAction>,
    events: mpsc::UnboundedSender<AppEvent>,
) -> io::Result<()> {
    serve_inner(
        config,
        interface,
        seconds,
        ServerMode::Controlled {
            actions: Some(actions),
            events,
        },
    )
    .await
}

async fn serve_inner(
    config: &Config,
    interface: &str,
    seconds: u64,
    mut mode: ServerMode,
) -> io::Result<()> {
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
    if let ServerMode::Controlled { events, .. } = &mode {
        if let Err(error) = send_app(events, AppEvent::Discoverable) {
            let _ = tokio::time::timeout(Duration::from_secs(2), registration.withdraw()).await;
            return Err(error);
        }
    } else {
        println!(
            "{}",
            json!({"event":"listening", "interface":interface, "address":address.to_string(),
                "port":AIRDROP_PORT, "seconds":seconds, "accept_files":true})
        );
    }
    let result = serve_connections(config, listener, acceptor, seconds, &mut mode).await;
    let withdrawn =
        match tokio::time::timeout(Duration::from_secs(2), registration.withdraw()).await {
            Ok(result) => result,
            Err(_) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "mDNS withdrawal timed out",
            )),
        };
    result.and(withdrawn)
}

async fn serve_connections(
    config: &Config,
    listener: TcpListener,
    acceptor: TlsAcceptor,
    seconds: u64,
    mode: &mut ServerMode,
) -> io::Result<()> {
    let (events, mut event_rx) = mpsc::unbounded_channel();
    let mut controls = std::collections::HashMap::new();
    let mut connections = JoinSet::new();
    let mut active: Option<ActiveTransfer> = None;
    let mut stopping = false;
    let mut next_id = 1_u64;
    let mut window = ReceiveWindow::new(tokio::time::Instant::now(), Duration::from_secs(seconds));
    let mut result = Ok(());
    loop {
        let deadline = window.deadline;
        tokio::select! {
            _ = async {
                match deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending().await,
                }
            } => break,
            signal = tokio::signal::ctrl_c() => {
                if let Err(error) = signal {
                    result = Err(error);
                    break;
                }
                stopping = true;
                match begin_controlled_shutdown(active, &controls).await {
                    Ok(true) => break,
                    Ok(false) => {},
                    Err(error) => { result = Err(error); break; },
                }
            },
            action = next_action(mode) => {
                match action {
                    Some(UiAction::Accept(id) | UiAction::Resolve(id, _) | UiAction::Decline(id)) => {
                        if deadline.is_some_and(|deadline| tokio::time::Instant::now() >= deadline) {
                            break;
                        }
                        let policy = match action {
                            Some(UiAction::Accept(_)) => Some(ConflictPolicy::KeepBoth),
                            Some(UiAction::Resolve(_, policy)) => Some(policy),
                            _ => None,
                        };
                        if let Some(active) = active.as_mut().filter(|active| {
                            active.id == id && active.stage == TransferStage::Prompt
                        }) && let Some(control) = controls.get(&id)
                            && control.send(ConnectionCommand::Answer(policy, None)).is_ok()
                            && policy.is_some()
                        {
                            active.stage = TransferStage::Accepted;
                        }
                    }
                    Some(UiAction::Exit { .. }) | None => {
                        stopping = true;
                        match begin_controlled_shutdown(active, &controls).await {
                            Ok(true) => break,
                            Ok(false) => {},
                            Err(error) => { result = Err(error); break; },
                        }
                    }
                }
            },
            accepted = listener.accept(), if !stopping => {
                match accepted {
                    Ok((stream, _)) if connections.len() < MAX_CONNECTIONS => {
                        let id = next_id;
                        next_id = next_id.wrapping_add(1).max(1);
                        let acceptor = acceptor.clone();
                        let events = events.clone();
                        let config = config.clone();
                        let policy = match mode {
                            ServerMode::Automatic => ConnectionPolicy::Automatic,
                            ServerMode::Controlled { .. } => {
                                let (commands, command_rx) = mpsc::unbounded_channel();
                                controls.insert(id, commands);
                                ConnectionPolicy::Controlled { commands: command_rx }
                            }
                        };
                        connections.spawn(async move {
                            let outcome = connection(stream, acceptor, config, id, policy, events.clone()).await;
                            let kind = match outcome {
                                Ok(()) => ConnectionEventKind::Closed,
                                Err(error) => ConnectionEventKind::ConnectionFailed { error },
                            };
                            let _ = events.send(ConnectionEvent { id, kind });
                        });
                    }
                    Ok(_) => {
                        let _ = events.send(ConnectionEvent { id: 0, kind: ConnectionEventKind::Refused });
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
            Some(event) = event_rx.recv() => {
                if matches!(event.kind, ConnectionEventKind::Closed | ConnectionEventKind::ConnectionFailed { .. }) {
                    controls.remove(&event.id);
                }
                match mode {
                    ServerMode::Automatic => {
                        if let Some(value) = event.into_json() {
                            println!("{value}");
                        }
                    }
                    ServerMode::Controlled { events, .. } => {
                        match handle_controlled_event(event, &mut active, &controls, stopping, events) {
                            Ok(true) => break,
                            Ok(false) => {},
                            Err(error) => { result = Err(error); break; },
                        }
                    }
                }
            },
            Some(joined) = connections.join_next(), if !connections.is_empty() => {
                // A finished task may still have queued publication and close events.
                // Only those ordered events can resolve its active transfer.
                if let Err(error) = joined {
                    result = Err(io::Error::other(error));
                    break;
                }
            },
        }
        window.set_paused(
            tokio::time::Instant::now(),
            stopping || active.is_some_and(|active| active.stage != TransferStage::Prompt),
        );
    }
    drop(events);
    if matches!(mode, ServerMode::Automatic) {
        while let Ok(event) = event_rx.try_recv() {
            if let Some(value) = event.into_json() {
                println!("{value}");
            }
        }
    }
    connections.abort_all();
    while connections.join_next().await.is_some() {}
    result
}

async fn next_action(mode: &mut ServerMode) -> Option<UiAction> {
    match mode {
        ServerMode::Controlled {
            actions: Some(actions),
            ..
        } => {
            let action = actions.recv().await;
            if action.is_none()
                && let ServerMode::Controlled { actions, .. } = mode
            {
                *actions = None;
            }
            action
        }
        _ => std::future::pending().await,
    }
}

fn send_app(events: &mpsc::UnboundedSender<AppEvent>, event: AppEvent) -> io::Result<()> {
    events
        .send(event)
        .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "application event loop closed"))
}

fn handle_controlled_event(
    event: ConnectionEvent,
    active: &mut Option<ActiveTransfer>,
    controls: &std::collections::HashMap<u64, mpsc::UnboundedSender<ConnectionCommand>>,
    stopping: bool,
    events: &mpsc::UnboundedSender<AppEvent>,
) -> io::Result<bool> {
    let id = event.id;
    let is_active = active.is_some_and(|active| active.id == id);
    let mut terminal = false;
    let update = match event.kind {
        ConnectionEventKind::Request { incoming, .. } => {
            if active.is_none() && !stopping {
                *active = Some(ActiveTransfer {
                    id,
                    stage: TransferStage::Prompt,
                });
                Some(AppEvent::Incoming(incoming))
            } else {
                if let Some(control) = controls.get(&id) {
                    let _ = control.send(ConnectionCommand::Answer(None, None));
                }
                eprintln!("paperdrop: declined concurrent transfer request on connection {id}");
                None
            }
        }
        ConnectionEventKind::Declined if is_active => {
            terminal = true;
            Some(AppEvent::TransferDeclined)
        }
        ConnectionEventKind::Withdrawn if is_active => {
            terminal = true;
            Some(AppEvent::Failed {
                message: "The sender withdrew the transfer request".into(),
                fatal: false,
            })
        }
        ConnectionEventKind::Receiving if is_active => {
            if let Some(active) = active.as_mut() {
                active.stage = TransferStage::Receiving;
            }
            Some(AppEvent::TransferStarted)
        }
        ConnectionEventKind::Progress(progress) if is_active => Some(AppEvent::Progress(progress)),
        ConnectionEventKind::Finalizing if is_active => {
            if let Some(active) = active.as_mut() {
                active.stage = TransferStage::Finalizing;
            }
            Some(AppEvent::Finalizing)
        }
        ConnectionEventKind::Completed(completed) if is_active => {
            terminal = true;
            Some(AppEvent::Completed(completed))
        }
        ConnectionEventKind::Failed { error, .. } if is_active => {
            terminal = true;
            Some(AppEvent::Failed {
                message: error.to_string(),
                fatal: false,
            })
        }
        ConnectionEventKind::Closed if is_active => {
            terminal = true;
            Some(AppEvent::Failed {
                message: "The sender closed the connection".into(),
                fatal: false,
            })
        }
        ConnectionEventKind::ConnectionFailed { error } if is_active => {
            terminal = true;
            Some(AppEvent::Failed {
                message: error.to_string(),
                fatal: false,
            })
        }
        ConnectionEventKind::ConnectionFailed { error } => {
            eprintln!("paperdrop: connection {id} failed: {error}");
            None
        }
        ConnectionEventKind::Refused => {
            eprintln!("paperdrop: refused a connection above the capacity limit");
            None
        }
        _ => None,
    };
    if terminal {
        *active = None;
    }
    if !stopping && let Some(update) = update {
        send_app(events, update)?;
    }
    Ok(stopping && terminal)
}

async fn begin_controlled_shutdown(
    active: Option<ActiveTransfer>,
    controls: &std::collections::HashMap<u64, mpsc::UnboundedSender<ConnectionCommand>>,
) -> io::Result<bool> {
    let Some(active) = active else {
        return Ok(true);
    };
    if active.stage == TransferStage::Finalizing {
        return Ok(false);
    }
    let Some(control) = controls.get(&active.id) else {
        return Ok(true);
    };
    let (acknowledged, acknowledgement) = tokio::sync::oneshot::channel();
    let command = match active.stage {
        TransferStage::Prompt => ConnectionCommand::Answer(None, Some(acknowledged)),
        TransferStage::Accepted | TransferStage::Receiving => {
            ConnectionCommand::Cancel(Some(acknowledged))
        }
        TransferStage::Finalizing => unreachable!(),
    };
    if control.send(command).is_err() {
        return Ok(true);
    }
    tokio::time::timeout(Duration::from_secs(2), acknowledgement)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "connection shutdown timed out"))?
        .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "connection shutdown failed"))?;
    Ok(true)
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
    id: u64,
    mut policy: ConnectionPolicy,
    events: mpsc::UnboundedSender<ConnectionEvent>,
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
    let mut answer_ack: Option<tokio::sync::oneshot::Sender<()>> = None;
    let mut window = (0_u64, Instant::now() + RATE_WINDOW);
    loop {
        while let Some(event) = session.poll() {
            let update = match event {
                TransferEvent::Protocol(Event::Transmit(bytes)) => {
                    tls.write_all(&bytes).await?;
                    tls.flush().await?;
                    None
                }
                TransferEvent::Protocol(Event::SetTimer(after)) => {
                    timer = after.map(|duration| Instant::now() + duration);
                    None
                }
                TransferEvent::Protocol(Event::Ask(_)) => {
                    let incoming = session
                        .pending_offer(id)
                        .ok_or_else(|| io::Error::other("missing incoming offer"))?;
                    let accepted = match policy {
                        ConnectionPolicy::Automatic => session.answer(true).is_ok(),
                        ConnectionPolicy::Controlled { .. } => false,
                    };
                    Some(ConnectionEventKind::Request { incoming, accepted })
                }
                TransferEvent::Protocol(Event::AskWithdrawn) => {
                    Some(ConnectionEventKind::Withdrawn)
                }
                TransferEvent::Protocol(Event::Close) => {
                    let _ = tls.shutdown().await;
                    if let Some(acknowledged) = answer_ack.take() {
                        let _ = acknowledged.send(());
                    }
                    return Ok(());
                }
                TransferEvent::Protocol(_) => None,
                TransferEvent::Receiving => {
                    receiving = true;
                    window = (0, Instant::now() + RATE_WINDOW);
                    Some(ConnectionEventKind::Receiving)
                }
                TransferEvent::Progress(progress) => Some(ConnectionEventKind::Progress(progress)),
                TransferEvent::Finalizing => Some(ConnectionEventKind::Finalizing),
                TransferEvent::Completed(completed) => {
                    receiving = false;
                    Some(ConnectionEventKind::Completed(completed))
                }
                TransferEvent::Failed { published, error } => {
                    let _ = events.send(ConnectionEvent {
                        id,
                        kind: ConnectionEventKind::Failed {
                            published,
                            error: io::Error::new(error.kind(), error.to_string()),
                        },
                    });
                    let _ = tls.shutdown().await;
                    return Err(error);
                }
            };
            if let Some(kind) = update {
                let _ = events.send(ConnectionEvent { id, kind });
            }
        }
        if let Some(acknowledged) = answer_ack.take() {
            let _ = acknowledged.send(());
        }
        tokio::select! {
            command = next_command(&mut policy) => {
                match command {
                    Some(ConnectionCommand::Answer(policy, acknowledged)) => {
                        match session.answer_with_policy(policy) {
                            Ok(()) if policy.is_none() => {
                                let _ = events.send(ConnectionEvent { id, kind: ConnectionEventKind::Declined });
                            }
                            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                                let _ = events.send(ConnectionEvent { id, kind: ConnectionEventKind::Declined });
                            }
                            Err(error) if error.kind() == io::ErrorKind::Other => {
                                if let Some(acknowledged) = acknowledged {
                                    let _ = acknowledged.send(());
                                }
                                continue;
                            }
                            Err(error) => return Err(error),
                            Ok(()) => {}
                        }
                        answer_ack = acknowledged;
                    }
                    Some(ConnectionCommand::Cancel(acknowledged)) => {
                        session.cancel();
                        let _ = tls.shutdown().await;
                        if let Some(acknowledged) = acknowledged {
                            let _ = acknowledged.send(());
                        }
                        return Ok(());
                    }
                    None => {
                        session.cancel();
                        let _ = tls.shutdown().await;
                        return Ok(());
                    }
                }
            }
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
                                    session.cancel();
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

async fn next_command(policy: &mut ConnectionPolicy) -> Option<ConnectionCommand> {
    match policy {
        ConnectionPolicy::Controlled { commands } => commands.recv().await,
        ConnectionPolicy::Automatic => std::future::pending().await,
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

    #[test]
    fn idle_window_retains_its_remaining_time_across_transfers() {
        let start = tokio::time::Instant::now();
        let mut window = ReceiveWindow::new(start, Duration::from_secs(900));
        window.set_paused(start + Duration::from_secs(870), true);
        assert_eq!(window.deadline, None);
        window.set_paused(start + Duration::from_secs(920), true);
        assert_eq!(window.deadline, None);

        window.set_paused(start + Duration::from_secs(990), false);
        assert_eq!(window.deadline, Some(start + Duration::from_secs(1020)));
        window.set_paused(start + Duration::from_secs(1000), true);
        window.set_paused(start + Duration::from_secs(1100), false);
        assert_eq!(window.deadline, Some(start + Duration::from_secs(1120)));
    }

    #[test]
    fn pausing_an_expired_window_does_not_restore_idle_time() {
        let start = tokio::time::Instant::now();
        let mut window = ReceiveWindow::new(start, Duration::from_secs(10));
        window.set_paused(start + Duration::from_secs(11), true);
        let finished = start + Duration::from_secs(600);
        window.set_paused(finished, false);
        assert_eq!(window.deadline, Some(finished));
    }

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
            connection(
                stream,
                acceptor,
                config,
                1,
                ConnectionPolicy::Automatic,
                events,
            )
            .await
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

    #[tokio::test(flavor = "current_thread")]
    async fn controlled_upload_reports_publication_after_sender_closes() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let file = source.path().join("controlled.txt");
        std::fs::write(&file, b"touch-controlled transfer").unwrap();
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
        let (events, mut event_rx) = mpsc::unbounded_channel();
        let (actions, action_rx) = mpsc::unbounded_channel();
        let server = tokio::spawn(async move {
            let mut mode = ServerMode::Controlled {
                actions: Some(action_rx),
                events,
            };
            serve_connections(&config, listener, acceptor, 10, &mut mode).await
        });
        let connector = tokio_rustls::TlsConnector::from(tls::client_config(None).unwrap());
        let sender = sender::Config::new("touch fixture", "abcdef123456");
        let next_result = async |events: &mut mpsc::UnboundedReceiver<AppEvent>| {
            tokio::time::timeout(Duration::from_secs(5), async {
                while let Some(event) = events.recv().await {
                    if matches!(event, AppEvent::Completed(_) | AppEvent::Failed { .. }) {
                        return event;
                    }
                }
                panic!("receiver stopped before reporting a transfer result");
            })
            .await
            .unwrap()
        };

        let stream = TcpStream::connect(address).await.unwrap();
        let mut stream = connector.connect(tls::server_name(), stream).await.unwrap();
        stream
            .write_all(&ask_request(&sender, "fixture", &offer))
            .await
            .unwrap();
        let AppEvent::Incoming(incoming) = event_rx.recv().await.unwrap() else {
            panic!("expected an incoming transfer");
        };
        actions.send(UiAction::Accept(incoming.id)).unwrap();
        assert!(
            response(&mut stream)
                .await
                .unwrap()
                .starts_with(b"HTTP/1.1 200")
        );
        stream
            .write_all(&upload_head("fixture", Compressor::Gzip, body.len() as u64))
            .await
            .unwrap();
        stream.shutdown().await.unwrap();
        drop(stream);
        assert!(matches!(
            next_result(&mut event_rx).await,
            AppEvent::Failed { .. }
        ));
        assert!(!destination.path().join("controlled.txt").exists());
        std::fs::write(destination.path().join("controlled.txt"), b"original").unwrap();

        let stream = TcpStream::connect(address).await.unwrap();
        let mut stream = connector.connect(tls::server_name(), stream).await.unwrap();
        stream
            .write_all(&ask_request(&sender, "fixture", &offer))
            .await
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), response(&mut stream))
                .await
                .is_err()
        );
        let AppEvent::Incoming(incoming) = event_rx.recv().await.unwrap() else {
            panic!("expected an incoming transfer");
        };
        assert_eq!(incoming.sender, "touch fixture");
        assert!(incoming.acceptable);
        assert!(incoming.conflicts[0].replaceable);
        actions
            .send(UiAction::Resolve(
                incoming.id,
                ConflictPolicy::ReplaceExisting,
            ))
            .unwrap();
        let answer = response(&mut stream).await.unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 200"), "{answer:?}");
        stream
            .write_all(&upload_head("fixture", Compressor::Gzip, body.len() as u64))
            .await
            .unwrap();
        stream.write_all(&body).await.unwrap();
        stream.shutdown().await.unwrap();
        drop(stream);

        let result = next_result(&mut event_rx).await;
        let AppEvent::Completed(completed) = result else {
            panic!("expected publication, got {result:?}");
        };
        assert_eq!(completed.files, ["controlled.txt"]);
        assert_eq!(
            std::fs::read(destination.path().join("controlled.txt")).unwrap(),
            b"touch-controlled transfer"
        );
        for exit in [false, true] {
            let stream = TcpStream::connect(address).await.unwrap();
            let mut stream = connector.connect(tls::server_name(), stream).await.unwrap();
            stream
                .write_all(&ask_request(&sender, "fixture", &offer))
                .await
                .unwrap();
            let AppEvent::Incoming(incoming) = event_rx.recv().await.unwrap() else {
                panic!("expected a conflict prompt");
            };
            assert!(incoming.conflicts[0].replaceable);
            let action = if exit {
                UiAction::Exit {
                    cancel_transfer: true,
                }
            } else {
                UiAction::Decline(incoming.id)
            };
            actions.send(action).unwrap();
            assert!(
                response(&mut stream)
                    .await
                    .unwrap()
                    .starts_with(b"HTTP/1.1 401")
            );
            if !exit {
                assert!(matches!(
                    event_rx.recv().await,
                    Some(AppEvent::TransferDeclined)
                ));
            }
        }
        tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(event_rx.recv().await.is_none());
    }
}
