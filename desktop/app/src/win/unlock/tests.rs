// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn only_program_files_counts_as_protected() {
    let exe = std::env::current_exe().unwrap();
    // Tests run from the build folder, which any user can write.
    assert!(!protected(&exe));
    assert!(!protected(Path::new(r"C:\Users\Public\nectarlink_credprov.dll")));
}

#[test]
fn a_folder_below_program_files_counts_only_when_nobody_else_can_swap_it() {
    // The user's own temporary folder stands in for an open folder in Program Files.
    let mine = tempfile::tempdir().unwrap();
    let base = mine.path();
    assert!(!protected_dir(&base.join("Some Game").join("Nectarlink"), base));
    assert!(protected_dir(&base.join("nectarlink"), base), "setup's default folder");
    assert!(!protected_dir(&base.join("Nectarlink2"), base));

    let program_files = crate::platform::install_dir::default_dir().parent().unwrap().to_path_buf();
    assert!(protected_dir(&program_files.join("Tools").join("Nectarlink"), &program_files));
    assert!(!protected_dir(Path::new(r"C:\Program Files Extra\Nectarlink"), &program_files));
}

#[test]
fn hex_round_trips_and_rejects_junk() {
    let bytes = [0u8, 1, 0xab, 0xff];
    assert_eq!(from_hex(&to_hex(&bytes)).as_deref(), Some(bytes.as_slice()));
    assert_eq!(from_hex("abc"), None);
    assert_eq!(from_hex("zz"), None);
    assert_eq!(from_hex("\u{e9}1"), None);
}

#[test]
fn the_signed_in_user_has_a_sid() {
    let sid = current_user_sid().unwrap();
    assert!(wire::user_ok(&sid), "{sid}");
    assert!(!current_user_name().is_empty());
}

// No test tries a wrong password: each failed check counts toward Windows'
// account lockout on the PC running the tests.

#[test]
fn a_network_logon_refusal_does_not_end_the_password_check() {
    use LogonOutcome::{Success, Unavailable, WrongPassword};
    use PasswordVerdict::{Accepted, Rejected, Unknown};
    assert_eq!(password_verdict(&[WrongPassword, Success]), Accepted);
    assert_eq!(password_verdict(&[WrongPassword, WrongPassword]), Rejected);
    assert_eq!(password_verdict(&[WrongPassword, Unavailable]), Unknown);
    assert_eq!(password_verdict(&[Unavailable]), Unknown);
}

const SID: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";
const LOGON: i64 = 134_090_000_000_000_000;

#[test]
fn the_logon_marker_counts_only_for_the_same_logon() {
    let marker = marker_text(3, LOGON, SID);
    assert!(marker_accepted(&marker, 3, LOGON, SID));
    // Another session, a new sign-in, another user.
    assert!(!marker_accepted(&marker, 4, LOGON, SID));
    assert!(!marker_accepted(&marker, 3, LOGON + 1, SID));
    assert!(!marker_accepted(&marker, 3, LOGON, "S-1-5-21-1-2-3-1002"));
    // Another format, junk, extra fields, nothing.
    assert!(!marker_accepted(&format!("v2;3;{LOGON};{SID}"), 3, LOGON, SID));
    assert!(!marker_accepted("junk", 3, LOGON, SID));
    assert!(!marker_accepted(&format!("{marker};x"), 3, LOGON, SID));
    assert!(!marker_accepted(&format!(" {marker}"), 3, LOGON, SID));
    assert!(!marker_accepted("", 3, LOGON, SID));
    // A session Windows gives no logon time, or no user: never.
    assert!(!marker_accepted(&marker_text(3, 0, SID), 3, 0, SID));
    assert!(!marker_accepted(&marker_text(3, LOGON, ""), 3, LOGON, ""));
}

#[test]
fn only_windows_saying_unlocked_is_noted() {
    assert!(should_record(SessionState::Unlocked, LOGON));
    assert!(!should_record(SessionState::Unknown, LOGON));
    assert!(!should_record(SessionState::Locked, LOGON));
    assert!(!should_record(SessionState::Unlocked, 0));
    assert!(!should_record(SessionState::Unlocked, -1));
}

#[test]
fn only_windows_saying_unlocked_is_a_look_that_counts() {
    assert_eq!(unlocked_logon(SessionState::Unlocked, LOGON), Some(LOGON));
    assert_eq!(unlocked_logon(SessionState::Locked, LOGON), None);
    assert_eq!(unlocked_logon(SessionState::Unknown, LOGON), None);
}

