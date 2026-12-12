//! Protocol tooling and an opt-in bounded bridge for explicit radio experiments.
//! The default feature opens no sockets or devices and never transmits.

pub mod bounded_air;
use owly_awdl::{Action, Channel, Config, Input, MacAddr, Node, Presence, RadioConstraints, Time};
use std::io;

pub const DRIVER_RECORD_MAGIC: &[u8; 4] = b"KTX1";
pub const MAX_FRAME: usize = 2304;
/// Explicit experimental ceiling; actual module budget may be smaller.
pub const MAX_TX_RECORDS: usize = 65_536;
/// Internal transport lease includes setup margin beyond the public300-second window.
pub const MAX_SESSION_SECONDS: u64 = 315;

/// The experimental kernel helper consumes one such record per write.
/// Building a record never sends it. A successful helper write would only
/// prove queue acceptance; an independent receiver must verify transmission.
pub fn tx_record(frame: &[u8]) -> io::Result<Vec<u8>> {
    if !(24..=MAX_FRAME).contains(&frame.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid raw frame size",
        ));
    }
    let mut out = Vec::with_capacity(8 + frame.len());
    out.extend_from_slice(DRIVER_RECORD_MAGIC);
    out.extend_from_slice(&(frame.len() as u16).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(frame);
    Ok(out)
}

/// Obtain an actual Owly discovery frame, including its protocol TLVs.
/// `mif` selects a Master Indication Frame; otherwise choose a PSF.
pub fn discovery_frame(mac: MacAddr, channel: u8, name: &str, mif: bool) -> io::Result<Vec<u8>> {
    if ![6, 44, 149].contains(&channel) || name.is_empty() || name.len() > 63 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid channel or host name",
        ));
    }
    let mut cfg = Config::new(
        mac,
        name,
        RadioConstraints {
            channel: Channel(channel),
            presence: Presence::Fixed,
        },
    );
    cfg.amsdu = false;
    cfg.accept_addba = false;
    cfg.neighbour_echo = false;
    let mut node = Node::new(cfg, Time(1));
    let mut timer = Time(1);
    for _ in 0..256 {
        for action in node.handle(Input::Timer(timer)) {
            match action {
                Action::Transmit { frame, .. } if frame.is_action() => {
                    if frame.bytes.get(30).copied() == Some(if mif { 3 } else { 0 }) {
                        return Ok(frame.bytes);
                    }
                }
                Action::ArmTimer(next) => timer = next,
                _ => {}
            }
        }
    }
    Err(io::Error::other(
        "Owly did not produce the requested discovery frame",
    ))
}

/// An AWDL data frame carrying a harmless IPv6 UDP marker, for one-frame
/// radio validation. It has a 24-byte non-QoS header, as Owly normally emits.
/// Destination should be the known test peer, not an unrelated device.
pub fn data_frame(mac: MacAddr, destination: MacAddr) -> Vec<u8> {
    let source_ip = mac.link_local().octets();
    let destination_ip = destination.link_local().octets();
    let marker = b"kodrop-radio-probe-v1";
    let udp_len = 8 + marker.len();
    let mut udp = Vec::new();
    udp.extend_from_slice(&49152u16.to_be_bytes());
    udp.extend_from_slice(&49153u16.to_be_bytes());
    udp.extend_from_slice(&(udp_len as u16).to_be_bytes());
    udp.extend_from_slice(&[0, 0]);
    udp.extend_from_slice(marker);
    let mut pseudo = Vec::new();
    pseudo.extend_from_slice(&source_ip);
    pseudo.extend_from_slice(&destination_ip);
    pseudo.extend_from_slice(&(udp_len as u32).to_be_bytes());
    pseudo.extend_from_slice(&[0, 0, 0, 17]);
    pseudo.extend_from_slice(&udp);
    let mut sum: u32 = pseudo
        .chunks(2)
        .map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]) as u32)
        .sum();
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    let checksum = !(sum as u16);
    let checksum = if checksum == 0 { 0xffff } else { checksum };
    udp[6..8].copy_from_slice(&checksum.to_be_bytes());
    let mut packet = vec![0x60, 0, 0, 0];
    packet.extend_from_slice(&(udp_len as u16).to_be_bytes());
    packet.extend_from_slice(&[17, 64]);
    packet.extend_from_slice(&source_ip);
    packet.extend_from_slice(&destination_ip);
    packet.extend_from_slice(&udp);
    owly_awdl::frame::data_frame(mac, destination, 0, 0, &packet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use owly_awdl::frame::{self, Received};
    const LOCAL: MacAddr = MacAddr([0x02, 1, 2, 3, 4, 5]);
    const PEER: MacAddr = MacAddr([0x02, 6, 7, 8, 9, 10]);

    #[test]
    fn real_discovery_frames_parse_with_owly() {
        for mif in [false, true] {
            let bytes = discovery_frame(LOCAL, 44, "KOReader", mif).unwrap();
            match frame::parse(&bytes).unwrap() {
                Received::Action {
                    header,
                    subtype,
                    tlvs,
                    ..
                } => {
                    assert_eq!(header.src, LOCAL);
                    assert_eq!(subtype, if mif { 3 } else { 0 });
                    assert!(!tlvs.is_empty());
                }
                _ => panic!("expected AWDL action"),
            }
        }
    }

    #[test]
    fn normal_data_is_not_qos_and_matches_real_awdl_snap() {
        let bytes = data_frame(LOCAL, PEER);
        assert_eq!(&bytes[..2], &[8, 0]);
        assert_eq!(&bytes[24..32], &[0xaa, 0xaa, 3, 0, 0x17, 0xf2, 8, 0]);
        assert!(matches!(
            frame::parse(&bytes).unwrap(),
            Received::Data { amsdu: false, .. }
        ));
        let record = tx_record(&bytes).unwrap();
        assert_eq!(&record[..4], b"KTX1");
        assert_eq!(
            u16::from_le_bytes([record[4], record[5]]) as usize,
            bytes.len()
        );
        assert_eq!(&record[6..8], &[0, 0]);
        assert_eq!(&record[8..], bytes);
    }

    #[test]
    fn reject_invalid_sizes_and_parameters() {
        assert!(tx_record(&[]).is_err());
        assert!(tx_record(&vec![0; MAX_FRAME + 1]).is_err());
        assert!(discovery_frame(LOCAL, 36, "KOReader", false).is_err());
    }
}

#[cfg(target_os = "linux")]
pub mod channel;
#[cfg(target_os = "linux")]
pub mod linux_lab;
#[cfg(target_os = "linux")]
pub mod session;
#[cfg(target_os = "linux")]
pub mod tun;

pub mod lab_wire;
