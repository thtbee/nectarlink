// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The user's keyboard layout, for typing through `/dev/uinput`.
//!
//! uinput sends physical key codes and the desktop turns them into
//! characters with the user's layout, so typing "z" means pressing the key
//! that is z on that layout (where Y is on a US keyboard, for German). This
//! compiles the configured layout with libxkbcommon, which every Qt app
//! already loads, and finds for each character the key and the modifiers
//! (Shift, AltGr) that produce it.

#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    ffi::{CString, c_char, c_int, c_void},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// What the virtual keyboard presses for one character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    /// Linux evdev `KEY_*` code.
    pub code: u16,
    pub shift: bool,
    pub altgr: bool,
}

/// An XKB layout as configured by the desktop: model, layout, variant and options.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    pub model: String,
    pub layout: String,
    pub variant: String,
    pub options: String,
}

/// Characters of one layout and the keys that type them.
#[derive(Debug, Default)]
pub struct Keymap {
    by_char: HashMap<char, KeyPress>,
}

impl Keymap {
    /// The key that types `ch`, if this layout has one.
    pub fn press_for(&self, ch: char) -> Option<KeyPress> {
        match ch {
            '\n' => Some(KeyPress { code: KEY_ENTER, shift: false, altgr: false }),
            '\t' => Some(KeyPress { code: KEY_TAB, shift: false, altgr: false }),
            _ => self.by_char.get(&ch).copied(),
        }
    }
}

/// The keymap for the layout the desktop types with now. `None` when it can't
/// be found or compiled: callers then must not type through uinput, since
/// guessing a layout types the wrong characters.
pub fn current() -> Option<Arc<Keymap>> {
    // The user switches layouts while the app runs: asked again every second.
    static LAST: Mutex<Option<(Instant, Option<Layout>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_ref().is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(1)) {
        *last = Some((Instant::now(), active_layout()));
    }
    let layout = last.as_ref().and_then(|(_, layout)| layout.clone())?;
    drop(last);
    compiled(&layout)
}

/// `layout`'s keymap, compiled the first time it's asked for.
fn compiled(layout: &Layout) -> Option<Arc<Keymap>> {
    static CACHE: Mutex<Vec<(Layout, Option<Arc<Keymap>>)>> = Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, keymap)) = cache.iter().find(|(l, _)| l == layout) {
        return keymap.clone();
    }
    let keymap = compile(layout).map(Arc::new);
    if keymap.is_none() {
        tracing::warn!(layout = %layout.layout, "can't compile the keyboard layout");
    }
    cache.push((layout.clone(), keymap.clone()));
    keymap
}

/// The layout in use: what the desktop says, or the only one configured. With
/// several and no word on which, `None` (D511).
fn active_layout() -> Option<Layout> {
    let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let ask = |program: &str, args: &[&str]| {
        super::run_cmd_timeout(program, args, Duration::from_secs(1))
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    if set("NIRI_SOCKET") {
        return ask("niri", &["msg", "-j", "keyboard-layouts"])
            .and_then(|json| parse_niri_layouts(&json))
            .and_then(|name| named_layout(&name));
    }
    let named = if set("HYPRLAND_INSTANCE_SIGNATURE") {
        ask("hyprctl", &["-j", "devices"]).and_then(|json| parse_hyprland_layout(&json))
    } else if set("SWAYSOCK") {
        ask("swaymsg", &["-r", "-t", "get_inputs"]).and_then(|json| parse_sway_layout(&json))
    } else {
        None
    };
    if let Some(layout) = named.and_then(|name| named_layout(&name)) {
        return Some(layout);
    }

    let gnome = |key: &str| {
        ask("gsettings", &["get", "org.gnome.desktop.input-sources", key])
            .map(|text| parse_gnome_sources(&text))
            .unwrap_or_default()
    };
    let sources = gnome("sources");
    if sources.len() > 1 && super::desktop_is(&["gnome", "unity", "ubuntu"]) {
        return gnome_source_in_use(&sources, &gnome("mru-sources")).and_then(GnomeSource::layout);
    }
    let configured = detect_layouts(sources.iter().filter_map(GnomeSource::layout).collect());
    if configured.len() < 2 {
        return configured.into_iter().next();
    }
    let index = if super::desktop_is(&["kde"]) {
        kde_layout_index()
    } else if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty()) {
        x11_layout_index()
    } else {
        None
    };
    index.and_then(|index| configured.into_iter().nth(index))
}