#[test]
fn a_phone_hears_which_unlock_check_failed() {
    use FromPhoneRefusal::*;
    use SessionState::{Locked, Unknown, Unlocked};
    let check = from_phone_check;
    assert_eq!(check(Some(Locked), true, true, true), Ok(()));
    // Windows can't say which session, or how it is.
    assert_eq!(check(None, true, true, true), Err(NotReady));
    assert_eq!(check(Some(Unknown), true, true, true), Err(NotReady));
    assert_eq!(check(Some(Unlocked), true, true, true), Err(NotLocked));
    assert_eq!(check(Some(Locked), false, true, true), Err(NotEnrolled));
    assert_eq!(check(Some(Locked), true, false, true), Err(NotReady));
    assert_eq!(check(Some(Locked), true, true, false), Err(PasswordFirst));
    // The most useful reason wins when several checks fail.
    assert_eq!(check(Some(Unlocked), false, false, false), Err(NotLocked));
    assert_eq!(check(Some(Locked), false, false, false), Err(NotEnrolled));
    assert_eq!(check(Some(Locked), true, false, false), Err(NotReady));
    // Every check has to pass: no combination but all of them unlocks.
    for (enrolled, serving, since) in (0..8).map(|b| (b & 1 != 0, b & 2 != 0, b & 4 != 0)) {
        for state in [None, Some(Locked), Some(Unlocked), Some(Unknown)] {
            let all = state == Some(Locked) && enrolled && serving && since;
            assert_eq!(
                check(state, enrolled, serving, since).is_ok(),
                all,
                "{state:?} {enrolled} {serving} {since}"
            );
        }
    }
}

#[test]
fn phones_start_only_so_many_unlocks_in_a_row() {
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let mut starts = Vec::new();
    for seconds in [0, 30, 60] {
        assert!(may_start(&mut starts, at(seconds)), "{seconds}");
    }
    assert!(!may_start(&mut starts, at(90)));
    assert!(!may_start(&mut starts, at(299)), "being refused doesn't count, nor does it help");
    assert!(may_start(&mut starts, at(300)), "the first is long enough ago");
    assert!(!may_start(&mut starts, at(301)));
}

#[test]
fn this_session_reads_with_a_logon_time() {
    let (state, logon) = session_info(this_session().unwrap());
    // Tests run signed in; CI runs them in a service session that may say neither.
    if state != SessionState::Unknown {
        assert!(logon > 0);
    }
}

#[test]
fn accounts_match_without_case() {
    assert!(same_account(r"PC\Jürgen", r"pc\JÜRGEN"));
    assert!(!same_account(r"PC\Jürgen", r"PC\admin"));
    assert!(!same_account(r"PC\Jürgen", r"OTHER\Jürgen"));
}

/// Whether `key` is volatile: Windows refuses a normal key under a volatile one.
fn is_volatile(key: &str) -> bool {
    let (parent, _) = create_key(HKEY_CURRENT_USER, key, REG_OPTION_NON_VOLATILE).unwrap();
    let mut child = HKEY::default();
    // SAFETY: valid out pointer; closed below when made.
    let status = unsafe {
        RegCreateKeyExW(
            parent,
            &HSTRING::from("Normal"),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut child,
            None,
        )
    };
    if status == ERROR_SUCCESS {
        close_key(child);
        // SAFETY: a live key handle and a valid wide string.
        let _ = unsafe { RegDeleteTreeW(parent, &HSTRING::from("Normal")) };
    }
    close_key(parent);
    status == windows::Win32::Foundation::ERROR_CHILD_MUST_BE_VOLATILE
}

#[test]
fn the_logon_marker_is_written_to_a_volatile_key() {
    let base = format!(r"Software\NectarlinkTest_Unlock_{}", std::process::id());
    let volatile = format!(r"{base}\Volatile");
    let read = || crate::platform::reg_string(HKEY_CURRENT_USER, &volatile, "UnlockedLogon");

    write_volatile(HKEY_CURRENT_USER, &base, "Volatile", "UnlockedLogon", "first").unwrap();
    assert_eq!(read().as_deref(), Some("first"));
    assert!(is_volatile(&volatile));
    // Written again over its own key.
    write_volatile(HKEY_CURRENT_USER, &base, "Volatile", "UnlockedLogon", "second").unwrap();
    assert_eq!(read().as_deref(), Some("second"));

    // A normal key in its place, with a stale value, is replaced by a volatile one.
    // SAFETY: a valid wide string.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(volatile.as_str())) };
    crate::platform::vcam::create_and_set(HKEY_CURRENT_USER, &volatile, &[(Some("UnlockedLogon"), "stale")])
        .unwrap();
    assert!(!is_volatile(&volatile));
    write_volatile(HKEY_CURRENT_USER, &base, "Volatile", "UnlockedLogon", "third").unwrap();
    assert_eq!(read().as_deref(), Some("third"));
    assert!(is_volatile(&volatile));

    // SAFETY: a valid wide string.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(base.as_str())) };
}

struct FakeKeyStore {
    existing: bool,
    current_dacl: Vec<u8>,
    fail_apply: bool,
    fail_finalize: bool,
    fail_export: bool,
    steps: Vec<&'static str>,
    persisted: bool,
    freed: usize,
}

