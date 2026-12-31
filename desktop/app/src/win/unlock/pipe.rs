// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

// ---- The pipe the credential provider asks on ----

/// Serves the unlock pipe while the credential provider is registered and the
/// signed-in user is set up with a phone; stops when no phone is left. Called
/// whenever that may have changed. The lock screen offers the tile only while
/// the pipe is served, so other accounts on this PC, and this one before setting
/// up, never see it.
pub fn serve() {
    if !is_registered() || !enrolled_with_any() {
        stop_serving();
        return;
    }
    if SERVING.swap(true, Ordering::SeqCst) {
        return;
    }
    UNUSED.store(false, Ordering::SeqCst);
    if let Err(e) = unlock_users::set_mine(true) {
        tracing::info!(error = %e, "couldn't note that this account unlocks with a phone");
    }
    let started = std::thread::Builder::new().name("unlock-pipe".into()).spawn(|| {
        let ended = run_pipe();
        SERVING.store(false, Ordering::SeqCst);
        match ended {
            // Nobody was set up. Someone may be by now.
            Ok(()) => serve(),
            Err(e) => tracing::warn!(error = %e, "unlock pipe stopped"),
        }
    });
    match started {
        Ok(thread) => *THREAD.lock().unwrap_or_else(|e| e.into_inner()) = Some(thread),
        Err(_) => SERVING.store(false, Ordering::SeqCst),
    }
}

/// The thread that serves the pipe.
static THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
/// Nobody is set up any more: the thread looks, and ends.
static UNUSED: AtomicBool = AtomicBool::new(false);

fn stop_serving() {
    use std::os::windows::io::AsRawHandle;
    if !SERVING.load(Ordering::SeqCst) {
        return;
    }
    UNUSED.store(true, Ordering::SeqCst);
    if let Some(thread) = THREAD.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        // It waits for the lock screen to connect, which may be hours away.
        // SAFETY: the handle of a thread whose `JoinHandle` is alive here.
        let _ = unsafe { CancelSynchronousIo(HANDLE(thread.as_raw_handle())) };
    }
}

struct Pipe(HANDLE);

