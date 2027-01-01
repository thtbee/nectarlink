// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The one window, in plain Win32: how it stands, a list, two buttons for the
//! chosen line, and Save results.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::{Duration, Instant},
};

use nectarlink_iphone_bt::{
    ancs::Action,
    clock::Now,
    record::Recording,
    runner::{self, Handle, Out},
    session::{Act, ActError},
};
use nectarlink_iphone_radio::{Phone, SystemRadio, paired_phones, texts::Doors};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{COLOR_BTNFACE, CreateFontIndirectW, HBRUSH, HFONT},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree,
            },
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            LibraryLoader::GetModuleHandleW,
            SystemInformation::GetLocalTime,
        },
        UI::{
            Controls::{
                ICC_LISTVIEW_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, LVCF_TEXT, LVCF_WIDTH,
                LVCOLUMNW, LVIF_TEXT, LVITEMW, LVM_DELETEITEM, LVM_ENSUREVISIBLE, LVM_GETNEXTITEM,
                LVM_INSERTCOLUMNW, LVM_INSERTITEMW, LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE,
                LVM_SETITEMTEXTW, LVN_ITEMCHANGED, LVNI_SELECTED, LVS_EX_DOUBLEBUFFER, LVS_EX_FULLROWSELECT,
                LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL, NMHDR, WC_BUTTONW, WC_COMBOBOXW, WC_LISTVIEWW,
                WC_STATICW,
            },
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::EnableWindow,
            Shell::{
                FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{
                CB_ADDSTRING, CB_GETCURSEL, CB_RESETCONTENT, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST,
                CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                GetClientRect, GetMessageW, HMENU, IDC_ARROW, IDOK, IDYES, IsDialogMessageW, LoadCursorW,
                MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_OKCANCEL, MB_YESNO, MESSAGEBOX_STYLE,
                MINMAXINFO, MSG, MessageBoxW, MoveWindow, NONCLIENTMETRICSW, PostMessageW, PostQuitMessage,
                RegisterClassW, SPI_GETNONCLIENTMETRICS, SW_SHOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
                SendMessageW, SetTimer, SetWindowTextW, ShowWindow, SystemParametersInfoW, TranslateMessage,
                WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED,
                WM_GETMINMAXINFO, WM_NOTIFY, WM_SETFONT, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CHILD,
                WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
            },
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

use crate::{
    log::{self, About, Log, Row},
    trial::{self, Left},
};

/// Something changed: show it.
const WM_CHANGED: u32 = WM_APP + 1;
/// The paired phones are here.
const WM_PHONES: u32 = WM_APP + 2;
/// A trial of the texts is over.
const WM_TRIED: u32 = WM_APP + 3;
const TIMER: usize = 1;

const ID_PHONES: usize = 101;
const ID_AGAIN: usize = 102;
const ID_YES: usize = 103;
const ID_NO: usize = 104;
const ID_SAVE: usize = 105;
const ID_LIST: usize = 106;
const ID_TEXTS: usize = 107;
const ID_ANSWER: usize = 108;

/// How long the mailbox stays open after a trial, for the iPhone to say that a
/// text came.
const LISTENS_FOR: Duration = Duration::from_secs(10 * 60);

/// What the bridge's thread and the window share.
struct Shared {
    log: Mutex<Log>,
    phones: Mutex<Vec<Phone>>,
    window: AtomicIsize,
    posted: AtomicBool,
    trial: Mutex<Trial>,
    /// Where the iPhone says that a text came, from the first trial on.
    doors: Mutex<Option<Doors>>,
}

/// "Test texts", going on or over.
#[derive(Default)]
struct Trial {
    runs: bool,
    /// What to say about it; taken when it's said.
    words: Option<String>,
    left: Left,
    /// When the mailbox that's left is closed.
    until: Option<Instant>,
}

impl Shared {
    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn trial(&self) -> MutexGuard<'_, Trial> {
        self.trial.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn phones(&self) -> MutexGuard<'_, Vec<Phone>> {
        self.phones.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn post(&self, message: u32) {
        let window = HWND(self.window.load(Ordering::SeqCst) as *mut _);
        // SAFETY: a message to this program's own window, or to none.
        let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
    }

    /// The way to the iPhone's texts. Windows can take a moment to open it.
    fn reach(self: &Arc<Self>) -> Option<Box<dyn nectarlink_iphone_texts::Reach>> {
        let mut doors = self.doors.lock().unwrap_or_else(|e| e.into_inner());
        if doors.is_none() {
            let shared = self.clone();
            let news = Arc::new(move |_: Option<&str>| {
                shared.log().brought_news(local_secs());
                shared.changed();
            });
            *doors = Doors::open(news).ok();
        }
        doors.as_ref().map(Doors::reach)
    }

    /// Asks the window to show what changed, once until it did.
    fn changed(&self) {
        if !self.posted.swap(true, Ordering::SeqCst) {
            self.post(WM_CHANGED);
        }
    }
}

struct Ui {
    shared: Arc<Shared>,
    recording: Recording,
    bridge: Option<Handle>,
    /// The phone the bridge is to.
    phone: Option<String>,
    status: HWND,
    hint: HWND,
    counts: HWND,
    phones: HWND,
    again: HWND,
    list: HWND,
    yes: HWND,
    no: HWND,
    save: HWND,
    texts: HWND,
    answer: HWND,
    /// The rows as the list has them.
    shown: Vec<Row>,
    fonts: Vec<HFONT>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

/// Runs `f` on the window's state. `None` while it's being made, or while a
/// question is open above it: what comes then is shown at the next tick.
fn ui<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|ui| ui.try_borrow_mut().ok()?.as_mut().map(f))
}

/// This PC's wall clock in seconds, counted as if it were UTC.
fn local_secs() -> i64 {
    // SAFETY: no arguments.
    let t = unsafe { GetLocalTime() };
    let text =
        format!("{:04}{:02}{:02}T{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    nectarlink_iphone_bt::clock::parse_date(&text).unwrap_or_default()
}

fn clock() -> runner::Clock {
    let started = Instant::now();
    Box::new(move || Now {
        at: started.elapsed(),
        unix_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64),
        local_secs: local_secs(),
    })
}

pub fn run() {
    // SAFETY: an apartment for the folder picker, kept until the program ends.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let go = ask(
        None,
        "This program tests whether your iPhone's notifications reach this PC over Bluetooth.\n\n\
         While it runs, it reads EVERY notification of the iPhone: names, messages and sign-in codes. \
         Tell the people who write to you.\n\n\
         It never uses the internet or the network. It keeps nothing until you click Save results.\n\n\
         Start?",
        MB_OKCANCEL | MB_ICONINFORMATION,
    );
    if go != IDOK.0 {
        return;
    }
    if let Err(e) = open() {
        ask(None, &format!("The window couldn't open: {e}"), MB_OK | MB_ICONWARNING);
        return;
    }
    let mut message = MSG::default();
    // SAFETY: the usual loop; `message` outlives each call.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let window = ui(|ui| ui.shared.window.load(Ordering::SeqCst)).unwrap_or(0);
            if window != 0 && IsDialogMessageW(HWND(window as *mut _), &message).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    // Lets go of the iPhone before the program ends.
    if let Some(bridge) = UI.with(|ui| ui.borrow_mut().as_mut().and_then(|ui| ui.bridge.take())) {
        bridge.stop();
    }
}

