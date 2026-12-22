// SPDX-License-Identifier: GPL-3.0-or-later
//! `Appearance`: how the system looks, for QML's theme: dark or light,
//! reduced motion, battery saver, the wallpaper's and the accent's colors,
//! the paired phones' colors, and whether the system shows this app's
//! notifications.

use std::{
    pin::Pin,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use nectarlink_core::LinkState;

use crate::{core_host, i18n::tr, platform, state::Changes};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, system_dark)]
        #[qproperty(bool, reduce_motion)]
        /// Battery saver is on: decorative animation rests.
        #[qproperty(bool, power_saver)]
        /// Bloom colors from the desktop wallpaper, as JSON in the shape of
        /// a tokens.json seed (`{ seed, light, dark }`); "" until known.
        #[qproperty(QString, wallpaper_colors)]
        /// Windows' accent color for the Fluent theme, `{"light": "#rrggbb", "dark": "#rrggbb"}`,
        /// or empty where there's none (other systems).
        #[qproperty(QString, system_accent)]
        /// The colors of Windows' high contrast theme while one is on, as JSON
        /// (`{ dark, window, text, highlight, highlightText, link }`), or empty.
        #[qproperty(QString, contrast_colors)]
        /// Material You color schemes for paired phones (`[{ id, key, name, label, hasAccent, scheme }]`).
        #[qproperty(QString, phone_colors)]
        /// Whether Windows shows this app's notifications.
        #[qproperty(bool, toasts_enabled)]
        type Appearance = super::AppearanceRust;

        /// Re-reads whether Windows shows this app's notifications (the user
        /// may have changed it in Settings).
        #[qinvokable]
        #[cxx_name = "refreshToastsEnabled"]
        fn refresh_toasts_enabled(self: Pin<&mut Appearance>);

        /// Colors the title bars Windows draws (`#rrggbb` each; anything else
        /// gives them back to the system).
        #[qinvokable]
        #[cxx_name = "tintTitleBars"]
        fn tint_title_bars(self: &Appearance, surface: &QString, text: &QString);
    }

    impl cxx_qt::Threading for Appearance {}
    impl cxx_qt::Initialize for Appearance {}
}

#[derive(Default)]
pub struct AppearanceRust {
    system_dark: bool,
    reduce_motion: bool,
    power_saver: bool,
    wallpaper_colors: QString,
    system_accent: QString,
    contrast_colors: QString,
    phone_colors: QString,
    toasts_enabled: bool,
}

/// The Appearance's thread handle while QML has it.
static APPEARANCE: OnceLock<Mutex<Option<CxxQtThread<qobject::Appearance>>>> = OnceLock::new();

/// The system's appearance changed (dark mode, accent, wallpaper, motion,
/// battery saver), as the tray hears it (any thread).
pub(crate) fn appearance_changed() {
    let qt = APPEARANCE.get().and_then(|cell| cell.lock().unwrap_or_else(|e| e.into_inner()).clone());
    if let Some(qt) = qt {
        let _ = qt.queue(|object| object.refresh_appearance());
    }
}

/// Reduce motion's choice in Settings changed (any thread): the app's
/// motion follows it at once.
pub(crate) fn motion_changed() {
    let qt = APPEARANCE.get().and_then(|cell| cell.lock().unwrap_or_else(|e| e.into_inner()).clone());
    if let Some(qt) = qt {
        let _ = qt.queue(|object| object.set_reduce_motion(crate::settings::reduce_motion()));
    }
}

impl cxx_qt::Initialize for qobject::Appearance {
    fn initialize(mut self: Pin<&mut Self>) {
        let initial_phone_colors = core_host::host().hub.read(|s| phone_colors_json(&s.devices));
        self.as_mut().set_phone_colors(QString::from(&initial_phone_colors));
        // On Linux, whether notifications show is asked off this thread:
        // until it's answered, they're taken to, so no warning flashes up.
        self.as_mut().set_toasts_enabled(true);
        let qt = self.qt_thread();
        super::attach(&APPEARANCE, qt.clone(), || self.as_mut().refresh_appearance());
        // What AppController's refresh listened to when it set the phones' colors.
        super::subscribe(
            qt,
            Changes::STATUS
                | Changes::DEVICES
                | Changes::CAPABILITIES
                | Changes::RINGING
                | Changes::REMOTE
                | Changes::TOGGLES
                | Changes::QUEUE,
            Self::refresh_phone_colors,
        );
    }
}

