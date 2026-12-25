// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Prints events until Ctrl+C; with `fetch_photos`, also asks for each new photo.
pub(crate) async fn watch(node: &Node, fetch_photos: bool) -> Result<()> {
    println!("Online as {}. Press Ctrl+C to stop.", node.device_id());
    for d in node.paired_devices()? {
        print_device(&d);
    }
    let mut events = node.events();
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => return Ok(()),
            event = events.recv() => match event {
                Ok(event) => {
                    print_event(node, &event);
                    if let (true, NodeEvent::PhotoAdded { device, photo }) = (fetch_photos, &event) {
                        let (node, device, id) = (node.clone(), *device, photo.id.clone());
                        tokio::spawn(async move {
                            if let Err(e) = node.fetch_photo(device, id).await {
                                println!("Couldn't fetch it: {e}");
                            }
                        });
                    }
                }
                Err(RecvError::Lagged(n)) => println!("(missed {n} events)"),
                Err(RecvError::Closed) => return Ok(()),
            }
        }
    }
}

pub(crate) enum TaskTransport {
    #[cfg(any(windows, target_os = "linux"))]
    DesktopDir(PathBuf),
    Standalone {
        node: Node,
        targets: Vec<DeviceId>,
    },
}

impl TaskTransport {
    async fn send(&self, device_query: Option<&str>, task: &TaskNotify) -> Result<()> {
        // Only the desktop app's queue (Windows / Linux) picks the phone by name here.
        #[cfg(not(any(windows, target_os = "linux")))]
        let _ = device_query;
        match self {
            #[cfg(windows)]
            TaskTransport::DesktopDir(dir) => win_watch::queue_desktop_task_notify(dir, device_query, task),
            #[cfg(target_os = "linux")]
            TaskTransport::DesktopDir(dir) => linux_watch::queue_desktop_task_notify(dir, device_query, task),
            TaskTransport::Standalone { node, targets } => {
                let mut sent_any = false;
                let mut last_err = None;
                for &id in targets {
                    match node.task_notify(Some(id), task.clone()).await {
                        Ok(()) => sent_any = true,
                        Err(e) => last_err = Some(e),
                    }
                }
                if !sent_any && let Some(e) = last_err {
                    bail!("couldn't notify phone: {e}");
                }
                Ok(())
            }
        }
    }

    async fn shutdown(self) {
        match self {
            TaskTransport::Standalone { node, .. } => node.shutdown().await,
            #[cfg(any(windows, target_os = "linux"))]
            TaskTransport::DesktopDir(_) => {}
        }
    }
}

async fn connect_task_transport(cli: &Cli, device_query: Option<&str>) -> Result<TaskTransport> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let desktop_dir = match &cli.data_dir {
            Some(dir) => Some(dir.clone()),
            None => dirs::data_local_dir().map(|d| d.join("Nectarlink")),
        };
        #[cfg(windows)]
        if let Some(dir) = desktop_dir
            && win_watch::is_desktop_running(&dir)
        {
            return Ok(TaskTransport::DesktopDir(dir));
        }
        #[cfg(target_os = "linux")]
        if let Some(dir) = desktop_dir
            && linux_watch::is_desktop_running(&dir)
        {
            return Ok(TaskTransport::DesktopDir(dir));
        }
    }
    let node = Box::pin(start_node(cli)).await?;
    let targets = match device_query {
        Some(q) => {
            let id = resolve(&node, q)?;
            wait_until_online(&node, id).await?;
            vec![id]
        }
        None => {
            let paired = node.paired_devices()?;
            let mut phones: Vec<DeviceId> =
                paired.iter().filter(|d| d.info.kind == DeviceKind::Phone).map(|d| d.id).collect();
            if phones.is_empty() {
                phones = paired.iter().map(|d| d.id).collect();
            }
            if phones.is_empty() {
                node.shutdown().await;
                bail!("no paired phone; run `nectarlink pair` first");
            }
            let mut events = node.events();
            let any_online = |node: &Node, ids: &[DeviceId]| {
                node.paired_devices()
                    .map(|ds| {
                        ds.iter().any(|d| ids.contains(&d.id) && matches!(d.link, LinkState::Online { .. }))
                    })
                    .unwrap_or(false)
            };
            let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
            while !any_online(&node, &phones) {
                if tokio::time::timeout_at(deadline, events.recv()).await.is_err() {
                    node.shutdown().await;
                    bail!("the paired phone didn't come online within 20 seconds");
                }
            }
            phones
        }
    };
    Ok(TaskTransport::Standalone { node, targets })
}

