// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `nectarlink-updater.exe`: see the library.

// No console window. Nobody reads its output: what it does goes to `update.log`.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;

    use nectarlink_update::{
        installed, older, open, prompts, service, tasks, watch,
        win::{permissions, scope, update_off},
    };

    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let args = match args.split_first() {
        Some((&scope::ONLY_ME_ARG, rest)) => {
            scope::set_only_me();
            rest
        }
        _ => args.as_slice(),
    };
    match args {
        [service::SERVICE_ARG] => service::run_task(),
        [service::ELEVATED_ARG, what, version] => service::run_elevated_ask(what, version),
        [service::ELEVATED_ARG, channel] => service::run_elevated(channel),
        [installed::FINISH_ARG] => installed::finish_here(),
        [installed::FINISH_ARG, "--dir", dir] => installed::finish(dir.as_ref()),
        [
            installed::SWAP_ARG,
            "--dir",
            dir,
            "--to",
            version,
            "--oldest-ok",
            oldest_ok,
            "--admin-only",
            admin_only,
        ] => installed::swap(dir.as_ref(), version, oldest_ok, *admin_only == "1"),
        [installed::REGISTER_ARG, "--dir", dir, "--admin-only", admin_only] => {
            installed::register(dir.as_ref(), *admin_only == "1")
        }
        [tasks::FILES_ARG, "--dir", dir, "--to", folder] => {
            if tasks::write_files(dir.as_ref(), folder.as_ref()).is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        [permissions::ABOVE_ARG, "--dir", dir] => {
            if permissions::path_is_admin_only(dir.as_ref()) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        [older::ASK_ARG, "--dir", dir] => older::ask(dir.as_ref()),
        [open::OPEN_ARG, pid] => open::run(pid.parse().unwrap_or(0), false),
        [open::OPEN_ARG, pid, open::SHOWN_ARG] => open::run(pid.parse().unwrap_or(0), true),
        [prompts::PROMPTS_ARG] => prompts::run(),
        [watch::WATCH_ARG] => watch::run_at_sign_in(),
        [watch::SIGN_IN_ARG] => watch::sign_in(),
        [installed::MAKE_WAY_ARG, "--dir", dir, "--for", why] => installed::make_way(dir.as_ref(), why),
        [update_off::SET_UP_ARG] => match update_off::set_up() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        _ => ExitCode::from(installed::DOESNT_KNOW),
    }
}

/// Only Windows needs it: elsewhere packages update themselves, or the app does.
#[cfg(not(windows))]
fn main() {}
