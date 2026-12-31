// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The screen that shows the enrollment code, in the elevated setup step for
//! phone control of admin prompts (`secure_desktop_service::run_enroll`).
//!
//! The code goes on a desktop of its own, made for this and open only to
//! SYSTEM and Administrators. The user's programs can't open it, so they
//! can't capture it, read its windows or draw over it. If anything switches
//! the screen away from it, the screen reports [`ScreenEvent::Interrupted`]
//! and the setup step drops that code. Whatever happens, the guard switches
//! back to the user's own desktop on the way out.
//!
//! Plain Win32 on purpose: this runs as an administrator, and Qt would read
//! plugin and import paths from the user's own environment. Its few strings
//! come from [`STRINGS`], since Qt's translations aren't loaded here.

#![allow(unsafe_code)]

use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicIsize, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::time::Duration;

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Globalization::GetUserDefaultUILanguage,
        Graphics::Gdi::{
            BeginPaint, CreateFontIndirectW, CreateSolidBrush, DT_CENTER, DT_NOPREFIX, DT_RTLREADING,
            DT_WORDBREAK, DeleteObject, DrawTextW, EndPaint, FillRect, HFONT, HGDIOBJ, InvalidateRect,
            PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
        },
        Security::SECURITY_ATTRIBUTES,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::{
                BS_PUSHBUTTON, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                GetClientRect, GetMessageW, GetSystemMetrics, HMENU, IDC_ARROW, IsDialogMessageW, KillTimer,
                LoadCursorW, MSG, NONCLIENTMETRICSW, PostMessageW, PostQuitMessage, RegisterClassW,
                SM_CXSCREEN, SM_CYSCREEN, SPI_GETNONCLIENTMETRICS, SW_SHOW,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetForegroundWindow, SetTimer,
                SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage, WINDOW_EX_STYLE,
                WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_PAINT, WM_SETFONT, WM_TIMER,
                WNDCLASSW, WS_CHILD, WS_EX_LAYOUTRTL, WS_EX_TOPMOST, WS_POPUP, WS_TABSTOP, WS_VISIBLE,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// What happened on the code screen, besides the setup step closing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenEvent {
    /// The user pressed Cancel or Escape.
    Cancelled,
    /// The screen couldn't be shown, or something switched away from it: the
    /// code may have been seen somewhere else, so it's dropped.
    Interrupted,
}

/// The texts the screen shows, by language.
pub struct Strings {
    pub heading: &'static str,
    pub body: &'static str,
    pub retry: &'static str,
    pub foot: &'static str,
    pub cancel: &'static str,
}

