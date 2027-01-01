// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The phone's folder as Windows really serves it: a sync root made with the app's own code
//! in a temporary folder, filled from a paired test phone, and a second process that deletes
//! and moves things in it as Explorer and other programs do.
//!
//! It runs only when asked to (`NECTARLINK_TEST_SYNC_ROOT=1`, as CI does) and in a process of
//! its own, as the app's core is one per process. The device, and so the sync root's ID, is
//! new each time: a NectarLink that runs beside it has nothing to do with it.

use std::{
    os::windows::process::ExitStatusExt,
    process::{Command, ExitStatus, Stdio},
    time::Instant,
};

use windows::Win32::{
    System::Com::{CLSCTX_ALL, CoCreateInstance},
    UI::Shell::{
        FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NO_UI, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
        IShellItem, SHCreateItemFromParsingName,
    },
};

use super::*;
use crate::folder_sync::tests::Two;

const ASKED: &str = "NECTARLINK_TEST_SYNC_ROOT";
/// What the second process does, and with what.
const DOES: &str = "NECTARLINK_TEST_PROGRAM";
const WITH: &str = "NECTARLINK_TEST_PATH";
const TO: &str = "NECTARLINK_TEST_TO";
const QUIET: Duration = Duration::from_millis(700);

/// What a program does in the phone's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    /// Lists a folder, as opening it does.
    Opens,
    Reads,
    DeletesFile,
    /// Lists and deletes what's in a folder, then the folder (`rd /s`, `Remove-Item`).
    DeletesTree,
    /// `RemoveDirectoryW` alone, without looking into it.
    RemovesFolder,
    Renames,
    /// Gives a file another name, in the same folder or another of the phone's.
    RenamesTo,
    /// `IFileOperation`, which is what Explorer uses.
    ShellDeletes,
    /// The same in a program that isn't Explorer, such as an app's Open window.
    OtherShellDeletes,
    ShellRecycles,
    ShellMoves,
    /// The same for all files in a folder, as when they're all selected.
    ShellRecyclesAll,
    /// Moves a file away and puts another there at once, older than it, as programs do that
    /// keep what they replace.
    Replaces,
    /// Deletes `Sub/b.txt` in a folder and renames `Sub` right after.
    DeletesThenRenames,
}

const ALL: [Does; 14] = [
    Does::Opens,
    Does::Reads,
    Does::DeletesFile,
    Does::DeletesTree,
    Does::RemovesFolder,
    Does::Renames,
    Does::RenamesTo,
    Does::ShellDeletes,
    Does::OtherShellDeletes,
    Does::ShellRecycles,
    Does::ShellMoves,
    Does::ShellRecyclesAll,
    Does::Replaces,
    Does::DeletesThenRenames,
];

/// Not a test of its own: what the second process runs.
#[test]
#[ignore = "run by what_people_do_with_the_phones_folder"]
fn a_program() {
    let Ok(does) = std::env::var(DOES) else { return };
    let does = ALL.into_iter().find(|d| format!("{d:?}") == does).expect("a known thing to do");
    let path = PathBuf::from(std::env::var_os(WITH).unwrap());
    let to = PathBuf::from(std::env::var_os(TO).unwrap_or_default());
    let done: Result<(), String> = match does {
        Does::Opens => std::fs::read_dir(&path).map(|items| for _ in items {}).map_err(|e| e.to_string()),
        Does::Reads => std::fs::read(&path).map(drop).map_err(|e| e.to_string()),
        Does::DeletesFile => std::fs::remove_file(&path).map_err(|e| e.to_string()),
        Does::DeletesTree => std::fs::remove_dir_all(&path).map_err(|e| e.to_string()),
        Does::RemovesFolder => std::fs::remove_dir(&path).map_err(|e| e.to_string()),
        Does::Renames => {
            std::fs::rename(&path, to.join(path.file_name().unwrap())).map_err(|e| e.to_string())
        }
        Does::RenamesTo => std::fs::rename(&path, &to).map_err(|e| e.to_string()),
        Does::ShellDeletes | Does::OtherShellDeletes => shell(&[path], None, FOF_NO_UI),
        Does::ShellRecycles => shell(&[path], None, TO_BIN),
        Does::ShellMoves => shell(&[path], Some(&to), FOF_NO_UI),
        Does::ShellRecyclesAll => {
            let all: Vec<PathBuf> = std::fs::read_dir(&path).unwrap().map(|f| f.unwrap().path()).collect();
            shell(&all, None, TO_BIN)
        }
        Does::Replaces => replace(&path, &to).map_err(|e| e.to_string()),
        Does::DeletesThenRenames => std::fs::remove_file(path.join("Sub").join("b.txt"))
            .and_then(|()| std::fs::rename(path.join("Sub"), path.join("Renamed")))
            .map_err(|e| e.to_string()),
    };
    if let Err(e) = done {
        println!("REFUSED: {e}");
        std::process::exit(3);
    }
}

const TO_BIN: FILEOPERATION_FLAGS =
    FILEOPERATION_FLAGS(FOF_NO_UI.0 | FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0);

fn replace(path: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(path, to.join(path.file_name().unwrap()))?;
    let mut new = std::fs::File::create_new(path)?;
    std::io::Write::write_all(&mut new, b"replacement")?;
    new.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
}

/// Deletes `paths`, or moves them into the folder `to`, as Explorer does.
fn shell(paths: &[PathBuf], to: Option<&Path>, flags: FILEOPERATION_FLAGS) -> Result<(), String> {
    let item = |path: &Path| -> windows::core::Result<IShellItem> {
        // SAFETY: a valid string, in an apartment.
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None) }
    };
    platform::with_com(|| -> windows::core::Result<bool> {
        // SAFETY: called in an apartment, with interfaces that live until the end of the block.
        unsafe {
            let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            operation.SetOperationFlags(flags)?;
            for path in paths {
                match to {
                    Some(to) => operation.MoveItem(&item(path)?, &item(to)?, PCWSTR::null(), None)?,
                    None => operation.DeleteItem(&item(path)?, None)?,
                }
            }
            operation.PerformOperations()?;
            Ok(operation.GetAnyOperationsAborted()?.as_bool())
        }
    })
    .map_err(|e| e.to_string())
    .and_then(|aborted| if aborted { Err("aborted".into()) } else { Ok(()) })
}

