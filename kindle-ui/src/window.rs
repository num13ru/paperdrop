//! A backgroundless X11 cover for the PW6 stock display. Pixels use HWTCON.

use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::time::Duration;

const KINDLE_X_SOCKET: &str = "/tmp/.X11-unix/X0";
const CREATE_WINDOW: u8 = 1;
const GET_WINDOW_ATTRIBUTES: u8 = 3;
const MAP_WINDOW: u8 = 8;
const INPUT_OUTPUT: u16 = 1;
const OVERRIDE_REDIRECT: u32 = 1 << 9;
const EVENT_MASK: u32 = 1 << 11;
const EXPOSURE: u32 = 1 << 15;
const STRUCTURE_NOTIFY: u32 = 1 << 17;
const IS_VIEWABLE: u8 = 2;
const EXPOSE: u8 = 12;
const DESTROY_NOTIFY: u8 = 17;
const UNMAP_NOTIFY: u8 = 18;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct WindowEvents {
    pub exposed: bool,
    pub lost: bool,
}

/// Closing the connection destroys its window, including on process exit.
pub struct Window {
    stream: UnixStream,
    id: u32,
    packet: [u8; 32],
    buffered: usize,
}

impl Window {
    pub fn open(width: u16, height: u16) -> io::Result<Self> {
        Self::map(UnixStream::connect(KINDLE_X_SOCKET)?, width, height)
    }

    fn map(mut stream: UnixStream, width: u16, height: u16) -> io::Result<Self> {
        let timeout = Some(Duration::from_secs(2));
        stream.set_read_timeout(timeout)?;
        stream.set_write_timeout(timeout)?;
        // Little-endian X11 v11 setup, using the stock local server's access policy.
        stream.write_all(&[b'l', 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
        let mut header = [0; 8];
        stream.read_exact(&mut header)?;
        if header[0] != 1 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Kindle X11 server refused the local client",
            ));
        }
        let mut setup = vec![0; usize::from(u16_at(&header, 6)) * 4];
        stream.read_exact(&mut setup)?;
        let root = Root::parse(&setup, width, height)?;
        let id = root.id_base | (root.id_mask & root.id_mask.wrapping_neg());

        let mut create = [0; 40];
        create[0] = CREATE_WINDOW;
        create[2..4].copy_from_slice(&10_u16.to_le_bytes());
        create[4..8].copy_from_slice(&id.to_le_bytes());
        create[8..12].copy_from_slice(&root.window.to_le_bytes());
        create[16..18].copy_from_slice(&width.to_le_bytes());
        create[18..20].copy_from_slice(&height.to_le_bytes());
        create[22..24].copy_from_slice(&INPUT_OUTPUT.to_le_bytes());
        // Inherit depth and visual. Leave background and border attributes unset.
        create[28..32].copy_from_slice(&(OVERRIDE_REDIRECT | EVENT_MASK).to_le_bytes());
        create[32..36].copy_from_slice(&1_u32.to_le_bytes());
        create[36..40].copy_from_slice(&(EXPOSURE | STRUCTURE_NOTIFY).to_le_bytes());
        stream.write_all(&create)?;
        stream.write_all(&window_request(MAP_WINDOW, id))?;
        stream.write_all(&window_request(GET_WINDOW_ATTRIBUTES, id))?;

        // The reply confirms the preceding void requests were processed and
        // the window is viewable. Initial MapNotify/Expose can precede it.
        let mut packet = [0; 32];
        for _ in 0..32 {
            stream.read_exact(&mut packet)?;
            match packet[0] {
                0 => return Err(request_error(&packet)),
                1 => {
                    let override_redirect = packet[27] == 1;
                    if u16_at(&packet, 2) != 3
                        || u32_at(&packet, 4) != 3
                        || packet[26] != IS_VIEWABLE
                        || !override_redirect
                    {
                        return Err(io::Error::other("Kindle X11 cover is not viewable"));
                    }
                    stream.read_exact(&mut [0; 12])?;
                    stream.set_nonblocking(true)?;
                    return Ok(Self {
                        stream,
                        id,
                        packet: [0; 32],
                        buffered: 0,
                    });
                }
                _ => {}
            }
        }
        Err(io::Error::other("Kindle X11 map reply was not received"))
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }

    pub fn events(&mut self) -> io::Result<WindowEvents> {
        let mut events = WindowEvents::default();
        loop {
            match self.stream.read(&mut self.packet[self.buffered..]) {
                Ok(0) => {
                    events.lost = true;
                    return Ok(events);
                }
                Ok(size) => self.buffered += size,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(events),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
            if self.buffered < self.packet.len() {
                continue;
            }
            self.buffered = 0;
            match self.packet[0] & 0x7f {
                0 => return Err(request_error(&self.packet)),
                1 | 35 => return Err(io::Error::other("unexpected Kindle X11 packet")),
                EXPOSE if u32_at(&self.packet, 4) == self.id && u16_at(&self.packet, 16) == 0 => {
                    events.exposed = true;
                }
                DESTROY_NOTIFY | UNMAP_NOTIFY if u32_at(&self.packet, 8) == self.id => {
                    events.lost = true;
                    return Ok(events);
                }
                _ => {}
            }
        }
    }
}

struct Root {
    window: u32,
    id_base: u32,
    id_mask: u32,
}