fn ask(window: Option<HWND>, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    // SAFETY: both strings outlive the call.
    unsafe { MessageBoxW(window, &HSTRING::from(text), w!("iPhone test"), style) }.0
}

fn open() -> windows::core::Result<()> {
    // SAFETY: plain window making; every string outlives its call, and the
    // class's procedure is this module's.
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES,
        };
        let _ = InitCommonControlsEx(&controls);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            lpszClassName: w!("NectarLink.IphoneTest"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("NectarLink.IphoneTest"),
            w!("iPhone test"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            900,
            640,
            None,
            None,
            Some(instance),
            None,
        )?;
        let child = |class: PCWSTR, text: PCWSTR, style: u32, ex: WINDOW_EX_STYLE, id: usize| {
            CreateWindowExW(
                ex,
                class,
                text,
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                0,
                0,
                10,
                10,
                Some(window),
                Some(HMENU(id as *mut _)),
                Some(instance),
                None,
            )
        };
        let none = WINDOW_EX_STYLE(0);
        let button = WS_TABSTOP.0;
        let status = child(WC_STATICW, w!("Starting"), 0, none, 0)?;
        let hint = child(WC_STATICW, w!(""), 0, none, 0)?;
        let phones = child(
            WC_COMBOBOXW,
            w!(""),
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0 | WS_VSCROLL.0,
            none,
            ID_PHONES,
        )?;
        let again = child(WC_BUTTONW, w!("Look again"), button, none, ID_AGAIN)?;
        let list = child(
            WC_LISTVIEWW,
            w!("Notifications"),
            LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS | WS_TABSTOP.0,
            WS_EX_CLIENTEDGE,
            ID_LIST,
        )?;
        let yes = child(WC_BUTTONW, w!("Answer"), button, none, ID_YES)?;
        let no = child(WC_BUTTONW, w!("Clear"), button, none, ID_NO)?;
        let counts = child(WC_STATICW, w!(""), 0, none, 0)?;
        let save = child(WC_BUTTONW, w!("Save results"), button, none, ID_SAVE)?;
        let texts = child(WC_BUTTONW, w!("Test texts"), button, none, ID_TEXTS)?;
        let answer = child(WC_BUTTONW, w!("Answer newest"), button, none, ID_ANSWER)?;

        let look = (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize;
        SendMessageW(list, LVM_SETEXTENDEDLISTVIEWSTYLE, Some(WPARAM(look as usize)), Some(LPARAM(look)));
        for (n, name) in ["Time", "App", "From", "Words"].iter().enumerate() {
            let mut name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let column = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH,
                cx: 100,
                pszText: PWSTR(name.as_mut_ptr()),
                ..Default::default()
            };
            let at = LPARAM(std::ptr::from_ref(&column) as isize);
            SendMessageW(list, LVM_INSERTCOLUMNW, Some(WPARAM(n)), Some(at));
        }

        let shared = Arc::new(Shared {
            log: Mutex::default(),
            phones: Mutex::default(),
            window: AtomicIsize::new(window.0 as isize),
            posted: AtomicBool::new(false),
            trial: Mutex::default(),
            doors: Mutex::default(),
        });
        UI.with(|cell| {
            *cell.borrow_mut() = Some(Ui {
                shared,
                recording: Recording::default(),
                bridge: None,
                phone: None,
                status,
                hint,
                counts,
                phones,
                again,
                list,
                yes,
                no,
                save,
                texts,
                answer,
                shown: Vec::new(),
                fonts: Vec::new(),
            });
        });
        ui(|ui| {
            ui.dress(window);
            ui.arrange(window);
            ui.show();
            ui.look();
        });
        SetTimer(Some(window), TIMER, 1000, None);
        let _ = ShowWindow(window, SW_SHOW);
    }
    Ok(())
}

