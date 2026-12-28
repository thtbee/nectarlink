// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The app's language: the system's or the one chosen in Settings, for the
//! QML (Qt's translators) and for the text the app builds in Rust, through
//! [`tr!`]. `cargo xtask strings` collects every `tr!` text into
//! `desktop/app/i18n/rust_strings.h`, which `lupdate` reads with the QML, so
//! translators see them in the same `.ts` catalogue.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Languages the app speaks, as Settings offers them: a locale name ("" for
/// the system's) and how the language calls itself.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("", ""),
    ("en", "English"),
    ("de", "Deutsch"),
    ("ja", "日本語"),
    ("zh_CN", "简体中文"),
    ("zh_TW", "繁體中文"),
    ("tr", "Türkçe"),
    ("pt_BR", "Português (Brasil)"),
    ("vi", "Tiếng Việt"),
    ("es", "Español"),
    ("ru", "Русский"),
    ("pl", "Polski"),
    ("uk", "Українська"),
    ("id", "Bahasa Indonesia"),
    ("ko", "한국어"),
    ("ar", "العربية"),
    ("fr", "Français"),
    ("fa", "فارسی"),
];

/// [`LANGUAGES`] without the system's, as JSON for Settings: `[{ code, name }]`.
pub fn languages_json() -> String {
    let list: Vec<_> = LANGUAGES
        .iter()
        .filter(|(code, _)| !code.is_empty())
        .map(|(code, name)| serde_json::json!({ "code": code, "name": name }))
        .collect();
    serde_json::Value::Array(list).to_string()
}

/// Whether `language` is one [`LANGUAGES`] offers.
pub fn is_known(language: &str) -> bool {
    LANGUAGES.iter().any(|(code, _)| *code == language)
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf))
}

fn has_qm_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("qm"))
    })
}

fn select_translation_dir(exe_dir: &Path) -> PathBuf {
    if has_qm_files(exe_dir) {
        return exe_dir.to_path_buf();
    }
    // In an app bundle they're in Contents/Resources, next to Contents/MacOS.
    #[cfg(target_os = "macos")]
    if let Some(resources) = exe_dir.parent().map(|contents| contents.join("Resources"))
        && has_qm_files(&resources)
    {
        return resources;
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(rel_share) = exe_dir.parent().map(|p| p.join("share").join("nectarlink"))
            && has_qm_files(&rel_share)
        {
            return rel_share;
        }
        let sys_share = Path::new("/usr/share/nectarlink");
        if has_qm_files(sys_share) {
            return sys_share.to_path_buf();
        }
    }
    exe_dir.to_path_buf()
}

/// The language the app shows for the setting `language` ("" for the
/// system's): the setting itself when the app speaks it, else the first of
/// the system's languages the app speaks.
pub fn effective(language: &str) -> String {
    if is_known(language) && !language.is_empty() {
        return language.to_owned();
    }
    // Qt goes down the whole list for a file, and English has none, so with English
    // first and German second it took German (#280). This stops at English.
    system_language(&crate::bridge::native::ffi::system_ui_languages()).to_owned()
}

/// Uses `language` ("" for the system's) from now on, laid out in `direction`
/// (see [`lays_out_right_to_left`]), retranslating the open windows, and
/// returns the language that is (see `effective`). Call on the Qt thread,
/// after the `QGuiApplication` exists.
pub fn install(chosen: &str, direction: &str) -> String {
    let language = effective(chosen);
    let language = language.as_str();
    tracing::info!(chosen, language, "app language");
    ZERO.store(u32::from(zero_digit(language)), Ordering::Relaxed);
    RIGHT_TO_LEFT.store(right_to_left(language), Ordering::Relaxed);
    if let Some(exe) = exe_dir() {
        let dir = select_translation_dir(&exe);
        let installed = crate::bridge::native::ffi::install_translator(&dir.to_string_lossy(), language);
        tracing::debug!(language, dir = %dir.display(), installed, "translator");
    }
    // After the translators, which Qt may take a direction from.
    apply_direction(language, direction);
    language.to_owned()
}

