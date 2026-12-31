// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The scheduled tasks, as Task Scheduler takes them.
//!
//! Setup registers them (`nectarlink.nsi`, `RegisterTasks`), with schtasks from the definitions
//! here rather than PowerShell, which security software can hold up without a word, leaving setup
//! stuck. Once: they all run [`IN_USE`](crate::installed), whatever version that is, and stay. The
//! two that start by themselves end at once when there's nothing to do.
//!
//! An installation that's only one account's has none ([`crate::win::scope`]). What the update task
//! does there, the updater does with the account's own rights, so [`UPDATE`] counts as there and is
//! started that way; setup has Windows go on with the rest at the next sign-in.

#[cfg(any(windows, test))]
use std::path::Path;

#[cfg(windows)]
use crate::win::scope::only_me;

/// The task any signed-in user may start. It installs a newer release.
pub const UPDATE: &str = "Nectarlink Update";
/// The task that finishes a swap that was cut off: started when one begins, and at each start or
/// sign-in (starting a PC that was shut down with fast startup isn't a start).
pub const FINISH: &str = "Nectarlink Finish Update";

/// The task that watches a new version after a sign-in, until that ran properly once
/// ([`crate::watch`]).
pub const WATCH: &str = "Nectarlink Watch Update";

/// The task that shows an administrator prompt on a phone ([`crate::prompts`]). Only where a phone
/// was let in: the app's own setup step for that registers it, and setup makes it again.
pub const PROMPTS: &str = "Nectarlink Secure Desktop";

/// SYSTEM and administrators may change it, signed-in users may read and start it.
#[cfg(any(windows, test))]
const USERS_MAY_START: &str = "D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;AU)";
/// The same, only for who's signed in at the PC or over Remote Desktop.
#[cfg(any(windows, test))]
const INTERACTIVE_MAY_START: &str = "D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;IU)";
#[cfg(any(windows, test))]
const ADMINS_ONLY: &str = "D:(A;;FA;;;SY)(A;;FA;;;BA)";

#[cfg(any(windows, test))]
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The definition of the task `name`, which runs `updater` with `argument`.
#[cfg(any(windows, test))]
fn definition(name: &str, updater: &Path, argument: &str) -> String {
    // As SYSTEM, or as whoever signs in, with the rights their programs have, one for each.
    const SYSTEM: &str = "<UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel>";
    const EACH_USER: &str = "<GroupId>S-1-5-32-545</GroupId><RunLevel>LeastPrivilege</RunLevel>";
    let (description, security, triggers, limit, runs_as, more) = match name {
        UPDATE => (
            "Installs new versions of NectarLink from its GitHub releases.",
            USERS_MAY_START,
            "",
            "PT45M",
            SYSTEM,
            "IgnoreNew",
        ),
        WATCH => (
            "Goes back to the version of NectarLink before, if a new one doesn't run.",
            USERS_MAY_START,
            "  <Triggers><LogonTrigger/></Triggers>\r\n",
            "PT1H",
            EACH_USER,
            "Parallel",
        ),
        PROMPTS => (
            "Lets a phone you chose answer Windows' administrator prompts.",
            INTERACTIVE_MAY_START,
            "",
            "PT1M",
            SYSTEM,
            "IgnoreNew",
        ),
        _ => (
            "Finishes an update of NectarLink that was cut off.",
            ADMINS_ONLY,
            "  <Triggers><BootTrigger/><LogonTrigger/></Triggers>\r\n",
            "PT2H",
            SYSTEM,
            "IgnoreNew",
        ),
    };
    let command = escaped(&updater.to_string_lossy());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
         <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
         \x20 <RegistrationInfo>\r\n\
         \x20   <Description>{description}</Description>\r\n\
         \x20   <SecurityDescriptor>{security}</SecurityDescriptor>\r\n\
         \x20 </RegistrationInfo>\r\n\
         {triggers}\
         \x20 <Principals>\r\n\
         \x20   <Principal id=\"Author\">{runs_as}</Principal>\r\n\
         \x20 </Principals>\r\n\
         \x20 <Settings>\r\n\
         \x20   <MultipleInstancesPolicy>{more}</MultipleInstancesPolicy>\r\n\
         \x20   <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n\
         \x20   <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
         \x20   <AllowStartOnDemand>true</AllowStartOnDemand>\r\n\
         \x20   <Enabled>true</Enabled>\r\n\
         \x20   <ExecutionTimeLimit>{limit}</ExecutionTimeLimit>\r\n\
         \x20 </Settings>\r\n\
         \x20 <Actions Context=\"Author\">\r\n\
         \x20   <Exec><Command>\"{command}\"</Command><Arguments>{argument}</Arguments></Exec>\r\n\
         \x20 </Actions>\r\n\
         </Task>\r\n"
    )
}

