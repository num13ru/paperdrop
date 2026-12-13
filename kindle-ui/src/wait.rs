//! Linux readiness waits over touch, a coalescing eventfd, power, and the X11 cover.

use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::sync::Arc;
use std::time::{Duration, Instant};

const EVENTFD_VALUE_SIZE: usize = std::mem::size_of::<u64>();

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Readiness {
    pub readable: bool,
    pub error: bool,
    pub hung_up: bool,
    pub invalid: bool,
}

impl Readiness {
    fn from_revents(revents: libc::c_short) -> Self {
        Self {
            readable: revents & libc::POLLIN != 0,
            error: revents & libc::POLLERR != 0,
            hung_up: revents & libc::POLLHUP != 0,
            invalid: revents & libc::POLLNVAL != 0,
        }
    }

    pub fn any(self) -> bool {
        self.readable || self.error || self.hung_up || self.invalid
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Ready {
    pub input: Readiness,
    pub notified: bool,
    pub deadline_elapsed: bool,
    pub power: Option<Readiness>,
    pub window: Readiness,
}

#[derive(Debug)]
pub struct EventWait {
    input_fd: RawFd,
    notification_fd: Arc<OwnedFd>,
}

#[derive(Clone, Debug)]
pub struct EventNotifier {
    notification_fd: Arc<OwnedFd>,
}

impl EventWait {
    pub fn new(input_fd: RawFd) -> io::Result<(Self, EventNotifier)> {
        let notification_fd = Arc::new(create_eventfd()?);
        validate_fd(input_fd)?;
        Ok((
            Self {
                input_fd,
                notification_fd: Arc::clone(&notification_fd),
            },
            EventNotifier { notification_fd },
        ))
    }

    /// Wait without busy polling. Power readiness is returned before other work.
    pub fn wait(
        &self,
        deadline: Option<Instant>,
        power: Option<BorrowedFd<'_>>,
    ) -> io::Result<Ready> {
        self.wait_with_window(deadline, power, None)
    }

    pub fn wait_with_window(
        &self,
        deadline: Option<Instant>,
        power: Option<BorrowedFd<'_>>,
        window: Option<BorrowedFd<'_>>,
    ) -> io::Result<Ready> {
        self.wait_with_poll(deadline, power, window, system_poll)
    }

    fn wait_with_poll<P>(
        &self,
        deadline: Option<Instant>,
        power: Option<BorrowedFd<'_>>,
        window: Option<BorrowedFd<'_>>,
        mut poll: P,
    ) -> io::Result<Ready>
    where
        P: FnMut(&mut [libc::pollfd; 4], libc::c_int) -> io::Result<libc::c_int>,
    {
        loop {
            let mut descriptors = [
                libc::pollfd {
                    fd: self.input_fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.notification_fd.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: power.map_or(-1, |fd| fd.as_raw_fd()),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: window.map_or(-1, |fd| fd.as_raw_fd()),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            let timeout = poll_timeout(deadline, Instant::now());
            let ready_count = match poll(&mut descriptors, timeout) {
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if ready_count == 0 {
                if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    return Ok(Ready {
                        deadline_elapsed: true,
                        ..Ready::default()
                    });
                }
                continue;
            }
            let power = Readiness::from_revents(descriptors[2].revents);
            if power.any() {
                return Ok(Ready {
                    power: Some(power),
                    ..Ready::default()
                });
            }
            let input = Readiness::from_revents(descriptors[0].revents);
            let notified = self.take_notification(descriptors[1].revents)?;
            let window = Readiness::from_revents(descriptors[3].revents);
            let deadline_elapsed = deadline.is_some_and(|deadline| Instant::now() >= deadline);
            if input.any() || notified || deadline_elapsed || window.any() {
                return Ok(Ready {
                    input,
                    notified,
                    deadline_elapsed,
                    power: None,
                    window,
                });
            }
        }
    }

    fn take_notification(&self, revents: libc::c_short) -> io::Result<bool> {
        if revents & libc::POLLNVAL != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "notification descriptor became invalid",
            ));
        }
        if revents & libc::POLLHUP != 0 {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "notification descriptor hung up",
            ));
        }
        if revents & libc::POLLERR != 0 {
            return Err(io::Error::other(
                "notification descriptor reported an error",
            ));
        }
        let notified = revents & libc::POLLIN != 0;
        if notified {
            consume_notification(self.notification_fd.as_raw_fd())?;
        }
        Ok(notified)
    }
}

