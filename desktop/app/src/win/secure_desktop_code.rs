// SPDX-License-Identifier: GPL-3.0-or-later
//! The window where the user types the code their phone shows, in the
//! elevated setup step for phone control of admin prompts
//! (`secure_desktop_service::run_enroll`).
//!
//! Plain Win32 on purpose: this runs as an administrator, and Qt would read
//! plugin and import paths from the user's own environment. The window runs at
//! high integrity, so the user's own programs can't type into it or read it
//! (UIPI). Its few strings come from [`STRINGS`], since Qt's translations
//! aren't loaded here.

#![allow(unsafe_code)]

use std::sync::{
    Mutex,
    atomic::{AtomicIsize, Ordering},
    mpsc::{self, Receiver, Sender},
};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Globalization::GetUserDefaultUILanguage,
        Graphics::Gdi::{
            CreateFontIndirectW, DeleteObject, GetStockObject, HBRUSH, HFONT, HGDIOBJ, WHITE_BRUSH,
        },
        System::{Diagnostics::Debug::MessageBeep, LibraryLoader::GetModuleHandleW},
        UI::{
            Controls::EM_LIMITTEXT,
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::{
                BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CreateWindowExW, DefWindowProcW, DestroyWindow,
                DispatchMessageW, ES_CENTER, ES_NUMBER, GetMessageW, GetSystemMetrics, GetWindowTextW, HMENU,
                HWND_TOPMOST, IDC_ARROW, IsDialogMessageW, LoadCursorW, MB_ICONWARNING, MSG,
                NONCLIENTMETRICSW, PostMessageW, PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN,
                SPI_GETNONCLIENTMETRICS, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetForegroundWindow, SetWindowPos,
                SetWindowTextW, ShowWindow, SystemParametersInfoW, TranslateMessage, WINDOW_EX_STYLE,
                WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD,
                WS_EX_DLGMODALFRAME, WS_EX_TOPMOST, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// What the user did with the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeResult {
    /// The digits they typed (already checked to be a whole code).
    Code(String),
    /// They closed it or pressed Cancel.
    Cancelled,
}

/// The texts the window shows, by language.
pub struct Strings {
    pub title: &'static str,
    pub heading: &'static str,
    pub body: &'static str,
    pub warning: &'static str,
    pub ok: &'static str,
    pub cancel: &'static str,
    pub incomplete: &'static str,
}

/// Every language the app speaks (`crate::i18n`), English first.
pub const STRINGS: &[(&str, Strings)] = &[
    (
        "en",
        Strings {
            title: "NectarLink",
            heading: "Type the code from your phone",
            body: "Your phone shows a 6-digit code. Type it here to let that phone answer admin prompts on this PC.",
            warning: "Only type a code your phone shows. Never type a code shown on this PC.",
            ok: "Continue",
            cancel: "Cancel",
            incomplete: "Type all 6 digits.",
        },
    ),
    (
        "ar",
        Strings {
            title: "NectarLink",
            heading: "اكتب الرمز الظاهر على هاتفك",
            body: "يعرض هاتفك رمزًا من 6 أرقام. اكتبه هنا ليتمكن ذلك الهاتف من الرد على مطالبات المسؤول على هذا الكمبيوتر.",
            warning: "اكتب فقط رمزًا يعرضه هاتفك. لا تكتب أبدًا رمزًا يظهر على هذا الكمبيوتر.",
            ok: "متابعة",
            cancel: "إلغاء",
            incomplete: "اكتب الأرقام الستة كلها.",
        },
    ),
    (
        "de",
        Strings {
            title: "NectarLink",
            heading: "Code vom Handy eingeben",
            body: "Dein Handy zeigt einen 6-stelligen Code. Gib ihn hier ein, damit dieses Handy Administratoranfragen auf diesem PC beantworten kann.",
            warning: "Gib nur einen Code ein, den dein Handy zeigt. Gib nie einen Code ein, der auf diesem PC angezeigt wird.",
            ok: "Weiter",
            cancel: "Abbrechen",
            incomplete: "Gib alle 6 Ziffern ein.",
        },
    ),
    (
        "es",
        Strings {
            title: "NectarLink",
            heading: "Escribe el código de tu teléfono",
            body: "Tu teléfono muestra un código de 6 dígitos. Escríbelo aquí para que ese teléfono pueda responder a las solicitudes de administrador en este PC.",
            warning: "Escribe solo un código que muestre tu teléfono. Nunca escribas un código que aparezca en este PC.",
            ok: "Continuar",
            cancel: "Cancelar",
            incomplete: "Escribe los 6 dígitos.",
        },
    ),
    (
        "id",
        Strings {
            title: "NectarLink",
            heading: "Ketik kode dari ponsel Anda",
            body: "Ponsel Anda menampilkan kode 6 digit. Ketik di sini agar ponsel itu dapat menjawab permintaan admin di PC ini.",
            warning: "Ketik hanya kode yang ditampilkan ponsel Anda. Jangan pernah mengetik kode yang muncul di PC ini.",
            ok: "Lanjutkan",
            cancel: "Batal",
            incomplete: "Ketik keenam digitnya.",
        },
    ),
    (
        "ja",
        Strings {
            title: "NectarLink",
            heading: "スマートフォンに表示されたコードを入力",
            body: "スマートフォンに 6 桁のコードが表示されています。ここに入力すると、そのスマートフォンでこの PC の管理者の確認に応答できるようになります。",
            warning: "スマートフォンに表示されたコードだけを入力してください。この PC に表示されたコードは絶対に入力しないでください。",
            ok: "続行",
            cancel: "キャンセル",
            incomplete: "6 桁すべてを入力してください。",
        },
    ),
    (
        "ko",
        Strings {
            title: "NectarLink",
            heading: "휴대폰에 표시된 코드 입력",
            body: "휴대폰에 6자리 코드가 표시됩니다. 여기에 입력하면 그 휴대폰으로 이 PC의 관리자 확인에 응답할 수 있습니다.",
            warning: "휴대폰에 표시된 코드만 입력하세요. 이 PC에 표시된 코드는 절대 입력하지 마세요.",
            ok: "계속",
            cancel: "취소",
            incomplete: "6자리를 모두 입력하세요.",
        },
    ),
    (
        "pl",
        Strings {
            title: "NectarLink",
            heading: "Wpisz kod z telefonu",
            body: "Telefon pokazuje 6-cyfrowy kod. Wpisz go tutaj, aby ten telefon mógł odpowiadać na monity administratora na tym komputerze.",
            warning: "Wpisuj tylko kod pokazany przez telefon. Nigdy nie wpisuj kodu pokazanego na tym komputerze.",
            ok: "Dalej",
            cancel: "Anuluj",
            incomplete: "Wpisz wszystkie 6 cyfr.",
        },
    ),
    (
        "pt_BR",
        Strings {
            title: "NectarLink",
            heading: "Digite o código do seu celular",
            body: "Seu celular mostra um código de 6 dígitos. Digite-o aqui para que esse celular possa responder a pedidos de administrador neste PC.",
            warning: "Digite apenas um código mostrado pelo seu celular. Nunca digite um código mostrado neste PC.",
            ok: "Continuar",
            cancel: "Cancelar",
            incomplete: "Digite os 6 dígitos.",
        },
    ),
    (
        "ru",
        Strings {
            title: "NectarLink",
            heading: "Введите код с телефона",
            body: "Телефон показывает 6-значный код. Введите его здесь, чтобы этот телефон мог отвечать на запросы администратора на этом ПК.",
            warning: "Вводите только код, который показывает телефон. Никогда не вводите код, показанный на этом ПК.",
            ok: "Продолжить",
            cancel: "Отмена",
            incomplete: "Введите все 6 цифр.",
        },
    ),
    (
        "tr",
        Strings {
            title: "NectarLink",
            heading: "Telefonunuzdaki kodu yazın",
            body: "Telefonunuz 6 haneli bir kod gösteriyor. O telefonun bu bilgisayardaki yönetici isteklerine yanıt verebilmesi için kodu buraya yazın.",
            warning: "Yalnızca telefonunuzun gösterdiği kodu yazın. Bu bilgisayarda gösterilen bir kodu asla yazmayın.",
            ok: "Devam",
            cancel: "İptal",
            incomplete: "6 hanenin tümünü yazın.",
        },
    ),
    (
        "uk",
        Strings {
            title: "NectarLink",
            heading: "Введіть код із телефона",
            body: "Телефон показує 6-значний код. Введіть його тут, щоб цей телефон міг відповідати на запити адміністратора на цьому ПК.",
            warning: "Вводьте лише код, який показує телефон. Ніколи не вводьте код, показаний на цьому ПК.",
            ok: "Продовжити",
            cancel: "Скасувати",
            incomplete: "Введіть усі 6 цифр.",
        },
    ),
    (
        "vi",
        Strings {
            title: "NectarLink",
            heading: "Nhập mã trên điện thoại",
            body: "Điện thoại của bạn hiển thị một mã 6 chữ số. Nhập mã vào đây để điện thoại đó có thể trả lời các yêu cầu quản trị viên trên máy tính này.",
            warning: "Chỉ nhập mã do điện thoại của bạn hiển thị. Không bao giờ nhập mã hiển thị trên máy tính này.",
            ok: "Tiếp tục",
            cancel: "Hủy",
            incomplete: "Hãy nhập đủ 6 chữ số.",
        },
    ),
    (
        "zh_CN",
        Strings {
            title: "NectarLink",
            heading: "输入手机上显示的代码",
            body: "你的手机显示一个 6 位数代码。在此输入，即可让该手机在这台电脑上回应管理员提示。",
            warning: "只输入手机显示的代码。切勿输入这台电脑上显示的代码。",
            ok: "继续",
            cancel: "取消",
            incomplete: "请输入全部 6 位数字。",
        },
    ),
    (
        "zh_TW",
        Strings {
            title: "NectarLink",
            heading: "輸入手機上顯示的代碼",
            body: "你的手機顯示一組 6 位數代碼。在此輸入，即可讓該手機在這台電腦上回應系統管理員提示。",
            warning: "只輸入手機顯示的代碼。切勿輸入這台電腦上顯示的代碼。",
            ok: "繼續",
            cancel: "取消",
            incomplete: "請輸入全部 6 位數字。",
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

const ID_EDIT: i32 = 100;
const ID_OK: i32 = 1; // IDOK, so Enter presses it
const ID_CANCEL: i32 = 2; // IDCANCEL, so Escape presses it
const ID_HINT: i32 = 101;

/// The open window (its `HWND`), so another thread can close it.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Where the window's answer goes.
static RESULT: Mutex<Option<Sender<CodeResult>>> = Mutex::new(None);
static TEXTS: Mutex<Option<&'static Strings>> = Mutex::new(None);

fn deliver(result: CodeResult) {
    if let Some(tx) = RESULT.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = tx.send(result);
    }
}

/// Opens the window on a thread of its own. The receiver gets the user's
/// answer once; [`close`] ends it from elsewhere (the answer is then `Cancelled`).
pub fn ask() -> Receiver<CodeResult> {
    let (tx, rx) = mpsc::channel();
    *RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    // SAFETY: plain Win32 query with no arguments.
    let language = language_for(unsafe { GetUserDefaultUILanguage() });
    *TEXTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(strings_for(language));
    let spawned = std::thread::Builder::new().name("sd-code".into()).spawn(|| {
        run_window();
        deliver(CodeResult::Cancelled);
    });
    if spawned.is_err() {
        deliver(CodeResult::Cancelled);
    }
    rx
}

/// Closes the window if it's open.
pub fn close() {
    let hwnd = WINDOW.load(Ordering::Acquire);
    if hwnd != 0 {
        // SAFETY: posting to a window this process made; a stale handle just fails.
        let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

fn texts() -> &'static Strings {
    TEXTS.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or(&STRINGS[0].1)
}

fn child(parent: HWND, class: PCWSTR, text: &str, style: u32, id: i32, font: HFONT) -> HWND {
    let text = HSTRING::from(text);
    // SAFETY: a child of our own window; strings outlive the call.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            &text,
            WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
            0,
            0,
            0,
            0,
            Some(parent),
            Some(HMENU(id as isize as *mut _)),
            None,
            None,
        )
    }
    .unwrap_or_default();
    // SAFETY: WM_SETFONT with a font that lives as long as the window.
    unsafe { SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1))) };
    hwnd
}

