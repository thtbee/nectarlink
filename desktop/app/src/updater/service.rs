// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// Why an update handed to the task doesn't install, while this copy goes on.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) enum NotInstalled {
    /// The task doesn't work here, or can't install it. In English, for the log.
    Failed(String),
    /// Nothing is wrong with it: somebody is at the PC, or at this very update.
    NotNow,
}

impl From<String> for NotInstalled {
    fn from(why: String) -> NotInstalled {
        NotInstalled::Failed(why)
    }
}

/// Starts [`TASK`], and once that installs, quits so the installer can replace
/// this copy; a hidden relauncher opens the new version afterwards. `shown`: open
/// its window again (the user asked for the update) rather than start in the tray.
/// Blocks until the task has said what it does. After an error this copy goes on.
/// Nobody asked for one that isn't `shown`: it waits when somebody is back.
#[cfg(windows)]
pub(super) fn install_with_task(mut shown: bool) -> Result<(), NotInstalled> {
    let _turn = hand_over_turn(shown).ok_or(NotInstalled::NotNow)?;
    if crate::bridge::app::is_quit_requested() {
        return Ok(());
    }
    let windows = crate::platform::admin_folder::windows_dir()
        .ok_or_else(|| "Windows didn't say where it is".to_owned())?;
    let update = available().ok_or_else(|| "no update".to_owned())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Without a note of it, a task that can't install would be asked again
    // after every restart: only a click goes on then.
    let data_dir = &core_host::host().data_dir;
    let earlier = attempt::read(data_dir);
    if let Err(e) = attempt::note_asked(data_dir, &update.version)
        && !shown
    {
        return Err(format!("couldn't note the attempt: {e}").into());
    }
    let log_before = update_log();
    let open_again = |shown| spawn_relauncher(&exe, env!("CARGO_PKG_VERSION"), shown, RELAUNCHER_READY);
    open_again(shown)?;
    if shown {
        crate::bridge::updater::handed_over();
    }
    let mut hold = None;
    let mut cmd = std::process::Command::new(windows.join(r"System32\schtasks.exe"));
    cmd.args(["/Run", "/TN", TASK]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd.creation_flags(CREATE_NO_WINDOW);
    let started = cmd
        .status()
        .map_err(|e| e.to_string())
        .and_then(|status| if status.success() { Ok(()) } else { Err(format!("schtasks /Run: {status}")) })
        .and_then(|()| {
            wait_for_task(&log_before, || {
                // It was in the tray, or the window was closed, and now the user waits for it.
                if !shown && USER_JOINED.load(Ordering::Acquire) {
                    shown = true;
                    hold = None;
                    if let Err(e) = open_again(true) {
                        tracing::warn!(error = e, "the new version opens in the tray");
                    }
                }
                if !shown && hold.is_none() && !quiet_here() {
                    hold = crate::platform::setup_asks::hold_update();
                }
            })
        });
    if let Err(e) = started {
        cancel_relauncher();
        if e.ends_with(WAITS) {
            attempt::put_back(data_dir, earlier);
            return Err(NotInstalled::NotNow);
        }
        return Err(e.into());
    }
    toast::remove(TOAST_GROUP, AVAILABLE_TOAST_KEY);
    tracing::info!(version = update.version, "updating; quitting for the installer");
    quit_for_update();
    Ok(())
}

/// Whose turn it is to hand an update to the task. A click on Update joins an
/// automatic one that's under way, and waits for how that ends; an automatic one
/// leaves it to a click: `None`.
pub(super) fn hand_over_turn(shown: bool) -> Option<MutexGuard<'static, ()>> {
    turn_of(&HANDING_OVER, &USER_JOINED, shown, crate::bridge::updater::handed_over)
}

pub(super) fn turn_of<'a>(
    turn: &'a Mutex<()>,
    joined: &AtomicBool,
    shown: bool,
    under_way: impl FnOnce(),
) -> Option<MutexGuard<'a, ()>> {
    match turn.try_lock() {
        Ok(turn) => Some(turn),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) if shown => {
            under_way();
            joined.store(true, Ordering::Release);
            let turn = turn.lock().unwrap_or_else(|e| e.into_inner());
            joined.store(false, Ordering::Release);
            Some(turn)
        }
        Err(TryLockError::WouldBlock) => None,
    }
}