impl EventNotifier {
    /// Publish shared state before calling this method. EAGAIN means an earlier
    /// notification is already pending and therefore counts as success.
    pub fn notify(&self) -> io::Result<()> {
        let value = 1_u64;
        loop {
            // SAFETY: eventfd requires one aligned native-endian u64 and the
            // shared OwnedFd remains valid for the entire write.
            let written = unsafe {
                libc::write(
                    self.notification_fd.as_raw_fd(),
                    (&value as *const u64).cast::<libc::c_void>(),
                    EVENTFD_VALUE_SIZE,
                )
            };
            if written == EVENTFD_VALUE_SIZE as libc::ssize_t {
                return Ok(());
            }
            if written == -1 {
                let error = io::Error::last_os_error();
                match error.kind() {
                    io::ErrorKind::Interrupted => continue,
                    io::ErrorKind::WouldBlock => return Ok(()),
                    _ => return Err(error),
                }
            }
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                format!("short eventfd notification write: {written} bytes"),
            ));
        }
    }
}

fn create_eventfd() -> io::Result<OwnedFd> {
    // SAFETY: no pointers are involved; nonblocking close-on-exec flags apply
    // from creation. A successful result is wrapped as owned exactly once.
    let raw_fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
    if raw_fd == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: eventfd returned a new owned descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(raw_fd) })
}