/// Every language the app speaks (`crate::i18n`), English first.
pub const STRINGS: &[(&str, Strings)] = &[
    (
        "en",
        Strings {
            heading: "Type this code on your phone",
            body: "Your phone shows a box for it. That lets the phone answer admin prompts on this PC.",
            retry: "That code didn't match. Here's a new one.",
            foot: "This screen is only for NectarLink and closes by itself when you're done.",
            cancel: "Cancel",
        },
    ),
    (
        "ar",
        Strings {
            heading: "اكتب هذا الرمز على هاتفك",
            body: "يعرض هاتفك مربعًا له. يتيح ذلك للهاتف الرد على مطالبات المسؤول على هذا الكمبيوتر.",
            retry: "لم يتطابق ذلك الرمز. إليك رمزًا جديدًا.",
            foot: "هذه الشاشة خاصة بـ NectarLink فقط وتُغلق تلقائيًا عند الانتهاء.",
            cancel: "إلغاء",
        },
    ),
    (
        "de",
        Strings {
            heading: "Gib diesen Code auf deinem Handy ein",
            body: "Dein Handy zeigt ein Feld dafür. Damit kann das Handy Administratoranfragen auf diesem PC beantworten.",
            retry: "Der Code hat nicht gepasst. Hier ist ein neuer.",
            foot: "Dieser Bildschirm gehört nur zu NectarLink und schließt sich von selbst, wenn du fertig bist.",
            cancel: "Abbrechen",
        },
    ),
    (
        "es",
        Strings {
            heading: "Escribe este código en tu teléfono",
            body: "Tu teléfono muestra un campo para él. Así el teléfono podrá responder a las solicitudes de administrador en este PC.",
            retry: "Ese código no coincidía. Aquí tienes uno nuevo.",
            foot: "Esta pantalla es solo de NectarLink y se cierra sola cuando termines.",
            cancel: "Cancelar",
        },
    ),
    (
        "id",
        Strings {
            heading: "Ketik kode ini di ponsel Anda",
            body: "Ponsel Anda menampilkan kotak untuknya. Dengan itu ponsel dapat menjawab permintaan admin di PC ini.",
            retry: "Kode itu tidak cocok. Ini kode baru.",
            foot: "Layar ini hanya untuk NectarLink dan tertutup sendiri setelah selesai.",
            cancel: "Batal",
        },
    ),
    (
        "ja",
        Strings {
            heading: "このコードをスマートフォンに入力してください",
            body: "スマートフォンに入力欄が表示されます。入力すると、スマートフォンでこの PC の管理者の確認に応答できるようになります。",
            retry: "コードが一致しませんでした。新しいコードはこちらです。",
            foot: "この画面は NectarLink 専用で、終わると自動で閉じます。",
            cancel: "キャンセル",
        },
    ),
    (
        "ko",
        Strings {
            heading: "이 코드를 휴대폰에 입력하세요",
            body: "휴대폰에 입력란이 표시됩니다. 입력하면 휴대폰으로 이 PC의 관리자 확인에 응답할 수 있습니다.",
            retry: "코드가 일치하지 않았습니다. 새 코드입니다.",
            foot: "이 화면은 NectarLink 전용이며 끝나면 저절로 닫힙니다.",
            cancel: "취소",
        },
    ),
    (
        "pl",
        Strings {
            heading: "Wpisz ten kod na telefonie",
            body: "Telefon pokazuje na niego pole. Dzięki temu telefon będzie mógł odpowiadać na monity administratora na tym komputerze.",
            retry: "Ten kod się nie zgadzał. Oto nowy.",
            foot: "Ten ekran należy tylko do NectarLink i zamknie się sam, gdy skończysz.",
            cancel: "Anuluj",
        },
    ),
    (
        "pt_BR",
        Strings {
            heading: "Digite este código no seu celular",
            body: "Seu celular mostra um campo para ele. Assim o celular pode responder a pedidos de administrador neste PC.",
            retry: "Esse código não confere. Aqui está um novo.",
            foot: "Esta tela é só do NectarLink e fecha sozinha quando você terminar.",
            cancel: "Cancelar",
        },
    ),
    (
        "ru",
        Strings {
            heading: "Введите этот код на телефоне",
            body: "Телефон покажет для него поле. Так телефон сможет отвечать на запросы администратора на этом ПК.",
            retry: "Этот код не совпал. Вот новый.",
            foot: "Этот экран только для NectarLink и закроется сам, когда вы закончите.",
            cancel: "Отмена",
        },
    ),
    (
        "tr",
        Strings {
            heading: "Bu kodu telefonunuza yazın",
            body: "Telefonunuz bunun için bir kutu gösterir. Böylece telefon bu bilgisayardaki yönetici isteklerine yanıt verebilir.",
            retry: "O kod eşleşmedi. İşte yeni bir kod.",
            foot: "Bu ekran yalnızca NectarLink içindir ve işiniz bitince kendiliğinden kapanır.",
            cancel: "İptal",
        },
    ),
    (
        "uk",
        Strings {
            heading: "Введіть цей код на телефоні",
            body: "Телефон покаже для нього поле. Так телефон зможе відповідати на запити адміністратора на цьому ПК.",
            retry: "Цей код не збігся. Ось новий.",
            foot: "Цей екран лише для NectarLink і закриється сам, коли ви закінчите.",
            cancel: "Скасувати",
        },
    ),
    (
        "vi",
        Strings {
            heading: "Nhập mã này trên điện thoại",
            body: "Điện thoại hiển thị một ô để nhập. Nhờ đó điện thoại có thể trả lời yêu cầu quản trị viên trên máy tính này.",
            retry: "Mã đó không khớp. Đây là mã mới.",
            foot: "Màn hình này chỉ dành cho NectarLink và tự đóng khi bạn xong.",
            cancel: "Hủy",
        },
    ),
    (
        "zh_CN",
        Strings {
            heading: "在手机上输入此代码",
            body: "你的手机会显示一个输入框。输入后，手机就能回应这台电脑上的管理员提示。",
            retry: "那个代码不匹配。这是新的代码。",
            foot: "此屏幕仅供 NectarLink 使用，完成后会自动关闭。",
            cancel: "取消",
        },
    ),
    (
        "zh_TW",
        Strings {
            heading: "在手機上輸入此代碼",
            body: "你的手機會顯示一個輸入框。輸入後，手機就能回應這台電腦上的系統管理員提示。",
            retry: "那組代碼不符。這是新的代碼。",
            foot: "此畫面僅供 NectarLink 使用，完成後會自動關閉。",
            cancel: "取消",
        },
    ),
    (
        "fr",
        Strings {
            heading: "Tapez ce code sur votre téléphone",
            body: "Votre téléphone affiche un champ pour cela. Il pourra ensuite répondre aux demandes d'administrateur sur ce PC.",
            retry: "Ce code ne correspondait pas. En voici un nouveau.",
            foot: "Cet écran est réservé à NectarLink et se ferme tout seul une fois que vous avez terminé.",
            cancel: "Annuler",
        },
    ),
    (
        "fa",
        Strings {
            heading: "این کد را در گوشی خود وارد کنید",
            body: "گوشی شما کادری برای آن نشان می‌دهد. با این کار گوشی می‌تواند به درخواست‌های مدیر در این کامپیوتر پاسخ دهد.",
            retry: "آن کد مطابقت نداشت. این هم کد جدید.",
            foot: "این صفحه فقط برای NectarLink است و وقتی کارتان تمام شد خودش بسته می‌شود.",
            cancel: "لغو",
        },
    ),
];

