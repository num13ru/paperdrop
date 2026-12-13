//! Framing validation for the explicitly enabled lab transport. No I/O.
use std::io;

/// Validate finite experiment bounds before any interface or device is opened.
pub fn validate_session_limits(seconds: u64, budget: usize) -> io::Result<()> {
    if !(1..=crate::MAX_SESSION_SECONDS).contains(&seconds)
        || !(1..=crate::MAX_TX_RECORDS).contains(&budget)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "lab requires seconds 1..315 and TX budget 1..65536",
        ));
    }
    Ok(())
}

/// Until-stopped applies only to the full transport, with a short native epoch.
pub fn validate_mode_limits(
    seconds: u64,
    budget: usize,
    until_stopped: bool,
    full: bool,
) -> io::Result<()> {
    validate_session_limits(seconds, budget)?;
    if until_stopped && (seconds != 30 || !full) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "--until-stopped requires full Node mode and --seconds 30",
        ));
    }
    Ok(())
}

/// The kernel's independent admission lease must cover the whole lab session.
pub fn validate_helper_lifetime(lifetime_ms: u64, seconds: u64) -> io::Result<()> {
    if !(1..=crate::MAX_SESSION_SECONDS).contains(&seconds)
        || lifetime_ms > crate::MAX_SESSION_SECONDS * 1000
        || lifetime_ms < seconds * 1000
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "helper lifetime must cover the lab session and be <=315000ms",
        ));
    }
    Ok(())
}

/// Continuous operation is authorized only by a live, explicitly renewable
/// native epoch. Cumulative counts never act as a session-wide TX ceiling.
pub fn validate_renewable_status(status: &str, minimum_budget: u64) -> io::Result<()> {
    renewable_epoch(status, minimum_budget).map(|_| ())
}

pub(crate) fn renewable_epoch(status: &str, minimum_budget: u64) -> io::Result<u32> {
    let field = |key: &str| -> io::Result<u64> {
        let prefix = format!("{key}=");
        let mut values = status
            .split_whitespace()
            .filter_map(|s| s.strip_prefix(&prefix));
        let value = values.next().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("renewable helper lacks {key}"),
            )
        })?;
        if values.next().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "duplicate epoch field",
            ));
        }
        value
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid epoch field"))
    };
    let epoch = field("lease_epoch")?;
    if field("allow_renew")? != 1
        || epoch >= u64::from(u32::MAX)
        || !(1..=30_000).contains(&field("lease_remaining_ms")?)
        || field("epoch_budget")? < minimum_budget
        || field("epoch_used")? >= field("epoch_budget")?
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "continuous operation requires a live renewable30-second helper epoch",
        ));
    }
    Ok(epoch as u32)
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn renewal_record(milliseconds: u32, budget: u32, epoch: u32) -> [u8; 16] {
    let mut record = [0; 16];
    record[..4].copy_from_slice(b"KRL1");
    record[4..8].copy_from_slice(&milliseconds.to_le_bytes());
    record[8..12].copy_from_slice(&budget.to_le_bytes());
    record[12..].copy_from_slice(&epoch.to_le_bytes());
    record
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionRejection {
    pub channel: u16,
    pub frame_len: usize,
    pub reason: &'static str,
}

/// ABI corruption is fatal. A complete record carrying another channel or a
/// peer frame the protocol cannot use is discarded individually at runtime.
pub fn runtime_action_record(
    record: &[u8],
    channel: u8,
) -> io::Result<Result<&[u8], ActionRejection>> {
    let bad = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a complete KRX1 AWDL action record; count-only status is not raw RX",
        )
    };
    if record.len() < 8 || &record[..4] != b"KRX1" {
        return Err(bad());
    }
    let len = u16::from_le_bytes([record[4], record[5]]) as usize;
    let actual_channel = u16::from_le_bytes([record[6], record[7]]);
    if !(40..=crate::MAX_FRAME).contains(&len) || record.len() != len + 8 {
        return Err(bad());
    }
    let rejected = |reason| {
        Ok(Err(ActionRejection {
            channel: actual_channel,
            frame_len: len,
            reason,
        }))
    };
    if actual_channel != channel as u16 {
        return rejected("other_channel");
    }
    let frame = &record[8..];
    if u16::from_le_bytes([frame[0], frame[1]]) & 0x00fc != 0x00d0
        || frame[24..29] != [0x7f, 0, 0x17, 0xf2, 8]
    {
        return rejected("unsupported_action");
    }
    match owly_awdl::frame::parse(frame) {
        Ok(owly_awdl::frame::Received::Action { tlvs, .. }) => {
            if owly_awdl::tlv::Advert::parse(tlvs).is_err() {
                return rejected("invalid_tlvs");
            }
        }
        _ => return rejected("unsupported_action"),
    }
    Ok(Ok(frame))
}

