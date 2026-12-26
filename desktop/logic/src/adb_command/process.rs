// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Runs one program with everything it starts in a group of its own, so stopping it, or
//! the app ending, leaves none of it behind.

use std::{
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use group::Group;

/// How long the rest of the output is waited for once the program has ended. Nothing of
/// its group is left then; another program the system started at the same moment can
/// have got hold of the pipe.
const OUTPUT_LIMIT: Duration = Duration::from_secs(2);

/// What adb would take from the environment and that isn't the user's to set for one
/// command: another device or server, and its own debug output.
const NOT_FROM_THE_ENVIRONMENT: &[&str] = &[
    "ADB_SERVER_SOCKET",
    "ADB_TRACE",
    "ANDROID_ADB_SERVER_ADDRESS",
    "ANDROID_ADB_SERVER_PORT",
    "ANDROID_SERIAL",
];

/// Stops a command that's running, or about to, from any thread.
#[derive(Debug, Default)]
pub struct Control {
    stopped: AtomicBool,
    group: Mutex<Option<Group>>,
}

impl Control {
    /// Ends the command and all it started. One that hasn't started won't.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(group) = &*self.group() {
            group.end();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn group(&self) -> MutexGuard<'_, Option<Group>> {
        self.group.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// How a command ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// By itself, with this exit code; `None` when a signal ended it.
    Exit(Option<i32>),
    /// By [`Control::stop`].
    Stopped,
}

/// Runs `program` with `args` in the folder `dir`, with nothing to read, and hands what it
/// prints, both streams in the order they came, to `on_output`. Blocks until it has ended:
/// on Linux it also ends with the thread this is called on.
pub fn run(
    program: &Path,
    args: &[String],
    dir: &Path,
    control: &Control,
    mut on_output: impl FnMut(&[u8]) + Send + 'static,
) -> io::Result<Ended> {
    let (mut reader, writer) = io::pipe()?;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        // An incremental install leaves a program of adb's running, to give the phone the
        // rest of the app as it's asked for.
        .env("ADB_INSTALL_DEFAULT_INCREMENTAL", "0");
    for name in NOT_FROM_THE_ENVIRONMENT {
        command.env_remove(name);
    }
    group::prepare(&mut command);

    let mut child = {
        // Under the lock, so a stop comes either before it starts or finds the group.
        let mut group = control.group();
        if control.is_stopped() {
            return Ok(Ended::Stopped);
        }
        let mut child = command.spawn()?;
        match Group::of(&mut child) {
            Ok(made) => *group = Some(made),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }
        child
    };
    // It holds the pipe's other end too, and the output would never end.
    drop(command);

    let (done, finished) = mpsc::channel::<()>();
    let reading = std::thread::Builder::new().name("adb-output".into()).spawn(move || {
        let _done = done;
        let mut buffer = vec![0u8; 32 * 1024];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => on_output(&buffer[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });

    let waited = if reading.is_ok() { group::wait(&mut child) } else { Ok(()) };
    {
        // Whatever it left running ends too, before its number can be another program's.
        let mut group = control.group();
        if let Some(group) = group.take() {
            group.end();
        }
    }
    let status = child.wait();
    // Disconnected once the reader is through; it never sends anything.
    let _ = finished.recv_timeout(OUTPUT_LIMIT);
    reading?;
    waited?;
    let status = status?;
    Ok(if control.is_stopped() { Ended::Stopped } else { Ended::Exit(status.code()) })
}

/// A job object: what's in it, and all that starts, ends with it. Windows closes it when
/// the app ends, however that happens.
#[cfg(windows)]
#[allow(unsafe_code)]
mod group {
    use std::{
        io,
        os::windows::{
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        process::{Child, Command},
        time::Duration,
    };

    use windows::{
        Win32::{
            Foundation::HANDLE,
            System::JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject, TerminateJobObject,
            },
        },
        core::PCWSTR,
    };

    #[derive(Debug)]
    pub struct Group(OwnedHandle);

    pub fn prepare(command: &mut Command) {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    impl Group {
        pub fn of(child: &mut Child) -> io::Result<Self> {
            // SAFETY: no attributes and no name; the handle it returns is ours alone.
            let job = unsafe {
                let job = CreateJobObjectW(None, PCWSTR::null())?;
                OwnedHandle::from_raw_handle(job.0)
            };
            let group = Group(job);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `limits` is what this class takes, with its size, and outlives the call.
            unsafe {
                SetInformationJobObject(
                    group.handle(),
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )?;
            }
            // SAFETY: both handles are open: the job's is `group`'s, the process's `child`'s.
            let added = unsafe { AssignProcessToJobObject(group.handle(), HANDLE(child.as_raw_handle())) };
            if let Err(e) = added {
                // One that has ended already can't be added, and needn't be.
                for _ in 0..20 {
                    if child.try_wait()?.is_some() {
                        return Ok(group);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                return Err(e.into());
            }
            Ok(group)
        }

        pub fn end(&self) {
            // SAFETY: the job's handle is open for as long as `self` is.
            let _ = unsafe { TerminateJobObject(self.handle(), 1) };
        }

        fn handle(&self) -> HANDLE {
            HANDLE(self.0.as_raw_handle())
        }
    }

    pub fn wait(child: &mut Child) -> io::Result<()> {
        child.wait().map(|_| ())
    }
}

/// A process group, led by the program.
#[cfg(unix)]
#[allow(unsafe_code)]
mod group {
    use std::{
        io,
        os::unix::process::CommandExt,
        process::{Child, Command},
    };

    #[derive(Debug)]
    pub struct Group(libc::pid_t);

    pub fn prepare(command: &mut Command) {
        command.process_group(0);
        // SAFETY: `prctl(PR_SET_PDEATHSIG, SIGKILL)` is async-signal-safe.
        #[cfg(target_os = "linux")]
        unsafe {
            command.pre_exec(|| {
                let _ = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
    }

    impl Group {
        pub fn of(child: &mut Child) -> io::Result<Self> {
            libc::pid_t::try_from(child.id()).map(Group).map_err(io::Error::other)
        }

        pub fn end(&self) {
            // SAFETY: only sends a signal. The group is still this one's: its leader isn't
            // reaped before the group is taken from `Control` (see `wait`).
            unsafe {
                libc::kill(-self.0, libc::SIGKILL);
            }
        }
    }

    /// Waits until `child` has ended, and leaves it to be reaped: until then no other
    /// process can get its number.
    pub fn wait(child: &mut Child) -> io::Result<()> {
        loop {
            // SAFETY: all zeros is a `siginfo_t`, which `waitid` fills in.
            let result = unsafe {
                let mut info: libc::siginfo_t = std::mem::zeroed();
                libc::waitid(
                    libc::P_PID,
                    child.id() as libc::id_t,
                    &raw mut info,
                    libc::WEXITED | libc::WNOWAIT,
                )
            };
            if result == 0 {
                return Ok(());
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}