/// The app's language code for a Windows UI language ID (`LANGID`).
pub fn language_for(langid: u16) -> &'static str {
    let primary = langid & 0x3FF;
    match primary {
        0x01 => "ar",
        0x07 => "de",
        0x0A => "es",
        0x0C => "fr",
        0x29 => "fa",
        0x21 => "id",
        0x11 => "ja",
        0x12 => "ko",
        0x15 => "pl",
        0x16 if langid == 0x0416 => "pt_BR",
        0x19 => "ru",
        0x1F => "tr",
        0x22 => "uk",
        0x2A => "vi",
        // Chinese: Traditional for Taiwan (0x0404), Hong Kong (0x0C04) and Macau (0x1404).
        0x04 if matches!(langid, 0x0404 | 0x0C04 | 0x1404) => "zh_TW",
        0x04 => "zh_CN",
        _ => "en",
    }
}

/// The texts for `language`, English when there are none.
pub fn strings_for(language: &str) -> &'static Strings {
    STRINGS.iter().find(|(code, _)| *code == language).map_or(&STRINGS[0].1, |(_, s)| s)
}

/// Whether `language` is written right to left.
pub fn is_rtl(language: &str) -> bool {
    matches!(language, "ar" | "fa")
}

/// The code in two groups of three, easier to read and type.
pub fn grouped(code: &str) -> String {
    if code.len() == 6 && code.is_ascii() {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_owned()
    }
}

const ID_CANCEL: i32 = 2; // IDCANCEL, so Escape presses it
const TIMER_WATCH: usize = 1;
/// `WM_APP + 1`: the code or the retry note changed; repaint.
const MSG_REFRESH: u32 = WM_APP + 1;