/// The layout a compositor calls `name` ("German (no dead keys)").
fn named_layout(name: &str) -> Option<Layout> {
    static KNOWN: Mutex<Vec<(String, Option<Layout>)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, layout)) = known.iter().find(|(n, _)| n == name) {
        return layout.clone();
    }
    let found = xkb_rules_xml().and_then(|rules| layout_for_description(&rules, name));
    if found.is_none() {
        tracing::warn!(layout = %name, "the keyboard layout isn't in the XKB rules");
    }
    known.push((name.to_owned(), found.clone()));
    found
}

/// The keyboard whose layout counts: each has its own on these compositors, so
/// our virtual one if it's listed, else the first that `main` picks.
fn typing_keyboard<'a>(
    keyboards: &'a [serde_json::Value],
    name: &str,
    main: impl Fn(&serde_json::Value) -> bool,
) -> Option<&'a serde_json::Value> {
    let ours = |k: &&serde_json::Value| {
        let name = k.get(name).and_then(|n| n.as_str()).unwrap_or_default().to_ascii_lowercase();
        name.replace(['-', '_'], " ").contains("nectarlink virtual input")
    };
    keyboards.iter().find(ours).or_else(|| keyboards.iter().find(|k| main(k)))
}

/// The active layout's name from `hyprctl -j devices`.
pub(crate) fn parse_hyprland_layout(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let main = |k: &serde_json::Value| k.get("main").and_then(|m| m.as_bool()).unwrap_or(false);
    let keyboard = typing_keyboard(value.get("keyboards")?.as_array()?, "name", main)?;
    Some(keyboard.get("active_keymap")?.as_str()?.to_owned())
}

/// The active layout's name from `swaymsg -r -t get_inputs`.
pub(crate) fn parse_sway_layout(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let main = |k: &serde_json::Value| k.get("xkb_active_layout_name").is_some_and(|n| n.is_string());
    let keyboard = typing_keyboard(value.as_array()?, "name", main)?;
    Some(keyboard.get("xkb_active_layout_name")?.as_str()?.to_owned())
}

/// The place of KDE's layout in use in its list.
fn kde_layout_index() -> Option<usize> {
    super::non_tokio(|| {
        let conn = super::session_bus().ok()?;
        if !super::dbus_name_has_owner(&conn, "org.kde.keyboard") {
            return None;
        }
        let service = "org.kde.keyboard";
        conn.call_method(Some(service), "/Layouts", Some("org.kde.KeyboardLayouts"), "getLayout", &())
            .ok()?
            .body()
            .deserialize::<u32>()
            .ok()
            .map(|index| index as usize)
    })
}

/// The X server's layout in use (its XKB group).
fn x11_layout_index() -> Option<usize> {
    const XKB_USE_CORE_KEYBOARD: std::ffi::c_uint = 0x100;
    type Open = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type Close = unsafe extern "C" fn(*mut c_void) -> c_int;
    type GetState = unsafe extern "C" fn(*mut c_void, std::ffi::c_uint, *mut u8) -> c_int;
    // SAFETY: functions of the system's libX11 by the signatures in XKBlib.h;
    // the display is opened and closed here, and `state` is more than the 18
    // bytes of an XkbStateRec, which starts with the group.
    unsafe {
        let lib = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if lib.is_null() {
            return None;
        }
        let find = |name: &std::ffi::CStr| {
            let found = libc::dlsym(lib, name.as_ptr());
            (!found.is_null()).then_some(found)
        };
        let open = std::mem::transmute::<*mut c_void, Open>(find(c"XOpenDisplay")?);
        let close = std::mem::transmute::<*mut c_void, Close>(find(c"XCloseDisplay")?);
        let get_state = std::mem::transmute::<*mut c_void, GetState>(find(c"XkbGetState")?);
        let display = open(std::ptr::null());
        if display.is_null() {
            return None;
        }
        super::survive_x11_loss(display);
        #[repr(align(8))]
        struct State([u8; 64]);
        let mut state = State([0; 64]);
        let status = get_state(display, XKB_USE_CORE_KEYBOARD, state.0.as_mut_ptr());
        close(display);
        (status == 0).then(|| usize::from(state.0[0]))
    }
}