/// The task's first line, before it needs the network.
const LOOKING: &str = "looking for the update";
/// How its last line ends when an app has it wait (`setup_asks::hold_update`).
pub(super) const WAITS: &str = "waits: somebody uses the PC again";
/// How long the task may take to start and say [`LOOKING`].
#[cfg(windows)]
const TASK_STARTS_WITHIN: Duration = Duration::from_secs(60);
/// And then until it installs: it waits for a network that doesn't answer, and
/// copies the installer, or downloads it.
#[cfg(windows)]
const TASK_INSTALLS_WITHIN: Duration = Duration::from_secs(15 * 60);

/// Waits until [`TASK`] installs. Windows says it started also when its program
/// is missing, and SYSTEM may not reach the feed where this account can: this
/// copy would have closed for nothing. `before`: the log before it was started.
/// `meanwhile` is called twice a second.
#[cfg(windows)]
fn wait_for_task(before: &str, mut meanwhile: impl FnMut()) -> Result<(), String> {
    let since = Instant::now();
    let mut limit = TASK_STARTS_WITHIN;
    while since.elapsed() < limit {
        let log = update_log();
        if let Some(said) = task_said(before, &log) {
            return said;
        }
        if log.len() > before.len() {
            limit = TASK_INSTALLS_WITHIN;
        }
        meanwhile();
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(format!("the task didn't install within {} s", limit.as_secs()))
}

/// Whether the task installs, by what it added to `update.log` ([`run_service`]),
/// or why not. `None` while it hasn't said that.
#[cfg(any(windows, test))]
pub(super) fn task_said(before: &str, log: &str) -> Option<Result<(), String>> {
    let new = log.strip_prefix(before).unwrap_or(log);
    let line = new.lines().map(str::trim).find(|line| !line.is_empty() && !line.ends_with(LOOKING))?;
    let installs = line.contains("] installing ") || line.starts_with("setup ");
    Some(if installs { Ok(()) } else { Err(format!("the task says {line}")) })
}

/// Setup asks this copy, like every other on the PC, to make way for an update
/// (`win::setup_asks`): it saves and quits, and with `reopen` comes back in the
/// tray once setup is done, unless something already waits to open it or the
/// user just quit it.
#[cfg(windows)]
pub fn make_way(reopen: bool) {
    if reopen && !FOR_GOOD.load(Ordering::Acquire) && waiting().is_none() {
        // This copy quits either way, and PowerShell may take its time to start.
        let started = std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| relauncher(&exe, env!("CARGO_PKG_VERSION"), false))
            .and_then(|mut relauncher| relauncher.spawn().map(drop).map_err(|e| e.to_string()));
        if let Err(e) = started {
            tracing::warn!(error = e, "nothing opens this copy again after the update");
        }
    }
    quit_for_update();
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn relaunch_version_allowed(version: &str) -> bool {
    version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
}

#[cfg(not(windows))]
pub(super) fn install_with_task(_shown: bool) -> Result<(), NotInstalled> {
    Err(NotInstalled::Failed(format!("{TASK} requires Windows")))
}

/// [`relauncher`], started. An error unless its script says within `limit` that
/// it runs: where a policy or security software keeps PowerShell from it, quitting
/// would leave the app closed.
#[cfg(windows)]
pub(super) fn spawn_relauncher(
    exe: &Path,
    version: &str,
    shown: bool,
    limit: Duration,
) -> Result<(), String> {
    keep_waiting(says_ready(&mut relauncher(exe, version, shown)?, limit)?);
    Ok(())
}

#[cfg(windows)]
fn waiting() -> MutexGuard<'static, Option<Relauncher>> {
    RELAUNCHER.lock().unwrap_or_else(|e| e.into_inner())
}