/// SYSTEM and Administrators only: the user's own programs (BA deny-only in
/// their token) can't open this desktop at all.
const DESKTOP_SDDL: &str = "O:BAD:P(A;;GA;;;SY)(A;;GA;;;BA)";
const GENERIC_ALL: u32 = 0x1000_0000;
const DESKTOP_SWITCHDESKTOP: u32 = 0x0100;
const DESKTOP_READOBJECTS: u32 = 0x0001;
const UOI_NAME: i32 = 2;

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateDesktopW(
        name: PCWSTR,
        device: PCWSTR,
        devmode: *const std::ffi::c_void,
        flags: u32,
        access: u32,
        attributes: *const SECURITY_ATTRIBUTES,
    ) -> isize;
    fn OpenDesktopW(name: PCWSTR, flags: u32, inherit: i32, access: u32) -> isize;
    fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> isize;
    fn SwitchDesktop(desktop: isize) -> i32;
    fn SetThreadDesktop(desktop: isize) -> i32;
    fn CloseDesktop(desktop: isize) -> i32;
    fn GetUserObjectInformationW(
        object: isize,
        index: i32,
        info: *mut std::ffi::c_void,
        length: u32,
        needed: *mut u32,
    ) -> i32;
}

#[derive(Default)]
struct Shown {
    code: String,
    retry: bool,
}

/// The open screen's window, its desktop's name, what it shows, and where
/// its events go.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Set when the setup step closes the screen, so a screen still starting up
/// never switches to its desktop after the step has given up on it.
static CLOSING: AtomicBool = AtomicBool::new(false);
/// How long `open` waits for the screen's window to exist.
const START_WAIT: Duration = Duration::from_secs(10);
static SHOWN: Mutex<Shown> = Mutex::new(Shown { code: String::new(), retry: false });
static EVENTS: Mutex<Option<Sender<ScreenEvent>>> = Mutex::new(None);
static TEXTS: Mutex<Option<(&'static Strings, bool)>> = Mutex::new(None);
static DESKTOP_NAME: Mutex<String> = Mutex::new(String::new());

fn report(event: ScreenEvent) {
    if let Some(tx) = EVENTS.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = tx.send(event);
    }
}

fn texts() -> (&'static Strings, bool) {
    TEXTS.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or((&STRINGS[0].1, false))
}

/// The code screen while it's up. Dropping it closes the screen.
pub struct CodeScreen {
    thread: Option<std::thread::JoinHandle<()>>,
}

impl CodeScreen {
    /// Opens the screen on a private desktop of its own and switches to it,
    /// showing `code`. Events (Cancel, an interruption) arrive on the receiver.
    /// Returns once the window exists (or couldn't be made), so dropping the
    /// screen right after can always close it.
    pub fn open(code: &str) -> (Self, Receiver<ScreenEvent>) {
        CLOSING.store(false, Ordering::Release);
        let (tx, rx) = mpsc::channel();
        *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        {
            let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
            shown.code = grouped(code);
            shown.retry = false;
        }
        // SAFETY: plain Win32 query with no arguments.
        let language = language_for(unsafe { GetUserDefaultUILanguage() });
        *TEXTS.lock().unwrap_or_else(|e| e.into_inner()) = Some((strings_for(language), is_rtl(language)));
        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("sd-code-screen".into())
            .spawn(move || {
                if !run_screen(ready_tx) {
                    report(ScreenEvent::Interrupted);
                }
            })
            .ok();
        if thread.is_none() {
            report(ScreenEvent::Interrupted);
        }
        // The window exists, or the thread gave up (the sender is gone).
        let _ = ready_rx.recv_timeout(START_WAIT);
        (Self { thread }, rx)
    }

    /// Shows a fresh code after one that didn't match.
    pub fn show_new_code(&self, code: &str) {
        {
            let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
            let mut old = std::mem::take(&mut shown.code).into_bytes();
            nectarlink_core::secure_desktop::wipe_bytes(&mut old);
            shown.code = grouped(code);
            shown.retry = true;
        }
        post(MSG_REFRESH);
    }
}

impl Drop for CodeScreen {
    fn drop(&mut self) {
        CLOSING.store(true, Ordering::Release);
        post(WM_CLOSE);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        let mut old = std::mem::take(&mut shown.code).into_bytes();
        nectarlink_core::secure_desktop::wipe_bytes(&mut old);
        EVENTS.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

fn post(msg: u32) {
    let hwnd = WINDOW.load(Ordering::Acquire);
    if hwnd != 0 {
        // SAFETY: posting to a window this process made; a stale handle just fails.
        let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0)) };
    }
}

