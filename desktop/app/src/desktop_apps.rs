// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which phone apps have a version for this PC, and whether it's running, for
//! the per-app rule "Not when open on PC" (`AppRule::NotWhenOpen`): someone
//! with WhatsApp on both gets each message once. Looked at when a
//! notification arrives, never in the background.

use std::{
    collections::HashSet,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Phone apps and the programs that show the same messages on a PC, whichever
/// case their names are written in. A name belongs here only once a source
/// confirms it: a wrong one would hide messages. A site opened in a browser
/// looks like any other tab, so it can't be told.
struct DesktopApp {
    /// Android package names.
    packages: &'static [&'static str],
    /// Bundle IDs on an iPhone, as Apple's lookup gives them for the app's page
    /// in the App Store (`itunes.apple.com/lookup?id=`, with the page's number).
    iphone: &'static [&'static str],
    /// Program files on Windows.
    windows: &'static [&'static str],
    /// Program files on Linux.
    linux: &'static [&'static str],
    /// On a Mac, the app (`Name.app`), or its program inside the app.
    mac: &'static [&'static str],
}

const APPS: &[DesktopApp] = &[
    DesktopApp {
        packages: &["com.whatsapp", "com.whatsapp.w4b"],
        iphone: &["net.whatsapp.WhatsApp", "net.whatsapp.WhatsAppSMB"],
        // The Store app became WhatsApp.Root.exe when it moved to WebView2.
        windows: &["WhatsApp.Root.exe", "WhatsApp.exe"],
        linux: &[],
        mac: &["WhatsApp.app"],
    },
    DesktopApp {
        // Any Telegram app shows the account's messages, so every one here
        // counts for every one on the phone.
        packages: &[
            "org.telegram.messenger",
            // The one from telegram.org.
            "org.telegram.messenger.web",
            // Telegram X.
            "org.thunderdog.challegram",
            "org.telegram.plus",
            "org.forkgram.messenger",
            "tw.nekomimi.nekogram",
            "com.exteragram.messenger",
            "com.radolyn.ayugram",
        ],
        iphone: &[
            "ph.telegra.Telegraph",
            // Swiftgram, Nicegram and iMe.
            "app.swiftgram.ios",
            "app.nicegram",
            "com.olcorporation.olai",
        ],
        windows: &["Telegram.exe", "AyuGram.exe", "materialgram.exe"],
        // Debian's and older builds are telegram-desktop.
        linux: &["Telegram", "telegram-desktop", "AyuGram", "materialgram"],
        mac: &[
            "Telegram.app",
            "Telegram Desktop.app",
            "Telegram Lite.app",
            "AyuGram.app",
            "materialgram.app",
        ],
    },
    DesktopApp {
        packages: &["org.thoughtcrime.securesms"],
        iphone: &["org.whispersystems.signal"],
        windows: &["Signal.exe"],
        linux: &["signal-desktop"],
        mac: &["Signal.app"],
    },
    DesktopApp {
        packages: &["com.discord"],
        iphone: &["com.hammerandchisel.discord"],
        windows: &["Discord.exe"],
        linux: &["Discord"],
        mac: &["Discord.app"],
    },
    DesktopApp {
        packages: &["com.Slack"],
        iphone: &["com.tinyspeck.chatlyio"],
        windows: &["slack.exe"],
        linux: &["slack"],
        mac: &["Slack.app"],
    },
    DesktopApp {
        packages: &["com.microsoft.teams"],
        iphone: &["com.microsoft.skype.teams"],
        // Teams.exe is the classic one.
        windows: &["ms-teams.exe", "Teams.exe"],
        // Microsoft has none for Linux; this is the community's.
        linux: &["teams-for-linux"],
        mac: &["Microsoft Teams.app"],
    },
    DesktopApp {
        packages: &["com.microsoft.office.outlook"],
        iphone: &["com.microsoft.Office.Outlook"],
        // The new Outlook, and the classic one.
        windows: &["olk.exe", "OUTLOOK.EXE"],
        linux: &[],
        mac: &["Microsoft Outlook.app"],
    },
    DesktopApp {
        packages: &["net.thunderbird.android"],
        // The App Store has none (December 2026).
        iphone: &[],
        windows: &["thunderbird.exe"],
        linux: &["thunderbird", "thunderbird-bin"],
        mac: &["Thunderbird.app"],
    },
    DesktopApp {
        packages: &["us.zoom.videomeetings"],
        iphone: &["us.zoom.videomeetings"],
        windows: &["Zoom.exe"],
        linux: &["zoom"],
        mac: &["zoom.us.app"],
    },
    DesktopApp {
        packages: &["com.tencent.mm"],
        iphone: &["com.tencent.xin"],
        // Weixin.exe since version 4.
        windows: &["Weixin.exe", "WeChat.exe"],
        linux: &["wechat"],
        mac: &["WeChat.app"],
    },
    DesktopApp {
        packages: &["com.tencent.mobileqq"],
        iphone: &["com.tencent.mqq"],
        windows: &["QQ.exe"],
        linux: &["qq"],
        mac: &["QQ.app"],
    },
    DesktopApp {
        packages: &["jp.naver.line.android"],
        iphone: &["jp.naver.line"],
        windows: &["LINE.exe"],
        linux: &[],
        mac: &["LINE"],
    },
    DesktopApp {
        packages: &["com.kakao.talk"],
        iphone: &["com.iwilab.KakaoTalk"],
        windows: &["KakaoTalk.exe"],
        linux: &[],
        mac: &[],
    },
    DesktopApp {
        packages: &["com.viber.voip"],
        iphone: &["com.viber"],
        windows: &["Viber.exe"],
        linux: &["Viber"],
        mac: &["Viber.app"],
    },
    DesktopApp {
        // Element X, and Element Classic.
        packages: &["io.element.android.x", "im.vector.app"],
        iphone: &["io.element.elementx", "im.vector.app"],
        windows: &["Element.exe"],
        linux: &["element-desktop"],
        mac: &["Element.app"],
    },
];