/// Lays the windows out for `language`, the one the app shows, in the
/// Direction setting `direction`. Open windows turn at once.
pub fn apply_direction(language: &str, direction: &str) {
    crate::bridge::native::ffi::set_app_layout_right_to_left(lays_out_right_to_left(language, direction));
}

/// Whether the windows start on the right: in Arabic and Persian, unless the
/// Direction setting is "ltr" (#1696). The texts read right to left either way.
fn lays_out_right_to_left(language: &str, direction: &str) -> bool {
    right_to_left(language) && direction != crate::settings::LEFT_TO_RIGHT
}

/// The language to use when following the system: the first of the user's
/// languages the app speaks, English included, from tags like `de-DE` or `zh-Hans-CN`.
fn system_language(preferred: &[String]) -> &'static str {
    for tag in preferred {
        let tag = tag.replace('_', "-").to_ascii_lowercase();
        let mut parts = tag.split('-');
        let base = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();
        let code = match base {
            "en" => "en",
            "de" => "de",
            "es" => "es",
            "ja" => "ja",
            "pl" => "pl",
            "uk" => "uk",
            "ru" => "ru",
            "tr" => "tr",
            "vi" => "vi",
            "ko" => "ko",
            "ar" => "ar",
            "fr" => "fr",
            "fa" => "fa",
            // "in" is the old code for Indonesian, which Java and Android still report.
            "id" | "in" => "id",
            "pt" if rest.contains(&"br") => "pt_BR",
            "zh" if rest.contains(&"hans") || rest.contains(&"cn") || rest.contains(&"sg") => "zh_CN",
            // Traditional: Taiwan, Hong Kong, Macau, or written as Hant.
            "zh" if rest.iter().any(|r| matches!(*r, "hant" | "tw" | "hk" | "mo")) => "zh_TW",
            "zh" if rest.is_empty() => "zh_CN",
            _ => continue,
        };
        if is_known(code) {
            return code;
        }
    }
    "en"
}

/// `text` (from `context`) in the app's language. Use [`tr!`], which also
/// fills in `%1`, `%2`... and marks the text for `cargo xtask strings`.
/// With no translation installed (or none for `text`), `text` itself.
pub fn translate(context: &str, text: &str) -> String {
    crate::bridge::native::ffi::translate(context, text)
}

/// The zero of the digits `%L1` writes, for the language the app is in.
static ZERO: AtomicU32 = AtomicU32::new('0' as u32);

/// The zero of `language`'s own digits, for the languages whose catalogue asks
/// for them with `%L1`.
fn zero_digit(language: &str) -> char {
    if language == "fa" { '۰' } else { '0' }
}

/// Puts `args` in for `%1`, `%2`... in `text` (Qt's placeholders, which
/// translators may reorder). `%L1` writes a number in the language's own digits,
/// as Qt does for the QML. `%%` is a literal `%`.
pub fn fill(text: &str, args: &[&dyn std::fmt::Display]) -> String {
    fill_with(text, args, char::from_u32(ZERO.load(Ordering::Relaxed)).unwrap_or('0'))
}

/// `arg` in the digits that start at `zero` when it's a whole number, else as it is:
/// a name, a version or an address keeps the digits it's written with.
fn in_digits(arg: String, zero: char) -> String {
    if zero == '0' || arg.is_empty() || !arg.bytes().all(|b| b.is_ascii_digit()) {
        return arg;
    }
    arg.bytes().filter_map(|b| char::from_u32(u32::from(zero) + u32::from(b - b'0'))).collect()
}

/// [`fill`], with the digits of `%L1` starting at `zero`.
fn fill_with(text: &str, args: &[&dyn std::fmt::Display], zero: char) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('%') => {
                chars.next();
                out.push('%');
            }
            Some(d @ '1'..='9') => {
                chars.next();
                match args.get(d as usize - '1' as usize) {
                    Some(arg) => out.push_str(&arg.to_string()),
                    None => {
                        out.push('%');
                        out.push(d);
                    }
                }
            }
            Some('L') => {
                let arg = match chars.clone().nth(1) {
                    Some(d @ '1'..='9') => args.get(d as usize - '1' as usize),
                    _ => None,
                };
                match arg {
                    Some(arg) => {
                        chars.nth(1);
                        out.push_str(&in_digits(arg.to_string(), zero));
                    }
                    None => out.push('%'),
                }
            }
            _ => out.push('%'),
        }
    }
    out
}

