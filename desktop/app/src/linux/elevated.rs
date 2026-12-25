// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Running a process with root privileges on Linux via `pkexec` (Polkit).

#![allow(unsafe_code)]

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::Duration,
};

/// Why starting or running the elevated process failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The user dismissed or declined the Polkit prompt (`pkexec` exit status 126).
    Declined,
    Other(String),
}

impl Error {
    #[allow(non_snake_case)]
    pub fn Failed(msg: String) -> Self {
        Self::Other(msg)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Declined => write!(f, "authentication declined"),
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for Error {}

/// A running elevated child process.
#[derive(Debug)]
pub struct Process(Mutex<Child>);

unsafe extern "C" {
    fn geteuid() -> u32;
}

/// Returns `true` if the current process is already running as `root` (`euid == 0`).
pub fn is_elevated() -> bool {
    // SAFETY: `geteuid` is always safe and has no preconditions.
    unsafe { geteuid() == 0 }
}

/// Where `pkexec` is: most distributions, then NixOS.
const PKEXEC: [&str; 3] = ["/usr/bin/pkexec", "/run/wrappers/bin/pkexec", "/bin/pkexec"];
/// The system's own program folders.
const SYSTEM_FOLDERS: [&str; 5] = ["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/run/current-system/sw/bin"];

fn pkexec() -> Result<&'static Path, Error> {
    PKEXEC
        .into_iter()
        .map(Path::new)
        .find(|path| path.is_file())
        .ok_or_else(|| Error::Failed("pkexec not found".into()))
}

/// The system's program called `program` (a full path stays as it is). What
/// runs as root is always the system's, whatever the user's `PATH` puts first.
fn system_program(program: &Path) -> Result<PathBuf, Error> {
    if program.is_absolute() {
        return Ok(program.to_path_buf());
    }
    SYSTEM_FOLDERS
        .into_iter()
        .map(|dir| Path::new(dir).join(program))
        .find(|path| path.is_file())
        .ok_or_else(|| Error::Failed(format!("{} not found", program.display())))
}

/// The command that runs `program` as root.
fn as_root(program: &Path, elevated: bool) -> Result<Command, Error> {
    let program = system_program(program)?;
    if elevated {
        return Ok(Command::new(program));
    }
    let mut command = Command::new(pkexec()?);
    command.arg(program);
    Ok(command)
}

pub fn classify_exit_code(code: Option<i32>, ran_via_pkexec: bool) -> Result<i32, Error> {
    match code {
        Some(126) if ran_via_pkexec => Err(Error::Declined),
        // Not allowed to, no program to ask with, or the program didn't start.
        Some(127) if ran_via_pkexec => Err(Error::Failed("pkexec couldn't run it as root".into())),
        Some(c) => Ok(c),
        None => Ok(1),
    }
}

fn split_params(params: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in params.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Starts `program` with `params` under `pkexec` (or directly when already `root`),
/// without waiting for it to finish.
pub fn start(program: &Path, params: &str) -> Result<Process, Error> {
    let elevated = is_elevated();
    let mut cmd = as_root(program, elevated)?;
    cmd.args(split_params(params)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| Error::Failed(e.to_string()))?;

    if !elevated {
        for _ in 0..10 {
            match child.try_wait() {
                Ok(Some(status)) => {
                    classify_exit_code(status.code(), true)?;
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => return Err(Error::Failed(e.to_string())),
            }
        }
    }

    Ok(Process(Mutex::new(child)))
}

/// Runs `program` with `args` under `pkexec` (or directly when already `root`)
/// and waits for its exit code, returning `Err(Error::Declined)` when the
/// prompt was dismissed.
pub fn run(program: &Path, args: &[&str]) -> Result<i32, Error> {
    let elevated = is_elevated();
    let status = as_root(program, elevated)?.args(args).status().map_err(|e| Error::Failed(e.to_string()))?;
    classify_exit_code(status.code(), !elevated)
}

/// Runs `script` as root in the system's shell, stopping at the first command
/// that fails; `args` are its `$1`, `$2`...
pub fn run_script(script: &str, args: &[&str]) -> Result<i32, Error> {
    let mut all = vec!["-e", "-c", script, "sh"];
    all.extend(args);
    run(Path::new("/bin/sh"), &all)
}

/// Runs `program` with `args` under `pkexec` and waits for its exit code.
pub fn run_elevated(program: &Path, args: &[&str]) -> Result<i32, String> {
    run(program, args).map_err(|e| e.to_string())
}

impl Process {
    /// `None` while the process is still running; `Some(code)` once it has exited.
    pub fn exit_code(&self) -> Option<u32> {
        let mut child = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match child.try_wait() {
            Ok(Some(status)) => Some(status.code().unwrap_or(1) as u32),
            Ok(None) => None,
            Err(_) => Some(1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quoted_and_unquoted_params() {
        let args = split_params("--install-to \"/opt/NectarLink App\" --quiet");
        assert_eq!(args, vec!["--install-to", "/opt/NectarLink App", "--quiet"]);
    }

    #[test]
    fn programs_run_as_root_are_the_systems_own() {
        let sh = system_program(Path::new("sh")).unwrap();
        assert!(SYSTEM_FOLDERS.iter().any(|dir| sh.parent() == Some(Path::new(dir))), "{}", sh.display());
        assert!(system_program(Path::new("nl-no-such-program")).is_err());
        let full = Path::new("/opt/app/program");
        assert_eq!(system_program(full).unwrap(), full);
        // As root already: the program itself, no prompt.
        assert_eq!(as_root(Path::new("sh"), true).unwrap().get_program(), sh.as_os_str());
    }

    #[test]
    fn tells_a_dismissed_prompt_from_one_that_couldnt_run() {
        assert_eq!(classify_exit_code(Some(126), true), Err(Error::Declined));
        assert!(matches!(classify_exit_code(Some(127), true), Err(Error::Other(_))));
        assert_eq!(classify_exit_code(Some(0), true), Ok(0));
        assert_eq!(classify_exit_code(Some(1), true), Ok(1));
        assert_eq!(classify_exit_code(Some(127), false), Ok(127));
    }
}