impl Root {
    fn parse(setup: &[u8], width: u16, height: u16) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid Kindle X11 setup");
        if setup.len() < 32 || setup[20] == 0 {
            return Err(invalid());
        }
        let vendor_bytes = usize::from(u16_at(setup, 16)).next_multiple_of(4);
        let root_offset = 32 + vendor_bytes + usize::from(setup[21]) * 8;
        let screen = setup
            .get(root_offset..root_offset + 40)
            .ok_or_else(invalid)?;
        if (u16_at(screen, 20), u16_at(screen, 22)) != (width, height) {
            return Err(io::Error::other(
                "Kindle X11 and framebuffer dimensions differ",
            ));
        }
        let root = Self {
            window: u32_at(screen, 0),
            id_base: u32_at(setup, 4),
            id_mask: u32_at(setup, 8),
        };
        if root.window == 0 || root.id_mask == 0 {
            return Err(invalid());
        }
        Ok(root)
    }
}

fn window_request(opcode: u8, window: u32) -> [u8; 8] {
    let mut request = [opcode, 0, 2, 0, 0, 0, 0, 0];
    request[4..].copy_from_slice(&window.to_le_bytes());
    request
}

fn request_error(packet: &[u8; 32]) -> io::Error {
    io::Error::other(format!(
        "Kindle X11 error {} for request {} (sequence {})",
        packet[1],
        packet[10],
        u16_at(packet, 2),
    ))
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn setup_reply() -> [u8; 84] {
        let mut reply = [0; 84];
        reply[..8].copy_from_slice(&[1, 0, 11, 0, 0, 0, 19, 0]);
        reply[12..16].copy_from_slice(&0x0020_0000_u32.to_le_bytes());
        reply[16..20].copy_from_slice(&0x001f_ffff_u32.to_le_bytes());
        reply[24] = 3; // Vendor name uses four bytes with padding.
        reply[28] = 1; // One screen.
        reply[44..48].copy_from_slice(&1_u32.to_le_bytes());
        reply[64..66].copy_from_slice(&1272_u16.to_le_bytes());
        reply[66..68].copy_from_slice(&1696_u16.to_le_bytes());
        reply
    }

    fn mapped_cover() -> (Window, UnixStream) {
        let (client, mut server) = UnixStream::pair().unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let peer = thread::spawn(move || {
            let mut handshake = [0; 12];
            server.read_exact(&mut handshake).unwrap();
            assert_eq!(handshake, [b'l', 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            server.write_all(&setup_reply()).unwrap();

            let mut requests = [0; 56];
            server.read_exact(&mut requests).unwrap();
            assert_eq!(requests[0], 1);
            assert_eq!(u16_at(&requests, 2), 10);
            assert_eq!(u32_at(&requests, 4), 0x0020_0001);
            assert_eq!(u32_at(&requests, 8), 1);
            assert_eq!((u16_at(&requests, 16), u16_at(&requests, 18)), (1272, 1696));
            assert_eq!(u16_at(&requests, 20), 0);
            assert_eq!(u16_at(&requests, 22), 1);
            assert_eq!(u32_at(&requests, 28), (1 << 9) | (1 << 11));
            assert_eq!(u32_at(&requests, 32), 1);
            assert_eq!(u32_at(&requests, 36), (1 << 15) | (1 << 17));
            assert_eq!(
                &requests[40..],
                &[8, 0, 2, 0, 1, 0, 32, 0, 3, 0, 2, 0, 1, 0, 32, 0]
            );

            let mut reply = [0; 44];
            reply[..8].copy_from_slice(&[1, 0, 3, 0, 3, 0, 0, 0]);
            reply[26..28].copy_from_slice(&[2, 1]);
            let mut mapped = [0; 32];
            mapped[0] = 19;
            server.write_all(&mapped).unwrap();
            server.write_all(&reply).unwrap();
            server
        });
        let window = Window::map(client, 1272, 1696).unwrap();
        (window, peer.join().unwrap())
    }

    #[test]
    fn handles_split_exposure_and_unmap_then_closes_the_socket() {
        let (mut window, mut server) = mapped_cover();
        let mut expose = [0; 32];
        expose[0] = 12;
        expose[4..8].copy_from_slice(&window.id.to_le_bytes());
        server.write_all(&expose[..12]).unwrap();
        assert_eq!(window.events().unwrap(), WindowEvents::default());
        server.write_all(&expose[12..]).unwrap();
        assert!(window.events().unwrap().exposed);

        let mut unmap = [0; 32];
        unmap[0] = 18;
        unmap[8..12].copy_from_slice(&window.id.to_le_bytes());
        server.write_all(&unmap).unwrap();
        assert!(window.events().unwrap().lost);
        drop(window);
        assert_eq!(server.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn rejects_a_denied_connection_and_mismatched_geometry() {
        let (client, mut server) = UnixStream::pair().unwrap();
        server.write_all(&[0; 8]).unwrap();
        assert_eq!(
            Window::map(client, 1272, 1696).err().unwrap().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(Root::parse(&setup_reply()[8..], 1264, 1680).is_err());
        assert!(Root::parse(&setup_reply()[8..40], 1272, 1696).is_err());
    }

    #[test]
    fn detects_server_disconnect() {
        let (mut window, server) = mapped_cover();
        drop(server);
        assert!(window.events().unwrap().lost);
    }
}
