//! PocketBook BG Store — install, update and remove apps on PocketBook e-readers.
//!
//! On ARM Linux it runs as a PocketBook InkView application; everywhere else it opens a
//! desktop window that simulates the e-reader screen and installs into a simulated
//! /mnt/ext1 folder, so the whole store can be tried on a PC.
//!
//! The formats, signature checks, compatibility rules and the installer live in the
//! `bgstore-core` crate; this crate is the user interface.

mod app;
mod geom;
mod gesture;
mod i18n;
mod jobs;
mod render;

#[cfg(all(target_arch = "arm", target_os = "linux"))]
#[path = "platform/pocketbook.rs"]
mod platform;

#[cfg(not(all(target_arch = "arm", target_os = "linux")))]
#[path = "platform/desktop.rs"]
mod platform;

fn main() {
    platform::run();
}