impl FakeKeyStore {
    fn new(existing: bool, initial_dacl: &[u8]) -> Self {
        Self {
            existing,
            current_dacl: initial_dacl.to_vec(),
            fail_apply: false,
            fail_finalize: false,
            fail_export: false,
            steps: Vec::new(),
            persisted: existing,
            freed: 0,
        }
    }
}

impl KeyStore for FakeKeyStore {
    type Key = u32;

    fn open(&mut self) -> Option<Self::Key> {
        self.steps.push("open");
        self.existing.then_some(1)
    }

    fn create(&mut self) -> Result<Self::Key, String> {
        self.steps.push("create");
        Ok(2)
    }

    fn read_dacl(&mut self, _key: &Self::Key) -> Option<Vec<u8>> {
        self.steps.push("read_dacl");
        Some(self.current_dacl.clone())
    }

    fn apply_target_dacl(&mut self, _key: &Self::Key) -> Result<(), String> {
        self.steps.push("apply_dacl");
        if self.fail_apply {
            return Err("dacl failed".into());
        }
        self.current_dacl = b"target".to_vec();
        Ok(())
    }

    fn restore_dacl(&mut self, _key: &Self::Key, dacl: &[u8]) {
        self.steps.push("restore_dacl");
        self.current_dacl = dacl.to_vec();
    }

    fn finalize(&mut self, _key: &Self::Key) -> Result<(), String> {
        self.steps.push("finalize");
        if self.fail_finalize {
            return Err("finalize failed".into());
        }
        self.persisted = true;
        Ok(())
    }

    fn export_public(&mut self, _key: &Self::Key) -> Result<Vec<u8>, String> {
        self.steps.push("export");
        if self.fail_export {
            return Err("export failed".into());
        }
        Ok(vec![1, 2, 3])
    }

    fn delete(&mut self, _key: Self::Key) {
        self.steps.push("delete");
        self.persisted = false;
        self.freed += 1;
    }

    fn free(&mut self, _key: Self::Key) {
        self.steps.push("free");
        self.freed += 1;
    }
}

#[test]
fn new_key_sets_acl_before_finalize_and_cleans_up_on_failure() {
    let mut ok_store = FakeKeyStore::new(false, b"default");
    assert_eq!(provision_machine_key(&mut ok_store).unwrap(), vec![1, 2, 3]);
    assert_eq!(ok_store.steps, ["open", "create", "apply_dacl", "finalize", "export", "free"]);
    assert_eq!(ok_store.current_dacl, b"target");
    assert!(ok_store.persisted);
    assert_eq!(ok_store.freed, 1);

    let mut acl_fail = FakeKeyStore::new(false, b"default");
    acl_fail.fail_apply = true;
    assert!(provision_machine_key(&mut acl_fail).is_err());
    assert_eq!(acl_fail.steps, ["open", "create", "apply_dacl", "free"]);
    assert!(!acl_fail.persisted);
    assert_eq!(acl_fail.freed, 1);

    let mut export_fail = FakeKeyStore::new(false, b"default");
    export_fail.fail_export = true;
    assert!(provision_machine_key(&mut export_fail).is_err());
    assert_eq!(export_fail.steps, ["open", "create", "apply_dacl", "finalize", "export", "delete"]);
    assert!(!export_fail.persisted);
    assert_eq!(export_fail.freed, 1);
}

#[test]
fn existing_key_updates_acl_and_restores_previous_on_export_failure() {
    let mut ok_store = FakeKeyStore::new(true, b"old");
    assert_eq!(provision_machine_key(&mut ok_store).unwrap(), vec![1, 2, 3]);
    assert_eq!(ok_store.steps, ["open", "read_dacl", "apply_dacl", "export", "free"]);
    assert_eq!(ok_store.current_dacl, b"target");
    assert_eq!(ok_store.freed, 1);

    let mut export_fail = FakeKeyStore::new(true, b"old");
    export_fail.fail_export = true;
    assert!(provision_machine_key(&mut export_fail).is_err());
    assert_eq!(export_fail.steps, ["open", "read_dacl", "apply_dacl", "export", "restore_dacl", "free"]);
    assert_eq!(export_fail.current_dacl, b"old");
    assert_eq!(export_fail.freed, 1);
}

#[test]
fn a_failed_setup_says_which_part_by_its_exit_code() {
    for failure in SetupFailure::ALL {
        let code = failure.exit_code();
        // Never "done", nor the code any other failure ends with.
        assert!(code > 1, "{failure:?}");
        assert_eq!(SetupFailure::from_exit_code(u32::from(code)), Some(failure));
    }
    for other in [0, 1, 2, 259, u32::MAX] {
        assert_eq!(SetupFailure::from_exit_code(other), None, "{other}");
    }
    let error = SetupError::new(SetupFailure::Registry, "RegDeleteTreeW(x) failed: 5");
    assert_eq!(error.to_string(), "the registry couldn't be changed: RegDeleteTreeW(x) failed: 5");
}
