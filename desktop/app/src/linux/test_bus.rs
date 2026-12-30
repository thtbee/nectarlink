// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A private D-Bus for tests, from `dbus-daemon`. Nothing on it is the
//! user's: a test adds the services it needs.

use std::{
    io::BufRead,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

/// A private bus, stopped when dropped.
pub struct TestBus {
    daemon: Child,
    pub address: String,
    dir: Option<PathBuf>,
}

impl TestBus {
    /// `None`, with a word on stderr, where `dbus-daemon` isn't installed.
    pub fn start() -> Option<Self> {
        Self::run(&["--session"], None)
    }

    /// A bus that can start `name` on demand, with a program that never takes
    /// the name: every call to it waits until the bus gives up after 5 seconds.
    pub fn with_dead_service(name: &str) -> Option<Self> {
        Self::with_service(name, "/bin/sleep 20")
    }

    /// A bus that starts `name` on demand by running `exec`.
    pub fn with_service(name: &str, exec: &str) -> Option<Self> {
        let dir = std::env::temp_dir().join(format!("nl-test-bus-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(
            dir.join(format!("{name}.service")),
            format!("[D-BUS Service]\nName={name}\nExec={exec}\n"),
        )
        .ok()?;
        let config = dir.join("bus.conf");
        std::fs::write(
            &config,
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <servicedir>{}</servicedir>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
  <limit name="service_start_timeout">5000</limit>
</busconfig>
"#,
                dir.display()
            ),
        )
        .ok()?;
        let config = format!("--config-file={}", config.display());
        Self::run(&[&config], Some(dir))
    }

    fn run(args: &[&str], dir: Option<PathBuf>) -> Option<Self> {
        let Ok(mut daemon) = Command::new("dbus-daemon")
            .args(args)
            .args(["--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
        else {
            eprintln!("skipped: dbus-daemon isn't installed");
            return None;
        };
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take()?).read_line(&mut address).ok()?;
        Some(Self { daemon, address: address.trim().to_owned(), dir })
    }

    pub fn connect(&self) -> zbus::connection::Builder<'static> {
        zbus::connection::Builder::address(self.address.as_str())
    }

    /// A connection to this bus, with what `set` adds: a name, what it serves.
    pub fn open(
        &self,
        set: impl FnOnce(zbus::connection::Builder<'static>) -> zbus::connection::Builder<'static>,
    ) -> super::dbus::Connection {
        super::dbus::Connection::open(set(self.connect())).unwrap()
    }
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
        if let Some(dir) = &self.dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
