//! Temporary, nonpersistent TUN ownership. Closing the final descriptor removes
//! the interface; no boot state, route, firewall, or radio setting is installed.
use std::{
    fs::{File, OpenOptions},
    io,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    process::{Command, Stdio},
};

const NAME: &str = "paperdrop0";
const MARKER: &str = "paperdrop:session-tun-v1";
const IFF_TUN: i16 = 0x0001;
const IFF_NO_PI: i16 = 0x1000;
const IFF_TUN_EXCL: i16 = 0x8000_u16 as i16;
const TUNSETIFF: libc::c_ulong = 0x400454ca;

fn valid_name(name: &str) -> bool {
    name.len() >= 6
        && name.len() <= 15
        && name.starts_with("paperdrop")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

pub struct Tun {
    control: Option<File>,
}
impl Tun {
    pub fn create() -> io::Result<Self> {
        if !valid_name(NAME) || std::path::Path::new("/sys/class/net").join(NAME).exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "paperdrop0 already exists",
            ));
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open("/dev/net/tun")?;
        // SAFETY: ifreq is initialized, the name is bounded/NUL terminated, and
        // TUNSETIFF reads and writes exactly the kernel-defined request structure.
        let mut request: libc::ifreq = unsafe { std::mem::zeroed() };
        for (out, byte) in request.ifr_name.iter_mut().zip(NAME.bytes()) {
            *out = byte as libc::c_char;
        }
        request.ifr_ifru.ifru_flags = IFF_TUN | IFF_NO_PI | IFF_TUN_EXCL;
        // SAFETY: request remains valid and writable for this synchronous ioctl.
        if unsafe { libc::ioctl(file.as_raw_fd(), TUNSETIFF as _, &mut request) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let returned = request
            .ifr_name
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect::<Vec<_>>();
        if returned != NAME.as_bytes() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "TUN returned another name",
            ));
        }
        let index = std::fs::read_to_string("/sys/class/net/paperdrop0/ifindex")?;
        std::fs::write("/sys/class/net/paperdrop0/ifalias", format!("{MARKER}\n"))?;
        if std::fs::read_to_string("/sys/class/net/paperdrop0/ifindex")? != index
            || std::fs::read_to_string("/sys/class/net/paperdrop0/ifalias")?.trim_end() != MARKER
        {
            return Err(io::Error::other(
                "TUN identity changed while marking ownership",
            ));
        }
        // These interface-local writes precede link-up, preventing a random
        // EUI-64 address and duplicate-address discovery on the AWDL link.
        std::fs::write("/proc/sys/net/ipv6/conf/paperdrop0/accept_dad", "0\n")?;
        std::fs::write("/proc/sys/net/ipv6/conf/paperdrop0/addr_gen_mode", "1\n")?;
        run(
            "ip",
            &["link", "set", NAME, "mtu", "1484", "multicast", "on", "up"],
        )?;
        Ok(Self {
            control: Some(file),
        })
    }
    pub fn configure_address(&self, address: std::net::Ipv6Addr) -> io::Result<()> {
        run(
            "ip",
            &["-6", "addr", "add", &format!("{address}/64"), "dev", NAME],
        )
    }
    pub fn duplicate(&self) -> io::Result<File> {
        self.control
            .as_ref()
            .ok_or_else(|| io::Error::other("TUN controller is closed"))?
            .try_clone()
    }
    pub fn close(mut self) -> io::Result<()> {
        self.control.take();
        for _ in 0..40 {
            if !std::path::Path::new("/sys/class/net/paperdrop0").exists() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        Err(io::Error::other(
            "paperdrop0 still has another attached owner",
        ))
    }
}

fn run(program: &str, arguments: &[&str]) -> io::Result<()> {
    let status = Command::new("timeout")
        .arg("8")
        .arg(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{program} exited with {status}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_only_temporary_paperdrop_names() {
        for name in ["paperdrop", "paperdrop0", "paperdrop-t_1"] {
            assert!(valid_name(name));
        }
        for name in [
            "",
            "wlan0",
            "kodrop0",
            "paperdrop/0",
            "paperdrop 0",
            "paperdrop123456789",
        ] {
            assert!(!valid_name(name));
        }
        assert_eq!(TUNSETIFF, 0x40000000 + 4 * 0x10000 + 84 * 256 + 202);
    }
}