/// Text the app shows, in the user's language: `tr!("Context", "Sent to %1", name)`.
/// The context and text must be literals (`cargo xtask strings` reads them).
macro_rules! tr {
    ($context:literal, $text:literal $(,)?) => {
        $crate::i18n::translate($context, $text)
    };
    ($context:literal, $text:literal, $($arg:expr),+ $(,)?) => {
        $crate::i18n::fill(&$crate::i18n::translate($context, $text), &[$(&$arg as &dyn std::fmt::Display),+])
    };
}
pub(crate) use tr;

/// A text to be translated later, as its context and the English, for lists
/// that are constants: `translate(context, text)` has it in the app's language.
/// `cargo xtask strings` finds these as it does [`tr!`].
macro_rules! noop {
    ($context:literal, $text:literal $(,)?) => {
        ($context, $text)
    };
}
pub(crate) use noop;

/// `number` (written `12` or `3.4`) of `unit` (`B`, `KB`, `MB`, `GB` or `TB`), such as
/// "3.4 MB". In a language with digits of its own (Persian), in those and in its words,
/// as the QML writes sizes (`Format.bytes`).
pub fn size(number: &str, unit: &str) -> String {
    let zero = char::from_u32(ZERO.load(Ordering::Relaxed)).unwrap_or('0');
    if zero == '0' {
        return format!("{number} {unit}");
    }
    let number = decimal_in_digits(number, zero);
    match unit {
        "KB" => tr!("TransferItem", "%1 KB", number),
        "MB" => tr!("TransferItem", "%1 MB", number),
        "GB" => tr!("TransferItem", "%1 GB", number),
        "TB" => tr!("TransferItem", "%1 TB", number),
        _ => tr!("TransferItem", "%1 B", number),
    }
}

/// `number` in the digits that start at `zero`, with the decimal sign that goes with them.
fn decimal_in_digits(number: &str, zero: char) -> String {
    number
        .chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32(u32::from(zero) + u32::from(c) - u32::from('0')).unwrap_or(c),
            '.' => '\u{66B}',
            c => c,
        })
        .collect()
}

/// A time such as "1:05" in the language's own digits, as the QML writes them (`Format.digits`).
pub fn digits(text: &str) -> String {
    match char::from_u32(ZERO.load(Ordering::Relaxed)) {
        Some(zero) if zero != '0' => decimal_in_digits(text, zero),
        _ => text.to_owned(),
    }
}

/// Whether the app's language is written from right to left.
static RIGHT_TO_LEFT: AtomicBool = AtomicBool::new(false);

fn right_to_left(language: &str) -> bool {
    matches!(language, "ar" | "fa")
}

/// A device's, file's or folder's name for a sentence in the app's language. Written from
/// right to left, a name in Latin letters takes the digits and marks beside it along, and
/// lands in the wrong place; set apart, it stays where the sentence has it.
pub fn name(text: &str) -> String {
    name_in(text, RIGHT_TO_LEFT.load(Ordering::Relaxed))
}

fn name_in(text: &str, right_to_left: bool) -> String {
    if right_to_left && !text.is_empty() { format!("\u{2068}{text}\u{2069}") } else { text.to_owned() }
}

/// A session's title in the app's language, by what it was (the core's own
/// title is English).
pub fn session_title(kind: nectarlink_core::SessionKind) -> String {
    use nectarlink_core::SessionKind;
    match kind {
        SessionKind::PhoneScreen | SessionKind::PcScreen => tr!("Timeline", "Screen mirroring"),
        SessionKind::AppWindow(n) => tr!("Timeline", "App window #%1", n),
        SessionKind::Webcam => tr!("Timeline", "Phone webcam"),
        SessionKind::Microphone => tr!("Timeline", "Phone microphone"),
    }
}

