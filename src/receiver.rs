use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use owly_airdrop::driver::tls::{self, Identity};
use owly_airdrop::proto::messages::Offer;
use owly_airdrop::proto::receiver::{self, Connection, Event};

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
    Completed { files: usize },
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
    }

    pub fn poll(&mut self) -> Option<TransferEvent> {
        if self.closed {
            return None;
        }
        while let Some(event) = self.connection.poll() {
            let result = match event {
                Event::Ask(ref ask) => {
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
                        return Some(TransferEvent::Receiving);
                    }
                    Err(error) => Err(error),
                },
                Event::CreateDir(_) => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "directory uploads are unsupported",
                )),
                Event::CreateFile(path) => self.stage().and_then(|stage| stage.create(&path)),
                Event::Data(bytes) => self.stage().and_then(|stage| stage.write(&bytes)),
                Event::EndFile => self.stage().and_then(Staging::end_file),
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
                    return Some(match result {
                        Ok(files) => TransferEvent::Completed { files },
                        Err((published, error)) => TransferEvent::Failed { published, error },
                    });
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