fn desktop_name(hdesk: isize) -> Option<String> {
    let mut name = [0u16; 128];
    let mut needed = 0u32;
    // SAFETY: a desktop handle and a stack buffer of the size passed.
    let ok = unsafe {
        GetUserObjectInformationW(
            hdesk,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            std::mem::size_of_val(&name) as u32,
            &mut needed,
        ) != 0
    };
    ok.then(|| {
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..len])
    })
}

/// The name of the desktop that has the screen and keyboard right now.
fn input_desktop_name() -> Option<String> {
    // SAFETY: a read-only desktop query, closed straight away.
    unsafe {
        let h = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if h == 0 {
            return None;
        }
        let name = desktop_name(h);
        CloseDesktop(h);
        name
    }
}

/// Owns the private desktop and, on the way out (also on a panic), switches
/// back to the user's own desktop if the private one still has the screen.
struct PrivateDesktop {
    desktop: isize,
    default: isize,
    name: String,
}

impl PrivateDesktop {
    fn create() -> Option<Self> {
        let mut rnd = [0u8; 8];
        if !super::secure_random(&mut rnd) {
            return None;
        }
        let name = format!("NectarLinkCode{}", rnd.iter().map(|b| format!("{b:02x}")).collect::<String>());
        let descriptor = super::secure_desktop_service::Descriptor::from_sddl(DESKTOP_SDDL).ok()?;
        let attrs = descriptor.attributes();
        let wide = HSTRING::from(name.as_str());
        // SAFETY: a new desktop with an explicit SYSTEM/Administrators-only DACL.
        let desktop = unsafe {
            CreateDesktopW(PCWSTR(wide.as_ptr()), PCWSTR::null(), std::ptr::null(), 0, GENERIC_ALL, &attrs)
        };
        if desktop == 0 {
            return None;
        }
        // SAFETY: the user's own desktop, opened only to switch back to it.
        let default = unsafe { OpenDesktopW(w!("Default"), 0, 0, DESKTOP_SWITCHDESKTOP) };
        if default == 0 {
            // SAFETY: the desktop made above.
            unsafe { CloseDesktop(desktop) };
            return None;
        }
        Some(Self { desktop, default, name })
    }
}

impl Drop for PrivateDesktop {
    fn drop(&mut self) {
        // Only take the screen back from our own desktop; if something else
        // (Ctrl+Alt+Del, a UAC prompt) has it, leave it there.
        if input_desktop_name().is_some_and(|n| n.eq_ignore_ascii_case(&self.name)) {
            // SAFETY: the user's own desktop handle opened in `create`.
            unsafe { SwitchDesktop(self.default) };
        }
        // SAFETY: handles opened in `create`, closed once.
        unsafe {
            CloseDesktop(self.default);
            CloseDesktop(self.desktop);
        }
    }
}

fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}

/// `RGB(r, g, b)` as Windows wants it.
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

struct Fonts {
    heading: HFONT,
    body: HFONT,
    code: HFONT,
}

static FONTS: Mutex<Option<(isize, isize, isize)>> = Mutex::new(None);