/// Languages written in Chinese or Japanese characters, which Windows' own
/// text drawing shows more crisply than Qt's.
fn uses_native_text(language: &str) -> bool {
    language.starts_with("zh") || language.starts_with("ja")
}

/// The screen scale (device pixel ratio, App size included) from which
/// Automatic draws Chinese and Japanese with Qt's renderer on Windows (#1163).
///
/// At any ratio other than 1, Qt's DirectWrite engine stops hinting glyphs to
/// whole pixels (it keeps only vertical hinting, or none above 16 px), so
/// Sharp loses most of what made it crisp, while Qt Quick still draws its
/// glyphs with ClearType's colour fringes and without the gamma Windows
/// blends them with: on a dark theme at 150% the characters come out rough.
/// From 150% the screen has the pixels for Qt's greyscale outlines to look
/// clean; below it (100%, 125%) hinting still sharpens small characters (#460).
pub const SMOOTH_FROM_PIXEL_RATIO: f64 = 1.5;

/// Whether text is drawn by the system's renderer (hinted to whole pixels)
/// rather than Qt's, for the Text setting `choice` (#785) with the app in
/// `language` and `theme` on `os` (`std::env::consts::OS`), on screens drawn
/// at `pixel_ratio` (1 at 100%, 1.5 at 150%). Automatic picks the system's on
/// Windows below [`SMOOTH_FROM_PIXEL_RATIO`] for Fluent (Segoe UI Variable is
/// hinted for DirectWrite, #1155) and for Chinese and Japanese (#460), and
/// Qt's smooth outlines for the other themes and from 150% scale up (#1163).
/// macOS has no choice: Qt's drawing there already is the system's look.
pub fn native_text(choice: &str, language: &str, theme: &str, os: &str, pixel_ratio: f64) -> bool {
    match choice {
        "sharp" => os != "macos",
        "smooth" => false,
        _ => {
            os == "windows"
                && !smooth_at(pixel_ratio)
                && (uses_native_text(language) || theme.eq_ignore_ascii_case("fluent"))
        }
    }
}

/// Whether `pixel_ratio` is at or above [`SMOOTH_FROM_PIXEL_RATIO`], allowing
/// for a screen that reports a hair under 150%. A ratio Qt couldn't read (NaN,
/// 0) counts as 100%.
fn smooth_at(pixel_ratio: f64) -> bool {
    pixel_ratio >= SMOOTH_FROM_PIXEL_RATIO - 0.01
}

/// [`native_text`] on this OS and these screens. Call on the Qt thread, after
/// the app object is made (before it, the ratio reads as 1).
pub fn native_text_here(choice: &str, language: &str, theme: &str) -> bool {
    native_text(choice, language, theme, std::env::consts::OS, crate::bridge::native::ffi::app_pixel_ratio())
}