/// As a UTF-16 file with its mark, which schtasks wants.
#[cfg(any(windows, test))]
fn as_utf16(text: &str) -> Vec<u8> {
    std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect()
}

#[cfg(windows)]
fn schtasks(args: &[&std::ffi::OsStr]) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Some(windows) = crate::win::admin_folder::windows_dir() else { return false };
    std::process::Command::new(windows.join(r"System32\schtasks.exe"))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// `--task-files --dir <install folder> --to <folder>`: writes `update.xml`, `finish.xml` and
/// `watch.xml` for setup to register, into a folder only administrators can change.
#[cfg(windows)]
pub const FILES_ARG: &str = "--task-files";

#[cfg(windows)]
pub fn write_files(install: &Path, to: &Path) -> std::io::Result<()> {
    let updater = install.join("updater").join(crate::installed::IN_USE);
    for (file, name, argument) in [
        ("update.xml", UPDATE, crate::service::SERVICE_ARG),
        ("finish.xml", FINISH, crate::installed::FINISH_ARG),
        ("watch.xml", WATCH, crate::watch::WATCH_ARG),
    ] {
        std::fs::write(to.join(file), as_utf16(&definition(name, &updater, argument)))?;
    }
    Ok(())
}

/// The definition of [`PROMPTS`] for the installation in `install`, as a file for schtasks.
#[cfg(windows)]
pub fn prompts_file(install: &Path) -> Vec<u8> {
    let updater = install.join("updater").join(crate::installed::IN_USE);
    as_utf16(&definition(PROMPTS, &updater, crate::prompts::PROMPTS_ARG))
}

#[cfg(windows)]
pub fn remove(name: &str) -> bool {
    !only_me() && schtasks(&["/Delete".as_ref(), "/TN".as_ref(), name.as_ref(), "/F".as_ref()])
}

/// The updater of the account's own installation.
#[cfg(windows)]
fn own_updater() -> Option<std::path::PathBuf> {
    crate::installed::updater(&crate::win::scope::install_dir()?)
}