/// Runs the screen until it closes. `false` if it couldn't be shown.
fn run_screen(ready: Sender<()>) -> bool {
    let Some(private) = PrivateDesktop::create() else { return false };
    *DESKTOP_NAME.lock().unwrap_or_else(|e| e.into_inner()) = private.name.clone();
    // SAFETY: this thread has no windows or hooks yet, so it can move to the new desktop.
    if unsafe { SetThreadDesktop(private.desktop) } == 0 {
        return false;
    }
    // SAFETY: before this process makes windows.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let (t, rtl) = texts();
    // SAFETY: class registration and window creation with static strings; the
    // window procedure only touches this module's statics.
    unsafe {
        let Ok(instance) = GetModuleHandleW(None) else { return false };
        let class = w!("NectarLinkSecureDesktopCodeScreen");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let ex = if rtl { WS_EX_TOPMOST | WS_EX_LAYOUTRTL } else { WS_EX_TOPMOST };
        let Ok(hwnd) = CreateWindowExW(
            ex,
            class,
            w!("NectarLink"),
            WINDOW_STYLE(WS_POPUP.0),
            0,
            0,
            sw,
            sh,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return false;
        };
        WINDOW.store(hwnd.0 as isize, Ordering::Release);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let _ = SystemParametersInfoW(
            SPI_GETNONCLIENTMETRICS,
            metrics.cbSize,
            Some(std::ptr::from_mut(&mut metrics).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let mut body = metrics.lfMessageFont;
        body.lfHeight = -scaled(16, dpi);
        let mut heading = body;
        heading.lfHeight = -scaled(26, dpi);
        heading.lfWeight = 600;
        let mut code = body;
        code.lfHeight = -scaled(72, dpi);
        code.lfWeight = 600;
        let fonts = Fonts {
            heading: CreateFontIndirectW(&heading),
            body: CreateFontIndirectW(&body),
            code: CreateFontIndirectW(&code),
        };
        *FONTS.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((fonts.heading.0 as isize, fonts.body.0 as isize, fonts.code.0 as isize));

        let (bw, bh) = (scaled(120, dpi), scaled(36, dpi));
        let cancel_text = HSTRING::from(t.cancel);
        let cancel = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            &cancel_text,
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_PUSHBUTTON as u32),
            (sw - bw) / 2,
            sh / 2 + scaled(190, dpi),
            bw,
            bh,
            Some(hwnd),
            Some(HMENU(ID_CANCEL as isize as *mut _)),
            None,
            None,
        )
        .unwrap_or_default();
        SendMessageW(cancel, WM_SETFONT, Some(WPARAM(fonts.body.0 as usize)), Some(LPARAM(1)));

        // From here a WM_CLOSE posted by `CodeScreen::drop` reaches the loop below.
        let _ = ready.send(());
        // Closed while starting up: never take the screen.
        if CLOSING.load(Ordering::Acquire) {
            let _ = DestroyWindow(hwnd);
            WINDOW.store(0, Ordering::Release);
            return true;
        }
        // Switch only once everything is in place, so the user never sees a blank desktop.
        if SwitchDesktop(private.desktop) == 0 {
            let _ = DestroyWindow(hwnd);
            WINDOW.store(0, Ordering::Release);
            return false;
        }
        // Twice on purpose: ShellExecute started this process hidden, and the
        // process's first ShowWindow takes that state instead of SW_SHOW.
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(hwnd, None, 0, 0, sw, sh, Default::default());
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), TIMER_WATCH, 100, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if IsDialogMessageW(hwnd, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        WINDOW.store(0, Ordering::Release);
        FONTS.lock().unwrap_or_else(|e| e.into_inner()).take();
        for font in [fonts.heading, fonts.body, fonts.code] {
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }
    drop(private);
    true
}

/// Draws one block of text centred in `area`, moving its top down past it.
fn draw_block(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    font: isize,
    color: COLORREF,
    text: &str,
    area: &mut RECT,
    gap: i32,
    rtl: bool,
) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut flags = DT_CENTER | DT_WORDBREAK | DT_NOPREFIX;
    if rtl {
        flags |= DT_RTLREADING;
    }
    // SAFETY: a paint DC, a live font, and a buffer DrawText may not grow (no DT_MODIFYSTRING).
    unsafe {
        SelectObject(hdc, HGDIOBJ(font as *mut _));
        SetTextColor(hdc, color);
        let mut measure = *area;
        DrawTextW(hdc, &mut wide, &mut measure, flags | windows::Win32::Graphics::Gdi::DT_CALCRECT);
        let height = measure.bottom - measure.top;
        let mut target = RECT { bottom: area.top + height, ..*area };
        DrawTextW(hdc, &mut wide, &mut target, flags);
        area.top += height + gap;
    }
}