impl Drop for Pipe {
    fn drop(&mut self) {
        // SAFETY: owned here, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn run_pipe() -> Result<(), String> {
    let session = this_session().ok_or("no session")?;
    let user = current_user_sid().ok_or("no user")?;
    // Only SYSTEM (LogonUI) may open it: never the user's own processes, so
    // nothing running as the user can ask for the password. OWNER RIGHTS keeps
    // the user, who owns it, from changing that: an owner may otherwise always
    // rewrite the access list.
    let sddl = HSTRING::from("D:P(A;;GA;;;SY)(A;;RC;;;OW)");
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` is freed with LocalFree below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut descriptor, None)
    }
    .map_err(|e| e.message())?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let instance = rand::random::<u128>();
    let name = HSTRING::from(wire::pipe_name(session, instance));
    // First instance only: if anything else made a pipe by this name, don't
    // share it. One instance: one unlock at a time.
    // SAFETY: `attributes` and `name` outlive the call; the handle is owned by `Pipe`.
    let pipe = unsafe {
        CreateNamedPipeW(
            &name,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            Some(&attributes),
        )
    };
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    if pipe.is_invalid() {
        let error = windows::core::Error::from_thread();
        return Err(format!(
            "can't create the unlock pipe in session {session} (another one exists?): {:#010x}",
            error.code().0
        ));
    }
    let pipe = Pipe(pipe);
    write_volatile(
        HKEY_CURRENT_USER,
        wire::PIPE_PARENT,
        &wire::pipe_key(session),
        wire::PIPE_VALUE,
        &format!("{instance:032x}"),
    )?;
    // The lock screen only asks this app if it runs as the account signed in
    // to this session: say so, without names, so a report shows it (#1357).
    let session_user = match (session_account(session), user_name(NameSamCompatible)) {
        (Some(session_user), Some(this_user)) => {
            if same_account(&session_user, &this_user) {
                "yes"
            } else {
                "no"
            }
        }
        _ => "unknown",
    };
    tracing::info!(
        session,
        elevated = crate::platform::elevated::is_elevated(),
        session_user,
        "unlock pipe: serving the lock screen"
    );
    // Only once there's a pipe to answer on: no watcher left behind otherwise.
    watch_first_unlock(session, &user);
    loop {
        if UNUSED.swap(false, Ordering::SeqCst) && !enrolled_with_any() {
            tracing::info!("unlock pipe: no phone is set up any more");
            return Ok(());
        }
        // SAFETY: a valid server handle; blocks until a client connects.
        // A client that connected before this call is ERROR_PIPE_CONNECTED: fine.
        if let Err(e) = unsafe { ConnectNamedPipe(pipe.0, None) }
            && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
        {
            // `stop_serving` ended the wait.
            if e.code() == ERROR_OPERATION_ABORTED.to_hresult() {
                continue;
            }
            return Err(format!("ConnectNamedPipe failed: {}", e.message()));
        }
        serve_one(pipe.0, session, &user);
        // SAFETY: valid handle; lets the client read before disconnecting.
        unsafe {
            let _ = FlushFileBuffers(pipe.0);
            let _ = DisconnectNamedPipe(pipe.0);
        }
    }
}

fn serve_one(pipe: HANDLE, session: u32, user: &str) {
    let mut request = [0u8; 256];
    let mut read = 0u32;
    // SAFETY: `request` is a valid buffer.
    if unsafe { ReadFile(pipe, Some(&mut request), Some(&mut read), None) }.is_err() {
        return;
    }
    // Only this question, which no password answers, takes a caller for LogonUI
    // because it just was.
    let only_looks = &request[..read as usize] == wire::PEEK_PHONE_REQUEST;
    let mut client = 0u32;
    // SAFETY: a connected server handle.
    if unsafe { GetNamedPipeClientProcessId(pipe, &mut client) }.is_err()
        || !is_logonui(pipe, client, session, only_looks)
    {
        tracing::warn!("unlock pipe: refused a caller that isn't this session's LogonUI");
        return;
    }
    if let Some(rejected) = wire::parse_rejected(&request[..read as usize]) {
        if rejected == user {
            forget_rejected(user);
        }
        return;
    }
    let request = &request[..read as usize];
    let (status, mut password) = if request == wire::PEEK_PHONE_REQUEST {
        let status = if requested_phone(session, false).is_some() {
            wire::Status::Ready
        } else {
            wire::Status::Failed
        };
        (status, Vec::new())
    } else if let Some(asked) = wire::parse_phone_request(request) {
        match (asked == user).then(|| requested_phone(session, true)).flatten() {
            Some(phone) => answer(user, Some(phone)),
            None => (wire::Status::Failed, Vec::new()),
        }
    } else {
        match wire::parse_request(request) {
            Some(asked)
                if asked == user
                    && session_locked(session)
                    && !UNLOCKED_SINCE_START.load(Ordering::SeqCst) =>
            {
                (wire::Status::PasswordFirst, Vec::new())
            }
            Some(asked) if asked == user && session_locked(session) => answer(user, None),
            // Not locked, or Windows doesn't say: the account may well be set up.
            Some(asked) if asked == user => (wire::Status::Failed, Vec::new()),
            Some(_) => (wire::Status::NotEnrolled, Vec::new()),
            None => (wire::Status::Failed, Vec::new()),
        }
    };
    // The phone takes a while: if the session was unlocked some other way
    // meanwhile, the password isn't needed and isn't handed out.
    let (status, mut password) = if status == wire::Status::Ok && !session_locked(session) {
        wire::wipe(&mut password);
        (wire::Status::Failed, Vec::new())
    } else {
        (status, password)
    };
    if status == wire::Status::Ok {
        forget_starts();
    }
    let mut reply = wire::answer(status, Some(&password));
    wire::wipe(&mut password);
    let mut written = 0u32;
    // SAFETY: `reply` is a valid buffer.
    let _ = unsafe { WriteFile(pipe, Some(&reply), Some(&mut written), None) };
    wire::wipe(&mut reply);
}

/// Windows refused the password a phone gave for `user`: it was changed since
/// setting up. Forgets it on every phone, so the lock screen stops offering it,
/// and says how to set it up again.
fn forget_rejected(user: &str) {
    let Some(node) = crate::core_host::node() else { return };
    let phones: Vec<(DeviceId, String)> = node
        .paired_devices()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| node.unlock_users(d.id).is_ok_and(|users| users.iter().any(|(sid, _)| sid == user)))
        .map(|d| (d.id, d.info.name.clone()))
        .collect();
    let user = user.to_owned();
    crate::core_host::host().runtime.spawn(async move {
        for (phone, name) in phones {
            if let Err(e) = node.unlock_forget(phone, Some(&user)).await {
                tracing::warn!(error = %e, "couldn't forget an out-of-date unlock password");
                continue;
            }
            tracing::info!("Windows refused the unlock password; it was forgotten");
            crate::platform::toast::show(crate::platform::toast::Toast {
                device: phone.to_string(),
                key: "unlock-rejected".into(),
                title: crate::i18n::tr!("Unlock", "Set up unlocking with %1 again", name),
                body: crate::i18n::tr!(
                    "Unlock",
                    "Windows didn't accept the password saved for it, so it was probably changed. Set it up again under Unlock this PC with the phone."
                ),
                attribution: "NectarLink".into(),
                icon: None,
                image: None,
                actions: Vec::new(),
                reply: None,
                silent: false,
                progress: None,
                call: false,
                persistent: false,
            });
        }
        // The tile goes with the last one.
        let _ = tokio::task::spawn_blocking(serve).await;
    });
}

/// Asks the phone `user` is enrolled with for the password.
fn answer(user: &str, requested: Option<DeviceId>) -> (wire::Status, Vec<u8>) {
    let Some(node) = crate::core_host::node() else { return (wire::Status::Failed, Vec::new()) };
    let phones: Vec<DeviceId> = node
        .paired_devices()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| requested.is_none_or(|phone| d.id == phone))
        .filter(|d| node.unlock_users(d.id).is_ok_and(|users| users.iter().any(|(sid, _)| sid == user)))
        .map(|d| d.id)
        .collect();
    if phones.is_empty() {
        return (wire::Status::NotEnrolled, Vec::new());
    }
    let mut last = wire::Status::PhoneAway;
    // No answer would ever come, and no time limit would end the wait.
    if crate::core_stop::stopped() {
        return (wire::Status::Failed, Vec::new());
    }
    for phone in phones {
        let asked = crate::core_host::host().runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(35), async {
                // An iPhone whose app is closed is called over Bluetooth first.
                // It needs its owner and an open app, so only a session counts.
                if node.session_epoch(&phone).is_none() && node.doorbell_is_set(&phone) {
                    crate::doorbell::call_for_unlock(&node, phone).await;
                }
                node.unlock_password(phone, user).await
            })
            .await
        });
        match asked {
            Ok(Ok(password)) => return (wire::Status::Ok, password.expose().to_vec()),
            // Not connected, or only away from this network: the next phone may be here.
            Ok(Err(Error::Offline)) => last = wire::Status::PhoneAway,
            Ok(Err(Error::NotFound)) => last = wire::Status::NotEnrolled,
            // The phone's prompt closed without its owner's answer (#929): not a no, so
            // the next phone may still answer; with none, it wasn't confirmed.
            Ok(Err(Error::Declined)) => last = wire::Status::Declined,
            Ok(Err(Error::Denied)) if node.unlock_locked_out() => {
                return (wire::Status::LockedOut, Vec::new());
            }
            Ok(Err(Error::Denied | Error::Timeout)) | Err(_) => return (wire::Status::Declined, Vec::new()),
            Ok(Err(_)) => last = wire::Status::Failed,
        }
    }
    (last, Vec::new())
}