/// `relauncher` opens the app once it has quit, instead of one that waited before.
#[cfg(windows)]
pub(super) fn keep_waiting(relauncher: Relauncher) {
    if let Some(before) = waiting().replace(relauncher) {
        before.end();
    }
}

/// The app doesn't quit after all, or for good.
#[cfg(windows)]
pub(super) fn cancel_relauncher() {
    if let Some(relauncher) = waiting().take() {
        relauncher.end();
    }
}

/// This copy ends. Unless that's for an update, the user wants it closed, also
/// when one is about to install: nothing opens it again.
#[cfg(windows)]
pub fn quitting() {
    if !FOR_UPDATE.load(Ordering::Acquire) {
        FOR_GOOD.store(true, Ordering::Release);
        cancel_relauncher();
    }
}

/// A hidden PowerShell that waits until this copy has quit, and then (up to 15
/// minutes) until setup says in `update.log` that it's done, or something
/// other than `version`, the one running now, is installed and no installer
/// runs any more, then opens the app again. Not a particular new version: the task
/// installs the latest, which can be newer than the one this copy knew about.
/// Or until a minute has gone by after "installing" without an installer: one that
/// stopped at once can't always write why.
#[cfg(windows)]
fn relauncher(exe: &Path, version: &str, shown: bool) -> Result<std::process::Command, String> {
    // Both come from this program (its own path, and a version the release
    // check already parsed); checked again so they can't break out of the script.
    let exe = exe.to_str().filter(|e| !e.contains('\n')).ok_or("unusual install path")?;
    if !relaunch_version_allowed(version) {
        return Err("unusual version".into());
    }
    let arguments = if shown { UPDATED_ARG.to_owned() } else { format!("--minimized {UPDATED_ARG}") };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let name = Path::new(exe).file_stem().and_then(|name| name.to_str()).unwrap_or_default();
    let script = relauncher_script(exe, version, &arguments, (std::process::id(), name), now);
    Ok(hidden_powershell(&script))
}

/// How long PowerShell may take to start the relauncher's script: seconds, on
/// a slow PC with a virus scanner.
#[cfg(windows)]
pub(super) const RELAUNCHER_READY: Duration = Duration::from_secs(20);

/// The script that waits to open the app again. It goes on without this.
#[cfg(windows)]
#[derive(Debug)]
pub(super) struct Relauncher(pub(super) std::process::Child);