impl Ui {
    /// The system's own font, larger for the state.
    fn dress(&mut self, window: HWND) {
        // SAFETY: `metrics` is sized as the call asks; the fonts live as long
        // as the window.
        unsafe {
            let size = size_of::<NONCLIENTMETRICSW>() as u32;
            let mut metrics = NONCLIENTMETRICSW { cbSize: size, ..Default::default() };
            let to = std::ptr::from_mut(&mut metrics).cast();
            if SystemParametersInfoW(
                SPI_GETNONCLIENTMETRICS,
                size,
                Some(to),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_err()
            {
                return;
            }
            let _ = window;
            let plain = CreateFontIndirectW(&metrics.lfMessageFont);
            let mut large = metrics.lfMessageFont;
            large.lfHeight = large.lfHeight * 5 / 3;
            let large = CreateFontIndirectW(&large);
            self.fonts.extend([plain, large]);
            let all = [
                self.hint,
                self.counts,
                self.phones,
                self.again,
                self.list,
                self.yes,
                self.no,
                self.save,
                self.texts,
                self.answer,
            ];
            for (control, font) in all.map(|c| (c, plain)).into_iter().chain([(self.status, large)]) {
                SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            }
        }
    }

    /// Puts everything in its place for the window's size.
    fn arrange(&self, window: HWND) {
        let mut area = RECT::default();
        // SAFETY: this program's own windows.
        unsafe {
            if GetClientRect(window, &mut area).is_err() {
                return;
            }
            let dpi = GetDpiForWindow(window).max(96) as i32;
            let px = |n: i32| n * dpi / 96;
            let (width, height, pad) = (area.right, area.bottom, px(14));
            let inner = width - 2 * pad;
            let place = |control: HWND, x: i32, y: i32, w: i32, h: i32| {
                let _ = MoveWindow(control, x, y, w.max(0), h.max(0), true);
            };
            place(self.status, pad, px(12), inner, px(30));
            place(self.hint, pad, px(44), inner, px(36));
            let again = px(110);
            let next = again + px(8);
            place(self.phones, pad, px(86), inner - 3 * next, px(240));
            place(self.again, width - pad - again - 2 * next, px(85), again, px(28));
            place(self.texts, width - pad - again - next, px(85), again, px(28));
            place(self.answer, width - pad - again, px(85), again, px(28));
            let list_top = px(124);
            let bottom = height - px(48);
            place(self.list, pad, list_top, inner, bottom - list_top);
            let button = px(150);
            place(self.yes, pad, bottom + px(10), button, px(30));
            place(self.no, pad + button + px(8), bottom + px(10), button, px(30));
            let save = px(120);
            place(self.save, width - pad - save, bottom + px(10), save, px(30));
            let from = pad + 2 * (button + px(8)) + px(8);
            place(self.counts, from, bottom + px(16), width - pad - save - px(12) - from, px(20));
            let widths = [px(76), px(120), px(170)];
            let rest = inner - widths.iter().sum::<i32>() - px(24);
            for (n, w) in widths.into_iter().chain([rest.max(px(120))]).enumerate() {
                SendMessageW(self.list, LVM_SETCOLUMNWIDTH, Some(WPARAM(n)), Some(LPARAM(w as isize)));
            }
        }
    }

    /// Asks Windows for the paired phones, off this thread.
    fn look(&self) {
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let phones = paired_phones();
            *shared.phones() = phones;
            shared.post(WM_PHONES);
        });
    }

    /// Fills the list of phones and starts with the only one there is.
    fn phones_came(&mut self) {
        let phones = self.shared.phones().clone();
        // SAFETY: this program's own combo box; the strings outlive each call.
        unsafe {
            SendMessageW(self.phones, CB_RESETCONTENT, None, None);
            for phone in &phones {
                let name = HSTRING::from(if phone.name.is_empty() { &phone.address } else { &phone.name });
                SendMessageW(self.phones, CB_ADDSTRING, None, Some(LPARAM(name.as_ptr() as isize)));
            }
            let chosen = phones.iter().position(|p| Some(&p.address) == self.phone.as_ref());
            let chosen = chosen.or_else(|| (phones.len() == 1).then_some(0));
            if let Some(n) = chosen {
                SendMessageW(self.phones, CB_SETCURSEL, Some(WPARAM(n)), None);
            }
        }
        self.phone_chosen();
        self.show();
    }

    fn phone_chosen(&mut self) {
        // SAFETY: this program's own combo box.
        let n = unsafe { SendMessageW(self.phones, CB_GETCURSEL, None, None) }.0;
        let phone = usize::try_from(n).ok().and_then(|n| self.shared.phones().get(n).cloned());
        let Some(phone) = phone.filter(|p| Some(&p.address) != self.phone.as_ref()) else { return };
        // The one before lets go first, off this thread: it can take a moment.
        if let Some(old) = self.bridge.take() {
            std::thread::spawn(move || old.stop());
        }
        let shared = self.shared.clone();
        let bridge = runner::start(
            SystemRadio::new,
            &phone.address,
            clock(),
            Some(self.recording.clone()),
            move |out: Out| {
                if shared.log().take(local_secs(), out) {
                    shared.changed();
                }
            },
        );
        self.bridge = bridge.ok();
        self.phone = Some(phone.address);
    }

    fn set_text(control: HWND, text: &str) {
        // SAFETY: the string outlives the call.
        let _ = unsafe { SetWindowTextW(control, &HSTRING::from(text)) };
    }

    /// Brings the window up to what the log says.
    fn show(&mut self) {
        self.shared.posted.store(false, Ordering::SeqCst);
        let (rows, status, hint, counts) = {
            let log = self.shared.log();
            let (status, hint) = if self.phone.is_some() {
                log.words()
            } else if self.shared.phones().is_empty() {
                (
                    "No iPhone yet",
                    "Pair it first: Windows Settings › Bluetooth & devices › Add device. On the iPhone, keep Settings › Bluetooth open. Then click Look again.",
                )
            } else {
                ("Which phone?", "Choose the iPhone below.")
            };
            let counts = format!("{} new, {} times disconnected", log.notifications, log.disconnections);
            (log.rows.clone(), status, hint, counts)
        };
        Self::set_text(self.status, status);
        Self::set_text(self.hint, hint);
        Self::set_text(self.counts, &counts);
        let grew = rows.len() > self.shown.len();
        // The oldest go when there are too many: from the first one that differs on.
        let same = rows.iter().zip(&self.shown).take_while(|(a, b)| a.about == b.about).count();
        while self.shown.len() > same {
            self.shown.pop();
            // SAFETY: this program's own list.
            unsafe { SendMessageW(self.list, LVM_DELETEITEM, Some(WPARAM(self.shown.len())), None) };
        }
        for (n, row) in rows.iter().enumerate() {
            let known = self.shown.get(n);
            if known == Some(row) {
                continue;
            }
            let gone = if row.there { "" } else { "  (gone)" };
            let cells = [&row.time, &row.app, &row.title, &format!("{}{gone}", row.words)];
            self.write(n, cells.map(String::as_str), known.is_none());
        }
        self.shown = rows;
        self.trial_buttons();
        if grew && self.chosen().is_none() && !self.shown.is_empty() {
            let last = WPARAM(self.shown.len() - 1);
            // SAFETY: this program's own list.
            unsafe { SendMessageW(self.list, LVM_ENSUREVISIBLE, Some(last), Some(LPARAM(0))) };
        }
        self.buttons();
    }

    fn write(&self, n: usize, cells: [&str; 4], new: bool) {
        for (column, text) in cells.into_iter().enumerate() {
            let mut text: Vec<u16> = text.encode_utf16().filter(|c| *c != 0).chain([0]).collect();
            let item = LVITEMW {
                mask: LVIF_TEXT,
                iItem: n as i32,
                iSubItem: column as i32,
                pszText: PWSTR(text.as_mut_ptr()),
                ..Default::default()
            };
            let message = if new && column == 0 { LVM_INSERTITEMW } else { LVM_SETITEMTEXTW };
            let at = LPARAM(std::ptr::from_ref(&item) as isize);
            // SAFETY: `item` and its text outlive the call.
            unsafe { SendMessageW(self.list, message, Some(WPARAM(n)), Some(at)) };
        }
    }

    fn chosen(&self) -> Option<&Row> {
        // SAFETY: this program's own list; -1 starts at the top.
        let n = unsafe {
            let from = WPARAM(usize::MAX);
            SendMessageW(self.list, LVM_GETNEXTITEM, Some(from), Some(LPARAM(LVNI_SELECTED as isize)))
        };
        usize::try_from(n.0).ok().and_then(|n| self.shown.get(n))
    }

    /// The row the buttons are for: the chosen one, else a call that rings.
    fn row(&self) -> Option<&Row> {
        self.chosen().or_else(|| self.shown.iter().rfind(|r| r.there && matches!(r.about, About::Call(_))))
    }

    /// The two buttons say what the iPhone offers for the row.
    fn buttons(&self) {
        let row = self.row().filter(|r| r.there);
        let yes = row.and_then(|r| r.yes.as_deref());
        let no = row.and_then(|r| r.no.as_deref());
        for (button, word) in [(self.yes, yes), (self.no, no)] {
            Self::set_text(button, word.unwrap_or("–"));
            // SAFETY: this program's own button.
            let _ = unsafe { EnableWindow(button, word.is_some()) };
        }
    }

    /// "Test texts" and "Answer newest" can be pressed when they do something.
    fn trial_buttons(&self) {
        let trial = self.shared.trial();
        let can_try = self.phone.is_some() && !trial.runs;
        let can_answer = can_try && trial.left.mailbox.is_some() && trial.left.newest.is_some();
        for (button, on) in [(self.texts, can_try), (self.answer, can_answer)] {
            // SAFETY: this program's own button.
            let _ = unsafe { EnableWindow(button, on) };
        }
    }

    /// Tries the iPhone's texts, contacts and calls, off this thread.
    fn try_texts(&self) {
        let Some(address) = self.phone.clone() else { return };
        if std::mem::replace(&mut self.shared.trial().runs, true) {
            return;
        }
        self.trial_buttons();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let Some(mut reach) = shared.reach() else {
                shared.trial().runs = false;
                return shared.post(WM_TRIED);
            };
            // The one before is let go of first: the iPhone may have room for one.
            let old = std::mem::take(&mut shared.trial().left);
            if let Some(mailbox) = old.mailbox {
                mailbox.close();
            }
            let mut all = Vec::new();
            let left = trial::run(&mut *reach, &address, &mut |tried| {
                shared.log().tried(local_secs(), &tried);
                all.push(tried);
            });
            *shared.trial() = Trial {
                runs: false,
                words: Some(trial::words(&all)),
                left,
                until: Some(Instant::now() + LISTENS_FOR),
            };
            shared.post(WM_TRIED);
        });
    }

    /// Answers the newest text, off this thread.
    fn answer_newest(&self) {
        let (mut mailbox, newest) = {
            let mut trial = self.shared.trial();
            let Some((_, number)) = trial.left.newest.clone() else { return };
            let Some(mailbox) = trial.left.mailbox.take() else { return };
            trial.runs = true;
            (mailbox, number)
        };
        self.trial_buttons();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let tried = trial::answer(&mut mailbox, &newest);
            shared.log().tried(local_secs(), &tried);
            let done = tried.1.first().is_some_and(|(_, value)| value == "yes");
            {
                let mut trial = shared.trial();
                trial.runs = false;
                trial.left.mailbox = Some(mailbox);
                trial.words = Some(
                    if done {
                        "The iPhone took the answer. Look at the iPhone: is it there, and did it arrive?"
                    } else {
                        "The iPhone didn't take the answer."
                    }
                    .into(),
                );
            }
            shared.post(WM_TRIED);
        });
    }

    fn press(&self, action: Action) {
        let (Some(row), Some(bridge)) = (self.row(), &self.bridge) else { return };
        let word = if action == Action::Positive { &row.yes } else { &row.no };
        let act = match &row.about {
            About::Call(id) => Act::Call(*id, action),
            About::Notification(key) => Act::Press(key.clone(), action),
        };
        let button = if action == Action::Positive { "yes" } else { "no" };
        let (shared, app) = (self.shared.clone(), row.app.clone());
        if word.is_some() {
            bridge.act(act, move |result: Result<(), ActError>| {
                shared.log().pressed(local_secs(), &app, button, result.is_ok());
                shared.changed();
            });
        }
    }

    fn tick(&mut self) {
        // Every few seconds is enough to see Phone Link come and go.
        if local_secs() % 5 == 0 {
            self.shared.log().phone_link(local_secs(), phone_link_runs());
        }
        if self.shared.posted.load(Ordering::SeqCst) {
            self.show();
        }
        // Long enough for a text to come: the iPhone is let go of.
        let over = {
            let mut trial = self.shared.trial();
            let over = !trial.runs && trial.until.is_some_and(|until| Instant::now() >= until);
            if over { trial.left.mailbox.take() } else { None }
        };
        if let Some(mailbox) = over {
            std::thread::spawn(move || mailbox.close());
            self.trial_buttons();
        }
    }
}