impl Drop for AppearanceRust {
    fn drop(&mut self) {
        if let Some(cell) = APPEARANCE.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }
}

impl qobject::Appearance {
    fn refresh_appearance(mut self: Pin<&mut Self>) {
        self.as_mut().set_system_dark(platform::system_dark());
        self.as_mut().set_system_accent(QString::from(
            platform::accent_colors().map(|(light, dark)| accent_json(light, dark)).unwrap_or_default(),
        ));
        #[cfg(windows)]
        self.as_mut().set_contrast_colors(QString::from(
            platform::high_contrast_colors()
                .map(|c| contrast_json([c.window, c.text, c.highlight, c.highlight_text, c.link]))
                .unwrap_or_default(),
        ));
        self.as_mut().set_reduce_motion(crate::settings::reduce_motion());
        refresh_wallpaper_colors(self.qt_thread());
        self.refresh_toasts_enabled();
    }

    fn refresh_phone_colors(mut self: Pin<&mut Self>) {
        let phone_colors = core_host::host().hub.read(|s| phone_colors_json(&s.devices));
        let phone_colors_q = QString::from(&phone_colors);
        if *self.phone_colors() != phone_colors_q {
            self.as_mut().set_phone_colors(phone_colors_q);
        }
    }

    pub fn tint_title_bars(&self, surface: &QString, text: &QString) {
        let (surface, text) = (String::from(surface), String::from(text));
        // Both or neither: one of them alone could be unreadable on the other.
        let (surface, text) = match (rgb_number(&surface), rgb_number(&text)) {
            (Some(surface), Some(text)) => (surface, text),
            _ => (-1, -1),
        };
        crate::bridge::native::ffi::tint_title_bars(surface, text);
    }

    pub fn refresh_toasts_enabled(self: Pin<&mut Self>) {
        // Also when the window comes back to the front: battery saver may
        // have changed meanwhile.
        refresh_power_saver(self.qt_thread());
        #[cfg(target_os = "linux")]
        {
            let qt = self.qt_thread();
            platform::toast::refresh_enabled(move |enabled| {
                let _ = qt.queue(move |object| object.set_toasts_enabled(enabled));
            });
        }
        #[cfg(not(target_os = "linux"))]
        self.set_toasts_enabled(platform::toast::enabled());
        core_host::spawn(core_host::refresh_wake());
    }
}