fn paint(hwnd: HWND) {
    let (t, rtl) = texts();
    let Some((heading, body, code)) = *FONTS.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let (shown_code, retry) = {
        let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        (shown.code.clone(), shown.retry)
    };
    // SAFETY: standard WM_PAINT handling on our own window.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        // Calm paper background and ink text; nothing green.
        let brush = CreateSolidBrush(rgb(0xF5, 0xF2, 0xEB));
        FillRect(hdc, &client, brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
        SetBkMode(hdc, TRANSPARENT);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let width = scaled(560, dpi).min(client.right - client.left);
        let left = (client.right - client.left - width) / 2;
        let mut area = RECT {
            left,
            right: left + width,
            top: client.bottom / 2 - scaled(170, dpi),
            bottom: client.bottom,
        };
        let ink = rgb(0x1C, 0x1B, 0x1F);
        let muted = rgb(0x5A, 0x57, 0x5E);
        draw_block(hdc, heading, ink, t.heading, &mut area, scaled(28, dpi), rtl);
        draw_block(hdc, code, ink, &shown_code, &mut area, scaled(24, dpi), false);
        if retry {
            draw_block(hdc, body, ink, t.retry, &mut area, scaled(12, dpi), rtl);
        }
        draw_block(hdc, body, muted, t.body, &mut area, scaled(12, dpi), rtl);
        draw_block(hdc, body, muted, t.foot, &mut area, 0, rtl);
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            return LRESULT(0);
        }
        MSG_REFRESH => {
            // SAFETY: our own window.
            let _ = unsafe { InvalidateRect(Some(hwnd), None, true) };
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == TIMER_WATCH => {
            // Anything else has the screen now: the code may be seen elsewhere.
            let ours = DESKTOP_NAME.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if !input_desktop_name().is_some_and(|n| n.eq_ignore_ascii_case(&ours)) {
                report(ScreenEvent::Interrupted);
                // SAFETY: our own window, from its own thread.
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_WATCH);
                    let _ = DestroyWindow(hwnd);
                }
            }
            return LRESULT(0);
        }
        WM_COMMAND if (wparam.0 & 0xFFFF) as i32 == ID_CANCEL => {
            report(ScreenEvent::Cancelled);
            // SAFETY: our own window, from its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            return LRESULT(0);
        }
        WM_CLOSE => {
            // SAFETY: our own window, from its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            return LRESULT(0);
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_app_language_has_every_text() {
        // Against the app's own list, so a language added there can't be missed here.
        let offered: Vec<&str> =
            crate::i18n::LANGUAGES.iter().map(|(code, _)| *code).filter(|code| !code.is_empty()).collect();
        assert_eq!(STRINGS.len(), offered.len());
        for code in offered {
            assert!(STRINGS.iter().any(|(c, _)| *c == code), "{code} missing");
            let s = strings_for(code);
            for text in [s.heading, s.body, s.retry, s.foot, s.cancel] {
                assert!(!text.trim().is_empty(), "{code} has an empty text");
                assert!(!text.contains('\u{2014}') && !text.contains('\u{2013}'), "{code} has a dash");
            }
            assert!(code == "en" || s.heading != STRINGS[0].1.heading, "{code} is untranslated");
        }
    }

    #[test]
    fn windows_languages_map_to_the_apps() {
        assert_eq!(language_for(0x0409), "en");
        assert_eq!(language_for(0x0407), "de");
        assert_eq!(language_for(0x0416), "pt_BR");
        assert_eq!(language_for(0x0816), "en"); // Portuguese (Portugal): not offered
        assert_eq!(language_for(0x0804), "zh_CN");
        assert_eq!(language_for(0x0404), "zh_TW");
        assert_eq!(language_for(0x0C04), "zh_TW");
        assert_eq!(language_for(0x0401), "ar");
        assert_eq!(language_for(0x0421), "id");
        assert_eq!(strings_for("xx").cancel, "Cancel");
        assert_eq!(language_for(0x040C), "fr");
        assert_eq!(language_for(0x0429), "fa");
        assert!(is_rtl("ar") && is_rtl("fa") && !is_rtl("de"));
    }

    #[test]
    fn the_code_reads_in_two_groups() {
        assert_eq!(grouped("482913"), "482 913");
        assert_eq!(grouped("12345"), "12345");
    }
}