/// Makes `choice` (see [`native_text`]) the text drawing for windows and
/// items made from now on. Items that bind `Theme.textRenderType` follow at
/// once; this covers the rest. Call on the Qt thread.
pub fn apply_text_rendering(choice: &str, language: &str, theme: &str) {
    crate::bridge::native::ffi::set_text_render_type(native_text_here(choice, language, theme));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_and_japanese_use_the_system_text_drawing() {
        for language in ["zh_CN", "zh_TW", "ja"] {
            assert!(uses_native_text(language), "{language}");
        }
        for language in ["", "en", "de", "ru", "vi", "pt_BR"] {
            assert!(!uses_native_text(language), "{language}");
        }
    }

    #[test]
    fn automatic_text_drawing_is_sharp_for_fluent_and_chinese_japanese_on_windows() {
        assert!(native_text("auto", "zh_CN", "bloom", "windows", 1.0));
        assert!(native_text("auto", "zh_TW", "bloom", "windows", 1.0));
        assert!(native_text("auto", "ja", "bloom", "windows", 1.0));
        for theme in ["bloom", "hive", "glass", "graphite"] {
            assert!(!native_text("auto", "de", theme, "windows", 1.0), "{theme}");
            assert!(!native_text("auto", "en", theme, "windows", 1.0), "{theme}");
        }
        // Fluent uses Windows' own Segoe UI Variable, which reads sharper
        // with native hinting at default DPI (#1155).
        for language in ["en", "de", "es", "zh_CN", "ja"] {
            assert!(native_text("auto", language, "fluent", "windows", 1.0), "{language}");
        }
        assert!(!native_text("auto", "en", "fluent", "linux", 1.0));
        assert!(!native_text("auto", "en", "fluent", "macos", 1.0));
        assert!(!native_text("auto", "zh_CN", "bloom", "linux", 1.0));
        assert!(!native_text("auto", "ja", "bloom", "macos", 1.0));
        // A value from a newer build reads as Automatic.
        assert!(native_text("bogus", "zh_CN", "bloom", "windows", 1.0));
        assert!(native_text("bogus", "en", "fluent", "windows", 1.0));
        assert!(!native_text("bogus", "en", "bloom", "windows", 1.0));
    }

    #[test]
    fn automatic_text_drawing_turns_smooth_from_150_percent() {
        // 100%, 125% and 140%: hinting still sharpens small characters (#460) and Fluent (#1155).
        for ratio in [1.0, 1.25, 1.4] {
            for language in ["zh_CN", "zh_TW", "ja"] {
                assert!(native_text("auto", language, "bloom", "windows", ratio), "{language} at {ratio}");
            }
            assert!(native_text("auto", "en", "fluent", "windows", ratio), "fluent at {ratio}");
        }
        // 150% (#1163), 175%, 200% and more, and App size on top of 100%
        // (1.0 x 1.5): Qt's clean outlines.
        for ratio in [1.5, 1.75, 2.0, 2.5, 3.0] {
            for language in ["zh_CN", "zh_TW", "ja"] {
                assert!(!native_text("auto", language, "bloom", "windows", ratio), "{language} at {ratio}");
            }
            assert!(!native_text("auto", "en", "fluent", "windows", ratio), "fluent at {ratio}");
        }
        // A screen reported a hair under 150% (1.4999) is still 150%.
        assert!(!native_text("auto", "zh_CN", "bloom", "windows", 1.4999));
        assert!(!native_text("auto", "en", "fluent", "windows", 1.4999));
        // A ratio Qt couldn't read counts as 100%.
        for ratio in [f64::NAN, 0.0, -1.0] {
            assert!(native_text("auto", "zh_CN", "bloom", "windows", ratio), "{ratio}");
            assert!(native_text("auto", "en", "fluent", "windows", ratio), "fluent {ratio}");
        }
        assert!(!native_text("auto", "zh_CN", "bloom", "windows", f64::INFINITY));
        assert!(!native_text("auto", "en", "fluent", "windows", f64::INFINITY));
        // Other languages, themes and systems never pick it, at any scale.
        for ratio in [1.0, 1.5, 2.0] {
            assert!(!native_text("auto", "en", "bloom", "windows", ratio), "{ratio}");
            assert!(!native_text("auto", "zh_CN", "bloom", "linux", ratio), "{ratio}");
            assert!(!native_text("auto", "ja", "bloom", "macos", ratio), "{ratio}");
            assert!(!native_text("auto", "en", "fluent", "linux", ratio), "{ratio}");
            assert!(!native_text("auto", "en", "fluent", "macos", ratio), "{ratio}");
        }
    }

    #[test]
    fn sharp_and_smooth_override_the_language_and_theme() {
        for theme in ["bloom", "fluent", "graphite"] {
            for language in ["en", "zh_CN", "ja", "ru"] {
                for ratio in [1.0, 1.5, 2.0] {
                    assert!(
                        native_text("sharp", language, theme, "windows", ratio),
                        "{theme} {language} at {ratio}"
                    );
                    assert!(
                        native_text("sharp", language, theme, "linux", ratio),
                        "{theme} {language} at {ratio}"
                    );
                    assert!(
                        !native_text("sharp", language, theme, "macos", ratio),
                        "{theme} {language} at {ratio}"
                    );
                    for os in ["windows", "linux", "macos"] {
                        assert!(
                            !native_text("smooth", language, theme, os, ratio),
                            "{theme} {language} on {os} at {ratio}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn placeholders_fill_in_any_order() {
        assert_eq!(fill("Sent to %1", &[&"Pixel"]), "Sent to Pixel");
        assert_eq!(fill("%2 then %1", &[&"a", &"b"]), "b then a");
        assert_eq!(fill("100%% of %1", &[&3]), "100% of 3");
        // A placeholder without an argument stays, so the mistake shows.
        assert_eq!(fill("%1 and %2", &[&"x"]), "x and %2");
        assert_eq!(fill("50% off", &[]), "50% off");
    }

    #[test]
    fn numbers_take_the_languages_digits_where_the_translation_asks() {
        assert_eq!(zero_digit("fa"), '۰');
        assert_eq!(zero_digit("ar"), '0');
        assert_eq!(zero_digit("en"), '0');
        assert_eq!(fill_with("%L1 فایل از %L2 فایل", &[&3, &1250], '۰'), "۳ فایل از ۱۲۵۰ فایل");
        assert_eq!(fill_with("%L1٪", &[&80], '۰'), "۸۰٪");
        // Only where it asks, and only a number: names and versions stay as they are.
        assert_eq!(fill_with("%1 · %L2", &[&"Pixel 9", &"Pixel 9"], '۰'), "Pixel 9 · Pixel 9");
        assert_eq!(fill_with("%L1", &[&"0.1.8"], '۰'), "0.1.8");
        assert_eq!(fill_with("%L1", &[&""], '۰'), "");
        // In a language with these digits it's the same as %1.
        assert_eq!(fill_with("%L1 of %2", &[&3, &4], '0'), "3 of 4");
        // No such argument, or no number after the L: it stays, so the mistake shows.
        assert_eq!(fill_with("%L2", &[&1], '۰'), "%L2");
        assert_eq!(fill_with("100%L", &[&1], '۰'), "100%L");
    }

    #[test]
    fn sizes_take_the_languages_digits_and_decimal_sign() {
        // English here, and in every language without digits of its own.
        assert_eq!(size("3.4", "MB"), "3.4 MB");
        assert_eq!(size("820", "B"), "820 B");
        assert_eq!(decimal_in_digits("3.4", '۰'), "۳٫۴");
        assert_eq!(decimal_in_digits("1023", '۰'), "۱۰۲۳");
        // It goes into the Persian text as it is.
        assert_eq!(fill_with("%L1 مگابایت", &[&"۳٫۴"], '۰'), "۳٫۴ مگابایت");
    }

    #[test]
    fn names_are_set_apart_only_from_right_to_left() {
        assert!(right_to_left("fa") && right_to_left("ar"));
        assert!(!right_to_left("en") && !right_to_left("ja"));
        // Left to right turns the windows, and other languages always were.
        for language in ["ar", "fa"] {
            assert!(lays_out_right_to_left(language, ""), "{language}");
            assert!(!lays_out_right_to_left(language, "ltr"), "{language}");
        }
        assert!(!lays_out_right_to_left("en", "") && !lays_out_right_to_left("en", "ltr"));
        assert_eq!(name_in("BEE-PC", false), "BEE-PC");
        assert_eq!(name_in("BEE-PC (2)", true), "\u{2068}BEE-PC (2)\u{2069}");
        assert_eq!(name_in("", true), "");
    }

    #[test]
    fn tr_fills_its_arguments() {
        let name = "Pixel 9";
        assert_eq!(tr!("Tests", "Sent to %1", name), "Sent to Pixel 9");
        assert_eq!(tr!("Tests", "Done"), "Done");
    }

    #[test]
    fn following_the_system_stops_at_the_first_language_it_speaks() {
        let list = |tags: &[&str]| tags.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
        // English first: English, even with German further down (#280).
        assert_eq!(system_language(&list(&["en-US", "de-DE"])), "en");
        assert_eq!(system_language(&list(&["en-IN", "hi-IN", "de"])), "en");
        assert_eq!(system_language(&list(&["de-DE", "en-US"])), "de");
        assert_eq!(system_language(&list(&["es-ES", "en-US"])), "es");
        assert_eq!(system_language(&list(&["es-MX"])), "es");
        // One it doesn't speak first: the next one it does.
        assert_eq!(system_language(&list(&["it-IT", "tr-TR"])), "tr");
        assert_eq!(system_language(&list(&["ja-JP", "en-US"])), "ja");
        assert_eq!(system_language(&list(&["ja"])), "ja");
        assert_eq!(system_language(&list(&["ru-RU", "en-US"])), "ru");
        assert_eq!(system_language(&list(&["vi-VN"])), "vi");
        assert_eq!(system_language(&list(&["pl-PL"])), "pl");
        assert_eq!(system_language(&list(&["pl"])), "pl");
        assert_eq!(system_language(&list(&["uk-UA", "en-US"])), "uk");
        assert_eq!(system_language(&list(&["id-ID"])), "id");
        assert_eq!(system_language(&list(&["in-ID", "en-US"])), "id");
        assert_eq!(system_language(&list(&["ko-KR", "en-US"])), "ko");
        assert_eq!(system_language(&list(&["ko"])), "ko");
        assert_eq!(system_language(&list(&["ar-SA", "en-US"])), "ar");
        assert_eq!(system_language(&list(&["ar-EG"])), "ar");
        assert_eq!(system_language(&list(&["ar"])), "ar");
        assert_eq!(system_language(&list(&["fr-FR", "en-US"])), "fr");
        assert_eq!(system_language(&list(&["fr-CA"])), "fr");
        assert_eq!(system_language(&list(&["fr"])), "fr");
        assert_eq!(system_language(&list(&["fa-IR", "en-US"])), "fa");
        assert_eq!(system_language(&list(&["fa"])), "fa");
        assert_eq!(system_language(&list(&["fa-AF"])), "fa");
        assert_eq!(system_language(&list(&["zh-Hans-CN"])), "zh_CN");
        assert_eq!(system_language(&list(&["zh-Hant-TW", "en"])), "zh_TW");
        assert_eq!(system_language(&list(&["zh-HK"])), "zh_TW");
        assert_eq!(system_language(&list(&["zh-TW"])), "zh_TW");
        assert_eq!(system_language(&list(&["zh-Hans-HK"])), "zh_CN", "written Simplified wins");
        assert_eq!(system_language(&list(&["pt-BR"])), "pt_BR");
        assert_eq!(system_language(&list(&["pt-PT", "en-GB"])), "en");
        assert_eq!(system_language(&list(&["it-IT"])), "en");
        assert_eq!(system_language(&[]), "en");
    }

    #[test]
    fn only_offered_languages_are_kept() {
        assert!(
            is_known("")
                && is_known("zh_CN")
                && is_known("zh_TW")
                && is_known("de")
                && is_known("en")
                && is_known("ja")
                && is_known("tr")
                && is_known("pt_BR")
                && is_known("fr")
                && is_known("fa")
        );
        let listed: Vec<serde_json::Value> = serde_json::from_str(&languages_json()).unwrap();
        assert_eq!(listed[0], serde_json::json!({ "code": "en", "name": "English" }));
        assert!(listed.iter().all(|l| l["code"] != ""), "the system's isn't a choice in the list");
        assert!(!is_known("xx"));
    }

    /// A language Settings offers is fully translated: languages still being
    /// translated (docs/translating.md) stay out of [`LANGUAGES`] until they're done.
    #[test]
    fn every_offered_language_is_fully_translated() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
        for (code, name) in LANGUAGES.iter().filter(|(code, _)| !code.is_empty() && *code != "en") {
            let ts = std::fs::read_to_string(dir.join(format!("nectarlink_{code}.ts")))
                .unwrap_or_else(|e| panic!("{name} is offered but has no catalogue: {e}"));
            let unfinished = ts.matches("type=\"unfinished\"").count();
            assert_eq!(unfinished, 0, "{name} is offered but has {unfinished} untranslated strings");
        }
    }
}
