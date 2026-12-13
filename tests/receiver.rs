use std::io::{self, Read};
use std::path::Path;

use owly_airdrop::driver::sender::prepare;
use owly_airdrop::driver::tls::{self, Identity};
use owly_airdrop::proto::archive::compress::Compressor;
use owly_airdrop::proto::messages::{AskFile, Offer};
use owly_airdrop::proto::receiver::Event;
use owly_airdrop::proto::sender::{self, ask_request, upload_head};
use paperdrop::config::Config;
use paperdrop::receiver::{Session, TransferEvent, tls_config};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const ID: &str = "3D813CBB-A32E-40F0-A9F3-BB9C702352E2";
const CONTENT: &[u8] = b"A PaperDrop file transfer fixture\n";

fn session(destination: &Path, max_transfer_bytes: u64) -> Session {
    Session::new(&Config {
        destination: destination.into(),
        max_transfer_bytes,
        ..Config::default()
    })
    .unwrap()
}

fn fixture() -> (Offer, Vec<u8>) {
    let source = tempfile::tempdir().unwrap();
    let file = source.path().join("book.epub");
    std::fs::write(&file, CONTENT).unwrap();
    let (offer, mut archive, _) = prepare(&[file], Compressor::Gzip).unwrap();
    let mut body = Vec::new();
    archive.read_to_end(&mut body).unwrap();
    assert!(!body.is_empty());
    (offer, body)
}

fn prompt(session: &mut Session, offer: &Offer) -> bool {
    let sender = sender::Config::new("fixture", "abcdef123456");
    session.receive(&ask_request(&sender, ID, offer));
    std::iter::from_fn(|| session.poll())
        .any(|event| matches!(event, TransferEvent::Protocol(Event::Ask(_))))
}

fn accept(session: &mut Session, offer: &Offer) {
    assert!(prompt(session, offer));
    session.answer(true).unwrap();
    drain(session);
}

fn upload(session: &mut Session, body: &[u8]) -> Vec<TransferEvent> {
    session.receive(&upload_head(ID, Compressor::Gzip, body.len() as u64));
    session.receive(body);
    drain(session)
}

fn drain(session: &mut Session) -> Vec<TransferEvent> {
    std::iter::from_fn(|| session.poll()).collect()
}

#[test]
fn accepts_a_valid_upload_and_publishes_the_verified_content() {
    let dest = tempfile::tempdir().unwrap();
    let (offer, body) = fixture();
    let mut receiver = session(dest.path(), 1024);
    accept(&mut receiver, &offer);
    let events = upload(&mut receiver, &body);
    let finalizing = events
        .iter()
        .position(|event| matches!(event, TransferEvent::Finalizing))
        .unwrap();
    let completed = events
        .iter()
        .position(|event| matches!(event, TransferEvent::Completed(_)))
        .unwrap();
    assert!(finalizing < completed);
    assert!(events[..finalizing].iter().any(|event| {
        matches!(event, TransferEvent::Progress(progress)
            if progress.received_bytes == CONTENT.len() as u64
                && progress.expected_bytes == Some(CONTENT.len() as u64)
                && progress.current_file.as_deref() == Some("book.epub")
                && progress.file_index == Some(1)
                && progress.file_count == 1)
    }));
    assert!(events.iter().any(|event| {
        matches!(event, TransferEvent::Completed(completed)
            if completed.files == ["book.epub"]
                && completed.total_bytes == CONTENT.len() as u64)
    }));
    let payload = std::fs::read(dest.path().join("book.epub")).unwrap();
    assert_eq!(Sha256::digest(payload), Sha256::digest(CONTENT));
    assert_eq!(dest.path().read_dir().unwrap().count(), 1);
}