/// The active layout's name from `niri msg -j keyboard-layouts`
/// (`{"names": ["English (US)", "Russian"], "current_idx": 1}`).
pub(crate) fn parse_niri_layouts(json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let index = usize::try_from(value.get("current_idx")?.as_u64()?).ok()?;
    Some(value.get("names")?.as_array()?.get(index)?.as_str()?.to_owned())
}

/// The XKB rules file that lists every layout by its description.
fn xkb_rules_xml() -> Option<String> {
    let roots = std::env::var("XKB_CONFIG_ROOT").ok().into_iter().chain(
        ["/usr/share/X11/xkb", "/run/current-system/sw/share/X11/xkb", "/usr/share/xkeyboard-config-2"]
            .map(String::from),
    );
    roots
        .flat_map(|root| ["evdev.xml", "base.xml"].map(|f| std::path::Path::new(&root).join("rules").join(f)))
        .find_map(|path| std::fs::read_to_string(path).ok())
}

/// The layout and variant whose description is `description` in an XKB
/// rules file. `None` when none or more than one match: never guess.
pub(crate) fn layout_for_description(rules: &str, description: &str) -> Option<Layout> {
    let tag = |text: &str, name: &str| -> Option<String> {
        let start = text.find(&format!("<{name}>"))? + name.len() + 2;
        let end = start + text[start..].find(&format!("</{name}>"))?;
        Some(unescape_xml(text[start..end].trim()))
    };
    let mut found = Vec::new();
    for block in rules.split("<layout>").skip(1) {
        let block = block.split("</layout>").next().unwrap_or_default();
        let (base, variants) = block.split_once("<variantList>").unwrap_or((block, ""));
        let Some(layout) = tag(base, "name") else { continue };
        if tag(base, "description").as_deref() == Some(description) {
            found.push(Layout { layout: layout.clone(), ..Layout::default() });
        }
        for variant in variants.split("<variant>").skip(1) {
            if tag(variant, "description").as_deref() == Some(description)
                && let Some(name) = tag(variant, "name")
            {
                found.push(Layout { layout: layout.clone(), variant: name, ..Layout::default() });
            }
        }
    }
    (found.len() == 1).then(|| found.remove(0))
}

fn unescape_xml(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

const KEY_TAB: u16 = 15;
const KEY_ENTER: u16 = 28;
/// The right Alt key, which is AltGr (ISO_Level3_Shift) on layouts that have a third level.
pub const KEY_RIGHTALT: u16 = 100;
/// XKB key codes are evdev codes plus 8.
const XKB_EVDEV_OFFSET: u32 = 8;

/// Keypad keys produce digits and operators too, but depend on Num Lock; the
/// main keys are the ones to press.
fn is_keypad(code: u16) -> bool {
    matches!(code, 55 | 71..=83 | 96 | 98 | 117 | 118 | 121)
}

// ---- Finding the layout ----

/// The layouts the desktop has, in its order, from the `XKB_DEFAULT_*`
/// variables, GNOME's input sources (`gnome`), KDE's keyboard settings, or the
/// system's keyboard configuration: the first of these that names any.
fn detect_layouts(gnome: Vec<Layout>) -> Vec<Layout> {
    let read = |path: &std::path::Path| std::fs::read_to_string(path).unwrap_or_default();
    let kde = || dirs::config_dir().map(|d| parse_kxkbrc(&read(&d.join("kxkbrc")))).unwrap_or_default();
    let debian = || parse_default_keyboard(&read("/etc/default/keyboard".as_ref()));
    let xorg = || parse_xorg_keyboard(&read("/etc/X11/xorg.conf.d/00-keyboard.conf".as_ref()));
    let mut found = from_env();
    if found.is_empty() {
        found = gnome;
    }
    for more in [&kde as &dyn Fn() -> Vec<Layout>, &debian, &xorg] {
        if found.is_empty() {
            found = more();
        }
    }
    found
}

fn from_env() -> Vec<Layout> {
    let var = |name: &str| std::env::var(name).unwrap_or_default().trim().to_owned();
    each_layout(
        &var("XKB_DEFAULT_LAYOUT"),
        &var("XKB_DEFAULT_VARIANT"),
        &var("XKB_DEFAULT_MODEL"),
        &var("XKB_DEFAULT_OPTIONS"),
    )
}

/// The layouts of XKB's comma-separated lists: "us,ru" with the variants
/// ",phonetic" is English, then phonetic Russian.
fn each_layout(layouts: &str, variants: &str, model: &str, options: &str) -> Vec<Layout> {
    let mut variants = variants.split(',');
    layouts
        .split(',')
        .map(|layout| Layout {
            model: model.to_owned(),
            layout: layout.trim().to_owned(),
            variant: variants.next().unwrap_or_default().trim().to_owned(),
            options: options.to_owned(),
        })
        .filter(|l| !l.layout.is_empty())
        .collect()
}

/// One of GNOME's input sources: `('xkb', 'de+nodeadkeys')` or `('ibus', 'mozc-jp')`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GnomeSource {
    kind: String,
    id: String,
}

