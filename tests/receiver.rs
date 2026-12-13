use std::io::Read;
use std::path::Path;

use owly_airdrop::driver::sender::prepare;
use owly_airdrop::driver::tls::{self, Identity};
use owly_airdrop::proto::archive::compress::Compressor;
use owly_airdrop::proto::messages::{AskFile, Offer};
use owly_airdrop::proto::receiver::Event;
use owly_airdrop::proto::sender::{self, ask_request, upload_head};
use paperdrop::app::ConflictPolicy;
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
    fixture_files(&["book.epub"], Compressor::Gzip)
}

fn fixture_files(names: &[&str], compressor: Compressor) -> (Offer, Vec<u8>) {
    let sources: Vec<_> = names.iter().map(|_| tempfile::tempdir().unwrap()).collect();
    let paths: Vec<_> = sources
        .iter()
        .zip(names)
        .map(|(dir, name)| {
            let path = dir.path().join(name);
            std::fs::write(&path, CONTENT).unwrap();
            path
        })
        .collect();
    let (offer, mut archive, _) = prepare(&paths, compressor).unwrap();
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

fn saved(events: Vec<TransferEvent>) -> Vec<String> {
    for event in events {
        match event {
            TransferEvent::Completed(completed) => return completed.files,
            TransferEvent::Failed { error, .. } => panic!("{error}"),
            _ => {}
        }
    }
    panic!("upload did not complete");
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
    assert!(prompt(&mut receiver, &offer));
    let incoming = receiver.pending_offer(1).unwrap();
    assert!(!incoming.conflicts[0].replaceable);
    assert!(
        receiver
            .answer_with_policy(Some(ConflictPolicy::ReplaceExisting))
            .is_err()
    );
    let mut receiver = session(dest.path(), 1024);
    assert!(prompt(&mut receiver, &offer));
    receiver.answer(true).unwrap();
    assert_eq!(saved(upload(&mut receiver, &body)), ["book (1).epub"]);
    assert!(dest.path().join("book.epub").is_symlink());
    assert!(!outside_file.exists());
}

#[test]
fn keeps_existing_copies_and_reports_the_actual_saved_name() {
    let (offer, body) = fixture();
    for copies in [1, 4] {
        let dest = tempfile::tempdir().unwrap();
        std::fs::write(dest.path().join("book.epub"), b"original").unwrap();
        for copy in 1..copies {
            std::fs::write(dest.path().join(format!("book ({copy}).epub")), b"copy").unwrap();
        }
        let mut receiver = session(dest.path(), 1024);
        assert!(prompt(&mut receiver, &offer));
        let proposed = format!("book ({copies}).epub");
        let incoming = receiver.pending_offer(1).unwrap();
        assert_eq!(incoming.files[0].size, Some(CONTENT.len() as u64));
        assert_eq!(incoming.conflicts[0].keep_both_name, proposed);
        assert_eq!(dest.path().read_dir().unwrap().count(), copies);
        receiver
            .answer_with_policy(Some(ConflictPolicy::KeepBoth))
            .unwrap();
        assert_eq!(saved(upload(&mut receiver, &body)), [proposed.as_str()]);
        assert_eq!(std::fs::read(dest.path().join(proposed)).unwrap(), CONTENT);
        assert_eq!(
            std::fs::read(dest.path().join("book.epub")).unwrap(),
            b"original"
        );
        for copy in 1..copies {
            assert_eq!(
                std::fs::read(dest.path().join(format!("book ({copy}).epub"))).unwrap(),
                b"copy"
            );
        }
    }
}

#[test]
fn replaces_only_after_the_complete_validated_body() {
    for compressor in [Compressor::Gzip, Compressor::DvZip] {
        let dest = tempfile::tempdir().unwrap();
        let original = dest.path().join("book.epub");
        std::fs::write(&original, b"old").unwrap();
        let (offer, body) = fixture_files(&["book.epub"], compressor);
        let mut receiver = session(dest.path(), 1024);
        assert!(prompt(&mut receiver, &offer));
        assert!(receiver.pending_offer(1).unwrap().conflicts[0].replaceable);
        receiver
            .answer_with_policy(Some(ConflictPolicy::ReplaceExisting))
            .unwrap();
        receiver.receive(&sender::upload_head(ID, compressor, body.len() as u64));
        let split = body.len() - 3;
        receiver.receive(&body[..split]);
        assert!(!drain(&mut receiver).iter().any(|event| matches!(
            event,
            TransferEvent::Completed(_) | TransferEvent::Failed { .. }
        )));
        assert_eq!(std::fs::read(&original).unwrap(), b"old");
        receiver.receive(&body[split..]);
        assert_eq!(saved(drain(&mut receiver)), ["book.epub"]);
        assert_eq!(std::fs::read(original).unwrap(), CONTENT);
        assert_eq!(dest.path().read_dir().unwrap().count(), 1);
    }
}

#[test]
fn chunked_replacement_waits_for_the_http_terminator() {
    let dest = tempfile::tempdir().unwrap();
    let original = dest.path().join("book.epub");
    std::fs::write(&original, b"old").unwrap();
    let (offer, body) = fixture();
    let mut receiver = session(dest.path(), 1024);
    assert!(prompt(&mut receiver, &offer));
    receiver
        .answer_with_policy(Some(ConflictPolicy::ReplaceExisting))
        .unwrap();
    let head = format!(
        "POST /Upload HTTP/1.1\r\nHost: fixture\r\nTransferID: {ID}\r\nContent-Type: {}\r\nTransfer-Encoding: chunked\r\n\r\n{:X}\r\n",
        Compressor::Gzip.content_type(),
        body.len()
    );
    receiver.receive(head.as_bytes());
    receiver.receive(&body);
    receiver.receive(b"\r\n");
    assert!(!drain(&mut receiver).iter().any(|event| matches!(
        event,
        TransferEvent::Completed(_) | TransferEvent::Failed { .. }
    )));
    assert_eq!(std::fs::read(&original).unwrap(), b"old");
    receiver.receive(b"0\r\n\r\n");
    assert_eq!(saved(drain(&mut receiver)), ["book.epub"]);
    assert_eq!(std::fs::read(original).unwrap(), CONTENT);
}

#[test]
fn cancelled_truncated_and_corrupt_replacements_preserve_the_original() {
    let (offer, body) = fixture();
    for failure in ["cancel", "eof", "short body", "bad crc"] {
        let dest = tempfile::tempdir().unwrap();
        let original = dest.path().join("book.epub");
        std::fs::write(&original, b"old").unwrap();
        let mut receiver = session(dest.path(), 1024);
        assert!(prompt(&mut receiver, &offer));
        receiver
            .answer_with_policy(Some(ConflictPolicy::ReplaceExisting))
            .unwrap();
        let prefix = &body[..body.len() - 4];
        let mut corrupt = body.clone();
        corrupt[body.len() - 8] ^= 0x80;
        if failure == "cancel" || failure == "eof" {
            receiver.receive(&upload_head(ID, Compressor::Gzip, body.len() as u64));
            receiver.receive(prefix);
            assert!(!drain(&mut receiver).iter().any(|event| matches!(
                event,
                TransferEvent::Completed(_) | TransferEvent::Failed { .. }
            )));
            if failure == "cancel" {
                receiver.cancel();
                assert!(receiver.poll().is_none());
            } else {
                receiver.eof();
                assert!(
                    drain(&mut receiver)
                        .iter()
                        .any(|event| matches!(event, TransferEvent::Failed { published: 0, .. }))
                );
            }
        } else {
            let upload_body = if failure == "bad crc" {
                &corrupt
            } else {
                prefix
            };
            assert!(
                upload(&mut receiver, upload_body)
                    .iter()
                    .any(|event| matches!(event, TransferEvent::Failed { published: 0, .. }))
            );
        }
        assert_eq!(std::fs::read(original).unwrap(), b"old", "{failure}");
        assert_eq!(dest.path().read_dir().unwrap().count(), 1, "{failure}");
    }
}

#[test]
fn mixed_conflicts_and_late_changes_keep_unapproved_entries() {
    let dest = tempfile::tempdir().unwrap();
    let names = [
        "book.epub",
        "notes.txt",
        "late.pdf",
        "changed.azw3",
        "folder.pdf",
    ];
    let (offer, body) = fixture_files(&names, Compressor::Gzip);
    for name in ["book.epub", "changed.azw3"] {
        std::fs::write(dest.path().join(name), b"old").unwrap();
    }
    std::fs::create_dir(dest.path().join("folder.pdf")).unwrap();
    let mut receiver = session(dest.path(), 1024);
    assert!(prompt(&mut receiver, &offer));
    let incoming = receiver.pending_offer(1).unwrap();
    assert_eq!(incoming.conflicts.len(), 3);
    assert_eq!(
        incoming
            .conflicts
            .iter()
            .filter(|conflict| conflict.replaceable)
            .count(),
        2
    );
    receiver
        .answer_with_policy(Some(ConflictPolicy::ReplaceExisting))
        .unwrap();
    std::fs::write(dest.path().join("late.pdf"), b"late arrival").unwrap();
    std::fs::write(dest.path().join("changed.azw3"), b"changed after prompt").unwrap();
    std::fs::write(dest.path().join("changed (1).azw3"), b"late copy").unwrap();
    let expected = [
        "book.epub",
        "notes.txt",
        "late (1).pdf",
        "changed (2).azw3",
        "folder (1).pdf",
    ];
    assert_eq!(saved(upload(&mut receiver, &body)), expected);
    for name in expected {
        assert_eq!(std::fs::read(dest.path().join(name)).unwrap(), CONTENT);
    }
    for (name, original) in [
        ("late.pdf", b"late arrival".as_slice()),
        ("changed.azw3", b"changed after prompt"),
        ("changed (1).azw3", b"late copy"),
    ] {
        assert_eq!(std::fs::read(dest.path().join(name)).unwrap(), original);
    }
    assert!(dest.path().join("folder.pdf").is_dir());
}

#[test]
fn archive_duplicates_are_declined_and_case_collisions_are_renamed() {
    let dest = tempfile::tempdir().unwrap();
    let (mut offer, body) = fixture_files(
        &["Book.epub", "book.epub", "book (1).epub"],
        Compressor::Gzip,
    );
    let mut receiver = session(dest.path(), 1024);
    assert!(prompt(&mut receiver, &offer));
    let incoming = receiver.pending_offer(1).unwrap();
    assert_eq!(incoming.conflicts.len(), 1);
    assert_eq!(incoming.conflicts[0].keep_both_name, "book (2).epub");
    receiver
        .answer_with_policy(Some(ConflictPolicy::KeepBoth))
        .unwrap();
    assert_eq!(
        saved(upload(&mut receiver, &body)),
        ["Book.epub", "book (2).epub", "book (1).epub"]
    );

    let Offer::Files(files) = &mut offer else {
        unreachable!()
    };
    files[1].bom_path = files[0].bom_path.trim_start_matches("./").into();
    files[1].name = files[0].name.clone();
    let mut receiver = session(dest.path(), 1024);
    assert!(prompt(&mut receiver, &offer));
    let incoming = receiver.pending_offer(1).unwrap();
    assert!(!incoming.acceptable);
    assert!(
        incoming
            .rejection_reason
            .unwrap()
            .contains("more than once")
    );
    assert!(receiver.answer(true).is_err());
    assert_eq!(dest.path().read_dir().unwrap().count(), 3);
}

#[test]
fn incomplete_archive_file_set_cannot_replace() {
    let dest = tempfile::tempdir().unwrap();
    let original = dest.path().join("book.epub");
    std::fs::write(&original, b"old").unwrap();
    let (offer, _) = fixture_files(&["book.epub", "notes.txt"], Compressor::Gzip);
    let (_, body) = fixture();
    let mut receiver = session(dest.path(), 1024);
    assert!(prompt(&mut receiver, &offer));
    receiver
        .answer_with_policy(Some(ConflictPolicy::ReplaceExisting))
        .unwrap();
    assert!(
        upload(&mut receiver, &body)
            .iter()
            .any(|event| matches!(event, TransferEvent::Failed { published: 0, .. }))
    );
    assert_eq!(std::fs::read(original).unwrap(), b"old");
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
