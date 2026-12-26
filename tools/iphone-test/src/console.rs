// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The window of `iphone-test.exe doorbell`: a console of its own, as the program has
//! none, Ctrl+C, and Windows' own lists of who is connected and paired.

use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    time::{Duration, Instant},
};

use nectarlink_iphone_bt::radio::Radio;
use nectarlink_iphone_radio::{SystemRadio, doorbell::serve};
use windows::{
    Devices::{
        Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice},
        Enumeration::{DeviceInformation, DeviceInformationUpdate, DeviceWatcher},
    },
    Foundation::TypedEventHandler,
    Win32::System::Console::{
        AllocConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler, SetConsoleTitleW,
    },
    core::{BOOL, HSTRING, Ref, Result as WinResult, w},
};

use crate::doorbell::{Did, IDS, Plan, USAGE, Visitors, describe, keep_up, pairings};

/// Ctrl+C was pressed, or the window is closing.
static STOP: AtomicBool = AtomicBool::new(false);
/// The service is gone.
static DONE: AtomicBool = AtomicBool::new(false);
/// How long closing the window waits for that. Windows ends the program after five seconds.
const CLOSES_WITHIN: Duration = Duration::from_secs(4);

unsafe extern "system" fn pressed(what: u32) -> BOOL {
    if DONE.load(Ordering::SeqCst) {
        // Nothing to take away any more: end as any program does.
        return BOOL(0);
    }
    STOP.store(true, Ordering::SeqCst);
    if what != CTRL_C_EVENT && what != CTRL_BREAK_EVENT {
        // The program ends as soon as this returns.
        let until = Instant::now() + CLOSES_WITHIN;
        while !DONE.load(Ordering::SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    BOOL(1)
}

/// The console, also when what's printed goes nowhere.
struct Console(File);

impl Console {
    fn open() -> std::io::Result<Console> {
        // SAFETY: takes nothing. It fails when there's one already, which will do.
        let _ = unsafe { AllocConsole() };
        // SAFETY: a string that's never freed.
        let _ = unsafe { SetConsoleTitleW(w!("NectarLink doorbell test")) };
        Ok(Console(OpenOptions::new().read(true).write(true).open("CONOUT$")?))
    }

    fn say(&mut self, text: &str) {
        let _ = write!(self.0, "{}\r\n", text.replace('\n', "\r\n"));
    }

    /// Keeps the window until Enter is pressed.
    fn wait(&mut self) {
        self.say("\nPress Enter to close this window.");
        if let Ok(mut keys) = OpenOptions::new().read(true).write(true).open("CONIN$") {
            let _ = keys.read(&mut [0; 16]);
        }
    }
}

/// Tells of each low energy device that connects from now on, or leaves again. Those
/// connected before are none of its business. Ends when dropped.
struct Connections(DeviceWatcher);

impl Connections {
    fn watch(tell: Sender<Did>) -> WinResult<Connections> {
        let connected =
            BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?;
        let watcher = DeviceInformation::CreateWatcherAqsFilter(&connected)?;
        // Who was there before, and whether that list is complete.
        let before: Arc<Mutex<(HashSet<String>, bool)>> = Arc::default();
        let (old, said) = (before.clone(), tell.clone());
        watcher.Added(&TypedEventHandler::new(move |_, info: Ref<'_, DeviceInformation>| {
            let Some(info) = info.as_ref() else { return Ok(()) };
            let id = info.Id()?.to_string_lossy();
            let mut old = old.lock().unwrap_or_else(|e| e.into_inner());
            if !old.1 {
                old.0.insert(id);
            } else if !old.0.contains(&id) {
                let _ = said.send(Did::Connected(id));
            }
            Ok(())
        }))?;
        let old = before.clone();
        watcher.Removed(&TypedEventHandler::new(move |_, info: Ref<'_, DeviceInformationUpdate>| {
            let Some(info) = info.as_ref() else { return Ok(()) };
            let id = info.Id()?.to_string_lossy();
            if !old.lock().unwrap_or_else(|e| e.into_inner()).0.contains(&id) {
                let _ = tell.send(Did::Left(id));
            }
            Ok(())
        }))?;
        // Windows tells of changes after the first list only when all three are listened to.
        watcher.Updated(&TypedEventHandler::new(|_, _: Ref<'_, DeviceInformationUpdate>| Ok(())))?;
        watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
            before.lock().unwrap_or_else(|e| e.into_inner()).1 = true;
            Ok(())
        }))?;
        watcher.Start()?;
        Ok(Connections(watcher))
    }
}

impl Drop for Connections {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}

/// How many pairings Windows has, of either kind of Bluetooth.
fn paired() -> Option<usize> {
    let count = |selector: WinResult<HSTRING>| -> WinResult<usize> {
        Ok(DeviceInformation::FindAllAsyncAqsFilter(&selector?)?.join()?.Size()? as usize)
    };
    let classic = count(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).ok()?;
    let low_energy = count(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).ok()?;
    Some(classic + low_energy)
}

pub fn usage() {
    if let Ok(mut console) = Console::open() {
        console.say(USAGE);
        console.wait();
    }
}

pub fn doorbell(plan: Plan) {
    // SAFETY: a function that lives as long as the program.
    let _ = unsafe { SetConsoleCtrlHandler(Some(pressed), true) };
    let Ok(mut console) = Console::open() else { return };
    console.say(
        "This keeps NectarLink's doorbell service up, for the test in READ-ME-FIRST.txt.\n\
         It knows no iPhone and keeps nothing. Ctrl+C ends it.\n\
         Windows tells no program about its pairing questions: count those on the screen.\n",
    );
    // Before anything else asks Windows: it also gets this thread ready for that.
    let _ = SystemRadio.adapter();
    let before = paired();
    let (tell, came) = channel();
    let connections = Connections::watch(tell.clone());
    if connections.is_err() {
        console.say("Windows doesn't say who connects. Everything else works.");
    }
    let ended =
        keep_up(plan, |desk| serve(IDS, desk), Visitors(tell), &came, &STOP, |line| console.say(line));
    drop(connections);
    DONE.store(true, Ordering::SeqCst);
    match ended {
        Ok(_) => console.say(&format!("\n{}", pairings(before, paired()))),
        Err(cant) => console.say(&describe(&cant)),
    }
    console.wait();
}