/// Preflight remains strict: it requires a complete record on the requested
/// channel that parses through the AWDL TLVs, with no inferred FCS stripping.
pub fn action_record(record: &[u8], channel: u8) -> io::Result<&[u8]> {
    runtime_action_record(record, channel)?.map_err(|rejection| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("strict action preflight rejected {rejection:?}"),
        )
    })
}

/// Strip radiotap, rejecting bad-FCS packets and removing a reported FCS.
/// The flags field follows optional aligned TSFT; later radiotap fields do
/// not change its offset. Extended presence words are bounds-checked.
pub fn radiotap_frame(packet: &[u8]) -> Option<&[u8]> {
    if packet.len() < 8 || packet[0] != 0 {
        return None;
    }
    let length = u16::from_le_bytes([packet[2], packet[3]]) as usize;
    if length < 8 || length > packet.len() {
        return None;
    }
    let present = u32::from_le_bytes(packet[4..8].try_into().ok()?);
    let mut word = 4;
    loop {
        if word + 4 > length {
            return None;
        }
        let bits = u32::from_le_bytes(packet[word..word + 4].try_into().ok()?);
        word += 4;
        if bits & (1 << 31) == 0 {
            break;
        }
    }
    let mut position = word;
    if present & 1 != 0 {
        position = (position + 7) & !7;
        position += 8;
    }
    if position > length {
        return None;
    }
    let flags = if present & 2 != 0 {
        if position >= length {
            return None;
        }
        packet[position]
    } else {
        0
    };
    if flags & 0x40 != 0 {
        return None;
    }
    let end = packet
        .len()
        .checked_sub(if flags & 0x10 != 0 { 4 } else { 0 })?;
    if end < length + 24 {
        return None;
    }
    Some(&packet[length..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use owly_awdl::MacAddr;
    #[test]
    fn validates_record_and_rejects_status_short_record_and_wrong_channel() {
        let frame =
            crate::discovery_frame(MacAddr([2, 1, 2, 3, 4, 5]), 44, "KOReader", false).unwrap();
        let mut record = b"KRX1".to_vec();
        record.extend_from_slice(&(frame.len() as u16).to_le_bytes());
        record.extend_from_slice(&44u16.to_le_bytes());
        record.extend_from_slice(&frame);
        assert_eq!(action_record(&record, 44).unwrap(), frame);
        assert!(action_record(&record, 6).is_err());
        assert!(action_record(&record[..record.len() - 1], 44).is_err());
        assert!(action_record(b"experimental=1 count_only=1", 44).is_err());
    }
    #[test]
    fn runtime_stream_skips_peer_rejections_but_rejects_corrupt_abi() {
        let frame =
            crate::discovery_frame(MacAddr([2, 1, 2, 3, 4, 5]), 44, "KOReader", false).unwrap();
        let mut valid = b"KRX1".to_vec();
        valid.extend_from_slice(&(frame.len() as u16).to_le_bytes());
        valid.extend_from_slice(&44u16.to_le_bytes());
        valid.extend_from_slice(&frame);
        let mut other = valid.clone();
        other[6..8].copy_from_slice(&6u16.to_le_bytes());
        let mut bad_tlv = valid.clone();
        bad_tlv[49..51].copy_from_slice(&u16::MAX.to_le_bytes());
        let mut accepted = 0;
        let mut reasons = Vec::new();
        for record in [&valid, &other, &bad_tlv, &valid] {
            match runtime_action_record(record, 44).unwrap() {
                Ok(bytes) => {
                    assert_eq!(bytes, frame);
                    accepted += 1;
                }
                Err(rejection) => reasons.push(rejection.reason),
            }
        }
        assert_eq!(accepted, 2);
        assert_eq!(reasons, ["other_channel", "invalid_tlvs"]);
        assert!(action_record(&other, 44).is_err());
        assert!(action_record(&bad_tlv, 44).is_err());
        let mut corrupt = valid.clone();
        corrupt[0] = b'X';
        assert!(runtime_action_record(&corrupt, 44).is_err());
        assert!(runtime_action_record(&valid[..valid.len() - 1], 44).is_err());
    }
    #[test]
    fn strips_only_reported_fcs_and_rejects_bad_crc_flag() {
        let frame = vec![8u8; 24];
        let mut packet = vec![0, 0, 9, 0, 2, 0, 0, 0, 0x10];
        packet.extend_from_slice(&frame);
        packet.extend_from_slice(&[1, 2, 3, 4]);
        assert_eq!(radiotap_frame(&packet).unwrap(), frame);
        packet[8] |= 0x40;
        assert!(radiotap_frame(&packet).is_none());
        packet[8] = 0;
        assert_eq!(radiotap_frame(&packet).unwrap().len(), 28);
    }
}

/// Retry one record only when the kernel has explicitly refused admission
/// with EAGAIN/WouldBlock. Such refusals consume no module budget. No short
/// write is ever split into a second record.
pub struct WriteReport {
    pub calls: usize,
    pub rate_limited: usize,
    pub result: io::Result<()>,
}
pub fn write_record_bounded<W: io::Write>(
    writer: &mut W,
    record: &[u8],
    deadline: std::time::Instant,
    cancelled: &std::sync::atomic::AtomicBool,
) -> WriteReport {
    use std::{
        sync::atomic::Ordering,
        time::{Duration, Instant},
    };
    let mut report = WriteReport {
        calls: 0,
        rate_limited: 0,
        result: Ok(()),
    };
    loop {
        if cancelled.load(Ordering::Relaxed) {
            report.result = Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "lab TX cancelled",
            ));
            return report;
        }
        if Instant::now() >= deadline {
            report.result = Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "lab TX deadline expired",
            ));
            return report;
        }
        report.calls += 1;
        match writer.write(record) {
            Ok(size) if size == record.len() => return report,
            Ok(_) => {
                report.result = Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "short KTX1 write; acceptance unknown",
                ));
                return report;
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                report.rate_limited += 1;
                std::thread::sleep(
                    Duration::from_millis(5)
                        .min(deadline.saturating_duration_since(Instant::now())),
                );
            }
            Err(error) => {
                report.result = Err(error);
                return report;
            }
        }
    }
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    use std::{
        sync::atomic::AtomicBool,
        time::{Duration, Instant},
    };
    struct RateLimited {
        calls: usize,
    }
    #[test]
    fn session_bounds_are_checked_before_device_access() {
        assert!(validate_session_limits(1, 1).is_ok());
        assert!(validate_session_limits(30, 2048).is_ok());
        assert!(validate_session_limits(300, 49_152).is_ok());
        assert!(validate_session_limits(315, 65_536).is_ok());
        for (seconds, budget) in [
            (0, 1),
            (316, 1),
            (1, 0),
            (1, 65_537),
            (u64::MAX, usize::MAX),
        ] {
            assert_eq!(
                validate_session_limits(seconds, budget).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }
    #[test]
    fn helper_lease_covers_long_session_without_becoming_unbounded() {
        assert!(validate_helper_lifetime(315_000, 303).is_ok());
        assert!(validate_helper_lifetime(315_000, 315).is_ok());
        assert!(validate_helper_lifetime(30_000, 28).is_ok());
        for (lease, seconds) in [
            (30_000, 303),
            (315_001, 300),
            (314_999, 315),
            (315_000, 0),
            (u64::MAX, u64::MAX),
        ] {
            assert_eq!(
                validate_helper_lifetime(lease, seconds).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }
    #[test]
    fn continuous_mode_has_an_explicit_short_epoch_and_preserves_finite_bounds() {
        assert!(validate_mode_limits(30, 8192, true, true).is_ok());
        assert!(validate_mode_limits(315, 65536, false, true).is_ok());
        for (seconds, budget, full) in [
            (0, 8192, true),
            (315, 8192, true),
            (30, 8192, false),
            (30, 65537, true),
        ] {
            assert!(validate_mode_limits(seconds, budget, true, full).is_err());
        }
    }
    #[test]
    fn renewable_preflight_requires_live_epoch_and_ignores_cumulative_totals() {
        let status = "allow_renew=1 lease_epoch=99 lease_remaining_ms=29000 epoch_budget=8192 epoch_used=7 attempted=4294967300";
        assert!(validate_renewable_status(status, 8192).is_ok());
        for bad in [
            status.replace("allow_renew=1", "allow_renew=0"),
            status.replace("29000", "0"),
            status.replace("29000", "30001"),
            status.replace("epoch_used=7", "epoch_used=8192"),
            status.replace("lease_epoch=99", "lease_epoch=4294967295"),
            format!("{status} lease_epoch=3"),
            status.replace("epoch_budget=8192", "epoch_budget=10"),
        ] {
            assert!(validate_renewable_status(&bad, 8192).is_err(), "{bad}");
        }
        assert!(validate_renewable_status("allow_renew=1", 8192).is_err());
    }

    #[test]
    fn renewal_record_uses_the_validated_epoch_and_little_endian_fields() {
        let status =
            "allow_renew=1 lease_epoch=258 lease_remaining_ms=29000 epoch_budget=8192 epoch_used=7";
        let epoch = renewable_epoch(status, 8192).unwrap();
        assert_eq!(
            &renewal_record(30_000, 8192, epoch),
            b"KRL1\x30\x75\0\0\0\x20\0\0\x02\x01\0\0"
        );
    }
    impl io::Write for RateLimited {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.calls += 1;
            if self.calls <= 2 {
                Err(io::ErrorKind::WouldBlock.into())
            } else {
                Ok(bytes.len())
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    #[test]
    fn backpressure_retries_whole_record_without_budget_charge() {
        let mut writer = RateLimited { calls: 0 };
        let result = write_record_bounded(
            &mut writer,
            b"one record",
            Instant::now() + Duration::from_secs(1),
            &AtomicBool::new(false),
        );
        assert!(result.result.is_ok());
        assert_eq!(result.calls, 3);
        assert_eq!(result.rate_limited, 2);
        assert_eq!(result.calls - result.rate_limited, 1);
    }
    #[test]
    fn expired_or_cancelled_session_performs_no_write() {
        let mut writer = RateLimited { calls: 0 };
        let expired = write_record_bounded(
            &mut writer,
            b"record",
            Instant::now(),
            &AtomicBool::new(false),
        );
        assert_eq!(expired.result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        let cancelled = write_record_bounded(
            &mut writer,
            b"record",
            Instant::now() + Duration::from_secs(1),
            &AtomicBool::new(true),
        );
        assert_eq!(
            cancelled.result.unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        assert_eq!(writer.calls, 0);
    }
}
