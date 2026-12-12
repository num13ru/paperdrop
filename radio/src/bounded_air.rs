//! A deliberately bounded `Air` bridge for the current TX proof module.
//!
//! This does not open a device, load a module, subscribe to receive packets, or
//! start AWDL. Its caller must supply an explicitly opened writer and a bounded
//! channel of already verified raw frames. The RX observer defaults to
//! count-only; its separate raw export must be explicitly enabled and verified.
//! This module performs no radio setup and is not a receiver application.
//!
//! KTX1 carries no per-frame rate/ACK metadata. This adapter therefore permits
//! only basic-rate, non-QoS traffic with matching ACK policy and stops after at
//! most 65536 TX calls. Group destinations imply no ACK even when the frame's
//! explicit no_ack flag is false.
//! A successful write means queue acceptance, never proof of over-air success.
//! The provided writer may block inside its driver syscall. This lab bridge
//! must not be treated as a validated, timing-safe production radio backend.
use owly_awdl::{
    MacAddr, TxRate,
    driver::{Air, Received},
    frame::Frame,
};
use std::io::{self, Write};
use tokio::sync::mpsc;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub attempted: usize,
    pub accepted_by_driver: usize,
    pub queue_full: usize,
    pub refused: usize,
    pub received: usize,
}

pub struct BoundedAir<W: Write> {
    writer: W,
    received: mpsc::Receiver<Received>,
    source: MacAddr,
    budget: usize,
    stats: Stats,
    failed: Option<String>,
}

impl<W: Write> BoundedAir<W> {
    /// Construction performs no I/O. `writer` must represent the explicitly
    /// enabled KTX1 probe, whose module budget must be at least `budget`.
    pub fn new(
        writer: W,
        received: mpsc::Receiver<Received>,
        source: MacAddr,
        budget: usize,
    ) -> io::Result<Self> {
        if budget == 0
            || budget > crate::MAX_TX_RECORDS
            || source.is_multicast()
            || source.0 == [0; 6]
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid bounded radio policy",
            ));
        }
        Ok(Self {
            writer,
            received,
            source,
            budget,
            stats: Stats::default(),
            failed: None,
        })
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    fn fail(&mut self, reason: impl Into<String>) {
        if self.failed.is_none() {
            self.failed = Some(reason.into());
        }
    }

    fn eligible(&self, frame: &Frame) -> bool {
        eligible(frame, self.source, false)
    }
}

/// Validate the fixed metadata the current helper can represent. Group frames
/// need no ACK regardless of Frame.no_ack; unicast must match module wait_ack.
pub(crate) fn eligible(frame: &Frame, source: MacAddr, wait_ack: bool) -> bool {
    let bytes = &frame.bytes;
    if bytes.len() < 32
        || bytes.len() > crate::MAX_FRAME
        || frame.rate != TxRate::BASIC
        || (!frame.to.is_multicast() && frame.no_ack == wait_ack)
        || bytes[10..16] != source.0
        || bytes[4..10] != frame.to.0
    {
        return false;
    }
    let fc = u16::from_le_bytes([bytes[0], bytes[1]]);
    if fc & (0x0003 | 0x0300 | 0x0400 | 0x4000 | 0x8000) != 0 || bytes[22] & 0x0f != 0 {
        return false;
    }
    match fc & 0x00fc {
        0x00d0 => bytes[24..29] == [0x7f, 0, 0x17, 0xf2, 8],
        0x0008 => bytes[24..32] == [0xaa, 0xaa, 3, 0, 0x17, 0xf2, 8, 0],
        _ => false,
    }
}

