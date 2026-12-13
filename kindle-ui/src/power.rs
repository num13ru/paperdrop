//! One-shot observation of Kindle powerd transitions.
//!
//! This listener never requests a power transition and does not replace the
//! existing NativeSession sleep-inhibition lease.

use anyhow::{Context, Result, ensure};
use std::io::Read;
use std::os::fd::{AsFd, BorrowedFd};
use std::process::{Child, ChildStdout, Command, Stdio};

const EVENTS: &str =
    "goingToScreenSaver,readyToSuspend,wakeupFromSuspend,exitingScreenSaver,outOfScreenSaver";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PowerEvent {
    EnteringSleep,
    LeavingSleep,
}

pub struct PowerMonitor {
    child: Child,
    output: ChildStdout,
}

impl PowerMonitor {
    pub fn start() -> Result<Self> {
        let mut child = Command::new("lipc-wait-event")
            .args(["-s", "0", "com.lab126.powerd", EVENTS])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .context("start Kindle power listener (lipc-wait-event)")?;
        let output = child.stdout.take().expect("piped Kindle power output");
        Ok(Self { child, output })
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.output.as_fd()
    }

    /// Read only after poll reports data or a closed pipe.
    pub fn read_event(&mut self) -> Result<PowerEvent> {
        let mut buffer = [0; 256];
        let count = self
            .output
            .read(&mut buffer)
            .context("read Kindle power event")?;
        let record = String::from_utf8_lossy(&buffer[..count]);
        let name = record.split_whitespace().next().unwrap_or_default();
        match name {
            "goingToScreenSaver" | "readyToSuspend" => Ok(PowerEvent::EnteringSleep),
            "wakeupFromSuspend" | "exitingScreenSaver" | "outOfScreenSaver" => {
                Ok(PowerEvent::LeavingSleep)
            }
            _ => {
                ensure!(
                    !record.is_empty(),
                    "Kindle power listener ended without an event"
                );
                anyhow::bail!("unexpected Kindle power event: {:?}", record.trim())
            }
        }
    }
}

impl Drop for PowerMonitor {
    fn drop(&mut self) {
        // The ordinary EXIT path stops the still-waiting one-shot listener.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