/// How long one look at the running programs is good for: a phone sends its
/// notifications in bursts.
const LOOK_FOR: Duration = Duration::from_secs(3);

/// The programs running at the last look (in lower case), and when that was.
static RUNNING: Mutex<Option<(Instant, HashSet<String>)>> = Mutex::new(None);

/// The programs on this kind of PC for a phone app; none when there's no
/// version of it here. `id` is what its notifications carry, in any case:
/// nothing says that an iPhone writes one as the App Store does.
fn programs(id: &str) -> &'static [&'static str] {
    let is = |known: &&str| known.eq_ignore_ascii_case(id);
    let Some(app) = APPS.iter().find(|a| a.packages.iter().chain(a.iphone).any(is)) else { return &[] };
    if cfg!(windows) {
        app.windows
    } else if cfg!(target_os = "macos") {
        app.mac
    } else {
        app.linux
    }
}

/// Whether a phone app has a version for this kind of PC that can be told
/// when it runs. It may not be installed.
pub fn known(id: &str) -> bool {
    !programs(id).is_empty()
}

/// Whether a phone app's version for this PC is running for this user, in the
/// tray included.
pub fn is_open(id: &str) -> bool {
    let programs = programs(id);
    if programs.is_empty() {
        return false;
    }
    let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = running.as_ref().is_some_and(|(at, _)| at.elapsed() < LOOK_FOR);
    if !fresh {
        *running = Some((Instant::now(), crate::platform::programs::running()));
    }
    running.as_ref().is_some_and(|(_, names)| any_running(programs, names))
}

/// Whether one of `programs` is among `running`, which are in lower case.
fn any_running(programs: &[&str], running: &HashSet<String>) -> bool {
    programs.iter().any(|p| running.contains(&p.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_found_in_any_case_and_only_whole() {
        let running: HashSet<String> = ["slack helper", "telegram.exe"].map(str::to_owned).into();
        assert!(any_running(&["Telegram.exe"], &running));
        assert!(!any_running(&["slack", "Slack.app"], &running));
        assert!(!any_running(&[], &running));
    }

    #[test]
    fn each_phone_app_is_listed_once() {
        // The same ID on both kinds of phone is the same app.
        let mut seen = std::collections::HashMap::new();
        for (row, app) in APPS.iter().enumerate() {
            for ids in [app.packages, app.iphone] {
                let one: HashSet<String> = ids.iter().map(|id| id.to_lowercase()).collect();
                assert_eq!(one.len(), ids.len(), "one is listed twice: {ids:?}");
                for id in one {
                    let other = seen.insert(id.clone(), row);
                    assert!(other.is_none_or(|other| other == row), "{id} is two apps");
                }
            }
        }
    }

    #[test]
    fn only_apps_with_a_version_here_are_known() {
        assert!(known("org.telegram.messenger"));
        assert_eq!(known("com.whatsapp"), !cfg!(target_os = "linux"));
        // On an iPhone too, however its name is written.
        for id in ["ph.telegra.Telegraph", "PH.telegra.telegraph", "com.tinyspeck.chatlyio"] {
            assert!(known(id), "{id}");
        }
        for id in ["net.whatsapp.WhatsApp", "net.whatsapp.WhatsAppSMB"] {
            assert_eq!(known(id), !cfg!(target_os = "linux"), "{id}");
        }
        // Only whole ones.
        assert!(!known("ph.telegra") && !known("ph.telegra.Telegraph.Share") && !known(""));
        assert!(!known("com.example.game"));
        assert!(!is_open("com.example.game"));
    }

    /// The names a look gives are what the table is compared with.
    #[test]
    fn running_programs_are_in_lower_case() {
        let running = crate::platform::programs::running();
        assert!(running.iter().all(|name| !name.is_empty() && *name == name.to_lowercase()));
    }
}
