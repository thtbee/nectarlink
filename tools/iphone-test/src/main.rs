// SPDX-License-Identifier: GPL-3.0-or-later
//! `iphone-test.exe`: do an iPhone's notifications reach this PC all day?
//!
//! For someone who isn't a developer. It lists every notification of an iPhone
//! that is paired in Windows, shows the buttons the iPhone offers, and counts
//! how often the connection went. It never uses the internet or the network,
//! and keeps nothing until **Save results**, which writes two files: `counts`
//! (times, app names, yes or no) and `raw` (everything, for a test later).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg_attr(not(windows), allow(dead_code))]
mod log;
#[cfg_attr(not(windows), allow(dead_code))]
mod trial;
#[cfg(windows)]
#[allow(unsafe_code)]
mod window;

#[cfg(windows)]
fn main() {
    window::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("iphone-test is a Windows program.");
}