#[cfg(windows)]
impl Relauncher {
    pub(super) fn end(mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts `cmd`, whose first line says "ready". Ended again when it doesn't
/// within `limit`.
#[cfg(windows)]
pub(super) fn says_ready(cmd: &mut std::process::Command, limit: Duration) -> Result<Relauncher, String> {
    use std::io::BufRead;
    let mut child =
        cmd.stdout(std::process::Stdio::piped()).spawn().map_err(|e| format!("relauncher: {e}"))?;
    let (sender, ready) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        // Ends with the script's first line, or with the script.
        let _ = std::thread::Builder::new().name("relauncher".into()).spawn(move || {
            let mut line = String::new();
            let read = std::io::BufReader::new(out).read_line(&mut line);
            let _ = sender.send(read.is_ok() && line.trim() == "ready");
        });
    }
    if ready.recv_timeout(limit) == Ok(true) {
        return Ok(Relauncher(child));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("PowerShell didn't run the relauncher".into())
}

/// PowerShell running `script` with no window, and still running after this app
/// quits. Not `DETACHED_PROCESS`: without a console PowerShell exits at once,
/// reporting success, and never runs the script.
#[cfg(windows)]
pub(super) fn hidden_powershell(script: &str) -> std::process::Command {
    let encoded: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    // From the Windows folder, never whatever comes first on PATH: the update task runs as SYSTEM.
    let exe = crate::platform::admin_folder::windows_dir()
        .map(|windows| windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .unwrap_or_else(|| "powershell.exe".into());
    let mut cmd = std::process::Command::new(exe);
    // Not in this app's folder: setup can't put a new one in place of a folder something runs in.
    cmd.current_dir(std::env::temp_dir());
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand"])
        .arg(data_encoding::BASE64.encode(&encoded))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// How long quitting can take: a recording is saved first, and the rest has its own
/// limit. The seconds on top are for what comes before both.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) const OLD_COPY_QUITS: Duration = crate::mirror::SAVE_WAIT
    .saturating_add(crate::quit_watchdog::DEADLINE)
    .saturating_add(Duration::from_secs(5));

/// Waits for the process `$1` to end, `$2` seconds at most, then runs the rest:
/// started any sooner, the new version would find the old one still there and
/// leave it to that.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) const UNIX_RELAUNCHER: &str = "\
old=$1; most=$2; shift 2; waited=0
while [ \"$waited\" -lt \"$most\" ] && kill -0 \"$old\" 2>/dev/null; do sleep 1; waited=$((waited + 1)); done
exec \"$@\"";

/// [`UNIX_RELAUNCHER`] for the program `exe`, once the process `old` has ended. The path
/// is an argument, never part of the script, so any will do.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) fn unix_relauncher(exe: &Path, old: u32, shown: bool) -> std::process::Command {
    let mut cmd = std::process::Command::new("sh");
    cmd.arg("-c").arg(UNIX_RELAUNCHER).arg("sh").arg(old.to_string());
    cmd.arg(OLD_COPY_QUITS.as_secs().to_string()).arg(exe);
    if !shown {
        cmd.arg("--minimized");
    }
    cmd.arg(UPDATED_ARG);
    // The program itself, not the launcher that sets this; an AppImage sets its own.
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_none() {
        crate::platform::launch_env::for_own_program(&mut cmd);
    }
    cmd
}

// Only Windows and Linux relaunch after an update; the Mac app doesn't update itself yet.
#[cfg(not(windows))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(super) fn spawn_relauncher(exe: &Path, shown: bool) -> Result<(), String> {
    unix_relauncher(exe, std::process::id(), shown)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("relauncher: {e}"))
}

/// `text` in single quotes for PowerShell, which takes the typographic ones for
/// quotes too: a folder may be called `Bob's apps`.
#[cfg_attr(not(windows), allow(dead_code))]
fn quoted(text: &str) -> String {
    let mut quoted = String::from("'");
    for c in text.chars() {
        quoted.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            quoted.push(c);
        }
    }
    quoted.push('\'');
    quoted
}

/// `app` is the process ID and name of the copy that quits (Windows may give the ID to
/// another program right after), and `since` when that was decided, in Unix
/// seconds: the script itself may start late. It counts its turns
/// rather than look at the clock, which goes on while the PC sleeps.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn relauncher_script(
    exe: &str,
    version: &str,
    arguments: &str,
    (app, name): (u32, &str),
    since: u64,
) -> String {
    let (exe, name) = (quoted(exe), quoted(name));
    let start = if arguments.is_empty() {
        format!("Start-Process -FilePath {exe}")
    } else {
        format!("Start-Process -FilePath {exe} -ArgumentList '{arguments}'")
    };
    format!(
        "$key = 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nectarlink'\n\
         $log = Join-Path (Split-Path -Parent {exe}) 'update.log'\n\
         $since = ([datetime]'1970-01-01').AddSeconds({since})\n\
         'ready'\n\
         while (Get-Process -Id {app} -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -eq {name} }}) {{\n\
           Start-Sleep -Milliseconds 500\n\
         }}\n\
         $seen = $false; $gone = 0; $none = 0\n\
         for ($turn = 0; $turn -lt 450; $turn++) {{\n\
           $installed = (Get-ItemProperty -Path $key -Name DisplayVersion -ErrorAction SilentlyContinue).DisplayVersion\n\
           $running = Get-Process -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like 'Nectarlink-*-setup' }}\n\
           $logged = Get-Item -LiteralPath $log -ErrorAction SilentlyContinue\n\
           $last = ''\n\
           if ($logged -and $logged.LastWriteTimeUtc -gt $since) {{\n\
             $last = Get-Content -LiteralPath $log -Tail 1 -ErrorAction SilentlyContinue\n\
           }}\n\
           if ($last -match '^setup (finished|stopped)') {{ break }}\n\
           if ($running) {{ $seen = $true; $gone = 0 }} else {{\n\
             if ($installed -and $installed -ne '{version}') {{ break }}\n\
             if ($last -and $last -notmatch 'installing') {{ break }}\n\
             if ($seen) {{ $gone++; if ($gone -ge 3) {{ break }} }}\n\
             elseif ($last) {{ $none++; if ($none -ge 30) {{ break }} }}\n\
           }}\n\
           Start-Sleep -Seconds 2\n\
         }}\n\
         {start}\n"
    )
}