/// Bumped per battery saver refresh, as for the wallpaper below.
static POWER_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Asks whether battery saver is on and hands the answer to QML. On a worker
/// thread: Linux starts a program for it, which held up the window each time it
/// came to the front.
fn refresh_power_saver(qt: CxxQtThread<qobject::Appearance>) {
    let generation = POWER_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let spawned = std::thread::Builder::new().name("power-saver".into()).spawn(move || {
        let on = platform::power_saver();
        let _ = qt.queue(move |object| {
            if POWER_GENERATION.load(Ordering::SeqCst) == generation {
                object.set_power_saver(on);
            }
        });
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't start reading battery saver");
    }
}

/// Bumped per wallpaper refresh, so a slow, older one can't overwrite a
/// newer result.
static WALLPAPER_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The accent pair QML reads (`Appearance.systemAccent`).
fn accent_json(light: [u8; 3], dark: [u8; 3]) -> String {
    let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    serde_json::json!({ "light": hex(light), "dark": hex(dark) }).to_string()
}

/// The high contrast colors QML reads (`Appearance.contrastColors`), from the
/// window, text, highlight, highlighted text and link colors.
/// `#rrggbb` as 0xRRGGBB.
fn rgb_number(color: &str) -> Option<i32> {
    let digits =
        color.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    i32::from_str_radix(digits, 16).ok()
}

#[cfg(any(windows, test))]
fn contrast_json([window, text, highlight, highlight_text, link]: [[u8; 3]; 5]) -> String {
    let hex = |c: [u8; 3]| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
    // Rough brightness is enough to tell a dark theme: its text is brighter.
    let bright = |c: [u8; 3]| c.iter().map(|&v| u32::from(v)).sum::<u32>();
    serde_json::json!({
        "dark": bright(text) > bright(window),
        "window": hex(window),
        "text": hex(text),
        "highlight": hex(highlight),
        "highlightText": hex(highlight_text),
        "link": hex(link),
    })
    .to_string()
}

/// Works out the wallpaper's colors on a worker thread (decoding a photo
/// takes a moment) and hands them to QML.
fn refresh_wallpaper_colors(qt: CxxQtThread<qobject::Appearance>) {
    let generation = WALLPAPER_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let spawned = std::thread::Builder::new().name("wallpaper-colors".into()).spawn(move || {
        let seed = platform::wallpaper::seed();
        tracing::debug!(seed = ?seed.map(|s| format!("#{:06X}", s.as_u32())), "wallpaper colors");
        let json = seed.map(|seed| crate::palette::scheme_json(seed).to_string());
        if WALLPAPER_GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        let _ = qt.queue(move |object| {
            // Checked again here: a newer one may have finished in between.
            if WALLPAPER_GENERATION.load(Ordering::SeqCst) == generation {
                object.set_wallpaper_colors(QString::from(json.as_deref().unwrap_or_default()));
            }
        });
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "can't start reading the wallpaper's colors");
    }
}

fn phone_colors_json(devices: &[crate::state::DeviceView]) -> String {
    // One entry per name. When a phone was paired again (reinstalled, reset), an
    // old entry can share its name: the connected, most recently paired one
    // speaks for it, so its live colors (wallpaper, or the artwork playing) win.
    let mut ordered: Vec<&crate::state::DeviceView> = devices.iter().collect();
    ordered.sort_by_key(|d| (!matches!(d.link, LinkState::Online { .. }), std::cmp::Reverse(d.paired_at)));
    let mut seen_names = std::collections::HashSet::new();
    let deduped: Vec<&crate::state::DeviceView> = ordered
        .into_iter()
        .filter(|d| {
            let key = d.info.name.trim().to_lowercase();
            key.is_empty() || seen_names.insert(key)
        })
        .collect();
    if deduped.is_empty() {
        return serde_json::json!([{
            "id": "",
            "key": "phone",
            "name": "",
            "label": tr!("App", "My phone's colors"),
            "hasAccent": false,
            "scheme": serde_json::Value::Null,
        }])
        .to_string();
    }
    let multiple = deduped.len() > 1;
    let entries: Vec<serde_json::Value> = deduped
        .into_iter()
        .map(|d| {
            let effective_accent = d.info.accent.or_else(|| {
                devices
                    .iter()
                    .filter(|o| matches!(o.link, LinkState::Online { .. }))
                    .find(|o| {
                        o.info.name.trim().eq_ignore_ascii_case(d.info.name.trim()) && o.info.accent.is_some()
                    })
                    .or_else(|| {
                        devices.iter().find(|o| {
                            o.info.name.trim().eq_ignore_ascii_case(d.info.name.trim())
                                && o.info.accent.is_some()
                        })
                    })
                    .and_then(|o| o.info.accent)
            });
            let scheme = effective_accent.map(cached_scheme);
            let id_str = d.id.to_string();
            let key = if multiple { format!("phone:{id_str}") } else { "phone".to_owned() };
            let label = if multiple {
                tr!("App", "My phone's colors (%1)", d.info.name)
            } else {
                tr!("App", "My phone's colors")
            };
            serde_json::json!({
                "id": id_str,
                "key": key,
                "name": d.info.name,
                "label": label,
                "hasAccent": scheme.is_some(),
                "scheme": scheme,
            })
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}

/// The most seeds [`cached_scheme`] keeps: a few phones, each with its
/// wallpaper or the artwork playing.
const SCHEMES_KEPT: usize = 16;

/// The Material scheme for a phone's accent (ARGB), worked out once per
/// seed: phone_colors_json runs on every status, ringing, queue and toggle
/// change, and the accents rarely change between them.
fn cached_scheme(argb: u32) -> serde_json::Value {
    static SCHEMES: Mutex<Vec<(u32, serde_json::Value)>> = Mutex::new(Vec::new());
    let seed = argb & 0x00FF_FFFF;
    let mut schemes = SCHEMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, scheme)) = schemes.iter().find(|(s, _)| *s == seed) {
        return scheme.clone();
    }
    let [_, r, g, b] = argb.to_be_bytes();
    let scheme = crate::palette::scheme_json(material_colors::color::Rgb::new(r, g, b));
    if schemes.len() >= SCHEMES_KEPT {
        schemes.remove(0);
    }
    schemes.push((seed, scheme.clone()));
    scheme
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::pins::{bridge_members, camel, initialize_sets, owned, parse, shape, sorted, sources};
    use nectarlink_core::DeviceId;

    const SOURCES: &[&str] = &["src/bridge/appearance.rs"];

    /// Every property QML reads on Appearance, with its type.
    const PROPERTIES: &[&str] = &[
        "systemDark: bool",
        "reduceMotion: bool",
        "powerSaver: bool",
        "wallpaperColors: QString",
        "systemAccent: QString",
        "contrastColors: QString",
        "phoneColors: QString",
        "toastsEnabled: bool",
    ];

    #[test]
    fn appearance_keeps_every_property_qml_reads() {
        let members = bridge_members(&sources(SOURCES));
        assert_eq!(sorted(members.properties), sorted(owned(PROPERTIES)));
    }

    #[test]
    fn appearance_keeps_every_invokable_and_signal_qml_calls() {
        let members = bridge_members(&sources(SOURCES));
        assert_eq!(
            members.invokables,
            owned(&["refreshToastsEnabled()", "tintTitleBars(&QString, &QString)"])
        );
        assert!(members.signals.is_empty());
    }

    // Before `initialize` runs, every property holds its type's default.
    #[test]
    fn appearance_properties_start_empty() {
        let a = AppearanceRust::default();
        let mut declared = Vec::new();
        for (name, value) in [
            ("wallpaper_colors", &a.wallpaper_colors),
            ("system_accent", &a.system_accent),
            ("contrast_colors", &a.contrast_colors),
            ("phone_colors", &a.phone_colors),
        ] {
            assert_eq!(*value, QString::default(), "{name}");
            declared.push(format!("{}: QString", camel(name)));
        }
        for (name, value) in [
            ("system_dark", a.system_dark),
            ("reduce_motion", a.reduce_motion),
            ("power_saver", a.power_saver),
            ("toasts_enabled", a.toasts_enabled),
        ] {
            assert!(!value, "{name}");
            declared.push(format!("{}: bool", camel(name)));
        }
        assert_eq!(sorted(declared), sorted(owned(PROPERTIES)));
    }

    // What QML sees once `initialize` has run: the phones' colors and
    // notifications taken to show; refresh_appearance, which it calls, reads
    // the rest from the system.
    #[test]
    fn appearance_initialize_sets_the_start_values_qml_reads() {
        let set = initialize_sets(&sources(SOURCES), "Appearance");
        let names: Vec<String> = set.iter().map(|(name, _)| name.clone()).collect();
        assert_eq!(names, owned(&["phone_colors", "toasts_enabled"]));
        assert!(set.contains(&("toasts_enabled".to_owned(), "true".to_owned())), "{set:?}");
    }

    #[test]
    fn phone_colors_come_from_the_connected_phone_when_an_old_pairing_shares_its_name() {
        let phone = |n: u8, accent: u32, online: bool| crate::state::DeviceView {
            id: DeviceId([n; 32]),
            info: nectarlink_core::DeviceInfo {
                name: "Galaxy".into(),
                kind: nectarlink_core::DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent: Some(accent),
                screen: None,
                install_id: None,
            },
            paired_at: i64::from(n),
            link: if online {
                LinkState::Online { path: nectarlink_core::ConnectionPath::Lan, rtt_ms: 4 }
            } else {
                LinkState::Offline { last_seen: None }
            },
            battery: None,
            power: nectarlink_core::PowerLevel::Basic,
            reconnect: true,
            proximity: None,
        };
        // The stale pairing is listed first and has its own (old) color.
        let devices = [phone(1, 0xFF00_00FF, false), phone(2, 0xFFFF_8800, true)];
        let entries: serde_json::Value = serde_json::from_str(&phone_colors_json(&devices)).unwrap();
        let entries = entries.as_array().unwrap();
        assert_eq!(entries.len(), 1, "one entry per name");
        assert_eq!(entries[0]["id"], DeviceId([2; 32]).to_string(), "the connected phone");
        let expected = crate::palette::scheme_json(material_colors::color::Rgb::new(0xFF, 0x88, 0x00));
        assert_eq!(entries[0]["scheme"], serde_json::json!(expected));
    }

    // Settings reads Appearance.systemAccent.
    #[test]
    fn system_accent_keeps_the_shape_qml_reads() {
        assert_eq!(
            parse(&accent_json([0x12, 0x34, 0xAB], [0xCD, 0xEF, 0x01])),
            serde_json::json!({ "light": "#1234AB", "dark": "#CDEF01" })
        );
    }

    #[test]
    fn a_title_bar_color_is_six_hex_digits() {
        assert_eq!(rgb_number("#F8F6F2"), Some(0xF8F6F2));
        assert_eq!(rgb_number("#000000"), Some(0));
        for other in ["", "#", "red", "#fff", "#80F8F6F2", "#+12345"] {
            assert_eq!(rgb_number(other), None, "{other}");
        }
    }

    // The theme reads Appearance.contrastColors.
    #[test]
    fn contrast_colors_keep_the_shape_qml_reads() {
        let (black, white, blue) = ([0, 0, 0], [0xFF; 3], [0x1A, 0xEB, 0xFF]);
        assert_eq!(
            parse(&contrast_json([black, white, blue, black, blue])),
            serde_json::json!({ "dark": true, "window": "#000000", "text": "#FFFFFF",
                "highlight": "#1AEBFF", "highlightText": "#000000", "link": "#1AEBFF" })
        );
        assert_eq!(parse(&contrast_json([white, black, blue, white, blue]))["dark"], false);
    }

    // The theme reads Appearance.wallpaperColors: a tokens.json seed.
    #[test]
    fn wallpaper_colors_keep_the_shape_qml_reads() {
        let scheme = crate::palette::scheme_json(material_colors::color::Rgb::new(0x33, 0x66, 0x99));
        let roles = [
            "primary",
            "onPrimary",
            "primaryContainer",
            "onPrimaryContainer",
            "secondaryContainer",
            "onSecondaryContainer",
            "surface",
            "surfaceContainerLow",
            "surfaceContainer",
            "surfaceContainerHigh",
            "surfaceContainerHighest",
            "onSurface",
            "onSurfaceVariant",
            "outline",
            "outlineVariant",
        ];
        let palette: serde_json::Map<String, serde_json::Value> =
            roles.iter().map(|r| ((*r).to_owned(), "string".into())).collect();
        assert_eq!(
            shape(&scheme),
            serde_json::json!({ "seed": "string", "achromatic": "bool", "light": palette, "dark": palette })
        );
        assert_eq!(scheme["seed"], "#336699");
        let hex = |v: &serde_json::Value| {
            let s = v.as_str().unwrap();
            s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
        };
        for side in ["light", "dark"] {
            for role in roles {
                assert!(hex(&scheme[side][role]), "{side}.{role}: {}", scheme[side][role]);
            }
        }
    }

    fn phone_view(n: u8, name: &str, accent: Option<u32>, online: bool) -> crate::state::DeviceView {
        crate::state::DeviceView {
            id: DeviceId([n; 32]),
            info: nectarlink_core::DeviceInfo {
                name: name.into(),
                kind: nectarlink_core::DeviceKind::Phone,
                os: "android".into(),
                os_ver: "16".into(),
                model: None,
                accent,
                screen: None,
                install_id: None,
            },
            paired_at: i64::from(n),
            link: if online {
                LinkState::Online { path: nectarlink_core::ConnectionPath::Lan, rtt_ms: 4 }
            } else {
                LinkState::Offline { last_seen: None }
            },
            battery: None,
            power: nectarlink_core::PowerLevel::Basic,
            reconnect: true,
            proximity: None,
        }
    }

    // Settings' color picker reads Appearance.phoneColors.
    #[test]
    fn phone_colors_keep_the_shape_qml_reads() {
        assert_eq!(
            parse(&phone_colors_json(&[])),
            serde_json::json!([{
                "id": "",
                "key": "phone",
                "name": "",
                "label": "My phone's colors",
                "hasAccent": false,
                "scheme": null,
            }])
        );
        let scheme = crate::palette::scheme_json(material_colors::color::Rgb::new(0xFF, 0x88, 0x00));
        let one = phone_view(0x31, "Galaxy", Some(0xFFFF_8800), true);
        assert_eq!(
            parse(&phone_colors_json(&[one])),
            serde_json::json!([{
                "id": DeviceId([0x31; 32]).to_string(),
                "key": "phone",
                "name": "Galaxy",
                "label": "My phone's colors",
                "hasAccent": true,
                "scheme": scheme,
            }])
        );
        let (a, b) = (DeviceId([0x32; 32]), DeviceId([0x33; 32]));
        let two = [phone_view(0x32, "Pixel", Some(0xFFFF_8800), true), phone_view(0x33, "Tab", None, false)];
        assert_eq!(
            parse(&phone_colors_json(&two)),
            serde_json::json!([
                {
                    "id": a.to_string(),
                    "key": format!("phone:{a}"),
                    "name": "Pixel",
                    "label": "My phone's colors (Pixel)",
                    "hasAccent": true,
                    "scheme": scheme,
                },
                {
                    "id": b.to_string(),
                    "key": format!("phone:{b}"),
                    "name": "Tab",
                    "label": "My phone's colors (Tab)",
                    "hasAccent": false,
                    "scheme": null,
                },
            ])
        );
    }

    /// phone_colors_json before its schemes were cached, verbatim: the output
    /// the cached one must keep.
    fn old_phone_colors_json(devices: &[crate::state::DeviceView]) -> String {
        // One entry per name. When a phone was paired again (reinstalled, reset), an
        // old entry can share its name: the connected, most recently paired one
        // speaks for it, so its live colors (wallpaper, or the artwork playing) win.
        let mut ordered: Vec<&crate::state::DeviceView> = devices.iter().collect();
        ordered
            .sort_by_key(|d| (!matches!(d.link, LinkState::Online { .. }), std::cmp::Reverse(d.paired_at)));
        let mut seen_names = std::collections::HashSet::new();
        let deduped: Vec<&crate::state::DeviceView> = ordered
            .into_iter()
            .filter(|d| {
                let key = d.info.name.trim().to_lowercase();
                key.is_empty() || seen_names.insert(key)
            })
            .collect();
        if deduped.is_empty() {
            return serde_json::json!([{
                "id": "",
                "key": "phone",
                "name": "",
                "label": tr!("App", "My phone's colors"),
                "hasAccent": false,
                "scheme": serde_json::Value::Null,
            }])
            .to_string();
        }
        let multiple = deduped.len() > 1;
        let entries: Vec<serde_json::Value> = deduped
            .into_iter()
            .map(|d| {
                let effective_accent = d.info.accent.or_else(|| {
                    devices
                        .iter()
                        .filter(|o| matches!(o.link, LinkState::Online { .. }))
                        .find(|o| {
                            o.info.name.trim().eq_ignore_ascii_case(d.info.name.trim())
                                && o.info.accent.is_some()
                        })
                        .or_else(|| {
                            devices.iter().find(|o| {
                                o.info.name.trim().eq_ignore_ascii_case(d.info.name.trim())
                                    && o.info.accent.is_some()
                            })
                        })
                        .and_then(|o| o.info.accent)
                });
                let scheme = effective_accent.map(|argb| {
                    let r = ((argb >> 16) & 0xFF) as u8;
                    let g = ((argb >> 8) & 0xFF) as u8;
                    let b = (argb & 0xFF) as u8;
                    crate::palette::scheme_json(material_colors::color::Rgb::new(r, g, b))
                });
                let id_str = d.id.to_string();
                let key = if multiple { format!("phone:{id_str}") } else { "phone".to_owned() };
                let label = if multiple {
                    tr!("App", "My phone's colors (%1)", d.info.name)
                } else {
                    tr!("App", "My phone's colors")
                };
                serde_json::json!({
                    "id": id_str,
                    "key": key,
                    "name": d.info.name,
                    "label": label,
                    "hasAccent": scheme.is_some(),
                    "scheme": scheme,
                })
            })
            .collect();
        serde_json::Value::Array(entries).to_string()
    }

    // Random phones (names shared by old pairings, accents missing, online
    // or not, more seeds than the cache keeps) give the same JSON as before
    // the cache, on the first call and the ones after.
    #[test]
    fn cached_phone_colors_match_the_old_output() {
        use crate::bridge::bench::Lcg;
        let names = ["Pixel", "pixel ", "Galaxy", "Tab", ""];
        for seed in 0..60u64 {
            let mut rng = Lcg(seed);
            let count = rng.below(5);
            let devices: Vec<crate::state::DeviceView> = (0..count)
                .map(|i| {
                    let accent = (rng.below(4) != 0).then(|| {
                        0xFF00_0000
                            | ((rng.below(SCHEMES_KEPT * 2) as u32).wrapping_mul(0x0012_3457) & 0x00FF_FFFF)
                    });
                    let mut view =
                        phone_view(i as u8 + 1, names[rng.below(names.len())], accent, rng.below(2) == 0);
                    view.paired_at = rng.below(1000) as i64;
                    view
                })
                .collect();
            for _ in 0..2 {
                assert_eq!(phone_colors_json(&devices), old_phone_colors_json(&devices), "seed {seed}");
            }
        }
    }

    /// H5 measurement for phoneColors: what Appearance's refresh costs on the
    /// UI thread. It runs on every status, devices, capabilities, ringing,
    /// remote, toggles and queue change, and phone_colors_json works out
    /// every phone's Material scheme from its accent again each time, then
    /// the setter's QString and compare (QML parses it only when it differs).
    /// The tape is what those changes mostly are: nothing here changes (a
    /// battery level, a ring, a queued item), and every 10th a phone goes on
    /// or offline. Also timed: the schemes alone, to see how much of the
    /// refresh they are.
    ///
    /// cargo test -p nectarlink-desktop --release phone_colors_update_cost -- --ignored --nocapture
    ///
    /// NECTARLINK_BENCH_UPDATES (default 500) and NECTARLINK_BENCH_PHONES (2).
    #[test]
    #[ignore = "a measurement: run it with --ignored --nocapture"]
    fn phone_colors_update_cost() {
        use crate::bridge::bench::{env_or, spread, timed};

        let updates = env_or("NECTARLINK_BENCH_UPDATES", 500).max(10);
        let phones = env_or("NECTARLINK_BENCH_PHONES", 2).clamp(1, 200);
        let mut devices: Vec<crate::state::DeviceView> = (0..phones)
            .map(|i| {
                let accent = 0xFF00_0000 | (0x3A_7B_D5u32.wrapping_mul(i as u32 + 1) & 0x00FF_FFFF);
                phone_view(i as u8 + 1, &format!("Phone {i}"), Some(accent), true)
            })
            .collect();

        let (mut refresh_ns, mut scheme_ns) = (Vec::with_capacity(updates), Vec::with_capacity(updates));
        let mut new_ns = Vec::with_capacity(updates);
        let (mut sent, mut bytes) = (0usize, 0usize);
        let mut last = QString::from(&old_phone_colors_json(&devices));
        let mut new_last = QString::from(&phone_colors_json(&devices));
        for update in 0..updates {
            if update % 10 == 9 {
                let at = update / 10 % phones;
                devices[at].link = match devices[at].link {
                    LinkState::Online { .. } => LinkState::Offline { last_seen: None },
                    _ => LinkState::Online { path: nectarlink_core::ConnectionPath::Lan, rtt_ms: 4 },
                };
            }
            // Appearance::refresh_phone_colors, without the hub's read lock,
            // before the schemes were cached...
            let ((json, changed), ns) = timed(|| {
                let json = old_phone_colors_json(&devices);
                let q = QString::from(&json);
                let changed = q != last;
                last = q;
                (json, changed)
            });
            refresh_ns.push(ns);
            if changed {
                sent += 1;
                bytes += json.len();
            }
            // ...and now.
            let (new_changed, ns) = timed(|| {
                let q = QString::from(&phone_colors_json(&devices));
                let changed = q != new_last;
                new_last = q;
                changed
            });
            new_ns.push(ns);
            assert_eq!(new_changed, changed);
            // The schemes alone, uncached.
            let (schemes, ns) = timed(|| {
                devices
                    .iter()
                    .filter_map(|d| d.info.accent)
                    .map(|argb| {
                        let [_, r, g, b] = argb.to_be_bytes();
                        crate::palette::scheme_json(material_colors::color::Rgb::new(r, g, b))
                    })
                    .count()
            });
            assert_eq!(schemes, phones);
            scheme_ns.push(ns);
        }
        println!("[PERF] phone colors: {updates} refreshes, {phones} phones with an accent");
        println!(
            "[PERF] old  refresh: {}; {sent} of {updates} refreshes changed it, {} bytes per change",
            spread(&mut refresh_ns),
            bytes / sent.max(1)
        );
        println!("[PERF] old  schemes alone: {}", spread(&mut scheme_ns));
        println!("[PERF] new  refresh, schemes cached: {}", spread(&mut new_ns));
    }
}