fn validate_fd(fd: RawFd) -> io::Result<()> {
    if fd < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "input descriptor must be nonnegative",
        ));
    }
    loop {
        // SAFETY: F_GETFD reads descriptor flags and has no third argument.
        let result = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        if result >= 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn system_poll(
    descriptors: &mut [libc::pollfd; 4],
    timeout: libc::c_int,
) -> io::Result<libc::c_int> {
    // SAFETY: all pollfd entries remain live and writable for this call.
    let result = unsafe {
        libc::poll(
            descriptors.as_mut_ptr(),
            descriptors.len() as libc::nfds_t,
            timeout,
        )
    };
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

fn poll_timeout(deadline: Option<Instant>, now: Instant) -> libc::c_int {
    let Some(deadline) = deadline else {
        return -1;
    };
    if deadline <= now {
        return 0;
    }
    duration_to_poll_timeout(deadline.duration_since(now))
}

fn duration_to_poll_timeout(remaining: Duration) -> libc::c_int {
    let nanos = remaining.as_nanos();
    let millis = nanos / 1_000_000 + u128::from(!nanos.is_multiple_of(1_000_000));
    millis.min(libc::c_int::MAX as u128) as libc::c_int
}

fn consume_notification(fd: RawFd) -> io::Result<()> {
    let mut value = 0_u64;
    loop {
        // SAFETY: eventfd writes one native-endian u64 into this live buffer.
        let read = unsafe {
            libc::read(
                fd,
                (&mut value as *mut u64).cast::<libc::c_void>(),
                EVENTFD_VALUE_SIZE,
            )
        };
        if read == EVENTFD_VALUE_SIZE as libc::ssize_t {
            return Ok(());
        }
        if read == -1 {
            let error = io::Error::last_os_error();
            return match error.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => Ok(()),
                _ => Err(error),
            };
        }
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "notification descriptor reached EOF",
            ));
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("short eventfd notification read: {read} bytes"),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::AsFd;
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::thread;

    fn pipe_pair() -> (OwnedFd, OwnedFd) {
        let mut fds = [-1; 2];
        // SAFETY: fds supplies two writable descriptor slots.
        let result = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) };
        assert_eq!(result, 0, "pipe2 failed: {}", io::Error::last_os_error());
        // SAFETY: successful pipe2 returned two distinct owned descriptors.
        unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
    }

    fn write_byte(fd: RawFd) {
        let value = [1_u8];
        // SAFETY: the one-byte buffer is live and the test owns fd.
        let written = unsafe { libc::write(fd, value.as_ptr().cast(), value.len()) };
        assert_eq!(
            written,
            1,
            "pipe write failed: {}",
            io::Error::last_os_error()
        );
    }

    #[test]
    fn idle_wait_blocks_until_notified() {
        let (input, _writer) = pipe_pair();
        let (waiter, notifier) = EventWait::new(input.as_raw_fd()).unwrap();
        let (result_tx, result_rx) = mpsc::channel();
        let worker = thread::spawn(move || result_tx.send(waiter.wait(None, None)).unwrap());
        assert!(matches!(
            result_rx.recv_timeout(Duration::from_millis(30)),
            Err(RecvTimeoutError::Timeout)
        ));
        notifier.notify().unwrap();
        let ready = result_rx
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .unwrap();
        assert!(ready.notified);
        assert_eq!(ready.input, Readiness::default());
        worker.join().unwrap();
    }

    #[test]
    fn notifications_coalesce_and_deadline_fires() {
        let (input, _writer) = pipe_pair();
        let (waiter, notifier) = EventWait::new(input.as_raw_fd()).unwrap();
        notifier.notify().unwrap();
        notifier.notify().unwrap();
        assert!(
            waiter
                .wait(Some(Instant::now() + Duration::from_secs(1)), None)
                .unwrap()
                .notified
        );
        let ready = waiter
            .wait(Some(Instant::now() + Duration::from_millis(10)), None)
            .unwrap();
        assert!(!ready.notified);
        assert!(ready.deadline_elapsed);
    }

    #[test]
    fn power_readiness_takes_priority() {
        let (input, input_writer) = pipe_pair();
        let (power, power_writer) = pipe_pair();
        let (waiter, notifier) = EventWait::new(input.as_raw_fd()).unwrap();
        write_byte(input_writer.as_raw_fd());
        write_byte(power_writer.as_raw_fd());
        notifier.notify().unwrap();
        let ready = waiter
            .wait(Some(Instant::now()), Some(power.as_fd()))
            .unwrap();
        assert!(ready.power.unwrap().readable);
        assert!(!ready.notified);
    }

    #[test]
    fn simultaneous_input_error_flags_are_preserved() {
        let (input, _writer) = pipe_pair();
        let (waiter, _notifier) = EventWait::new(input.as_raw_fd()).unwrap();
        let ready = waiter
            .wait_with_poll(None, None, None, |descriptors, _| {
                descriptors[0].revents = libc::POLLIN | libc::POLLERR | libc::POLLHUP;
                Ok(1)
            })
            .unwrap();
        assert!(ready.input.readable);
        assert!(ready.input.error);
        assert!(ready.input.hung_up);
    }

    #[test]
    fn interrupted_poll_retries() {
        let (input, input_writer) = pipe_pair();
        let (waiter, _notifier) = EventWait::new(input.as_raw_fd()).unwrap();
        let mut calls = 0;
        let ready = waiter
            .wait_with_poll(
                Some(Instant::now() + Duration::from_secs(1)),
                None,
                None,
                |fds, timeout| {
                    calls += 1;
                    if calls == 1 {
                        return Err(io::Error::from(io::ErrorKind::Interrupted));
                    }
                    write_byte(input_writer.as_raw_fd());
                    system_poll(fds, timeout)
                },
            )
            .unwrap();
        assert_eq!(calls, 2);
        assert!(ready.input.readable);
    }

    #[test]
    fn x11_readiness_wakes_the_ui() {
        let (input, _input_writer) = pipe_pair();
        let (window, window_writer) = pipe_pair();
        let (waiter, _notifier) = EventWait::new(input.as_raw_fd()).unwrap();
        write_byte(window_writer.as_raw_fd());
        let ready = waiter
            .wait_with_window(None, None, Some(window.as_fd()))
            .unwrap();
        assert!(ready.window.readable);
        assert!(!ready.input.any());
    }

    #[test]
    fn timeouts_round_up_and_invalid_input_is_rejected() {
        assert_eq!(duration_to_poll_timeout(Duration::from_nanos(1)), 1);
        assert_eq!(duration_to_poll_timeout(Duration::from_micros(1_001)), 2);
        assert_eq!(
            duration_to_poll_timeout(Duration::from_secs(u64::MAX)),
            libc::c_int::MAX
        );
        assert_eq!(
            EventWait::new(-1).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
