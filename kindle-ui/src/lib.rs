//! Small native Kindle display, touch, and event-wait primitives.
//!
//! This crate deliberately contains no application state, network protocol, or
//! remote-framebuffer transport. Unsafe code is limited to the OS ABI boundary.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod display;
pub mod input;
#[cfg(target_os = "linux")]
pub mod power;
#[cfg(target_os = "linux")]
pub mod wait;
#[cfg(any(target_os = "linux", test))]
pub mod window;