/// Runs `command` for a minute and a half at most: how it ended and what it said.
fn run(command: &mut Command) -> (ExitStatus, String) {
    let log = tempfile::NamedTempFile::new().unwrap();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(log.reopen().unwrap())
        .stderr(log.reopen().unwrap())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(90) {
            let _ = child.kill();
            let _ = child.wait();
            break ExitStatus::from_raw(1460); // ERROR_TIMEOUT
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    (status, std::fs::read_to_string(log.path()).unwrap_or_default())
}

/// What's in a folder, a word for each item: `a.txt=text`, `a.txt~3` for one with three
/// bytes still only on the phone, `Sub/` and then what's in it, or `Sub/?` for a folder
/// nobody opened. `gone` when it isn't there, and `!` with why for one Windows can't say anything
/// about. `placeholders`: whether there may be any.
fn words(path: &Path, placeholders: bool) -> String {
    let _sees = SeesPlaceholders::here();
    let unread = |path: &Path| {
        if never_opened(path) { "?".to_owned() } else { format!("!({})", state_of(path)) }
    };
    fn walk(
        path: &Path,
        rel: &str,
        placeholders: bool,
        unread: &dyn Fn(&Path) -> String,
        words: &mut Vec<String>,
    ) {
        for child in std::fs::read_dir(path).into_iter().flatten().flatten() {
            let rel = format!("{rel}{}", child.file_name().to_string_lossy());
            let path = child.path();
            let is_dir = child.file_type().is_ok_and(|kind| kind.is_dir());
            let odd = !placeholders && placeholder_state(&path).is_some_and(is_placeholder);
            let odd = if odd { "!placeholder" } else { "" };
            if is_dir && !listed_here(&path) {
                words.push(format!("{rel}/{}{odd}", unread(&path)));
            } else if is_dir {
                words.push(format!("{rel}/{odd}"));
                walk(&path, &format!("{rel}/"), placeholders, unread, words);
            } else if file_data_at(&path) == FileData::OnPhone {
                words.push(format!("{rel}~{}{odd}", child.metadata().map_or(0, |data| data.len())));
            } else {
                let text = std::fs::read_to_string(&path).unwrap_or_else(|e| format!("({e})"));
                words.push(format!("{rel}={text}{odd}"));
            }
        }
    }
    if std::fs::symlink_metadata(path).is_err() {
        return "gone".into();
    }
    if !listed_here(path) {
        return unread(path);
    }
    let mut found = Vec::new();
    walk(path, "", placeholders, &unread, &mut found);
    found.sort();
    found.join(" ")
}

/// What Windows says about a file or folder, or why it says nothing.
fn state_of(path: &Path) -> String {
    match look_up(path) {
        Ok((attributes, tag)) => {
            // SAFETY: plain values read by FindFirstFileW.
            let state = unsafe { CfGetPlaceholderStateFromAttributeTag(attributes, tag) };
            format!("attributes {attributes:#x}, tag {tag:#x}, state {:#x}", state.0)
        }
        Err(e) => format!("{e}"),
    }
}

/// What `look` finds, once it's what's `wanted` or 15 seconds are over.
fn once(wanted: &str, look: impl Fn() -> String) -> String {
    let start = Instant::now();
    loop {
        let found = look();
        if found == wanted || start.elapsed() > Duration::from_secs(15) {
            return found;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The sync root, which goes with whatever is in it, however the test ends.
struct Registered {
    root: Arc<ActiveRoot>,
}

impl Registered {
    fn new(device: DeviceId, path: &Path) -> Self {
        platform::with_com(|| register_and_connect(device, "Test phone", path, true)).unwrap();
        Registered { root: get_active_root(&device).unwrap() }
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        shutdown();
        platform::with_com(|| {
            if let Err(e) = StorageProviderSyncRootManager::Unregister(&sync_root_id(self.root.device)) {
                println!("the sync root is still registered: {e}");
            }
        });
        let _ = std::fs::remove_dir_all(&self.root.root_path);
    }
}

fn is_registered(device: DeviceId, path: &Path) -> bool {
    let id = sync_root_id(device).to_string_lossy();
    let folder = registered_roots().into_iter().find(|root| root.0 == id).map(|root| root.1);
    assert!(folder.as_deref().is_none_or(|folder| folder == path), "{folder:?}");
    folder.is_some()
}

/// Everything one run needs. Each case has a folder of its own on the phone.
struct Pc {
    registered: Registered,
    two: Two,
    /// The phone's storage, in the form that takes any name.
    phone: PathBuf,
    /// Where things are moved to, on the same drive.
    out: PathBuf,
    /// This program by Explorer's name, which is how the app tells it.
    explorer: PathBuf,
    case: String,
    failed: Vec<String>,
}

impl Pc {
    fn root(&self) -> &Arc<ActiveRoot> {
        &self.registered.root
    }

    /// Starts a case: the phone has `files` in the case's folder, which shows here unopened.
    fn case(&mut self, name: &str, files: &[(&str, &str)]) {
        self.case = name.replace(' ', "-");
        println!("--- {name}");
        std::fs::create_dir_all(self.phone.join(&self.case)).unwrap();
        for (rel, text) in files {
            self.on_phone(rel, text);
        }
        core_host::host().runtime.block_on(refresh_folder(self.root().clone(), ""));
        self.is_here("?");
    }

    /// The phone's file is this now, and nobody told the PC.
    fn on_phone(&self, rel: &str, text: &str) {
        let path = self.phone.join(&self.case).join(rel.replace('/', "\\"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn at(&self, rel: &str) -> PathBuf {
        let folder = self.root().root_path.join(&self.case);
        if rel.is_empty() { folder } else { folder.join(rel.replace('/', "\\")) }
    }

    fn check(&mut self, what: &str, found: &str, wanted: &str) {
        let good = found == wanted;
        println!("    {} {what}: {found:?}", if good { "ok  " } else { "FAIL" });
        if !good {
            self.failed.push(format!("{}: {what} is {found:?}, not {wanted:?}", self.case));
        }
    }

    fn does(&self, does: Does, path: &Path, to: &Path) -> Result<(), String> {
        let test = format!("{}::a_program", module_path!().split_once("::").unwrap().1);
        let start = Instant::now();
        // What the shell does, Explorer does, but for `OtherShellDeletes`.
        let shell = format!("{does:?}").starts_with("Shell");
        let program = if shell { self.explorer.clone() } else { std::env::current_exe().unwrap() };
        let (status, said) = run(Command::new(program)
            .args(["--ignored", "--exact", "--nocapture", &test])
            .env(DOES, format!("{does:?}"))
            .env(WITH, path)
            .env(TO, to));
        let said: Vec<&str> = said.lines().filter(|line| line.contains("REFUSED")).collect();
        println!("    {does:?} in {} ms: {status} {}", start.elapsed().as_millis(), said.join(" "));
        if status.success() { Ok(()) } else { Err(format!("{status} {}", said.join(" "))) }
    }

    /// A program does something with `rel` that has to work.
    fn done(&mut self, does: Does, rel: &str) {
        let (path, out) = (self.at(rel), self.out.clone());
        if let Err(e) = self.does(does, &path, &out) {
            self.failed.push(format!("{}: {does:?} {rel} failed: {e}", self.case));
        }
        self.settle(QUIET);
    }

    /// The same for something that Windows has to refuse. The app reads what was refused
    /// again a second later.
    fn refused(&mut self, does: Does, rel: &str) {
        let (path, out) = (self.at(rel), self.out.clone());
        if self.does(does, &path, &out).is_ok() {
            println!("    FAIL it wasn't refused");
            self.failed.push(format!("{}: {does:?} {rel} wasn't refused", self.case));
        }
        self.settle(QUIET + Duration::from_secs(1));
    }

    /// A program gives `from` the name `to`, which has to work.
    fn renames(&mut self, from: &str, to: &str) {
        let (path, new) = (self.at(from), self.at(to));
        if let Err(e) = self.does(Does::RenamesTo, &path, &new) {
            self.failed.push(format!("{}: {from} couldn't be renamed: {e}", self.case));
        }
        self.settle(QUIET);
    }

    /// Opens the case's folder and each in `folders`, and downloads `files`.
    fn opens(&mut self, folders: &[&str], files: &[&str]) {
        // One the phone kept is back a second after the last delete in it.
        let folder = self.at("");
        once("here", || if folder.exists() { "here" } else { "gone" }.to_owned());
        for (does, rels) in [(Does::Opens, [&[""][..], folders].concat()), (Does::Reads, files.to_vec())] {
            for rel in rels {
                let path = self.at(rel);
                if let Err(e) = self.does(does, &path, Path::new("")) {
                    self.failed.push(format!("{}: {does:?} {rel} failed: {e}", self.case));
                }
            }
        }
        self.settle(QUIET);
    }

    /// Waits until the app has had nothing left to do in the folder for `quiet_for`.
    fn settle(&mut self, quiet_for: Duration) {
        let root = self.root().clone();
        let (start, mut quiet) = (Instant::now(), Instant::now());
        while quiet.elapsed() < quiet_for {
            let busy = !root.deletes.is_empty()
                || !lock(&root.removing).is_empty()
                || !lock(&root.uploads).active.is_empty()
                || lock(&root.tending).is_running()
                // Catching up with a phone that's back reads every folder once.
                || lock(&root.refreshing).0;
            if busy {
                quiet = Instant::now();
            }
            if start.elapsed() > Duration::from_secs(60) {
                println!("    FAIL still busy after a minute");
                self.failed.push(format!("{}: still busy after a minute", self.case));
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// How often the app did `what` with something of this case.
    fn told(&self, what: &str) -> usize {
        lock(&TOLD).iter().filter(|(did, rel)| did == what && is_within(rel, &self.case)).count()
    }

    /// Once all is done, nothing of this case is read or sent again.
    fn stays_quiet(&mut self) {
        self.settle(Duration::from_secs(1));
        // A folder that changed twice is read once more, after a pause.
        once("none", || if lock(&REREADS).0.is_empty() { "none" } else { "folders to read" }.to_owned());
        self.settle(Duration::from_secs(1));
        let before = lock(&TOLD).len();
        std::thread::sleep(Duration::from_secs(5));
        let again: Vec<String> = lock(&TOLD)[before..]
            .iter()
            .filter(|(_, rel)| is_within(rel, &self.case))
            .map(|(what, rel)| format!("{what} {rel}"))
            .collect();
        self.check("done again", &again.join(", "), "");
    }

    /// Prints what Windows and what the app say about a file.
    fn says(&self, when: &str, rel: &str) {
        let path = self.at(rel);
        let windows = look_into(&path).map(|(info, _)| info.in_sync);
        println!(
            "    {when}: Windows says in sync {windows:?}, the app {:?}; {:?}, {:?}",
            local_state(&path),
            file_stamp(&path),
            file_data_at(&path)
        );
    }

    /// Whether `rel` counts as the phone's copy, as it does once it was sent.
    fn is_in_sync(&mut self, rel: &str) {
        let path = self.at(rel);
        let state = once("Mirror", || format!("{:?}", local_state(&path)));
        self.check(rel, &state, "Mirror");
    }

    /// Shows a file of the phone's here as 0.1.7 did, which left out only names Windows
    /// can't have, and notes it as the app does when it starts.
    fn shows_as_before(&self, rel: &str) {
        let path = format!("{}/{rel}", self.case);
        let there = phone_version(&self.two.pc, self.two.phone_id, &path);
        let there = core_host::host().runtime.block_on(there).unwrap().unwrap();
        let entry =
            StorageEntry { name: rel.to_owned(), size: there.size, modified: there.modified, is_dir: false };
        let (name, folder) = (to_wide_null(rel), wide_path(&self.at("")));
        // It carried the path then.
        let mut infos = [build_placeholder_create_info(&entry, &name, path.as_bytes())];
        // SAFETY: folder is null-terminated; name, path and infos stay alive for the call.
        unsafe {
            CfCreatePlaceholders(
                PCWSTR(folder.as_ptr()),
                &mut infos,
                windows::Win32::Storage::CloudFilters::CF_CREATE_FLAG_NONE,
                None,
            )
        }
        .unwrap();
        note_shown(self.root(), &self.case);
    }

    fn is_here(&mut self, wanted: &str) {
        let folder = self.at("");
        let found = once(wanted, || words(&folder, true));
        if found != wanted {
            println!("    the folder: {}, {:?}", state_of(&folder), space::pin_at(&folder));
            println!(
                "    the app: {:?}, may download: {}",
                lock(&self.root().tending),
                space::may_download(self.root())
            );
        }
        self.check("here", &found, wanted);
    }

    fn phone_has(&mut self, wanted: &str) {
        let folder = self.phone.join(&self.case);
        let found = once(wanted, || words(&folder, false));
        self.check("phone", &found, wanted);
    }

    /// What's in the phone's trash beside the case's folder, and empties that.
    fn trash_has(&mut self, wanted: &str) {
        let trash = || -> Vec<PathBuf> {
            let there = std::fs::read_dir(&self.phone).unwrap().flatten().map(|entry| entry.path());
            there
                .filter(|path| path.file_name().unwrap().to_string_lossy().starts_with(".trashed-"))
                .collect()
        };
        let found = once(wanted, || {
            let texts = trash().into_iter().map(|path| std::fs::read_to_string(path).unwrap_or_default());
            let mut texts: Vec<String> = texts.collect();
            texts.sort();
            texts.join(" ")
        });
        for path in trash() {
            std::fs::remove_file(path).unwrap();
        }
        self.check("phone's trash", &found, wanted);
    }

    /// What was moved out, which has to be plain files, and clears it away.
    fn out_has(&mut self, wanted: &str) {
        let found = words(&self.out, false);
        self.check("moved out", &found, wanted);
        std::fs::remove_dir_all(&self.out).unwrap();
        std::fs::create_dir(&self.out).unwrap();
    }

    /// Restores `rel` from the Recycle Bin with the Bin's own command.
    fn restores(&mut self, rel: &str) {
        let path = self.at(rel);
        let (status, said) = run(powershell(RESTORE).env(WITH, &path));
        println!("    restored: {status} {}", said.trim());
        if !status.success() {
            self.failed.push(format!("{}: {rel} wasn't restored: {}", self.case, said.trim()));
        }
        self.settle(QUIET);
    }
}

fn powershell(script: &str) -> Command {
    let mut command = Command::new("powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-Sta", "-Command", script]);
    command
}

/// Exit code 4: nothing of that name in the Bin.
const RESTORE: &str = r#"
$path = $env:NECTARLINK_TEST_PATH
$bin = (New-Object -ComObject Shell.Application).Namespace(10)
$item = $bin.Items() | Where-Object {
    $_.ExtendedProperty('System.Recycle.DeletedFrom') -eq (Split-Path $path) -and
    $_.ExtendedProperty('System.ItemNameDisplay') -like ([IO.Path]::GetFileNameWithoutExtension($path) + '*') }
if (-not $item) { "not in the Recycle Bin, which has:"; $bin.Items() | ForEach-Object { $_.ExtendedProperty('System.Recycle.DeletedFrom') + ' ' + $_.Name }; exit 4 }
@($item)[0].InvokeVerb('undelete')
foreach ($i in 1..100) { if (Test-Path -LiteralPath $path) { exit 0 }; Start-Sleep -Milliseconds 100 }
"it didn't come back"; exit 5
"#;

/// Empties the Bin of what this test put there, and of nothing else.
const CLEAR_BIN: &str = r#"
$root = $env:NECTARLINK_TEST_PATH
(New-Object -ComObject Shell.Application).Namespace(10).Items() |
    Where-Object { "$($_.ExtendedProperty('System.Recycle.DeletedFrom'))".StartsWith($root) } |
    ForEach-Object {
        $held = $_.Path
        Remove-Item -LiteralPath $held -Recurse -Force
        Remove-Item -LiteralPath (Join-Path (Split-Path $held) ((Split-Path $held -Leaf) -replace '^\$R', '$$I')) -Force
    }
"#;

#[test]
#[ignore = "registers a sync root with Windows, in a process of its own"]
fn what_people_do_with_the_phones_folder() {
    assert_eq!(std::env::var(ASKED).as_deref(), Ok("1"), "set {ASKED}=1 to run this");
    if !cloud_files_available() {
        println!("::warning title=The phone's folder wasn't tested::This Windows has no Cloud Files API.");
        return;
    }
    {
        use tracing_subscriber::{EnvFilter, fmt, prelude::*};
        let ours = EnvFilter::new("off,nectarlink_desktop=debug");
        tracing_subscriber::registry().with(fmt::layer().with_ansi(false)).with(ours).init();
    }
    let temp = tempfile::Builder::new().prefix("nectarlink-folder-test-").tempdir().unwrap();
    // The long form of each name, as Windows reports it, without the `\\?\`.
    let base = PathBuf::from(normalize_win_path(&temp.path().canonicalize().unwrap()));
    let two = core_host::start_for_test(base.join("data"), async {
        let two = Two::start().await;
        (two.pc.clone(), two)
    });
    let device = two.phone_id;
    // What the app does with the core's events, for this folder.
    let mut events = two.pc.events();
    core_host::spawn(async move {
        while let Ok(event) = events.recv().await {
            if matches!(event, NodeEvent::StorageChanged { .. }) {
                on_event(&event);
            }
        }
    });
    let out = base.join("Desktop");
    std::fs::create_dir(&out).unwrap();
    let phone = two.phone_root.path().canonicalize().unwrap();
    *active_roots() = Some(HashMap::new());
    let folder = base.join("Test phone");
    let registered = Registered::new(device, &folder);
    assert!(is_registered(device, &folder));
    let explorer = base.join("explorer.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &explorer).unwrap();
    let mut pc = Pc { registered, two, phone, out, explorer, case: String::new(), failed: Vec::new() };

    copies(&mut pc);
    edits(&mut pc);
    renames(&mut pc);
    lists_by_itself(&mut pc);
    deletes(&mut pc);
    recycles(&mut pc);
    moves(&mut pc);
    photos(&mut pc);
    at_once(&mut pc);
    // The runner's drive may have less free than files that are kept leave.
    *lock(&space::PRETEND_FREE) = Some(1 << 40);
    space(&mut pc);
    kept_and_changed(&mut pc);
    card(&mut pc);
    deleted_on_the_phone(&mut pc);
    saved_while_closed(&mut pc);
    renamed_and_turned_off(&mut pc);

    let Pc { registered, two, failed, .. } = pc;
    let (status, said) = run(powershell(CLEAR_BIN).env(WITH, &base));
    println!("cleared the Bin: {status} {}", said.trim());
    drop(registered);
    core_host::host().runtime.block_on(two.stop());
    assert!(!is_registered(device, &folder), "the sync root is gone");
    assert!(!folder.exists(), "and its folder");
    assert!(failed.is_empty(), "{} failed:\n{}", failed.len(), failed.join("\n"));
}

/// A folder with a file that's downloaded, one that isn't, and the same in a folder in it.
const MIXED: &[(&str, &str)] =
    &[("a.txt", "a"), ("cloud.txt", "cloud"), ("Sub/b.txt", "bb"), ("Sub/cloud.txt", "cloud2")];
/// A name NTFS takes and no Windows program does, so the PC leaves it out.
const CANT_SHOW: &str = "Call.";

/// Programs save a file they opened from the phone's folder, in place as Notepad does.
fn edits(pc: &mut Pc) {
    what_windows_says_of_a_journal_number(pc);

    pc.case("a downloaded file edited here", &[("a.txt", "old")]);
    pc.opens(&[], &["a.txt"]);
    // The second time with as many bytes.
    for (n, text) in ["changed", "another"].into_iter().enumerate() {
        std::fs::write(pc.at("a.txt"), text).unwrap();
        pc.phone_has(&format!("a.txt={text}"));
        pc.is_in_sync("a.txt");
        pc.stays_quiet();
        let sent = pc.told("sent").to_string();
        pc.check("sent", &sent, &(n + 1).to_string());
    }

    for only_appends in [true, false] {
        kept_open(pc, only_appends);
    }
    never_touched(pc);

    // Saved again while the first save is on its way. The same size, so only the content tells.
    const SIZE: usize = 24 << 20;
    pc.case("saved again while it's sent", &[("big.bin", "old")]);
    pc.opens(&[], &["big.bin"]);
    let (path, there) = (pc.at("big.bin"), pc.phone.join(&pc.case).join("big.bin"));
    std::fs::write(&path, vec![b'1'; SIZE]).unwrap();
    once("1", || pc.told("sending").to_string());
    let first_is_out = pc.told("sent") > 0;
    std::fs::write(&path, vec![b'2'; SIZE]).unwrap();
    println!("    the second save came {} the first was sent", if first_is_out { "after" } else { "before" });
    let has = once("the second", || match std::fs::read(&there) {
        Ok(data) if data.len() == SIZE && data.iter().all(|byte| *byte == b'2') => "the second".into(),
        Ok(data) => format!("{} bytes, not all of the second", data.len()),
        Err(e) => e.to_string(),
    });
    pc.check("the phone's", &has, "the second");
    pc.is_in_sync("big.bin");
    pc.stays_quiet();
    let kept = std::fs::read(&path).unwrap().iter().all(|byte| *byte == b'2');
    pc.check("here", if kept { "the second" } else { "something else" }, "the second");
}

/// A file that only has another name isn't sent again, nor downloaded for that.
fn renames(pc: &mut Pc) {
    pc.case(
        "files renamed",
        &[("a.txt", "a"), ("cloud.txt", "cloud"), ("mine.txt", "old"), ("Sub/b.txt", "b")],
    );
    pc.opens(&["Sub"], &["a.txt", "mine.txt"]);
    // This one was sent from here.
    std::fs::write(pc.at("mine.txt"), "mine").unwrap();
    pc.phone_has("Sub/ Sub/b.txt=b a.txt=a cloud.txt=cloud mine.txt=mine");
    pc.is_in_sync("mine.txt");
    pc.stays_quiet();
    let sent = pc.told("sending");
    pc.renames("a.txt", "a2.txt");
    pc.renames("cloud.txt", "cloud2.txt");
    pc.renames("mine.txt", "mine2.txt");
    // Twice in a row, and into another folder.
    pc.renames("a2.txt", "a3.txt");
    pc.renames("a3.txt", "Sub/a4.txt");
    let all = "Sub/ Sub/a4.txt=a Sub/b.txt=b cloud2.txt=cloud mine2.txt=mine";
    pc.phone_has(all);
    pc.is_here("Sub/ Sub/a4.txt=a Sub/b.txt~1 cloud2.txt~5 mine2.txt=mine");
    for rel in ["Sub/a4.txt", "cloud2.txt", "mine2.txt"] {
        pc.is_in_sync(rel);
    }
    pc.stays_quiet();
    let again = pc.told("sending") - sent;
    pc.check("sent again", &again.to_string(), "0");

    // Written to right after, with the size and the date it had: that goes.
    pc.case("a file renamed and changed at once", &[("a.txt", "old")]);
    pc.opens(&[], &["a.txt"]);
    let (from, to) = (pc.at("a.txt"), pc.at("b.txt"));
    let date = std::fs::metadata(&from).unwrap().modified().unwrap();
    if let Err(e) = pc.does(Does::RenamesTo, &from, &to) {
        pc.failed.push(format!("{}: {e}", pc.case));
    }
    let file = std::fs::File::options().write(true).open(&to).unwrap();
    std::io::Write::write_all(&mut &file, b"new").unwrap();
    file.set_modified(date).unwrap();
    drop(file);
    pc.phone_has("b.txt=new");
    pc.is_here("b.txt=new");
    pc.stays_quiet();
}

/// A program keeps a file open and writes to it more than once. Windows still calls it in sync when
/// it was opened only to append, as logs are: the app's own record tells.
fn kept_open(pc: &mut Pc, only_appends: bool) {
    let how = if only_appends { "to append only" } else { "to read and write" };
    let open = |path: &Path| {
        let mut options = std::fs::File::options();
        if only_appends {
            return options.append(true).open(path).unwrap();
        }
        let mut file = options.read(true).write(true).open(path).unwrap();
        std::io::Seek::seek(&mut file, std::io::SeekFrom::End(0)).unwrap();
        file
    };
    let write = |file: &mut std::fs::File, text: &[u8]| {
        std::io::Write::write_all(file, text).unwrap();
        file.sync_all().unwrap();
    };

    pc.case(&format!("a file kept open {how}"), &[("a.txt", "old"), ("cloud.txt", "old")]);
    pc.opens(&[], &["a.txt"]);
    let path = pc.at("a.txt");
    let mut file = open(&path);
    pc.says("opened", "a.txt");
    write(&mut file, b" one");
    pc.says("written", "a.txt");
    pc.phone_has("a.txt=old one cloud.txt=old");
    pc.stays_quiet();
    pc.says("sent", "a.txt");
    // More can come at any time.
    let state = format!("{:?}", local_state(&path));
    pc.check("a.txt, still open,", &state, "NeedsUpload");
    write(&mut file, b" two");
    drop(file);
    pc.says("written and closed", "a.txt");
    pc.phone_has("a.txt=old one two cloud.txt=old");
    pc.is_in_sync("a.txt");
    pc.stays_quiet();
    pc.says("settled", "a.txt");

    // Closed later, with nothing more written.
    let mut file = open(&path);
    write(&mut file, b" three");
    pc.phone_has("a.txt=old one two three cloud.txt=old");
    pc.stays_quiet();
    pc.says("sent", "a.txt");
    drop(file);
    pc.says("closed", "a.txt");
    pc.is_in_sync("a.txt");
    pc.stays_quiet();
    pc.phone_has("a.txt=old one two three cloud.txt=old");

    // The phone's file isn't shown over what didn't go out yet.
    write(&mut open(&path), b" four");
    pc.says("written, not sent", "a.txt");
    let shown = show_version(&path, PhoneVersion { size: 9, modified: 1_900_000_000_000 }, None);
    pc.check("another version", &format!("{shown:?}"), "Err(Kept)");
    pc.phone_has("a.txt=old one two three four cloud.txt=old");
    pc.is_in_sync("a.txt");

    // One that isn't downloaded yet.
    write(&mut open(&pc.at("cloud.txt")), b" more");
    pc.says("written, never opened", "cloud.txt");
    pc.phone_has("a.txt=old one two three four cloud.txt=old more");
    pc.is_in_sync("cloud.txt");
    pc.stays_quiet();
}

/// Whatever version showed or sent them and whatever became of their dates, files that nobody
/// wrote to are never sent, also not by the look for unsent ones at each start.
fn never_touched(pc: &mut Pc) {
    const HOUR: u64 = 3600;
    // Sets a file's date without opening it to write, as programs do that keep or restore dates.
    let set_date = |path: &Path, date: std::time::SystemTime| {
        use std::os::windows::fs::OpenOptionsExt;
        let file = std::fs::File::options().access_mode(FILE_WRITE_ATTRIBUTES.0).open(path).unwrap();
        file.set_modified(date).unwrap();
    };
    let set_there = |path: &Path, date: std::time::SystemTime| {
        std::fs::File::options().write(true).open(path).unwrap().set_modified(date).unwrap();
    };
    // Not on a whole second.
    let date = std::time::UNIX_EPOCH + Duration::from_millis(1_700_000_001_123);
    let rounded = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let hours = |n: u64| Duration::from_secs(n * HOUR);
    // What the phone gives as the date of a file that's here with `date`, sent by a Nightly.
    let sent = [
        ("sent-second.txt", rounded + Duration::from_secs(1)),
        ("sent-fat.txt", rounded),
        ("sent-fat-up.txt", rounded + Duration::from_secs(2)),
        ("sent-zone-back.txt", rounded - hours(5)),
        ("sent-zone-on.txt", rounded + hours(5)),
        ("sent-later.txt", date + hours(48)),
    ];
    let own = ["by-0.1.7.txt", "by-nightly.txt", "by-now.txt", "set-back.txt", "set-on.txt"];
    let mut files: Vec<(&str, &str)> = own.iter().map(|name| (*name, "text")).collect();
    files.extend(sent.iter().map(|(name, _)| (*name, "text")));
    pc.case("files nobody touched", &files);
    let there = pc.phone.join(&pc.case);
    for (name, _) in &files {
        set_there(&there.join(name), date);
    }
    let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    pc.opens(&[], &names);
    read_again(pc);

    let noted = |pc: &Pc, name: &str, identity: &[u8]| {
        let handle = open_placeholder(&pc.at(name), false).unwrap();
        // SAFETY: handle is open with write access; identity is valid for the call.
        unsafe {
            CfUpdatePlaceholder(
                handle,
                None,
                Some(identity.as_ptr().cast()),
                identity.len() as u32,
                None,
                CF_UPDATE_FLAG_MARK_IN_SYNC,
                None,
                None,
            )
        }
        .unwrap();
        // SAFETY: handle came from CreateFileW.
        let _ = unsafe { CloseHandle(handle) };
    };
    let version = |path: &Path| version_here(&std::fs::metadata(path).unwrap());
    let path = format!("{}/by-0.1.7.txt", pc.case);
    noted(pc, "by-0.1.7.txt", path.as_bytes());
    noted(pc, "by-nightly.txt", &identity_of(Some(version(&there.join("by-nightly.txt")))));
    for (name, on_phone) in sent {
        set_there(&there.join(name), on_phone);
        noted(pc, name, &identity_of(Some(version(&there.join(name)))));
    }
    set_date(&pc.at("set-back.txt"), date - hours(24 * 365));
    set_date(&pc.at("set-on.txt"), date + hours(24 * 365));

    read_again(pc);
    core_host::spawn(send_unsent(pc.root().clone()));
    pc.stays_quiet();
    let unsent = unsent_items(&pc.root().root_path);
    let unsent: Vec<&String> = unsent.iter().filter(|rel| is_within(rel, &pc.case)).collect();
    pc.check("unsent", &format!("{unsent:?}"), "[]");
    pc.check("sent", &pc.told("sending").to_string(), "0");
    for name in &names {
        let (path, name) = (pc.at(name), *name);
        let state = format!("{:?} {:?}", local_state(&path), file_data_at(&path));
        pc.check(name, &state, "Mirror Here");
    }

    // Appended to, each goes. Of those shown by 0.1.7 nobody knows more than Windows does.
    for name in &names {
        let mut file = std::fs::File::options().append(true).open(pc.at(name)).unwrap();
        std::io::Write::write_all(&mut file, b" more").unwrap();
    }
    pc.says("appended to", "by-0.1.7.txt");
    let mut wanted: Vec<String> = names
        .iter()
        .map(|name| match *name {
            "by-0.1.7.txt" => format!("{name}=text"),
            _ => format!("{name}=text more"),
        })
        .collect();
    wanted.sort();
    pc.phone_has(&wanted.join(" "));
    pc.stays_quiet();
}

/// Prints what Windows answers when a file edited in place is marked as in sync with its place in
/// the journal, as the app did up to the 0.1.8 Nightlies, and without. Nothing depends on it.
fn what_windows_says_of_a_journal_number(pc: &mut Pc) {
    for with_number in [true, false] {
        let name = if with_number { "marked with a journal number" } else { "marked without one" };
        pc.case(name, &[("a.txt", "old")]);
        pc.opens(&[], &["a.txt"]);
        let path = pc.at("a.txt");
        // Within the moment the app waits for more changes.
        std::fs::write(&path, "changed").unwrap();
        let before = file_stamp(&path).unwrap();
        let handle = open_placeholder(&path, false).unwrap();
        let (opened, identity) = (stamp_of(handle), identity_of(None));
        let mut usn = before.usn;
        let given = with_number.then_some(std::ptr::from_mut(&mut usn));
        // SAFETY: handle is open with write access; identity and usn are valid for the call.
        let answer = unsafe {
            CfUpdatePlaceholder(
                handle,
                None,
                Some(identity.as_ptr().cast()),
                identity.len() as u32,
                None,
                CF_UPDATE_FLAG_MARK_IN_SYNC,
                given,
                None,
            )
        };
        // SAFETY: handle came from CreateFileW.
        let _ = unsafe { CloseHandle(handle) };
        let code = answer.as_ref().map_or_else(|e| code_text(e.code()), |()| "taken".into());
        println!(
            "    PROBE {name}: {code}; the file at {before:?}, opened {opened:?}, the number after {usn}"
        );
        println!("    PROBE after it: {:?}, {:?}", file_stamp(&path), local_state(&path));
        pc.settle(QUIET);
    }
}

fn copies(pc: &mut Pc) {
    let now = || if moving::copying() { "copying" } else { "quiet" };
    pc.case("an update waits for a copy", &[("a.txt", "a")]);
    pc.check("before", now(), "quiet");
    pc.opens(&[], &["a.txt"]);
    pc.check("after", now(), "copying");
}

/// Whether Windows asks the phone when this process lists a folder nobody opened. Only said: the
/// app fills such a folder itself ([`read_unopened`]), whatever Windows does.
fn lists_by_itself(pc: &mut Pc) {
    pc.case("a folder this process opens", MIXED);
    let folder = pc.at("");
    let found = std::fs::read_dir(&folder).map(|items| items.flatten().count());
    println!("    listed in this process: {found:?}, then {}", state_of(&folder));
    let (root, case) = (pc.root().clone(), pc.case.clone());
    let read = core_host::host().runtime.block_on(read_unopened(&root, &case));
    pc.check("filled", if read { "yes" } else { "no" }, "yes");
    pc.is_here("Sub/? a.txt~1 cloud.txt~5");
}

fn deletes(pc: &mut Pc) {
    pc.case("edited on the phone, which says so", &[("a.txt", "a"), ("cloud.txt", "cloud")]);
    pc.opens(&[], &["a.txt"]);
    pc.on_phone("a.txt", "edited");
    pc.on_phone("cloud.txt", "edited2");
    core_host::spawn(reread_changed(pc.root().clone(), pc.case.clone()));
    pc.is_here("a.txt~6 cloud.txt~7");
    pc.opens(&[], &["a.txt", "cloud.txt"]);
    pc.is_here("a.txt=edited cloud.txt=edited2");

    for does in [Does::DeletesFile, Does::ShellDeletes] {
        pc.case(&format!("files, {does:?}"), &[("a.txt", "a"), ("cloud.txt", "cloud"), ("stays.txt", "s")]);
        pc.opens(&[], &["a.txt"]);
        pc.is_here("a.txt=a cloud.txt~5 stays.txt~1");
        pc.done(does, "a.txt");
        pc.done(does, "cloud.txt");
        pc.phone_has("stays.txt=s");
        pc.is_here("stays.txt~1");

        pc.case(&format!("edited on the phone, {does:?}"), &[("a.txt", "a"), ("cloud.txt", "cloud")]);
        pc.opens(&[], &["a.txt"]);
        pc.on_phone("a.txt", "edited");
        pc.on_phone("cloud.txt", "edited2");
        pc.done(does, "a.txt");
        pc.done(does, "cloud.txt");
        pc.phone_has("a.txt=edited cloud.txt=edited2");
        pc.is_here("a.txt~6 cloud.txt~7");
        // Seen now, it goes.
        pc.done(does, "a.txt");
        pc.phone_has("cloud.txt=edited2");
    }

    for (does, older) in [(Does::DeletesTree, false), (Does::DeletesTree, true), (Does::ShellDeletes, false)]
    {
        let phone = if older { "0.1.7 phone" } else { "phone" };
        pc.two.older.store(older, Ordering::Relaxed);
        pc.case(&format!("folder, {does:?}, {phone}"), MIXED);
        pc.opens(&["Sub"], &["a.txt", "Sub/b.txt"]);
        pc.is_here("Sub/ Sub/b.txt=bb Sub/cloud.txt~6 a.txt=a cloud.txt~5");
        pc.done(does, "");
        pc.phone_has("gone");
        pc.is_here("gone");

        pc.case(&format!("folder nobody opened, {does:?}, {phone}"), MIXED);
        pc.done(does, "");
        pc.phone_has("gone");
        pc.is_here("gone");

        pc.case(&format!("folder with more on the phone, {does:?}, {phone}"), MIXED);
        pc.on_phone(CANT_SHOW, "unseen");
        pc.opens(&["Sub"], &["a.txt"]);
        pc.is_here("Sub/ Sub/b.txt~2 Sub/cloud.txt~6 a.txt=a cloud.txt~5");
        pc.on_phone("Sub/new.txt", "new");
        pc.on_phone("a.txt", "edited");
        pc.done(does, "");
        pc.phone_has("Call.=unseen Sub/ Sub/new.txt=new a.txt=edited");
        pc.opens(&["Sub"], &[]);
        pc.is_here("Sub/ Sub/new.txt~3 a.txt~6");
    }
    pc.two.older.store(false, Ordering::Relaxed);

    pc.case("folder nobody opened, RemovesFolder", MIXED);
    let (path, out) = (pc.at(""), pc.out.clone());
    // Windows may do it or not, but the phone has everything.
    let _ = pc.does(Does::RemovesFolder, &path, &out);
    pc.settle(QUIET);
    pc.phone_has("Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    // Read when it came back, or never gone.
    pc.settle(Duration::from_secs(2));
    let folder = pc.at("");
    let unread = words(&folder, true) == "?";
    pc.is_here(if unread { "?" } else { "Sub/ Sub/b.txt~2 Sub/cloud.txt~6 a.txt~1 cloud.txt~5" });

    // The first time it's back with what's in it to see, and then it goes.
    pc.case("folder nobody opened, another program's window", MIXED);
    pc.done(Does::OtherShellDeletes, "");
    pc.phone_has("Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    pc.is_here("Sub/ Sub/b.txt~2 Sub/cloud.txt~6 a.txt~1 cloud.txt~5");
    pc.done(Does::OtherShellDeletes, "");
    pc.phone_has("gone");
    pc.is_here("gone");

    // Windows' own delete tries the folder, deletes what's in it, and doesn't come back to it.
    const DEEP: &[(&str, &str)] = &[("a.txt", "a"), ("Sub/b.txt", "bb"), ("Sub/Deep/c.txt", "c")];
    for does in [Does::ShellDeletes, Does::OtherShellDeletes] {
        pc.case(&format!("folder with nothing downloaded, {does:?}"), DEEP);
        pc.opens(&["Sub", "Sub/Deep"], &[]);
        pc.done(does, "");
        pc.phone_has("gone");
        pc.is_here("gone");

        pc.case(&format!("nothing downloaded and more on the phone, {does:?}"), DEEP);
        pc.on_phone(CANT_SHOW, "unseen");
        pc.opens(&["Sub", "Sub/Deep"], &[]);
        pc.done(does, "");
        pc.phone_has("Call.=unseen");
    }

    // Whoever only wants an empty folder gone takes nothing with it, and what's deleted in it
    // much later doesn't take the folder along.
    pc.case("folder that isn't empty, RemovesFolder", &[("a.txt", "a"), ("Sub/b.txt", "bb")]);
    pc.opens(&["Sub"], &[]);
    pc.refused(Does::RemovesFolder, "");
    pc.phone_has("Sub/ Sub/b.txt=bb a.txt=a");
    std::thread::sleep(STILL_TRYING);
    pc.done(Does::DeletesTree, "Sub");
    pc.done(Does::DeletesFile, "a.txt");
    std::thread::sleep(FINISHES_WITHIN * 2);
    pc.phone_has("");
    pc.is_here("");
}

fn recycles(pc: &mut Pc) {
    let does = Does::ShellRecycles;
    pc.case("files to the Bin", &[("a.txt", "a"), ("cloud.txt", "cloud")]);
    pc.opens(&[], &["a.txt"]);
    pc.done(does, "a.txt");
    pc.done(does, "cloud.txt");
    pc.phone_has("");
    pc.is_here("");
    pc.restores("a.txt");
    pc.phone_has("a.txt=a");
    pc.is_here("a.txt=a");

    pc.case("edited on the phone, to the Bin", &[("a.txt", "a")]);
    pc.opens(&[], &["a.txt"]);
    pc.on_phone("a.txt", "edited");
    pc.done(does, "a.txt");
    pc.phone_has("a.txt=edited");
    pc.is_here("a.txt~6");
    pc.done(does, "a.txt");
    pc.phone_has("");

    pc.case("folder to the Bin", MIXED);
    pc.opens(&["Sub"], &["a.txt", "Sub/b.txt"]);
    pc.done(does, "");
    pc.phone_has("gone");
    pc.is_here("gone");
    pc.restores("");
    pc.phone_has("Sub/ Sub/b.txt=bb a.txt=a");
    pc.is_here("Sub/ Sub/b.txt=bb a.txt=a");

    // Of the hidden ones, those the phone had go back to it with their folder.
    const HIDDEN: &[(&str, &str)] = &[("a.txt", "a"), (".nomedia", "n"), (".keep/app.json", "k")];
    pc.case("folder with hidden files to the Bin", HIDDEN);
    pc.opens(&[".keep"], &["a.txt", ".nomedia", ".keep/app.json"]);
    std::fs::write(pc.at(".made-here.txt"), "m").unwrap();
    pc.done(does, "");
    pc.phone_has("gone");
    pc.is_here("gone");
    // As after a restart.
    *lock(&pc.root().hidden_left) = Names::load(names::file_for(names::HIDDEN, pc.root().device));
    pc.restores("");
    pc.phone_has(".keep/ .keep/app.json=k .nomedia=n a.txt=a");
    pc.is_here(".keep/ .keep/app.json=k .made-here.txt=m .nomedia=n a.txt=a");

    pc.case("folder nobody opened, to the Bin", MIXED);
    pc.done(does, "");
    pc.phone_has("gone");
    pc.is_here("gone");

    pc.case("folder with one nobody opened in it, to the Bin", MIXED);
    pc.opens(&[], &["a.txt"]);
    pc.is_here("Sub/? a.txt=a cloud.txt~5");
    pc.done(does, "");
    pc.phone_has("gone");
    pc.is_here("gone");

    pc.case("folder with more on the phone, to the Bin", MIXED);
    pc.on_phone(CANT_SHOW, "unseen");
    pc.opens(&["Sub"], &["a.txt", "Sub/b.txt"]);
    pc.on_phone("Sub/new.txt", "new");
    pc.on_phone("a.txt", "edited");
    pc.done(does, "");
    pc.phone_has("Call.=unseen Sub/ Sub/new.txt=new a.txt=edited");
    pc.opens(&["Sub"], &[]);
    pc.is_here("Sub/ Sub/new.txt~3 a.txt~6");
}

fn moves(pc: &mut Pc) {
    for does in [Does::Renames, Does::ShellMoves] {
        pc.case(&format!("file moved out, {does:?}"), &[("a.txt", "a"), ("edited.txt", "old")]);
        pc.opens(&[], &["a.txt", "edited.txt"]);
        pc.done(does, "a.txt");
        pc.out_has("a.txt=a");
        pc.phone_has("edited.txt=old");
        pc.on_phone("edited.txt", "edited");
        pc.refused(does, "edited.txt");
        pc.out_has("");
        pc.phone_has("edited.txt=edited");
        pc.is_here("edited.txt~6");
        pc.opens(&[], &["edited.txt"]);
        pc.done(does, "edited.txt");
        pc.out_has("edited.txt=edited");
        pc.phone_has("");

        let all = ["a.txt", "cloud.txt", "Sub/b.txt", "Sub/cloud.txt"];
        pc.case(&format!("folder moved out, {does:?}"), MIXED);
        pc.opens(&["Sub"], &all);
        pc.done(does, "");
        let name = pc.case.clone();
        pc.out_has(&format!(
            "{name}/ {name}/Sub/ {name}/Sub/b.txt=bb {name}/Sub/cloud.txt=cloud2 {name}/a.txt=a {name}/cloud.txt=cloud"
        ));
        pc.phone_has("gone");
        pc.is_here("gone");

        pc.case(&format!("folder with more on the phone moved out, {does:?}"), MIXED);
        pc.on_phone(CANT_SHOW, "unseen");
        pc.opens(&["Sub"], &all);
        pc.refused(does, "");
        pc.out_has("");
        pc.phone_has("Call.=unseen Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
        pc.is_here("Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    }

    // Only what's all here can be renamed out. The shell may copy instead, and then all of
    // it has to be there.
    pc.case("folder with cloud files moved out, Renames", MIXED);
    pc.opens(&["Sub"], &["a.txt"]);
    pc.refused(Does::Renames, "");
    pc.refused(Does::Renames, "cloud.txt");
    pc.out_has("");
    pc.phone_has("Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");

    pc.case("folder nobody opened moved out, Renames", MIXED);
    pc.refused(Does::Renames, "");
    pc.out_has("");
    pc.phone_has("Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    pc.is_here("?");

    // One that stops being downloaded after the move was allowed ends it: left out of what
    // moves, it would be deleted on the phone too.
    pc.case("file no longer downloaded in a folder moved out", MIXED);
    pc.opens(&["Sub"], &["a.txt", "Sub/b.txt"]);
    for (to_recycle_bin, wanted) in [(false, "refused"), (true, "2 made plain")] {
        let made = make_files_plain(&pc.at(""), true, to_recycle_bin);
        let found = made.as_ref().map_or("refused".into(), |plain| format!("{} made plain", plain.len()));
        restore_placeholders(&made.unwrap_or_default());
        pc.check("a move", &found, wanted);
        for rel in ["a.txt", "Sub/b.txt"] {
            let state = format!("{:?}", local_state(&pc.at(rel)));
            pc.check(rel, &state, "Mirror");
        }
        pc.settle(QUIET);
        pc.is_here("Sub/ Sub/b.txt=bb Sub/cloud.txt~6 a.txt=a cloud.txt~5");
        pc.phone_has("Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    }

    // A file by itself has nothing to leave behind: to the Bin without its data, it would be
    // gone here and then on the phone.
    pc.case("file no longer downloaded on its way to the Bin", &[("cloud.txt", "cloud")]);
    pc.opens(&[], &[]);
    let made = make_files_plain(&pc.at("cloud.txt"), false, true);
    pc.check("to the Bin", if made.is_err() { "refused" } else { "let go" }, "refused");
    pc.is_here("cloud.txt~5");

    another_drive(pc);
}

/// To another drive the shell copies, then deletes what it copied.
fn another_drive(pc: &mut Pc) {
    let here = pc.out.to_string_lossy()[..2].to_owned();
    let other = std::env::var_os("RUNNER_TEMP").map(PathBuf::from);
    let Some(other) = other.filter(|other| !other.to_string_lossy().starts_with(&here)) else {
        println!(
            "::warning title=A move to another drive wasn't tested::RUNNER_TEMP isn't on another drive."
        );
        return;
    };
    let other = tempfile::tempdir_in(other).unwrap();
    pc.case("folder moved to another drive", MIXED);
    pc.on_phone(CANT_SHOW, "unseen");
    pc.opens(&["Sub"], &["a.txt"]);
    let path = pc.at("");
    if let Err(e) = pc.does(Does::ShellMoves, &path, other.path()) {
        pc.failed.push(format!("{}: {e}", pc.case));
    }
    pc.settle(QUIET);
    let found = words(&other.path().join(&pc.case), false);
    pc.check("other drive", &found, "Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    pc.phone_has("Call.=unseen");
    pc.is_here("?");
}

/// Android's trash renames photos, videos and songs in the folder they're in.
fn photos(pc: &mut Pc) {
    const PHOTOS: &[(&str, &str)] =
        &[("a.jpg", "a"), ("cloud.jpg", "cloud"), ("Sub/a.jpg", "a2"), ("Sub/n.txt", "n")];
    for older in [false, true] {
        let phone = if older { "0.1.7 phone" } else { "phone" };
        pc.two.older.store(older, Ordering::Relaxed);
        for does in [Does::DeletesTree, Does::ShellDeletes, Does::ShellRecycles] {
            pc.case(&format!("folder of photos, {does:?}, {phone}"), PHOTOS);
            pc.opens(&["Sub"], &["a.jpg", "Sub/a.jpg"]);
            pc.done(does, "");
            pc.phone_has("gone");
            pc.is_here("gone");
            pc.trash_has("a a2 cloud");
        }
        pc.case(&format!("folder of photos moved out, {phone}"), PHOTOS);
        pc.on_phone(".trashed-1700000000-old.jpg", "old");
        pc.opens(&["Sub"], &["a.jpg", "cloud.jpg", "Sub/a.jpg", "Sub/n.txt"]);
        pc.is_here("Sub/ Sub/a.jpg=a2 Sub/n.txt=n a.jpg=a cloud.jpg=cloud");
        pc.done(Does::Renames, "");
        let name = pc.case.clone();
        pc.out_has(&format!(
            "{name}/ {name}/Sub/ {name}/Sub/a.jpg=a2 {name}/Sub/n.txt=n {name}/a.jpg=a {name}/cloud.jpg=cloud"
        ));
        pc.phone_has("gone");
        pc.trash_has("a a2 cloud old");
    }
    pc.two.older.store(false, Ordering::Relaxed);

    // What 0.1.7 showed of the phone's trash goes from here, and stays there.
    const OLD: &str = ".trashed-1700000000-old.jpg";
    const LEFT: &[(&str, &str)] = &[(OLD, "old"), ("n.txt", "n")];
    pc.case("trash shown by 0.1.7", LEFT);
    pc.opens(&[], &[]);
    pc.is_here("n.txt~1");
    pc.shows_as_before(OLD);
    pc.is_here(&format!("{OLD}~3 n.txt~1"));
    core_host::spawn(reread_changed(pc.root().clone(), pc.case.clone()));
    pc.is_here("n.txt~1");
    pc.settle(QUIET);
    pc.phone_has(&format!("{OLD}=old n.txt=n"));
    for does in [Does::DeletesTree, Does::ShellDeletes, Does::ShellRecycles] {
        for read in [&[][..], &[OLD][..]] {
            let state = if read.is_empty() { "in the cloud" } else { "downloaded" };
            pc.case(&format!("folder with trash shown by 0.1.7, {state}, {does:?}"), LEFT);
            pc.opens(&[], &[]);
            pc.shows_as_before(OLD);
            pc.opens(&[], read);
            pc.done(does, "");
            pc.phone_has("gone");
            pc.is_here("gone");
            pc.trash_has("old");
        }
    }

    // One photo stays in its folder's trash, and doesn't show here.
    pc.case("one photo", &[("a.jpg", "a"), ("b.jpg", "b")]);
    pc.opens(&[], &["a.jpg"]);
    pc.done(Does::ShellRecycles, "a.jpg");
    pc.phone_has(".trashed-1800000000-a.jpg=a b.jpg=b");
    pc.is_here("b.jpg~1");
}

/// Explorer's "Free up space" and "Always keep on this device", which only note what was picked,
/// and the button in Settings.
fn space(pc: &mut Pc) {
    use windows::Win32::Storage::CloudFilters::{CF_PIN_STATE_PINNED, CF_PIN_STATE_UNPINNED};

    pc.case("free up space", MIXED);
    pc.opens(&["Sub"], &["a.txt", "cloud.txt", "Sub/b.txt"]);
    pc.is_here("Sub/ Sub/b.txt=bb Sub/cloud.txt~6 a.txt=a cloud.txt=cloud");
    let open = std::fs::File::open(pc.at("cloud.txt")).unwrap();
    for rel in ["", "a.txt", "cloud.txt", "Sub", "Sub/b.txt", "Sub/cloud.txt"] {
        space::set_pin(&pc.at(rel), CF_PIN_STATE_UNPINNED);
    }
    // One that's open stays.
    pc.is_here("Sub/ Sub/b.txt~2 Sub/cloud.txt~6 a.txt~1 cloud.txt=cloud");
    pc.settle(Duration::from_secs(1));
    drop(open);
    pc.phone_has("Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    // Opened again, they stay like any other.
    pc.opens(&[], &["a.txt", "Sub/cloud.txt"]);
    pc.settle(Duration::from_secs(2));
    pc.is_here("Sub/ Sub/b.txt~2 Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");

    pc.case("always keep", MIXED);
    space::set_pin(&pc.at(""), CF_PIN_STATE_PINNED);
    pc.is_here("Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    pc.on_phone("a.txt", "edited");
    pc.on_phone("new.txt", "new");
    core_host::spawn(reread_changed(pc.root().clone(), pc.case.clone()));
    let kept = "Sub/ Sub/b.txt=bb Sub/cloud.txt=cloud2 a.txt=edited cloud.txt=cloud new.txt=new";
    pc.is_here(kept);
    let folder = pc.at("");

    // Up to 0.1.7 a change that kept size and date could count as the phone's.
    pc.case("a copy that isn't the phone's file", &[("a.txt", "phone"), ("b.txt", "phone")]);
    pc.opens(&[], &["a.txt", "b.txt"]);
    let path = pc.at("a.txt");
    let date = std::fs::metadata(&path).unwrap().modified().unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    std::io::Write::write_all(&mut &file, b"my pc").unwrap();
    file.set_modified(date).unwrap();
    drop(file);
    for rel in ["a.txt", "b.txt"] {
        // In sync, and saying nothing of a version.
        mark_path_in_sync(&pc.at(rel), file_stamp(&pc.at(rel)));
        let no_version = b"\0";
        let handle = open_placeholder(&pc.at(rel), false).unwrap();
        // SAFETY: handle is open with write access; the identity is valid for the call.
        unsafe {
            CfUpdatePlaceholder(
                handle,
                None,
                Some(no_version.as_ptr().cast()),
                1,
                None,
                CF_UPDATE_FLAG_MARK_IN_SYNC,
                None,
                None,
            )
        }
        .unwrap();
        // SAFETY: handle came from CreateFileW.
        let _ = unsafe { CloseHandle(handle) };
        space::set_pin(&pc.at(rel), CF_PIN_STATE_UNPINNED);
    }
    pc.settle(Duration::from_secs(3));
    let both = words(&pc.phone.join(&pc.case), false);
    pc.check(
        "the PC's one",
        if both.contains("=my pc") { "is on the phone" } else { "is lost" },
        "is on the phone",
    );
    pc.check("the phone's", if both.contains("a.txt=phone") { "is too" } else { "is lost" }, "is too");
    let freed = file_data_at(&pc.at("b.txt")) == FileData::OnPhone;
    pc.check("the same one", if freed { "is freed" } else { "stays" }, "is freed");

    pc.case("free up space in Settings", &[("a.txt", "a"), ("edited.txt", "old"), ("mine.txt", "m")]);
    pc.opens(&[], &["a.txt", "edited.txt"]);
    pc.on_phone("edited.txt", "edited");
    let (files, bytes) = copies_here();
    pc.check("there's something to free", if files >= 2 && bytes >= 4 { "yes" } else { "no" }, "yes");
    pc.check("all of it", if free_copies() { "went" } else { "some stays" }, "some stays");
    // The phone had another version of that one: it's shown now.
    pc.is_here("a.txt~1 edited.txt~6 mine.txt~1");
    pc.check("the rest", if free_copies() { "went" } else { "some stays" }, "went");
    pc.check("left", &format!("{:?}", copies_here()), "(0, 0)");
    pc.phone_has("a.txt=a edited.txt=edited mine.txt=m");
    pc.check("what's kept", &words(&folder, true), kept);
}

/// A kept file that changes on the phone stays as it was until the new version is here.
fn kept_and_changed(pc: &mut Pc) {
    use windows::Win32::Storage::CloudFilters::CF_PIN_STATE_PINNED;

    pc.case("a kept file changes with no room for it", &[("a.txt", "old"), ("b.txt", "b")]);
    pc.opens(&[], &["a.txt"]);
    space::set_pin(&pc.at("a.txt"), CF_PIN_STATE_PINNED);
    pc.settle(QUIET);
    *lock(&space::PRETEND_FREE) = Some(1 << 30);
    pc.on_phone("a.txt", "a longer one");
    core_host::spawn(reread_changed(pc.root().clone(), pc.case.clone()));
    pc.settle(Duration::from_secs(3));
    pc.is_here("a.txt=old b.txt~1");
    pc.check("told", if space::told_no_room() { "yes" } else { "no" }, "yes");

    // Room again, but a program has it open: the new one waits beside it.
    *lock(&space::PRETEND_FREE) = Some(1 << 40);
    let open = std::fs::File::open(pc.at("a.txt")).unwrap();
    space::tend(pc.root());
    pc.settle(Duration::from_secs(3));
    pc.is_here("a.txt=old b.txt~1");
    let (path, rel) = (pc.phone.join(&pc.case).join("a.txt"), format!("{}/a.txt", pc.case));
    let there = version_here(&std::fs::metadata(path).unwrap());
    let came = newer::ready(pc.root().device, &rel, there).is_some();
    pc.check("came", if came { "yes" } else { "no" }, "yes");
    drop(open);
    space::tend(pc.root());
    pc.is_here("a.txt=a longer one b.txt~1");
    pc.settle(QUIET);
    pc.check("still kept", &format!("{:?}", space::pin_at(&pc.at("a.txt"))), "Keep");
    pc.check("told again", if space::told_no_room() { "yes" } else { "no" }, "no");
    pc.phone_has("a.txt=a longer one b.txt=b");
}

/// What a folder at the top is on, as the phone says it.
fn storage(pc: &Pc, id: Option<&str>) {
    pc.two.cards.lock().unwrap().insert(pc.case.clone(), id.map(str::to_owned));
}

/// Has the app read the top and the case's folder, twice: what stays has to stay.
fn read_again(pc: &Pc) {
    let runtime = &core_host::host().runtime;
    for _ in 0..2 {
        runtime.block_on(refresh_folder(pc.root().clone(), ""));
        runtime.block_on(refresh_folder(pc.root().clone(), &pc.case));
    }
}

fn is_kept(pc: &mut Pc, rel: &str) {
    let pin = format!("{:?}", space::pin_at(&pc.at(rel)));
    pc.check(&format!("{rel}, still kept,"), &pin, "Keep");
}

/// An SD card that's taken out takes its folder off the phone's list. That's no delete.
fn card(pc: &mut Pc) {
    use windows::Win32::Storage::CloudFilters::CF_PIN_STATE_PINNED;

    const CARD: &[(&str, &str)] = &[
        ("a.txt", "a"),
        ("cloud.txt", "cloud"),
        ("kept.txt", "k"),
        ("Sub/b.txt", "bb"),
        ("Sub/c.txt", "c"),
        ("Shut/d.txt", "d"),
    ];
    let starts = |pc: &mut Pc, name: &str| {
        pc.case(name, CARD);
        storage(pc, Some("1A2B-3C4D"));
        pc.opens(&["Sub"], &["a.txt", "kept.txt", "Sub/b.txt"]);
        read_again(pc);
        for rel in ["a.txt", "kept.txt"] {
            space::set_pin(&pc.at(rel), CF_PIN_STATE_PINNED);
        }
        pc.settle(QUIET);
        let (there, drawer) = (pc.phone.join(&pc.case), pc.out.with_file_name(format!("Drawer {}", pc.case)));
        std::fs::rename(&there, &drawer).unwrap();
        read_again(pc);
        pc.settle(QUIET);
        pc.is_here("Sub/ Sub/b.txt=bb a.txt=a kept.txt=k");
        (there, drawer)
    };

    let (there, drawer) = starts(pc, "card taken out");
    // The phone would make a folder in its own storage for it.
    std::fs::write(pc.at("mine.txt"), "m").unwrap();
    pc.settle(Duration::from_secs(2));
    pc.phone_has("gone");
    std::fs::rename(&drawer, &there).unwrap();
    // Only the top is read: the rest follows by itself.
    core_host::host().runtime.block_on(refresh_folder(pc.root().clone(), ""));
    pc.is_here("Shut/? Sub/ Sub/b.txt=bb Sub/c.txt~1 a.txt=a cloud.txt~5 kept.txt=k mine.txt=m");
    pc.phone_has(
        "Shut/ Shut/d.txt=d Sub/ Sub/b.txt=bb Sub/c.txt=c a.txt=a cloud.txt=cloud kept.txt=k mine.txt=m",
    );
    is_kept(pc, "a.txt");

    // Another card, with the same name and a photo or two on it.
    let (there, _) = starts(pc, "another card");
    storage(pc, Some("5E6F-7081"));
    std::fs::create_dir(&there).unwrap();
    pc.on_phone("new.txt", "new");
    pc.on_phone("a.txt", "another");
    read_again(pc);
    pc.settle(Duration::from_secs(2));
    pc.is_here("Sub/ Sub/b.txt=bb a.txt=another kept.txt=k new.txt~3");
    is_kept(pc, "kept.txt");
    pc.phone_has("a.txt=another new.txt=new");
    // The first one's file of that name.
    let phone = pc.root().root_path.file_name().unwrap().to_string_lossy().into_owned();
    let aside = pc.root().root_path.with_file_name(format!("{phone} (earlier files)")).join(&pc.case);
    let found = words(&aside, false);
    pc.check("aside", &found, "a.txt=a");

    // The first card again, and then the other: nothing is kept twice.
    for (id, text) in [("1A2B-3C4D", "a"), ("5E6F-7081", "another")] {
        storage(pc, Some(id));
        pc.on_phone("a.txt", text);
        read_again(pc);
        pc.settle(Duration::from_secs(2));
        pc.is_here(&format!("Sub/ Sub/b.txt=bb a.txt={text} kept.txt=k new.txt~3"));
    }
    let mut found: Vec<String> = std::fs::read_dir(&aside)
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    found.sort();
    pc.check("aside", &found.join(" "), "a another");

    // One that's failing lists a part of its files, and says nothing.
    pc.case("a failing card", CARD);
    storage(pc, Some("1A2B-3C4D"));
    pc.opens(&[], &["a.txt", "kept.txt"]);
    read_again(pc);
    space::set_pin(&pc.at("kept.txt"), CF_PIN_STATE_PINNED);
    pc.settle(QUIET);
    std::fs::remove_file(pc.phone.join(&pc.case).join("kept.txt")).unwrap();
    read_again(pc);
    pc.settle(QUIET);
    pc.is_here("Shut/? Sub/? a.txt=a cloud.txt~5 kept.txt=k");
    is_kept(pc, "kept.txt");

    // The card was changed while nobody looked, and one that can't be told from another.
    for (id, name) in [(Some("5E6F-7081"), "card changed unseen"), (None, "card without an ID")] {
        pc.case(name, CARD);
        storage(pc, id.map(|_| "1A2B-3C4D"));
        pc.opens(&[], &["a.txt", "kept.txt"]);
        read_again(pc);
        space::set_pin(&pc.at("kept.txt"), CF_PIN_STATE_PINNED);
        pc.settle(QUIET);
        std::fs::remove_dir_all(pc.phone.join(&pc.case)).unwrap();
        storage(pc, id);
        std::fs::create_dir(pc.phone.join(&pc.case)).unwrap();
        pc.on_phone("new.txt", "new");
        read_again(pc);
        let kept = words(&pc.at(""), true).contains("kept.txt=k");
        pc.check("kept", if kept { "stays" } else { "is gone" }, "stays");
        pc.phone_has("new.txt=new");
    }
}

/// What's deleted on the phone goes from here too, unless there's a doubt.
fn deleted_on_the_phone(pc: &mut Pc) {
    use windows::Win32::Storage::CloudFilters::CF_PIN_STATE_PINNED;

    const FILES: &[(&str, &str)] = &[("a.txt", "a"), ("b.txt", "b"), ("c.txt", "c"), ("d.txt", "d")];
    pc.case("a folder emptied on the phone", FILES);
    pc.opens(&[], &["a.txt", "b.txt", "c.txt"]);
    read_again(pc);
    for rel in ["a.txt", "b.txt"] {
        space::set_pin(&pc.at(rel), CF_PIN_STATE_PINNED);
    }
    pc.settle(QUIET);
    let there = pc.phone.join(&pc.case);
    // One of several, and its folder is where it was: deleted, also when it's kept.
    std::fs::remove_file(there.join("a.txt")).unwrap();
    read_again(pc);
    pc.is_here("b.txt=b c.txt=c d.txt~1");
    for name in ["b.txt", "c.txt", "d.txt"] {
        std::fs::remove_file(there.join(name)).unwrap();
    }
    read_again(pc);
    pc.is_here("b.txt=b c.txt=c");
    // The next photo changes nothing about that.
    pc.on_phone("new.txt", "new");
    read_again(pc);
    pc.is_here("b.txt=b c.txt=c new.txt~3");
    pc.phone_has("new.txt=new");

    // The folder goes, one of its files is changed here, and the phone has it again with that.
    pc.case("a folder deleted on the phone", FILES);
    pc.opens(&[], &["a.txt", "b.txt"]);
    read_again(pc);
    std::fs::remove_dir_all(pc.phone.join(&pc.case)).unwrap();
    read_again(pc);
    pc.is_here("a.txt=a b.txt=b");
    std::fs::write(pc.at("a.txt"), "changed").unwrap();
    pc.phone_has("a.txt=changed");
    read_again(pc);
    pc.stays_quiet();
    pc.is_in_sync("a.txt");
    pc.is_here("a.txt=changed b.txt=b");

    // An edit goes to the phone before the PC saw that its folder is gone there.
    const TRIP: &[(&str, &str)] =
        &[("Trip/a.txt", "a"), ("Trip/kept.txt", "k"), ("Trip/notes.txt", "old"), ("b.txt", "b")];
    pc.case("a folder the PC made again", TRIP);
    pc.opens(&["Trip"], &["Trip/a.txt", "Trip/kept.txt", "Trip/notes.txt"]);
    read_again(pc);
    let trip = format!("{}/Trip", pc.case);
    let reads_trip = |pc: &Pc| {
        for _ in 0..2 {
            core_host::host().runtime.block_on(refresh_folder(pc.root().clone(), &trip));
        }
    };
    reads_trip(pc);
    space::set_pin(&pc.at("Trip/kept.txt"), CF_PIN_STATE_PINNED);
    pc.settle(QUIET);
    std::fs::remove_dir_all(pc.phone.join(&pc.case).join("Trip")).unwrap();
    std::fs::write(pc.at("Trip/notes.txt"), "changed").unwrap();
    pc.phone_has("Trip/ Trip/notes.txt=changed b.txt=b");
    pc.settle(QUIET);
    reads_trip(pc);
    pc.stays_quiet();
    pc.is_here("Trip/ Trip/a.txt=a Trip/kept.txt=k Trip/notes.txt=changed b.txt~1");

    // Something new in a folder of its own, which the phone makes with the one it lost.
    pc.case("a new folder in one the phone lost", TRIP);
    pc.opens(&["Trip"], &["Trip/kept.txt"]);
    let trip = format!("{}/Trip", pc.case);
    for _ in 0..2 {
        core_host::host().runtime.block_on(refresh_folder(pc.root().clone(), &trip));
    }
    space::set_pin(&pc.at("Trip/kept.txt"), CF_PIN_STATE_PINNED);
    pc.settle(QUIET);
    std::fs::remove_dir_all(pc.phone.join(&pc.case).join("Trip")).unwrap();
    std::fs::create_dir(pc.at("Trip/New")).unwrap();
    std::fs::write(pc.at("Trip/New/n.txt"), "n").unwrap();
    pc.phone_has("Trip/ Trip/New/ Trip/New/n.txt=n b.txt=b");
    pc.settle(QUIET);
    for _ in 0..2 {
        core_host::host().runtime.block_on(refresh_folder(pc.root().clone(), &trip));
    }
    pc.stays_quiet();
    pc.is_here("Trip/ Trip/New/ Trip/New/n.txt=n Trip/kept.txt=k b.txt~1");

    // The same at the top, seen while the edit still waits.
    pc.case("a folder at the top the PC made again", FILES);
    pc.opens(&[], &["a.txt", "b.txt"]);
    read_again(pc);
    space::set_pin(&pc.at("b.txt"), CF_PIN_STATE_PINNED);
    pc.settle(QUIET);
    std::fs::remove_dir_all(pc.phone.join(&pc.case)).unwrap();
    std::fs::write(pc.at("a.txt"), "changed").unwrap();
    core_host::host().runtime.block_on(refresh_folder(pc.root().clone(), ""));
    pc.phone_has("a.txt=changed");
    pc.settle(QUIET);
    read_again(pc);
    pc.is_here("a.txt=changed b.txt=b");

    // A phone from before 0.1.9 doesn't say which storage it is.
    pc.case("one deleted on an older phone", FILES);
    storage(pc, None);
    pc.opens(&[], &["a.txt", "b.txt"]);
    read_again(pc);
    space::set_pin(&pc.at("a.txt"), CF_PIN_STATE_PINNED);
    pc.settle(QUIET);
    for name in ["a.txt", "b.txt"] {
        std::fs::remove_file(pc.phone.join(&pc.case).join(name)).unwrap();
    }
    read_again(pc);
    pc.is_here("a.txt=a c.txt~1 d.txt~1");
}

/// Word and others save by putting a new file in the old one's place. Done with NectarLink closed,
/// it's still made from the version that was shown.
fn saved_while_closed(pc: &mut Pc) {
    pc.case("saved while the app was closed", &[("a.txt", "old"), ("both.txt", "old")]);
    pc.opens(&[], &["a.txt", "both.txt"]);
    read_again(pc);
    pc.settle(QUIET);
    let (device, path) = (pc.root().device, pc.root().root_path.clone());
    let _ = disconnect_device_root(device);
    for rel in ["a.txt", "both.txt"] {
        let (file, new) = (pc.at(rel), pc.out.join("new.tmp"));
        std::fs::write(&new, "saved here").unwrap();
        if let Err(e) = std::fs::rename(&new, &file) {
            pc.failed.push(format!("{}: {rel} can't be replaced: {e}", pc.case));
        }
    }
    pc.on_phone("both.txt", "edited there");
    platform::with_com(|| register_and_connect(device, "Test phone", &path, true)).unwrap();
    pc.registered.root = get_active_root(&device).unwrap();
    pc.settle(Duration::from_secs(2));
    let there = pc.phone.join(&pc.case);
    let has = once("both", || {
        let words = words(&there, false);
        let kept = words.contains("both.txt=edited there") && words.matches("=saved here").count() == 2;
        if words.contains("a.txt=saved here") && kept { "both".into() } else { words }
    });
    // Only the one that changed on both sides is there twice.
    pc.check("the phone's", &has, "both");
    let files = std::fs::read_dir(&there).unwrap().count().to_string();
    pc.check("files on the phone", &files, "3");
    pc.is_in_sync("a.txt");
    pc.stays_quiet();
}

/// Another name changes nothing in the folder. Turned off, what's downloaded outlasts it, and is
/// the phone's copy again when it's back, with nothing sent that the phone no longer has.
fn renamed_and_turned_off(pc: &mut Pc) {
    use windows::Win32::Storage::CloudFilters::CF_PIN_STATE_PINNED;

    const FILES: &[(&str, &str)] = &[
        ("a.txt", "a"),
        ("cloud.txt", "cloud"),
        ("deleted.txt", "d"),
        ("edited.txt", "old"),
        ("here.txt", "old"),
        ("kept.txt", "k"),
        ("Gone/g.txt", "g"),
        ("Sub/b.txt", "bb"),
    ];
    pc.case("renamed and turned off", FILES);
    let read = ["a.txt", "deleted.txt", "edited.txt", "here.txt", "kept.txt", "Gone/g.txt", "Sub/b.txt"];
    pc.opens(&["Gone", "Sub"], &read);
    read_again(pc);
    space::set_pin(&pc.at("kept.txt"), CF_PIN_STATE_PINNED);
    pc.settle(QUIET);
    let (device, path) = (pc.root().device, pc.root().root_path.clone());

    // Open in a program, as a document often is.
    let open = std::fs::File::open(pc.at("a.txt")).unwrap();
    let _ = disconnect_device_root(device);
    platform::with_com(|| register_and_connect(device, "Renamed phone", &path, true)).unwrap();
    pc.registered.root = get_active_root(&device).unwrap();
    drop(open);
    pc.settle(Duration::from_secs(1));
    let all = "Gone/ Gone/g.txt=g Sub/ Sub/b.txt=bb a.txt=a cloud.txt~5 deleted.txt=d edited.txt=old here.txt=old kept.txt=k";
    pc.is_here(all);
    is_kept(pc, "kept.txt");

    platform::with_com(|| remove_device_root(device, None, false));
    // Nothing here was changed: none of it counts as never sent. Files of the cases before may.
    let unsent = pc.told("never sent");
    let changed = lock(&TOLD)
        .iter()
        .filter(|(what, path)| what == "changed since it was noted" && path.contains(&pc.case))
        .count();
    pc.check("never sent", &(unsent + changed).to_string(), "0");
    // Without a phone, they're normal files.
    let found = words(&pc.at(""), false);
    pc.check("left", &found, &all.replace(" cloud.txt~5", ""));
    // Meanwhile on the phone and here.
    let there = pc.phone.join(&pc.case);
    std::fs::remove_file(there.join("deleted.txt")).unwrap();
    std::fs::remove_dir_all(there.join("Gone")).unwrap();
    pc.on_phone("edited.txt", "edited");
    std::fs::write(pc.at("here.txt"), "changed").unwrap();

    platform::with_com(|| register_and_connect(device, "Renamed phone", &path, true)).unwrap();
    pc.registered.root = get_active_root(&device).unwrap();
    pc.settle(Duration::from_secs(2));
    pc.phone_has("Sub/ Sub/b.txt=bb a.txt=a cloud.txt=cloud edited.txt=edited here.txt=changed kept.txt=k");
    pc.is_here(
        "Gone/ Gone/g.txt=g Sub/ Sub/b.txt=bb a.txt=a cloud.txt~5 deleted.txt=d edited.txt~6 here.txt=changed kept.txt=k",
    );
    for rel in ["a.txt", "deleted.txt", "kept.txt", "Gone/g.txt", "Sub/b.txt"] {
        let state = format!("{:?}", local_state(&pc.at(rel)));
        pc.check(rel, &state, "Mirror");
    }
    is_kept(pc, "kept.txt");
    pc.is_in_sync("here.txt");
    pc.stays_quiet();

    // Deleted here now, it's a new file if it's put back: nothing takes it for the phone's.
    pc.done(Does::ShellRecycles, "a.txt");
    pc.phone_has("Sub/ Sub/b.txt=bb cloud.txt=cloud edited.txt=edited here.txt=changed kept.txt=k");
    // One the PC hasn't seen: with it shown here, Windows would ask before it replaces it.
    pc.stays_quiet();
    pc.on_phone("a.txt", "another");
    pc.restores("a.txt");
    let both = once("are there", || {
        let both = words(&there, false);
        if both.contains("=a ") && both.contains("a.txt=another") { "are there".into() } else { both }
    });
    pc.check("both", &both, "are there");
    pc.stays_quiet();

    // It can't be noted which files are the phone's, as on a full drive: they stay what they are,
    // or they'd be sent as new ones later.
    pc.case("turned off with no room for a note", &[("a.txt", "a"), ("b.txt", "b")]);
    pc.opens(&[], &["a.txt", "b.txt"]);
    let note = names::file_for("copies", device).unwrap();
    let _ = std::fs::remove_file(&note);
    std::fs::create_dir_all(&note).unwrap();
    let went = platform::with_com(|| remove_device_root(device, None, false));
    pc.check("the folder", if went { "went" } else { "stays" }, "stays");
    let sees = SeesPlaceholders::here();
    let state = format!("{:?}", local_state(&pc.at("a.txt")));
    drop(sees);
    pc.check("a.txt", &state, "Mirror");
    std::fs::remove_dir(&note).unwrap();
    std::fs::remove_file(pc.phone.join(&pc.case).join("a.txt")).unwrap();
    platform::with_com(|| register_and_connect(device, "Renamed phone", &path, true)).unwrap();
    pc.registered.root = get_active_root(&device).unwrap();
    pc.settle(Duration::from_secs(2));
    pc.phone_has("b.txt=b");

    // A program may put a file in a folder nobody opened.
    pc.case("turned off", &[("a.txt", "a"), ("cloud.txt", "cloud"), ("Shut/b.txt", "b")]);
    pc.opens(&[], &["a.txt"]);
    pc.root().stop_watcher.store(true, Ordering::Relaxed);
    std::fs::write(pc.at("Shut/unsent.txt"), "u").unwrap();
    platform::with_com(|| remove_device_root(device, None, false));
    let found = words(&pc.at(""), false);
    pc.check("left", &found, "Shut/ Shut/unsent.txt=u a.txt=a");
    pc.phone_has("Shut/ Shut/b.txt=b a.txt=a cloud.txt=cloud");
}

/// What programs do faster than the phone answers.
fn at_once(pc: &mut Pc) {
    let names: Vec<String> = (0..60).map(|n| format!("{n}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "text")).collect();
    pc.case("many files to the Bin at once", &files);
    pc.opens(&[], &[]);
    // In this process, as one for each takes long. Windows downloads them all the same.
    for name in &names {
        let read = std::fs::read(pc.at(name));
        assert_eq!(read.unwrap(), b"text");
    }
    pc.done(Does::ShellRecyclesAll, "");
    pc.phone_has("");
    pc.is_here("");

    pc.case("a file replaced at once", &[("a.txt", "old")]);
    pc.opens(&[], &["a.txt"]);
    pc.done(Does::Replaces, "a.txt");
    pc.out_has("a.txt=old");
    pc.is_here("a.txt=replacement");
    pc.phone_has("a.txt=replacement");

    pc.case("a folder renamed right after a delete in it", MIXED);
    pc.opens(&["Sub"], &[]);
    pc.done(Does::DeletesThenRenames, "");
    pc.phone_has("Renamed/ Renamed/cloud.txt=cloud2 a.txt=a cloud.txt=cloud");
    pc.is_here("Renamed/ Renamed/cloud.txt~6 a.txt~1 cloud.txt~5");

    // Nothing moves a folder while a program has a file in it open.
    pc.case("folder to the Bin with a file open", MIXED);
    pc.opens(&["Sub"], &["a.txt", "Sub/b.txt"]);
    let open = std::fs::File::open(pc.at("a.txt")).unwrap();
    let (path, out) = (pc.at(""), pc.out.clone());
    // What the shell does with a folder it can't move is its own business.
    let _ = pc.does(Does::ShellRecycles, &path, &out);
    drop(open);
    pc.settle(QUIET + Duration::from_secs(1));
    let (here, there) = (words(&pc.at(""), true), words(&pc.phone.join(&pc.case), false));
    println!("    here {here:?}, phone {there:?}");
    let named = |words: &str| -> Vec<String> {
        words.split(' ').map(|word| word.split(['=', '~']).next().unwrap().to_owned()).collect()
    };
    pc.check("here, by name,", &named(&here).join(" "), &named(&there).join(" "));
}