impl GnomeSource {
    /// `None` for an input method, which isn't a layout.
    fn layout(&self) -> Option<Layout> {
        let (layout, variant) = self.id.split_once('+').unwrap_or((&self.id, ""));
        (self.kind == "xkb" && !self.id.is_empty()).then(|| Layout {
            layout: layout.into(),
            variant: variant.into(),
            ..Layout::default()
        })
    }
}

/// The source GNOME types with: the one used last that's still in `sources`,
/// else the first. GNOME writes `used` (`mru-sources`) only when the user
/// switches by hand, so it can be empty or name sources removed since.
fn gnome_source_in_use<'a>(sources: &'a [GnomeSource], used: &[GnomeSource]) -> Option<&'a GnomeSource> {
    used.iter().find_map(|last| sources.iter().find(|s| *s == last)).or_else(|| sources.first())
}

/// GNOME: `[('xkb', 'de+nodeadkeys'), ('ibus', 'mozc-jp')]`. An empty list
/// (`@a(ss) []`) means the system's layout.
pub(crate) fn parse_gnome_sources(text: &str) -> Vec<GnomeSource> {
    let mut sources = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("('") {
        rest = &rest[start + 2..];
        let Some((kind, after)) = rest.split_once("', '") else { break };
        let Some((id, after)) = after.split_once("')") else { break };
        rest = after;
        sources.push(GnomeSource { kind: kind.into(), id: id.into() });
    }
    sources
}

/// KDE: `~/.config/kxkbrc`, used only when `Use=true` (otherwise KDE keeps the system layout).
pub(crate) fn parse_kxkbrc(text: &str) -> Vec<Layout> {
    let mut in_layout = false;
    let mut values = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_layout = line == "[Layout]";
        } else if in_layout && let Some((key, value)) = line.split_once('=') {
            values.insert(key.trim(), value.trim());
        }
    }
    let value = |key: &str| values.get(key).copied().unwrap_or_default();
    if value("Use") != "true" {
        return Vec::new();
    }
    each_layout(value("LayoutList"), value("VariantList"), value("Model"), value("Options"))
}

/// Debian and Ubuntu: `/etc/default/keyboard` (`XKBLAYOUT="de"`, ...).
pub(crate) fn parse_default_keyboard(text: &str) -> Vec<Layout> {
    let mut values = HashMap::new();
    for line in text.lines() {
        if let Some((key, value)) = line.trim().split_once('=') {
            values.insert(key.trim(), value.trim().trim_matches('"'));
        }
    }
    let value = |key: &str| values.get(key).copied().unwrap_or_default();
    each_layout(value("XKBLAYOUT"), value("XKBVARIANT"), value("XKBMODEL"), value("XKBOPTIONS"))
}

