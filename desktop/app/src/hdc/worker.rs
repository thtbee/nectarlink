// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- Running hdc ----

/// The longest one `hdc` run may take.
const RUN_LIMIT: Duration = Duration::from_secs(10);
/// The most of its output that's read.
const OUTPUT_LIMIT: u64 = 256 * 1024;

#[derive(Debug)]
pub(super) enum RunError {
    Spawn(std::io::Error),
    TimedOut,
    Stopped,
}

impl RunError {
    pub(super) fn describe(&self) -> String {
        match self {
            RunError::Spawn(e) => {
                tracing::debug!(kind = ?e.kind(), "hdc: couldn't run the program");
                tr!("Hdc", "Couldn't run the hdc program.")
            }
            RunError::TimedOut => tr!("Hdc", "HDC didn't answer in time."),
            RunError::Stopped => String::new(),
        }
    }
}

/// How long after `hdc` ended the rest of its output is waited for.
const OUTPUT_WAIT: Duration = Duration::from_secs(1);

/// Runs `program` with `args` and returns what it printed (both streams),
/// within [`RUN_LIMIT`]. `stop` ends it early.
pub(super) fn run(program: &Path, args: &[&str], stop: Option<&AtomicBool>) -> Result<String, RunError> {
    let mut command = Process::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(RunError::Spawn)?;
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        nectarlink_core::threads::spawn("hdc-output", move || {
            let mut text = Vec::new();
            if let Some(pipe) = pipe {
                let _ = pipe.take(OUTPUT_LIMIT).read_to_end(&mut text);
            }
            text
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let deadline = Instant::now() + RUN_LIMIT;
    let ended = loop {
        match child.try_wait() {
            Ok(Some(_)) => break Ok(()),
            Ok(None) if stop.is_some_and(|s| s.load(Ordering::Relaxed)) => break Err(RunError::Stopped),
            Ok(None) if Instant::now() >= deadline => break Err(RunError::TimedOut),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => break Err(RunError::Spawn(e)),
        }
    };
    if ended.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let mut text = Vec::new();
    // A helper hdc leaves running (its server) can hold on to the output, and
    // reading it would never end: what's there is there a moment later.
    let read_by = Instant::now() + OUTPUT_WAIT;
    for reader in [stdout, stderr].into_iter().flatten() {
        while !reader.is_finished() && Instant::now() < read_by {
            std::thread::sleep(Duration::from_millis(5));
        }
        if !reader.is_finished() {
            tracing::debug!("hdc ended, but something still holds its output");
            continue;
        }
        if let Ok(part) = reader.join() {
            text.extend(part);
            text.push(b'\n');
        }
    }
    ended.map(|()| String::from_utf8_lossy(&text).into_owned())
}

/// Runs one phone shell `line` on `target`, marked so its exit code comes back.
fn run_line(
    program: &Path,
    target: &str,
    line: &str,
    stop: Option<&AtomicBool>,
) -> Result<Outcome, RunError> {
    let line = marked(line);
    run(program, &["-t", target, "shell", &line], stop).map(|out| outcome(&out))
}

/// [`run_line`], and for a wireless phone HDC lost, one `hdc tconn` and a
/// second try.
pub(super) fn run_line_reconnecting(
    program: &Path,
    target: &str,
    line: &str,
    stop: Option<&AtomicBool>,
) -> Result<(Outcome, String), RunError> {
    let marked_line = marked(line);
    let args = ["-t", target, "shell", marked_line.as_str()];
    let out = run(program, &args, stop)?;
    let first = outcome(&out);
    if matches!(first, Outcome::Unreachable(_)) && wireless_address(target).is_some() {
        tracing::info!("HDC lost the phone's wireless connection; connecting again");
        run(program, &["tconn", target], stop)?;
        let out = run(program, &args, stop)?;
        return Ok((outcome(&out), out));
    }
    Ok((first, out))
}

// ---- One phone's worker ----

pub(super) struct Worker {
    pub(super) queue: Mutex<Queue>,
    pub(super) wake: Condvar,
    /// Read the screen size before anything else.
    pub(super) prepare: AtomicBool,
    stop: AtomicBool,
}

static WORKERS: Mutex<Option<HashMap<DeviceId, Arc<Worker>>>> = Mutex::new(None);

/// How long a worker waits with nothing to do before it ends.
const IDLE_END: Duration = Duration::from_secs(60);

pub(super) fn worker(device: DeviceId) -> Arc<Worker> {
    let mut workers = WORKERS.lock().unwrap_or_else(|e| e.into_inner());
    let map = workers.get_or_insert_with(HashMap::new);
    if let Some(worker) = map.get(&device) {
        return worker.clone();
    }
    let worker = Arc::new(Worker {
        queue: Mutex::new(Queue::default()),
        wake: Condvar::new(),
        prepare: AtomicBool::new(false),
        stop: AtomicBool::new(false),
    });
    let running = worker.clone();
    if nectarlink_core::threads::spawn("hdc-input", move || work(device, &running)).is_some() {
        map.insert(device, worker.clone());
    }
    worker
}

pub(super) fn stop_worker(device: &DeviceId) {
    let worker = WORKERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(device));
    if let Some(worker) = worker {
        worker.stop.store(true, Ordering::Relaxed);
        worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
        worker.wake.notify_all();
    }
}

/// Leaves the worker map, unless another worker took its place already.
fn retire(device: DeviceId, worker: &Arc<Worker>) {
    let mut workers = WORKERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(map) = workers.as_mut()
        && map.get(&device).is_some_and(|w| Arc::ptr_eq(w, worker))
    {
        map.remove(&device);
    }
}

/// Notices about HDC trouble go up at most this often.
const TROUBLE_EVERY: Duration = Duration::from_secs(10);

fn work(device: DeviceId, worker: &Arc<Worker>) {
    let window = Window::screen(device);
    let mut screen: Option<Screen> = None;
    let mut text_way_point = false;
    let mut last_tap: Option<(u32, u32)> = None;
    let mut last_trouble: Option<Instant> = None;
    let trouble = |text: String, last: &mut Option<Instant>| {
        if last.is_none_or(|t| t.elapsed() >= TROUBLE_EVERY) {
            *last = Some(Instant::now());
            crate::mirror::set_notice(window, text);
        }
    };
    loop {
        let next = {
            let mut queue = worker.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if worker.stop.load(Ordering::Relaxed) {
                    return;
                }
                if worker.prepare.swap(false, Ordering::Relaxed) && screen.is_none() {
                    break None;
                }
                if let Some(command) = queue.pop() {
                    break Some(command);
                }
                let (lock, waited) =
                    worker.wake.wait_timeout(queue, IDLE_END).unwrap_or_else(|e| e.into_inner());
                queue = lock;
                if waited.timed_out() && queue.is_empty() && !worker.prepare.load(Ordering::Relaxed) {
                    // With the queue held: what comes in from here on finds it
                    // closed, and goes to a new worker (`hdc::input`).
                    queue.closed = true;
                    retire(device, worker);
                    return;
                }
            }
        };
        let binding = binding(&device);
        let (Some(program), Some(target), true) =
            (binding.program.clone(), binding.target.clone(), binding.enabled)
        else {
            worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
            continue;
        };
        if screen.is_none() {
            match run_line_reconnecting(&program, &target, SCREEN_QUERY, Some(&worker.stop)) {
                Ok((Outcome::Done, out)) => match parse_screen_size(&out) {
                    Some(size) => {
                        tracing::info!(
                            width = size.width,
                            height = size.height,
                            "HDC read the phone's screen size"
                        );
                        screen = Some(size);
                    }
                    None => {
                        tracing::warn!("HDC's screen report has no size this version reads");
                        trouble(
                            tr!("Mirror", "Couldn't read the phone's screen size through HDC."),
                            &mut last_trouble,
                        );
                    }
                },
                Ok((Outcome::Unreachable(_), _)) => {
                    trouble(cant_see(device), &mut last_trouble);
                }
                Ok((Outcome::Failed(code, _), _)) => {
                    tracing::warn!(code, "HDC couldn't read the phone's screen size");
                    trouble(
                        tr!("Mirror", "Couldn't read the phone's screen size through HDC."),
                        &mut last_trouble,
                    );
                }
                Err(RunError::Stopped) => return,
                Err(error) => {
                    tracing::warn!(?error, "couldn't run hdc");
                    trouble(error.describe(), &mut last_trouble);
                }
            }
            if screen.is_none() {
                // Nothing can be placed without it: what's waiting goes.
                worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
                continue;
            }
        }
        let Some(command) = next else { continue };
        let Some(size) = screen.map(|s| s.oriented(crate::mirror::stream_size(&window))) else { continue };
        if let Command::Tap(p) | Command::LongPress(p, _) = &command {
            last_tap = Some(size.px(*p));
        }
        let way = match (text_way_point, last_tap) {
            (true, Some((x, y))) => TextWay::AtPoint(x, y),
            _ => TextWay::AtFocus,
        };
        let Some(line) = shell_line(&command, size, way) else { continue };
        let started = Instant::now();
        let result = run_line_reconnecting(&program, &target, &line, Some(&worker.stop));
        match result {
            Ok((Outcome::Done, out))
                if matches!(command, Command::Text(_)) && way == TextWay::AtFocus && uitest_refused(&out) =>
            {
                // An older uitest without `text`: type at the last tap instead.
                text_way_point = true;
                if let Some((x, y)) = last_tap
                    && let Some(line) = shell_line(&command, size, TextWay::AtPoint(x, y))
                {
                    let _ = run_line(&program, &target, &line, Some(&worker.stop));
                }
            }
            Ok((Outcome::Done, _)) => {
                tracing::trace!(
                    kind = command.kind(),
                    ms = started.elapsed().as_millis() as u64,
                    "HDC input sent"
                );
            }
            Ok((Outcome::Failed(code, first), _)) => {
                if matches!(command, Command::Text(_)) && way == TextWay::AtFocus && last_tap.is_some() {
                    // Same as above, where uitest says so by its exit code.
                    text_way_point = true;
                    if let Some((x, y)) = last_tap
                        && let Some(line) = shell_line(&command, size, TextWay::AtPoint(x, y))
                    {
                        let _ = run_line(&program, &target, &line, Some(&worker.stop));
                    }
                    continue;
                }
                tracing::warn!(kind = command.kind(), code, "the phone didn't take an HDC command");
                trouble(tr!("Mirror", "HDC didn't take that: %1", first), &mut last_trouble);
            }
            Ok((Outcome::Unreachable(_), _)) => {
                worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
                trouble(cant_see(device), &mut last_trouble);
            }
            Err(RunError::Stopped) => return,
            Err(error) => {
                tracing::warn!(?error, kind = command.kind(), "couldn't run hdc");
                worker.queue.lock().unwrap_or_else(|e| e.into_inner()).clear();
                trouble(error.describe(), &mut last_trouble);
            }
        }
    }
}

fn cant_see(device: DeviceId) -> String {
    let name = core_host::host().hub.read(|s| s.name_of(&device).unwrap_or_default());
    tr!("Mirror", "HDC can't see %1. Check the cable or the wireless address in Settings.", name)
}