fn scaled(value: i32, dpi: u32) -> i32 {
    value * dpi as i32 / 96
}

fn run_window() {
    // SAFETY: setting this process's DPI awareness before it has windows.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let t = texts();
    // SAFETY: class registration and window creation with static strings; the
    // window procedure only touches this module's statics.
    unsafe {
        let Ok(instance) = GetModuleHandleW(None) else { return };
        let class = w!("NectarLinkSecureDesktopCode");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let title = HSTRING::from(t.title);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
            class,
            &title,
            WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0),
            0,
            0,
            100,
            100,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return;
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
        let mut body_font = metrics.lfMessageFont;
        body_font.lfHeight = -scaled(15, dpi);
        let mut heading_font = body_font;
        heading_font.lfHeight = -scaled(20, dpi);
        heading_font.lfWeight = 600;
        let mut code_font = body_font;
        code_font.lfHeight = -scaled(28, dpi);
        let body = CreateFontIndirectW(&body_font);
        let heading = CreateFontIndirectW(&heading_font);
        let code = CreateFontIndirectW(&code_font);

        let pad = scaled(24, dpi);
        let width = scaled(440, dpi);
        let inner = width - 2 * pad;
        let static_class = w!("STATIC");
        let mut y = pad;
        let place = |h: HWND, x: i32, y: i32, w: i32, height: i32| {
            let _ = SetWindowPos(h, None, x, y, w, height, Default::default());
        };
        let heading_h = child(hwnd, static_class, t.heading, 0, -1, heading);
        place(heading_h, pad, y, inner, scaled(30, dpi));
        y += scaled(38, dpi);
        let body_h = child(hwnd, static_class, t.body, 0, -1, body);
        place(body_h, pad, y, inner, scaled(44, dpi));
        y += scaled(56, dpi);
        let edit = child(
            hwnd,
            w!("EDIT"),
            "",
            (WS_TABSTOP.0 as i32 | ES_NUMBER | ES_CENTER) as u32 | 0x0080_0000,
            ID_EDIT,
            code,
        );
        SendMessageW(edit, EM_LIMITTEXT, Some(WPARAM(6)), None);
        place(edit, pad + inner / 4, y, inner / 2, scaled(44, dpi));
        y += scaled(52, dpi);
        let hint = child(hwnd, static_class, "", 0x1 /* SS_CENTER */, ID_HINT, body);
        place(hint, pad, y, inner, scaled(20, dpi));
        y += scaled(28, dpi);
        let warning_h = child(hwnd, static_class, t.warning, 0, -1, body);
        place(warning_h, pad, y, inner, scaled(44, dpi));
        y += scaled(60, dpi);
        let button_w = scaled(110, dpi);
        let button_h = scaled(32, dpi);
        let cancel =
            child(hwnd, w!("BUTTON"), t.cancel, WS_TABSTOP.0 | BS_PUSHBUTTON as u32, ID_CANCEL, body);
        place(cancel, width - pad - button_w, y, button_w, button_h);
        let ok = child(hwnd, w!("BUTTON"), t.ok, WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32, ID_OK, body);
        place(ok, width - pad - 2 * button_w - scaled(8, dpi), y, button_w, button_h);
        y += button_h + pad;

        // Outer size for that client area, centred on the main screen.
        let mut frame = RECT { left: 0, top: 0, right: width, bottom: y };
        let _ = windows::Win32::UI::WindowsAndMessaging::AdjustWindowRectEx(
            &mut frame,
            WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0),
            false,
            WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
        );
        let (fw, fh) = (frame.right - frame.left, frame.bottom - frame.top);
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let _ =
            SetWindowPos(hwnd, Some(HWND_TOPMOST), (sw - fw) / 2, (sh - fh) / 2, fw, fh, Default::default());
        // The first ShowWindow takes the hidden state ShellExecute started us
        // with; the second one shows the window.
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(edit));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if IsDialogMessageW(hwnd, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        WINDOW.store(0, Ordering::Release);
        for font in [body, heading, code] {
            let _ = DeleteObject(HGDIOBJ(font.0));
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            if id == ID_OK {
                let mut buf = [0u16; 16];
                // SAFETY: our own edit control; `buf` holds its whole text (limited to 6).
                let len = unsafe {
                    let edit = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(hwnd), ID_EDIT)
                        .unwrap_or_default();
                    GetWindowTextW(edit, &mut buf)
                };
                let typed = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
                if let Some(code) = nectarlink_core::secure_desktop::normalize_code(&typed) {
                    deliver(CodeResult::Code(code));
                    // SAFETY: our own window, from its own thread.
                    let _ = unsafe { DestroyWindow(hwnd) };
                } else {
                    // SAFETY: our own static control and a plain beep.
                    unsafe {
                        let hint = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(hwnd), ID_HINT)
                            .unwrap_or_default();
                        let _ = SetWindowTextW(hint, &HSTRING::from(texts().incomplete));
                        let _ = MessageBeep(MB_ICONWARNING);
                    }
                }
                return LRESULT(0);
            }
            if id == ID_CANCEL {
                deliver(CodeResult::Cancelled);
                // SAFETY: our own window, from its own thread.
                let _ = unsafe { DestroyWindow(hwnd) };
                return LRESULT(0);
            }
        }
        WM_CLOSE => {
            deliver(CodeResult::Cancelled);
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
        let offered = [
            "en", "ar", "de", "es", "id", "ja", "ko", "pl", "pt_BR", "ru", "tr", "uk", "vi", "zh_CN", "zh_TW",
        ];
        assert_eq!(STRINGS.len(), offered.len());
        for code in offered {
            let s = strings_for(code);
            assert!(STRINGS.iter().any(|(c, _)| *c == code), "{code} missing");
            for text in [s.title, s.heading, s.body, s.warning, s.ok, s.cancel, s.incomplete] {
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
        assert_eq!(strings_for("xx").ok, "Continue");
    }
}