/// Fedora, Arch and others: `/etc/X11/xorg.conf.d/00-keyboard.conf`
/// (`Option "XkbLayout" "de"`), as written by `localectl`.
pub(crate) fn parse_xorg_keyboard(text: &str) -> Vec<Layout> {
    let mut values = HashMap::new();
    for line in text.lines() {
        // Option "XkbVariant" ",phonetic"
        let parts: Vec<&str> = line.split('"').collect();
        if let [option, key, _, value, ..] = parts[..]
            && option.trim() == "Option"
        {
            values.insert(key, value);
        }
    }
    let value = |key: &str| values.get(key).copied().unwrap_or_default();
    each_layout(value("XkbLayout"), value("XkbVariant"), value("XkbModel"), value("XkbOptions"))
}

// ---- Compiling it with libxkbcommon ----

#[repr(C)]
struct RuleNames {
    rules: *const c_char,
    model: *const c_char,
    layout: *const c_char,
    variant: *const c_char,
    options: *const c_char,
}

type ContextNew = unsafe extern "C" fn(c_int) -> *mut c_void;
type ContextUnref = unsafe extern "C" fn(*mut c_void);
type KeymapNewFromNames = unsafe extern "C" fn(*mut c_void, *const RuleNames, c_int) -> *mut c_void;
type KeymapUnref = unsafe extern "C" fn(*mut c_void);
type KeymapKeycode = unsafe extern "C" fn(*mut c_void) -> u32;
type KeymapNumLevels = unsafe extern "C" fn(*mut c_void, u32, u32) -> u32;
type KeymapSymsByLevel = unsafe extern "C" fn(*mut c_void, u32, u32, u32, *mut *const u32) -> c_int;
type KeysymToUtf32 = unsafe extern "C" fn(u32) -> u32;