/// Whether Windows' own Phone Link runs, which may take the iPhone's connection.
fn phone_link_runs() -> bool {
    // SAFETY: a snapshot of the processes, walked and closed here; `entry` is
    // sized as the calls ask.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        let mut runs = false;
        while more && !runs {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            runs = String::from_utf16_lossy(&entry.szExeFile[..len])
                .eq_ignore_ascii_case("PhoneExperienceHost.exe");
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        runs
    }
}

/// Asks for a folder.
fn pick_folder(window: HWND) -> Option<PathBuf> {
    // SAFETY: the picker's own objects; the path is freed after it's copied.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dialog.SetTitle(w!("Where should the two files go?")).ok()?;
        dialog.Show(Some(window)).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0.cast()));
        path
    }
}

fn write_files(folder: &Path, at: i64, counts: &str, raw: &str) -> std::io::Result<(PathBuf, PathBuf)> {
    let counts_file = folder.join(log::file_name("counts", at, "csv"));
    let raw_file = folder.join(log::file_name("raw", at, "txt"));
    std::fs::write(&counts_file, counts)?;
    std::fs::write(&raw_file, format!("{}{raw}", log::RAW_HEAD))?;
    Ok((counts_file, raw_file))
}

/// Asks where, and writes both files. Not under the window's state: the
/// picker runs a message loop of its own.
fn save(window: HWND) -> bool {
    let Some(folder) = pick_folder(window) else { return false };
    let Some((counts, raw)) = ui(|ui| (ui.shared.log().counts(), ui.recording.text())) else { return false };
    match write_files(&folder, local_secs(), &counts, &raw) {
        Ok((counts, raw)) => {
            ui(|ui| ui.shared.log().unsaved = false);
            ask(
                Some(window),
                &format!(
                    "Saved.\n\nSend us only this one. It has times, app names and yes or no:\n{}\n\n\
                     This one has everything the iPhone sent, messages and codes included. Keep it on this PC, \
                     never put it on the internet, and delete it when it isn't needed any more:\n{}",
                    counts.display(),
                    raw.display()
                ),
                MB_OK | MB_ICONINFORMATION,
            );
            true
        }
        Err(e) => {
            ask(Some(window), &format!("The files couldn't be written: {e}"), MB_OK | MB_ICONWARNING);
            false
        }
    }
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_SIZE => {
            ui(|ui| ui.arrange(window));
        }
        WM_DPICHANGED => {
            // SAFETY: Windows gives the rectangle it suggests.
            let to = unsafe { &*(lparam.0 as *const RECT) };
            // SAFETY: this program's own window.
            let _ =
                unsafe { MoveWindow(window, to.left, to.top, to.right - to.left, to.bottom - to.top, true) };
        }
        WM_GETMINMAXINFO => {
            // SAFETY: Windows gives a MINMAXINFO to fill in.
            let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            (info.ptMinTrackSize.x, info.ptMinTrackSize.y) = (720, 420);
        }
        WM_CHANGED => {
            ui(Ui::show);
        }
        WM_PHONES => {
            ui(Ui::phones_came);
        }
        WM_TRIED => {
            let words = ui(|ui| {
                ui.show();
                ui.shared.trial().words.take()
            });
            if let Some(words) = words.flatten() {
                ask(Some(window), &words, MB_OK | MB_ICONINFORMATION);
            }
        }
        WM_TIMER => {
            ui(Ui::tick);
        }
        WM_COMMAND => {
            let (id, code) = (wparam.0 & 0xFFFF, (wparam.0 >> 16) as u32 & 0xFFFF);
            match id {
                ID_PHONES if code == CBN_SELCHANGE => {
                    ui(|ui| {
                        ui.phone_chosen();
                        ui.show();
                    });
                }
                ID_AGAIN if code == 0 => {
                    ui(|ui| {
                        ui.look();
                        if let Some(bridge) = &ui.bridge {
                            bridge.refresh();
                        }
                    });
                }
                ID_YES if code == 0 => {
                    ui(|ui| ui.press(Action::Positive));
                }
                ID_NO if code == 0 => {
                    ui(|ui| ui.press(Action::Negative));
                }
                ID_TEXTS if code == 0 => {
                    let go = ask(
                        Some(window),
                        "This asks the iPhone once for its texts, contacts and recent calls, and marks the newest \
                         unread text as read. Only how many there are goes into the results.\n\nIt can take a \
                         minute, and the iPhone may ask you to allow it. Start?",
                        MB_OKCANCEL | MB_ICONINFORMATION,
                    );
                    if go == IDOK.0 {
                        ui(|ui| ui.try_texts());
                    }
                }
                ID_ANSWER if code == 0 => {
                    let who = ui(|ui| ui.shared.trial().left.newest.clone()).flatten();
                    if let Some((name, _)) = who
                        && ask(
                            Some(window),
                            &format!(
                                "This sends a text from your iPhone to {name}:\n\n\"This is a test from my PC. No \
                                 need to answer.\"\n\nYour provider may charge for it. Send it?"
                            ),
                            MB_YESNO | MB_ICONWARNING,
                        ) == IDYES.0
                    {
                        ui(|ui| ui.answer_newest());
                    }
                }
                ID_SAVE if code == 0 => {
                    save(window);
                }
                _ => {}
            }
        }
        WM_NOTIFY => {
            // SAFETY: a WM_NOTIFY's lParam starts with an NMHDR.
            let header = unsafe { &*(lparam.0 as *const NMHDR) };
            if header.idFrom == ID_LIST && header.code == LVN_ITEMCHANGED {
                ui(|ui| ui.buttons());
            }
        }
        WM_CLOSE => {
            let unsaved = ui(|ui| ui.shared.log().unsaved && ui.phone.is_some()).unwrap_or(false);
            let keep = unsaved
                && ask(
                    Some(window),
                    "Close without saving the results? Nothing of them is kept.",
                    MB_YESNO | MB_ICONWARNING,
                ) != IDYES.0;
            if !keep {
                // SAFETY: this program's own window.
                let _ = unsafe { DestroyWindow(window) };
            }
        }
        WM_DESTROY => {
            ui(|ui| ui.shared.window.store(0, Ordering::SeqCst));
            // SAFETY: ends this thread's loop.
            unsafe { PostQuitMessage(0) };
        }
        // SAFETY: everything else as Windows does it.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_files_are_written_side_by_side() {
        let dir = std::env::temp_dir().join(format!("iphone-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (counts, raw) = write_files(&dir, 1_798_106_400, "c", "1 connected\n").unwrap();
        assert_eq!(std::fs::read_to_string(counts).unwrap(), "c");
        let raw = std::fs::read_to_string(raw).unwrap();
        assert!(raw.starts_with('#') && raw.ends_with("1 connected\n"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn this_pcs_clock_is_read() {
        assert!(local_secs() > 1_700_000_000);
        let _ = phone_link_runs();
    }

    /// Opens the window for real, shows some rows in it, and closes it.
    #[test]
    fn the_window_opens_and_shows_what_comes() {
        open().unwrap();
        let rows = ui(|ui| {
            use nectarlink_iphone_bt::session::{Call, CallStage, Event};
            let call = |stage| Call {
                id: 1,
                stage,
                incoming: true,
                name: "Mum".into(),
                app: "com.apple.mobilephone".into(),
                app_name: "Phone".into(),
                answers: stage == CallStage::Ringing,
                ends: stage != CallStage::Ended,
            };
            ui.shared.log().take(local_secs(), Out::Event(Event::Call(call(CallStage::Ringing))));
            ui.show();
            let ringing = ui.row().and_then(|r| r.yes.clone());
            ui.shared.log().take(local_secs(), Out::Event(Event::Call(call(CallStage::Ended))));
            ui.show();
            assert!(ui.row().is_none());
            (ui.shown.len(), ringing)
        });
        assert_eq!(rows, Some((1, Some("Answer".into()))));
        let window = ui(|ui| ui.shared.window.load(Ordering::SeqCst)).unwrap();
        // SAFETY: this test's own window.
        unsafe { DestroyWindow(HWND(window as *mut _)) }.unwrap();
    }
}