/// The task's job (as SYSTEM, from [`SERVICE_ARG`]): installs the latest
/// release if it's newer than this copy. Writes what it did to `update.log`
/// beside the program, where only administrators can write.
pub fn run_service() -> ExitCode {
    let log_path =
        std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("update.log")));
    let log = |message: &str| {
        // log-ok: the update service's own fixed lines, also written to update.log.
        tracing::info!("{message}");
        if let Some(path) = &log_path {
            let line = format!("{} {message}\n", unix_seconds_now());
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        }
    };
    if let Some(why) = machine_auto().refusal() {
        log(why);
        return ExitCode::SUCCESS;
    }
    if let Some(channel) = read_service_channel() {
        *CHANNEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(channel);
    }
    log(LOOKING);
    let goes_on = || {
        #[cfg(windows)]
        {
            !crate::platform::setup_asks::update_held()
        }
        #[cfg(not(windows))]
        {
            true
        }
    };
    install_latest(&log, false, &goes_on)
}

/// After the administrator prompt, when there's no update task (Windows):
/// does what the task does, on the channel the user follows. The app only asks; this copy of
/// NectarLink, installed where only administrators can write, finds the
/// release, and checks and runs a copy that only administrators can change.
/// Then `open_after` says who opens the new version: the installer, or, the
/// better way, what the app left waiting in its own account.
pub fn run_elevated(channel: Option<&str>, open_after: bool) -> ExitCode {
    if let Some(channel) = channel.and_then(Channel::parse) {
        *CHANNEL.lock().unwrap_or_else(|e| e.into_inner()) = Some(channel);
    }
    let log = |message: &str| tracing::info!(step = %message, "update");
    // The user asked for this one.
    install_latest(&log, open_after, &|| true)
}

/// Where the update service or the elevated update stopped, as its exit
/// code: the app reads it after the administrator prompt, and Task Scheduler
/// shows it as the task's last result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ServiceExit {
    /// The feed couldn't be read.
    Check = 2,
    /// The update found isn't one the service installs ([`service_accepts`]).
    Refused = 3,
    /// No folder only administrators can change for the download.
    NoFolder = 4,
    /// The installer couldn't be copied or downloaded, or didn't match.
    Download = 5,
    /// The installer didn't start.
    Start = 6,
}

impl ServiceExit {
    const ALL: [ServiceExit; 5] = [
        ServiceExit::Check,
        ServiceExit::Refused,
        ServiceExit::NoFolder,
        ServiceExit::Download,
        ServiceExit::Start,
    ];

    pub(super) fn code(self) -> ExitCode {
        ExitCode::from(self as u8)
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(super) fn from_code(code: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|exit| *exit as u32 == code)
    }

    /// For the app's log.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(super) fn reason(self) -> &'static str {
        match self {
            ServiceExit::Check => "couldn't read the update feed",
            ServiceExit::Refused => "the update isn't one to install",
            ServiceExit::NoFolder => "no folder only administrators can change for the download",
            ServiceExit::Download => "the installer couldn't be fetched, or didn't match",
            ServiceExit::Start => "the installer didn't start",
        }
    }
}