/// Compiles `layout` and maps every character it can type to a key.
pub fn compile(layout: &Layout) -> Option<Keymap> {
    // SAFETY: libxkbcommon is loaded and its functions resolved by name with
    // the signatures from xkbcommon.h; every object created here is released
    // before returning, and `syms` points into the keymap while it is alive.
    unsafe {
        let lib = libc::dlopen(c"libxkbcommon.so.0".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if lib.is_null() {
            return None;
        }
        let sym = |name: &std::ffi::CStr| {
            let p = libc::dlsym(lib, name.as_ptr());
            (!p.is_null()).then_some(p)
        };
        let context_new: ContextNew = std::mem::transmute(sym(c"xkb_context_new")?);
        let context_unref: ContextUnref = std::mem::transmute(sym(c"xkb_context_unref")?);
        let keymap_new: KeymapNewFromNames = std::mem::transmute(sym(c"xkb_keymap_new_from_names")?);
        let keymap_unref: KeymapUnref = std::mem::transmute(sym(c"xkb_keymap_unref")?);
        let min_keycode: KeymapKeycode = std::mem::transmute(sym(c"xkb_keymap_min_keycode")?);
        let max_keycode: KeymapKeycode = std::mem::transmute(sym(c"xkb_keymap_max_keycode")?);
        let num_levels: KeymapNumLevels = std::mem::transmute(sym(c"xkb_keymap_num_levels_for_key")?);
        let syms_by_level: KeymapSymsByLevel = std::mem::transmute(sym(c"xkb_keymap_key_get_syms_by_level")?);
        let to_utf32: KeysymToUtf32 = std::mem::transmute(sym(c"xkb_keysym_to_utf32")?);

        let c = |s: &str| CString::new(s).ok();
        let (model, name, variant, options) =
            (c(&layout.model)?, c(&layout.layout)?, c(&layout.variant)?, c(&layout.options)?);
        let opt = |s: &CString| if s.as_bytes().is_empty() { std::ptr::null() } else { s.as_ptr() };
        let names = RuleNames {
            rules: std::ptr::null(),
            model: opt(&model),
            layout: name.as_ptr(),
            variant: opt(&variant),
            options: opt(&options),
        };

        let ctx = context_new(0);
        if ctx.is_null() {
            return None;
        }
        let km = keymap_new(ctx, &names, 0);
        if km.is_null() {
            context_unref(ctx);
            return None;
        }

        let mut by_char = HashMap::new();
        for keycode in min_keycode(km)..=max_keycode(km) {
            let Some(code) = keycode.checked_sub(XKB_EVDEV_OFFSET).and_then(|c| u16::try_from(c).ok()) else {
                continue;
            };
            if is_keypad(code) {
                continue;
            }
            // Levels 0 to 3 of the standard key types: none, Shift, AltGr, Shift+AltGr.
            for level in 0..num_levels(km, keycode, 0).min(4) {
                let mut syms: *const u32 = std::ptr::null();
                let count = syms_by_level(km, keycode, 0, level, &mut syms);
                if count <= 0 || syms.is_null() {
                    continue;
                }
                for &keysym in std::slice::from_raw_parts(syms, count as usize) {
                    let Some(ch) = char::from_u32(to_utf32(keysym)).filter(|ch| !ch.is_control()) else {
                        continue;
                    };
                    // The lowest level wins: plain before Shift before AltGr.
                    by_char.entry(ch).or_insert(KeyPress { code, shift: level % 2 == 1, altgr: level >= 2 });
                }
            }
        }
        keymap_unref(km);
        context_unref(ctx);
        Some(Keymap { by_char })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_active_niri_layout() {
        let json = r#"{"names":["English (US)","Russian","German (no dead keys)"],"current_idx":2}"#;
        assert_eq!(parse_niri_layouts(json).as_deref(), Some("German (no dead keys)"));
        assert_eq!(parse_niri_layouts(r#"{"names":["English (US)"],"current_idx":3}"#), None);
        assert_eq!(parse_niri_layouts("not json"), None);

        let rules = r#"<xkbConfigRegistry><layoutList>
          <layout><configItem><name>us</name><shortDescription>en</shortDescription><description>English (US)</description></configItem>
            <variantList><variant><configItem><name>intl</name><description>English (US, intl., with dead keys)</description></configItem></variant></variantList></layout>
          <layout><configItem><name>de</name><description>German</description></configItem>
            <variantList><variant><configItem><name>nodeadkeys</name><description>German (no dead keys)</description></configItem></variant></variantList></layout>
          <layout><configItem><name>ru</name><description>Russian</description></configItem></layout>
          <layout><configItem><name>gb</name><description>English (UK) &amp; more</description></configItem></layout>
        </layoutList></xkbConfigRegistry>"#;
        let found = |d: &str| layout_for_description(rules, d).map(|l| (l.layout, l.variant));
        assert_eq!(found("English (US)"), Some(("us".into(), String::new())));
        assert_eq!(found("German (no dead keys)"), Some(("de".into(), "nodeadkeys".into())));
        assert_eq!(found("Russian"), Some(("ru".into(), String::new())));
        assert_eq!(found("English (UK) & more"), Some(("gb".into(), String::new())));
        assert_eq!(found("Klingon"), None);
    }

    fn names(layouts: &[Layout]) -> Vec<(&str, &str)> {
        layouts.iter().map(|l| (l.layout.as_str(), l.variant.as_str())).collect()
    }

    #[test]
    fn reads_every_layout_from_each_desktop() {
        let gnome = parse_gnome_sources("[('ibus', 'mozc-jp'), ('xkb', 'de+nodeadkeys'), ('xkb', 'us')]\n");
        assert!(gnome[0].layout().is_none(), "an input method isn't a layout");
        let gnome: Vec<Layout> = gnome.iter().filter_map(GnomeSource::layout).collect();
        assert_eq!(names(&gnome), [("de", "nodeadkeys"), ("us", "")]);
        assert!(parse_gnome_sources("@a(ss) []\n").is_empty());

        let kde = parse_kxkbrc(
            "[Layout]\nDisplayNames=,\nLayoutList=us,ru\nModel=pc105\nUse=true\nVariantList=,phonetic\n",
        );
        assert_eq!(names(&kde), [("us", ""), ("ru", "phonetic")]);
        assert_eq!(kde[1].model, "pc105");
        let unused = parse_kxkbrc("[Layout]\nLayoutList=fr\nUse=false\n");
        assert!(unused.is_empty(), "Use=false keeps the system layout");

        let debian = "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"de,us\"\nXKBVARIANT=\"\"\nXKBOPTIONS=\"\"\n";
        assert_eq!(names(&parse_default_keyboard(debian)), [("de", ""), ("us", "")]);

        let xorg = "Section \"InputClass\"\n        Identifier \"system-keyboard\"\n        Option \"XkbLayout\" \"us,ch\"\n        Option \"XkbVariant\" \",fr\"\nEndSection\n";
        assert_eq!(names(&parse_xorg_keyboard(xorg)), [("us", ""), ("ch", "fr")]);
    }

    #[test]
    fn gnome_types_with_the_source_used_last_that_is_still_there() {
        let in_use = |sources: &str, used: &str| {
            gnome_source_in_use(&parse_gnome_sources(sources), &parse_gnome_sources(used))
                .map(|s| s.id.clone())
        };
        let two = "[('xkb', 'us'), ('xkb', 'de')]";
        assert_eq!(in_use(two, "@a(ss) []").as_deref(), Some("us"), "never switched by hand");
        assert_eq!(in_use(two, "[('xkb', 'de'), ('xkb', 'us')]").as_deref(), Some("de"));
        assert_eq!(
            in_use(two, "[('xkb', 'fr'), ('xkb', 'us')]").as_deref(),
            Some("us"),
            "French was removed"
        );
        let methods = "[('xkb', 'us'), ('ibus', 'mozc-jp')]";
        assert_eq!(in_use(methods, "[('ibus', 'libpinyin'), ('xkb', 'us')]").as_deref(), Some("us"));
        assert_eq!(in_use(methods, "[('ibus', 'mozc-jp')]").as_deref(), Some("mozc-jp"));
        assert_eq!(in_use("@a(ss) []", "[('xkb', 'us')]"), None);
    }

    #[test]
    fn our_own_keyboards_layout_counts_where_each_has_one() {
        let real = r#"{"name":"at-translated-set-2-keyboard","main":true,"active_keymap":"Russian"}"#;
        let ours = r#"{"name":"nectarlink-virtual-input","main":false,"active_keymap":"English (US)"}"#;
        let hyprland = |list: &str| parse_hyprland_layout(&format!(r#"{{"keyboards":[{list}]}}"#));
        assert_eq!(hyprland(real).as_deref(), Some("Russian"));
        assert_eq!(hyprland(&format!("{real},{ours}")).as_deref(), Some("English (US)"));
        assert_eq!(hyprland(""), None);

        let sway = r#"[{"name":"Mouse","type":"pointer"},
            {"name":"AT Keyboard","type":"keyboard","xkb_active_layout_name":"German"},
            {"name":"NectarLink Virtual Input","type":"keyboard","xkb_active_layout_name":"Russian"}]"#;
        assert_eq!(parse_sway_layout(sway).as_deref(), Some("Russian"));
    }

    fn layout(name: &str, variant: &str) -> Keymap {
        compile(&Layout { layout: name.into(), variant: variant.into(), ..Layout::default() })
            .expect("libxkbcommon and xkeyboard-config are installed wherever Qt is")
    }

    #[test]
    fn finds_the_key_for_each_character_on_the_layout() {
        let us = layout("us", "");
        assert_eq!(us.press_for('z'), Some(KeyPress { code: 44, shift: false, altgr: false }));
        assert_eq!(us.press_for('Z'), Some(KeyPress { code: 44, shift: true, altgr: false }));
        assert_eq!(us.press_for('@'), Some(KeyPress { code: 3, shift: true, altgr: false }));

        // German: Y and Z swap places, @ is AltGr+Q, umlauts have their own keys.
        let de = layout("de", "");
        assert_eq!(de.press_for('z'), Some(KeyPress { code: 21, shift: false, altgr: false }));
        assert_eq!(de.press_for('y'), Some(KeyPress { code: 44, shift: false, altgr: false }));
        assert_eq!(de.press_for('@'), Some(KeyPress { code: 16, shift: false, altgr: true }));
        assert_eq!(de.press_for('ö'), Some(KeyPress { code: 39, shift: false, altgr: false }));

        // French: A and Q swap, digits need Shift.
        let fr = layout("fr", "");
        assert_eq!(fr.press_for('a'), Some(KeyPress { code: 16, shift: false, altgr: false }));
        assert_eq!(fr.press_for('1'), Some(KeyPress { code: 2, shift: true, altgr: false }));

        assert_eq!(us.press_for('\n').map(|p| p.code), Some(KEY_ENTER));
        assert_eq!(us.press_for('ö'), None, "a character the layout can't type");
    }
}