pub(crate) async fn run_notify_when(
    cli: &Cli,
    title_override: Option<&str>,
    device: Option<&str>,
    target: &[String],
) -> Result<i32> {
    if cli.as_phone {
        bail!("notify-when runs on the PC: omit --as-phone");
    }
    if target.is_empty() {
        bail!("specify a process ID or `-- <command> [args...]`");
    }

    let is_pid = target.len() == 1 && target[0].parse::<u32>().is_ok();
    if is_pid {
        #[cfg(windows)]
        {
            let pid: u32 = target[0].parse()?;
            let watched = win_watch::open_process(pid)?;
            let title = title_override
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| watched.title.clone());
            let started = watched.started_ms;
            let initial_elapsed = now_unix_ms().saturating_sub(started) as u64;
            let task_id = format!("pid-{pid}-{started}");
            let transport = connect_task_transport(cli, device).await?;
            let running = TaskNotify {
                id: task_id.clone(),
                title: title.clone(),
                active: true,
                elapsed_ms: initial_elapsed,
                exit_code: None,
            };
            transport.send(device, &running).await?;
            let mut wait_handle = tokio::task::spawn_blocking(move || win_watch::wait_process(watched));
            let exit_code = tokio::select! {
                res = &mut wait_handle => res.context("process watch task panicked")??,
                _ = tokio::signal::ctrl_c() => {
                    let dismissed = TaskNotify {
                        id: task_id,
                        title,
                        active: false,
                        elapsed_ms: 0,
                        exit_code: None,
                    };
                    let _ = transport.send(device, &dismissed).await;
                    transport.shutdown().await;
                    return Ok(130);
                }
            };
            let total_elapsed = now_unix_ms().saturating_sub(started) as u64;
            let finished = TaskNotify {
                id: task_id,
                title: title.clone(),
                active: false,
                elapsed_ms: total_elapsed,
                exit_code: Some(exit_code),
            };
            let took = TaskNotify::format_took(total_elapsed);
            let send_res = transport.send(device, &finished).await;
            transport.shutdown().await;
            send_res?;
            println!(
                "{} (exit {exit_code}, {took}).",
                if exit_code == 0 { format!("{title} finished") } else { format!("{title} failed") },
            );
            return Ok(0);
        }
        #[cfg(target_os = "linux")]
        {
            let pid: u32 = target[0].parse()?;
            let watched = linux_watch::open_process(pid)?;
            let title = title_override
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| watched.name.clone());
            let started = watched.started_epoch_ms;
            let initial_elapsed = (now_unix_ms().max(0) as u64).saturating_sub(started);
            let task_id = format!("pid-{pid}-{started}");
            let transport = connect_task_transport(cli, device).await?;
            let running = TaskNotify {
                id: task_id.clone(),
                title: title.clone(),
                active: true,
                elapsed_ms: initial_elapsed,
                exit_code: None,
            };
            transport.send(device, &running).await?;
            let mut wait_handle = tokio::task::spawn_blocking(move || linux_watch::wait_process(watched));
            let elapsed = tokio::select! {
                res = &mut wait_handle => res.context("process watch task panicked")?,
                _ = tokio::signal::ctrl_c() => {
                    let dismissed = TaskNotify {
                        id: task_id,
                        title,
                        active: false,
                        elapsed_ms: 0,
                        exit_code: None,
                    };
                    let _ = transport.send(device, &dismissed).await;
                    transport.shutdown().await;
                    return Ok(130);
                }
            };
            let total_elapsed = elapsed.as_millis() as u64;
            let finished = TaskNotify {
                id: task_id,
                title: title.clone(),
                active: false,
                elapsed_ms: total_elapsed,
                exit_code: Some(0),
            };
            let took = TaskNotify::format_took(total_elapsed);
            let send_res = transport.send(device, &finished).await;
            transport.shutdown().await;
            send_res?;
            // Linux gives another program's exit code only to its parent.
            println!("{title} ended ({took}).");
            return Ok(0);
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            bail!("watching a process by PID is only supported on Windows and Linux");
        }
    }

    let title = title_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| default_command_title(&target[0]));
    run_command(&title, target, device, connect_task_transport(cli, device)).await
}