/// Does what the update task does, as this account. One that runs already goes on, and this one
/// ends (`crate::service::run_task`).
#[cfg(windows)]
fn start_updater() -> bool {
    use std::{os::windows::process::CommandExt, process::Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    own_updater().is_some_and(|updater| {
        let mut cmd = std::process::Command::new(updater);
        // Not in the install folder: its files are about to move.
        cmd.arg(crate::service::SERVICE_ARG).current_dir(std::env::temp_dir());
        cmd.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::win::process::start_quietly(&mut cmd).is_ok()
    })
}

/// Starts the task `name`, which any signed-in user may do with [`UPDATE`].
#[cfg(windows)]
pub fn start(name: &str) -> bool {
    if only_me() {
        return name == UPDATE && start_updater();
    }
    schtasks(&["/Run".as_ref(), "/TN".as_ref(), name.as_ref()])
}

/// Whether the task `name` is there. The update task may be gone for a moment while it's registered
/// again: where there should be one, it's looked for more than once.
#[cfg(windows)]
pub fn exists(name: &str) -> bool {
    use crate::win::registry::{KEY, number};
    if only_me() {
        return name == UPDATE && own_updater().is_some();
    }
    let there = || schtasks(&["/Query".as_ref(), "/TN".as_ref(), name.as_ref()]);
    there()
        || (name == UPDATE
            && number(KEY, "AdminOnlyFolder") == Some(1)
            && (0..3).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(500));
                there()
            }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every source file below `dir`.
    fn sources(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
        for file in std::fs::read_dir(dir).unwrap().flatten() {
            let path = file.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|kind| kind == "rs" || kind == "cpp" || kind == "h") {
                found.push(path);
            }
        }
    }

    /// A program that registers tasks for itself looks like malware to a virus scanner, and Defender
    /// said so of a nightly's updater. `test-updater.ps1` sees that an update leaves them alone.
    #[test]
    fn only_setup_registers_tasks_and_each_in_one_place() {
        let desktop = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut files = Vec::new();
        for part in ["app/src", "app/cpp", "update/src", "logic/src"] {
            sources(&desktop.join(part), &mut files);
        }
        assert!(files.len() > 100, "{}", files.len());
        // The task for administrator prompts is the user's own doing: it comes with the first phone
        // they let in, after Windows' question, and nowhere else.
        let prompts = "app/src/win/secure_desktop_service.rs";
        let service = std::fs::read_to_string(desktop.join(prompts)).unwrap();
        assert_eq!(service.matches("\"/Create\"").count(), 1);
        assert!(service.contains(r#"["/Create", "/TN", tasks::PROMPTS, "/XML"]"#));
        let elsewhere =
            |file: &&std::path::PathBuf| !file.ends_with("update/src/tasks.rs") && !file.ends_with(prompts);
        for file in files.iter().filter(elsewhere) {
            let text = String::from_utf8_lossy(&std::fs::read(file).unwrap()).to_lowercase();
            // What a test names isn't done by the app.
            let text = text.split("\nmod tests {").next().unwrap();
            for way in ["schtasks", "/create\"", "register-scheduledtask", "itaskservice", "taskscheduler"] {
                assert!(!text.contains(way), "{} has {way}", file.display());
            }
        }
        let own = include_str!("tasks.rs").split("#[cfg(test)]\nmod tests").next().unwrap();
        assert!(!own.contains("/Create"));

        let setup = include_str!("../../installer/nectarlink.nsi");
        assert_eq!(setup.matches("/Create /TN").count(), 1, "in RegisterTask alone");
        let body = |function: &str| {
            let (_, rest) = setup.split_once(&format!("Function {function}\n")).unwrap();
            rest.split_once("FunctionEnd").unwrap().0
        };
        // Both only where they aren't yet: the second is asked once, by the first.
        let (_, first) = body("RegisterFinishTask").split_once("${If} $TasksThere != 1").unwrap();
        let (_, others) = body("RegisterTasks").split_once("${ElseIf} $TasksThere != 1").unwrap();
        assert_eq!(first.matches("!insertmacro RegisterTask ").count(), 1);
        assert_eq!(others.matches("!insertmacro RegisterTask ").count(), 3);
        assert_eq!(setup.matches("!insertmacro RegisterTask ").count(), 4);
    }

    #[test]
    fn only_the_update_task_can_be_started_by_users_and_only_the_other_starts_itself() {
        let updater = Path::new(r"D:\Apps & <more>\Nectarlink\updater\nectarlink-updater-1.exe");
        let update = definition(UPDATE, updater, "--service");
        assert!(update.contains(USERS_MAY_START) && !update.contains("Trigger"));
        assert!(update.contains(
            r#"<Command>"D:\Apps &amp; &lt;more&gt;\Nectarlink\updater\nectarlink-updater-1.exe"</Command><Arguments>--service</Arguments>"#
        ));
        let finish = definition(FINISH, updater, "--finish");
        assert!(finish.contains(ADMINS_ONLY) && !finish.contains(";AU)"));
        assert!(finish.contains("<BootTrigger/><LogonTrigger/>"));
        // Never with more rights than the user who signs in.
        let watch = definition(WATCH, updater, "--watch");
        assert!(watch.contains("<LogonTrigger/>") && !watch.contains("BootTrigger"));
        assert!(watch.contains("LeastPrivilege") && !watch.contains("S-1-5-18"));
        // Never the app itself, which may be another version by then.
        let prompts = definition(PROMPTS, updater, crate::prompts::PROMPTS_ARG);
        assert!(prompts.contains(INTERACTIVE_MAY_START) && !prompts.contains(";AU)"));
        assert!(
            prompts.contains(r"updater\nectarlink-updater-1.exe") && !prompts.contains("nectarlink-desktop")
        );
        assert!(!prompts.contains("Trigger") && prompts.contains("PT1M") && prompts.contains("IgnoreNew"));
        for task in [update, finish, prompts] {
            assert!(task.contains("<UserId>S-1-5-18</UserId>") && task.ends_with("</Task>\r\n"));
            assert_eq!(as_utf16(&task)[..4], [0xFF, 0xFE, b'<', 0]);
        }
    }
}