#[test]
fn declining_an_offer_never_creates_staging() {
    let dest = tempfile::tempdir().unwrap();
    let (offer, body) = fixture();
    let mut receiver = session(dest.path(), 1024);
    assert!(prompt(&mut receiver, &offer));
    receiver.answer(false).unwrap();
    assert!(receiver.answer(true).is_err());
    drain(&mut receiver);
    assert!(
        !upload(&mut receiver, &body)
            .iter()
            .any(|e| matches!(e, TransferEvent::Completed { .. }))
    );
    assert_eq!(dest.path().read_dir().unwrap().count(), 0);
}

#[test]
fn cancels_and_cleans_up_an_incomplete_upload() {
    let dest = tempfile::tempdir().unwrap();
    let (offer, body) = fixture();
    let mut receiver = session(dest.path(), 1024);
    accept(&mut receiver, &offer);
    receiver.receive(&upload_head(ID, Compressor::Gzip, body.len() as u64));
    receiver.receive(&body[..body.len() / 2]);
    assert!(
        drain(&mut receiver)
            .iter()
            .any(|e| matches!(e, TransferEvent::Receiving))
    );
    assert_eq!(dest.path().read_dir().unwrap().count(), 1);
    assert!(!dest.path().join("book.epub").exists());
    receiver.cancel();
    assert!(receiver.poll().is_none());
    assert_eq!(dest.path().read_dir().unwrap().count(), 0);
}

#[test]
fn malformed_archive_and_unreported_oversize_are_cleaned_up() {
    let dest = tempfile::tempdir().unwrap();
    let (mut offer, body) = fixture();
    let Offer::Files(files) = &mut offer else {
        unreachable!()
    };
    files[0].size = Some(1);
    for (limit, upload_body) in [(1, body.as_slice()), (1024, b"invalid gzip archive")] {
        let mut receiver = session(dest.path(), limit);
        accept(&mut receiver, &offer);
        assert!(
            upload(&mut receiver, upload_body)
                .iter()
                .any(|e| matches!(e, TransferEvent::Failed { published: 0, .. }))
        );
        assert_eq!(dest.path().read_dir().unwrap().count(), 0);
    }
}

#[test]
fn invalid_names_do_not_get_approved() {
    let dest = tempfile::tempdir().unwrap();
    for name in [
        "../escape",
        "/absolute",
        "..",
        "sub/file",
        "bad:name",
        "NUL.txt",
        "bad ",
    ] {
        let offer = Offer::Files(vec![AskFile {
            name: name.into(),
            file_type: "public.data".into(),
            size: Some(1),
            bom_path: format!("./{name}"),
            is_directory: false,
        }]);
        let mut receiver = session(dest.path(), 1024);
        if prompt(&mut receiver, &offer) {
            assert!(receiver.answer(true).is_err(), "accepted {name}");
        }
        assert_eq!(dest.path().read_dir().unwrap().count(), 0);
    }
}

#[test]
fn existing_symlink_is_a_collision() {
    let dest = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("book.epub");
    std::os::unix::fs::symlink(&outside_file, dest.path().join("book.epub")).unwrap();
    let (offer, body) = fixture();
    let mut receiver = session(dest.path(), 1024);
    accept(&mut receiver, &offer);
    assert!(upload(&mut receiver, &body).iter().any(|e| matches!(e, TransferEvent::Failed { error, .. } if error.kind() == io::ErrorKind::AlreadyExists)));
    assert!(!outside_file.exists());
    assert_eq!(dest.path().read_dir().unwrap().count(), 1);
}

#[tokio::test]
async fn owly_tls_handshake_uses_an_in_memory_stream() {
    let identity = Identity::generate().unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(tls_config(&identity).unwrap());
    let connector = tokio_rustls::TlsConnector::from(tls::client_config(None).unwrap());
    let (server, client) = tokio::io::duplex(16 * 1024);
    let (server, client) = tokio::join!(
        acceptor.accept(server),
        connector.connect(tls::server_name(), client)
    );
    let (mut server, mut client) = (server.unwrap(), client.unwrap());
    let mut received = [0; 7];
    client.write_all(b"fixture").await.unwrap();
    server.read_exact(&mut received).await.unwrap();
    assert_eq!(&received, b"fixture");
}