/// Installs the latest release if it's newer than this copy, from a copy in
/// [`service_dir`] checked there; with `open_after`, the installer opens the
/// new version (`/RUN`). It only starts when it still `goes_on` by then.
fn install_latest(log: &dyn Fn(&str), open_after: bool, goes_on: &dyn Fn() -> bool) -> ExitCode {
    let update = match latest_or_left() {
        Ok(Some(update)) => update,
        Ok(None) => {
            log("up to date");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            log(&format!("couldn't check: {e}"));
            return ServiceExit::Check.code();
        }
    };
    if let Err(why) = service_accepts(&update, channel(), env!("CARGO_PKG_VERSION")) {
        log(&format!("{} not installed: {why}", update.version));
        return ServiceExit::Refused.code();
    }
    let dir = match service_dir() {
        Ok(dir) => dir,
        Err(e) => {
            log(&format!("no folder for the download: {e}"));
            return ServiceExit::NoFolder.code();
        }
    };
    let verified = match download_verified(&update, &dir) {
        Ok(verified) => verified,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            log(&format!("{} not installed: {e}", update.version));
            return ServiceExit::Download.code();
        }
    };
    // The last moment: setup closes every copy.
    if !goes_on() {
        drop(verified);
        let _ = std::fs::remove_dir_all(&dir);
        log(&format!("{} {WAITS}", update.version));
        return ExitCode::SUCCESS;
    }
    let path = &verified.path;
    // Not waited for: the installer replaces this program, which must not be running.
    #[cfg(windows)]
    let spawned = {
        let mut cmd = std::process::Command::new(path);
        cmd.arg("/S");
        if open_after {
            cmd.arg("/RUN");
        }
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
        cmd.spawn()
    };
    #[cfg(not(windows))]
    let spawned = {
        let _ = open_after;
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        if name.ends_with(".deb") {
            std::process::Command::new("sh")
                .args(["-c", "apt-get install -y -- \"$1\" || dpkg -i -- \"$1\"", "sh"])
                .arg(path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        } else if name.ends_with(".rpm") {
            std::process::Command::new("sh")
                .args(["-c", RPM_INSTALL_COMMAND, "sh"])
                .arg(path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        } else if name.ends_with(".tar.gz") {
            std::process::Command::new("sh")
                .args([
                    "-e",
                    "-c",
                    "tar -C \"$2\" -xzf \"$1\" && set -- \"$2\"/Nectarlink-*/install.sh && [ -x \"$1\" ] && \"$1\"",
                    "sh",
                ])
                .arg(path)
                .arg(&dir)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        } else {
            // An AppImage replaces itself from the app; the service can't.
            Err(std::io::Error::other(format!("{name} isn't installed by the update service")))
        }
    };
    let exit = match spawned {
        Ok(_) => {
            log(&format!("installing {}", update.version));
            ExitCode::SUCCESS
        }
        Err(e) => {
            log(&format!("couldn't start the installer: {e}"));
            ServiceExit::Start.code()
        }
    };
    // Held until the installer has started (see `Verified`).
    drop(verified);
    exit
}

/// What the update service installs, checked again however the update was
/// found: a build strictly newer than `current`, a release when `channel` is
/// Stable, an installer for this kind of install from this repository's
/// releases, and a SHA-256 to check it by.
pub(super) fn service_accepts(update: &Update, channel: Channel, current: &str) -> Result<(), &'static str> {
    service_accepts_for(update, channel, current, install_suffixes())
}

pub(super) fn service_accepts_for(
    update: &Update,
    channel: Channel,
    current: &str,
    suffixes: &[&str],
) -> Result<(), &'static str> {
    let official =
        |url: &str| url.starts_with(RELEASE_DOWNLOADS) && !url[RELEASE_DOWNLOADS.len()..].contains("..");
    if version::compare(&update.version, current).is_none() || !is_newer(&update.version, current) {
        return Err("not newer than the installed version");
    }
    if channel == Channel::Stable && version::channel_of(&update.version) != Channel::Stable {
        return Err("not a release, and this PC follows Stable");
    }
    if !suffixes.iter().any(|suffix| is_installer_name(&update.installer_name, suffix)) {
        return Err("not an installer for this PC");
    }
    if !official(&update.installer_url) {
        return Err("not from this project's releases");
    }
    if update.sha256.len() != 64 || !update.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("no checksum to check it by");
    }
    Ok(())
}

/// Seconds since 1970, for the log (no calendar needed).
fn unix_seconds_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("[{secs}]")
}