impl<W: Write> Air for BoundedAir<W> {
    async fn recv(&mut self) -> io::Result<Received> {
        if let Some(reason) = &self.failed {
            return Err(io::Error::other(reason.clone()));
        }
        // Tokio's channel receive is cancellation-safe. No raw frame is
        // consumed and then held across a further await in this method.
        let frame = self.received.recv().await.ok_or_else(|| {
            io::Error::new(io::ErrorKind::UnexpectedEof, "raw frame producer stopped")
        })?;
        if frame.bytes.len() < 24 || frame.bytes.len() > 16384 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "raw frame outside probe limits",
            ));
        }
        self.stats.received += 1;
        Ok(frame)
    }

    fn send(&mut self, frame: Frame) -> Result<(), Frame> {
        if self.failed.is_some() {
            return Ok(());
        }
        if !self.eligible(&frame) {
            self.stats.refused += 1;
            self.fail("frame requires unsupported source, rate, ACK policy, or header");
            return Ok(());
        }
        if self.stats.attempted >= self.budget {
            self.fail("bounded radio TX budget exhausted");
            return Ok(());
        }
        let record = match crate::tx_record(&frame.bytes) {
            Ok(record) => record,
            Err(error) => {
                self.fail(error.to_string());
                return Ok(());
            }
        };
        // Exactly one write per record: write_all could split a short write
        // into a second malformed kernel request. Every attempted write may
        // consume the kernel module's budget, even when enqueueing fails.
        self.stats.attempted += 1;
        match self.writer.write(&record) {
            Ok(size) if size == record.len() => {
                self.stats.accepted_by_driver += 1;
                Ok(())
            }
            Ok(_) => {
                self.fail("short KTX1 write; frame acceptance unknown");
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                self.stats.queue_full += 1;
                if self.stats.attempted >= self.budget {
                    self.fail("bounded radio TX budget exhausted after backpressure");
                }
                Err(frame)
            }
            Err(error) => {
                self.fail(format!("KTX1 probe write failed: {error}"));
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    const SOURCE: MacAddr = MacAddr([2, 1, 2, 3, 4, 5]);
    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<Vec<u8>>>>);
    impl Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().push(bytes.to_vec());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    fn action() -> Frame {
        Frame {
            bytes: crate::discovery_frame(SOURCE, 44, "KOReader", false).unwrap(),
            to: MacAddr::BROADCAST,
            rate: TxRate::BASIC,
            no_ack: true,
        }
    }

    #[tokio::test]
    async fn no_automatic_io_and_budget_stops_driver_instead_of_spinning() {
        let sink = Sink::default();
        let (_tx, rx) = mpsc::channel(2);
        let mut air = BoundedAir::new(sink.clone(), rx, SOURCE, 1).unwrap();
        assert!(sink.0.lock().unwrap().is_empty());
        assert!(air.send(action()).is_ok());
        let (count, magic) = {
            let records = sink.0.lock().unwrap();
            (records.len(), records[0][..4].to_vec())
        };
        assert_eq!(count, 1);
        assert_eq!(magic, b"KTX1");
        assert!(air.send(action()).is_ok());
        assert!(
            air.recv()
                .await
                .unwrap_err()
                .to_string()
                .contains("budget exhausted")
        );
        assert_eq!(air.stats().attempted, 1);
        assert_eq!(air.stats().accepted_by_driver, 1);
    }

    #[tokio::test]
    async fn cancellation_does_not_consume_next_received_frame() {
        let (tx, rx) = mpsc::channel(2);
        let mut air = BoundedAir::new(Sink::default(), rx, SOURCE, 1).unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(1), air.recv())
                .await
                .is_err()
        );
        let bytes = action().bytes;
        tx.send(Received {
            bytes: bytes.clone(),
            rssi: None,
        })
        .await
        .unwrap();
        assert_eq!(air.recv().await.unwrap().bytes, bytes);
    }

    #[test]
    fn accepts_live_node_group_ack_metadata() {
        let mut group = action();
        group.no_ack = false; // Owly's actual PSF/MIF setting.
        assert!(eligible(&group, SOURCE, false));
        assert!(eligible(&group, SOURCE, true));
    }

    #[test]
    fn unicast_ack_metadata_must_match_explicit_helper_mode() {
        let peer = MacAddr([2, 6, 7, 8, 9, 10]);
        let mut frame = Frame {
            bytes: crate::data_frame(SOURCE, peer),
            to: peer,
            rate: TxRate::BASIC,
            no_ack: false,
        };
        assert!(eligible(&frame, SOURCE, true));
        assert!(!eligible(&frame, SOURCE, false));
        frame.no_ack = true;
        assert!(eligible(&frame, SOURCE, false));
        assert!(!eligible(&frame, SOURCE, true));
    }

    #[tokio::test]
    async fn refuses_metadata_that_ktx1_cannot_represent() {
        let sink = Sink::default();
        let (_tx, rx) = mpsc::channel(2);
        let mut air = BoundedAir::new(sink.clone(), rx, SOURCE, 1).unwrap();
        let mut frame = action();
        frame.no_ack = false;
        frame.to = MacAddr([2, 6, 7, 8, 9, 10]);
        frame.bytes[4..10].copy_from_slice(&frame.to.0);
        assert!(air.send(frame).is_ok());
        assert!(sink.0.lock().unwrap().is_empty());
        assert!(air.recv().await.is_err());
        assert_eq!(air.stats().attempted, 0);
    }
}