/// Runs `target` and tells the phone how it goes. The command comes first:
/// without a phone to tell, it still runs to its end, and what this returns is
/// always its own exit code.
pub(crate) async fn run_command(
    title: &str,
    target: &[String],
    device: Option<&str>,
    connect: impl Future<Output = Result<TaskTransport>>,
) -> Result<i32> {
    let started = now_unix_ms();
    let started_instant = std::time::Instant::now();
    let notice = |active: bool, elapsed_ms: u64, exit_code: Option<i32>| TaskNotify {
        id: format!("cmd-{}-{started}", std::process::id()),
        title: title.to_owned(),
        active,
        elapsed_ms,
        exit_code,
    };
    let elapsed = || started_instant.elapsed().as_millis() as u64;
    let mut child = tokio::process::Command::new(&target[0])
        .args(&target[1..])
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .spawn()
        .with_context(|| format!("can't start {:?}", target[0]))?;

    let transport = match connect.await {
        Ok(transport) => {
            let _ = transport.send(device, &notice(true, elapsed(), None)).await;
            Some(transport)
        }
        Err(e) => {
            eprintln!("nectarlink: the phone won't hear about this: {e:#}");
            None
        }
    };

    let status = tokio::select! {
        res = child.wait() => res.context("failed while waiting for command")?,
        _ = tokio::signal::ctrl_c() => {
            let _ = child.kill().await;
            if let Some(transport) = transport {
                let _ = transport.send(device, &notice(false, 0, None)).await;
                transport.shutdown().await;
            }
            return Ok(130);
        }
    };
    let exit_code = status.code().unwrap_or(1);
    if let Some(transport) = transport {
        if let Err(e) = transport.send(device, &notice(false, elapsed(), Some(exit_code))).await {
            eprintln!("nectarlink: couldn't tell the phone it finished: {e:#}");
        }
        transport.shutdown().await;
    }
    Ok(exit_code)
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) mod win_watch {
    use std::{
        fs,
        hash::{DefaultHasher, Hash, Hasher},
        io::Write,
        path::Path,
        sync::atomic::{AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    use anyhow::{Context, Result, bail};
    use nectarlink_core::TaskNotify;
    use serde::Serialize;
    use windows::{
        Win32::{
            Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_OBJECT_0},
            System::Threading::{
                EVENT_MODIFY_STATE, GetExitCodeProcess, GetProcessTimes, INFINITE, OpenEventW, OpenProcess,
                PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                QueryFullProcessImageNameW, SetEvent, WaitForSingleObject,
            },
        },
        core::{HSTRING, PWSTR},
    };

    static REQUEST_SEQ: AtomicU64 = AtomicU64::new(0);
    const WINDOWS_TO_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

    #[derive(Serialize)]
    #[serde(tag = "kind", rename_all = "camelCase")]
    enum DesktopRequest<'a> {
        TaskNotify {
            #[serde(skip_serializing_if = "Option::is_none")]
            device: Option<&'a str>,
            task: &'a TaskNotify,
        },
    }

    pub fn desktop_activate_event_name(data_dir: &Path) -> HSTRING {
        let mut hasher = DefaultHasher::new();
        data_dir.to_string_lossy().to_lowercase().hash(&mut hasher);
        let tag = format!("{:016x}", hasher.finish());
        HSTRING::from(format!(r"Local\Nectarlink.Desktop.Activate.{tag}"))
    }

    pub fn is_desktop_running(data_dir: &Path) -> bool {
        let event_name = desktop_activate_event_name(data_dir);
        // SAFETY: Opening a named event in the local session and immediately closing the handle.
        unsafe {
            if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name) {
                let _ = CloseHandle(event);
                true
            } else {
                false
            }
        }
    }

    pub fn queue_desktop_task_notify(data_dir: &Path, device: Option<&str>, task: &TaskNotify) -> Result<()> {
        let dir = data_dir.join("requests");
        fs::create_dir_all(&dir).context("can't create desktop requests directory")?;
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let seq = REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!("{nanos:024}-{}-{seq:04}", std::process::id());
        let partial = dir.join(format!("{name}.tmp"));
        let payload = serde_json::to_vec(&DesktopRequest::TaskNotify { device, task })?;
        let mut file = fs::File::create(&partial)?;
        file.write_all(&payload)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&partial, dir.join(format!("{name}.json")))?;

        let event_name = desktop_activate_event_name(data_dir);
        // SAFETY: Signaling the running desktop instance's auto-reset event handle.
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, false, &event_name)
                .context("the desktop app is no longer running")?;
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        }
        Ok(())
    }

    pub struct WatchedProcess {
        handle: HANDLE,
        pub title: String,
        pub started_ms: i64,
    }

    // SAFETY: Win32 process kernel handles can be transferred across threads for WaitForSingleObject.
    unsafe impl Send for WatchedProcess {}

    impl Drop for WatchedProcess {
        fn drop(&mut self) {
            // SAFETY: `self.handle` is owned by `WatchedProcess` and closed once on drop.
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }

    fn filetime_to_unix_ms(ft: FILETIME) -> Option<i64> {
        let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
        let unix_ticks = ticks.checked_sub(WINDOWS_TO_UNIX_EPOCH_TICKS)?;
        Some((unix_ticks / 10_000) as i64)
    }

    pub fn open_process(pid: u32) -> Result<WatchedProcess> {
        // SAFETY: Opening the target process with SYNCHRONIZE | QUERY_LIMITED_INFORMATION.
        let handle = unsafe {
            OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                .with_context(|| format!("can't open process {pid}"))?
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` is a writable UTF-16 buffer of `len` elements.
        let image_ok = unsafe {
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok()
        };
        let title = if image_ok && len > 0 {
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            Path::new(&full)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&full)
                .to_owned()
        } else {
            format!("PID {pid}")
        };

        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: All four FILETIME pointers are valid writable stack locals.
        let times_ok =
            unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok() };
        let started_ms =
            if times_ok { filetime_to_unix_ms(creation) } else { None }.unwrap_or_else(super::now_unix_ms);

        Ok(WatchedProcess { handle, title, started_ms })
    }

    pub fn wait_process(proc: WatchedProcess) -> Result<i32> {
        // SAFETY: Waiting on the valid process handle until it terminates, then querying its exit code.
        unsafe {
            let waited = WaitForSingleObject(proc.handle, INFINITE);
            if waited != WAIT_OBJECT_0 {
                bail!("failed waiting for process to exit ({waited:?})");
            }
            let mut code = 0u32;
            GetExitCodeProcess(proc.handle, &mut code).context("can't read process exit code")?;
            Ok(code as i32)
        }
    }
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub(crate) mod linux_watch {
    use std::{
        fs,
        io::Write,
        os::unix::{
            io::{AsRawFd, FromRawFd, OwnedFd, RawFd},
            net::UnixStream,
        },
        path::Path,
        sync::atomic::{AtomicU64, Ordering},
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    use anyhow::{Context, Result, anyhow};
    use nectarlink_core::TaskNotify;
    use serde::Serialize;

    static REQUEST_SEQ: AtomicU64 = AtomicU64::new(0);

    #[derive(Serialize)]
    #[serde(tag = "kind", rename_all = "camelCase")]
    enum DesktopRequest<'a> {
        TaskNotify {
            #[serde(skip_serializing_if = "Option::is_none")]
            device: Option<&'a str>,
            task: &'a TaskNotify,
        },
    }

    pub fn is_desktop_running(data_dir: &Path) -> bool {
        let lock_path = data_dir.join("instance.lock");
        if let Ok(file) = fs::File::open(&lock_path) {
            // SAFETY: `file.as_raw_fd()` is a valid open file descriptor for the duration of this block.
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            if rc == 0 {
                // SAFETY: Releasing the non-blocking probe lock immediately before closing `file`.
                unsafe {
                    let _ = libc::flock(file.as_raw_fd(), libc::LOCK_UN);
                }
            } else {
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EWOULDBLOCK)
                    || err.raw_os_error() == Some(libc::EAGAIN)
                    || err.kind() == std::io::ErrorKind::WouldBlock
                {
                    return true;
                }
            }
        }
        let sock_path = data_dir.join("instance.sock");
        UnixStream::connect(sock_path).is_ok()
    }

    pub fn queue_desktop_task_notify(data_dir: &Path, device: Option<&str>, task: &TaskNotify) -> Result<()> {
        let dir = data_dir.join("requests");
        fs::create_dir_all(&dir).context("can't create desktop requests directory")?;
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let seq = REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!("{nanos:024}-{}-{seq:04}", std::process::id());
        let partial = dir.join(format!("{name}.tmp"));
        let final_path = dir.join(format!("{name}.json"));
        let payload = serde_json::to_vec(&DesktopRequest::TaskNotify { device, task })?;
        let mut file = fs::File::create(&partial)?;
        file.write_all(&payload)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&partial, &final_path)?;

        let sock_path = data_dir.join("instance.sock");
        if let Ok(mut stream) = UnixStream::connect(&sock_path) {
            let _ = writeln!(stream, "{}", final_path.display());
            let _ = stream.flush();
        }
        Ok(())
    }

    #[derive(Debug)]
    pub struct WatchedProcess {
        pub pid: u32,
        pub name: String,
        pub started_epoch_ms: u64,
        pidfd: Option<OwnedFd>,
    }

    fn parse_proc_stat_comm(stat_content: &str) -> Option<String> {
        let open = stat_content.find('(')?;
        let close = stat_content.rfind(')')?;
        if close <= open + 1 {
            return None;
        }
        let comm = stat_content[open + 1..close].trim();
        (!comm.is_empty()).then(|| comm.to_owned())
    }

    fn parse_started_epoch_ms(stat_content: &str) -> Option<u64> {
        let close = stat_content.rfind(')')?;
        let after_comm = stat_content.get(close + 1..)?;
        // Field 22 in `/proc/<pid>/stat` is `starttime` (19th 0-indexed token after `(comm)`).
        let starttime_ticks: u64 = after_comm.split_whitespace().nth(19)?.parse().ok()?;

        let proc_stat = fs::read_to_string("/proc/stat").ok()?;
        let btime_secs: u64 = proc_stat
            .lines()
            .find_map(|line| line.strip_prefix("btime "))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;

        // SAFETY: `sysconf(_SC_CLK_TCK)` is a thread-safe POSIX query with no pointer arguments.
        let clk_tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        if clk_tck <= 0 {
            return None;
        }
        let offset_ms = (u128::from(starttime_ticks) * 1000) / (clk_tck as u128);
        Some(btime_secs.saturating_mul(1000).saturating_add(offset_ms as u64))
    }

    pub fn open_process(pid: u32) -> Result<WatchedProcess> {
        let stat_path = format!("/proc/{pid}/stat");
        let stat_content = fs::read_to_string(&stat_path)
            .map_err(|_| anyhow!("cannot open PID {pid}: process does not exist"))?;

        let name = fs::read_to_string(format!("/proc/{pid}/comm"))
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .or_else(|| parse_proc_stat_comm(&stat_content))
            .unwrap_or_else(|| format!("PID {pid}"));

        let started_epoch_ms = parse_started_epoch_ms(&stat_content).unwrap_or(0);

        let pidfd = if (pid as libc::pid_t) > 0 {
            // SAFETY: `SYS_pidfd_open` with flags=0 returns a new file descriptor on success or -1 on error.
            let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0 as libc::c_uint) };
            if raw >= 0 {
                // SAFETY: `raw` is a valid, freshly opened file descriptor returned by `pidfd_open`.
                Some(unsafe { OwnedFd::from_raw_fd(raw as RawFd) })
            } else {
                None
            }
        } else {
            None
        };

        Ok(WatchedProcess { pid, name, started_epoch_ms, pidfd })
    }

    fn proc_stat_alive(pid: u32) -> bool {
        let Ok(stat_content) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        let Some(close) = stat_content.rfind(')') else {
            return false;
        };
        let state = stat_content.get(close + 1..).and_then(|s| s.split_whitespace().next()).unwrap_or("");
        !matches!(state, "Z" | "X" | "x")
    }

    pub fn wait_process(proc: WatchedProcess) -> Duration {
        let started_wait = Instant::now();
        if let Some(fd) = proc.pidfd.as_ref() {
            let mut pfd = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            loop {
                // SAFETY: `pfd` is a valid single-element `pollfd` referencing an open `pidfd`.
                let rc = unsafe { libc::poll(&mut pfd, 1, -1) };
                if rc >= 0 {
                    break;
                }
                let err = std::io::Error::last_os_error();
                if err.raw_os_error() != Some(libc::EINTR) {
                    break;
                }
            }
        } else {
            while proc_stat_alive(proc.pid) {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        let waited = started_wait.elapsed();
        if proc.started_epoch_ms == 0 {
            waited
        } else {
            let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
            Duration::from_millis(now_ms.saturating_sub(proc.started_epoch_ms)).max(waited)
        }
    }
}
