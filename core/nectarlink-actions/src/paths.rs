// SPDX-License-Identifier: MPL-2.0
//! Paths an agent passes for files on this PC. Only plain absolute paths,
//! resolved first, and never into places that hold keys or logins.

use std::path::{Component, Path, PathBuf, Prefix};

use crate::error::ActionError;

/// Folder names that hold keys, logins or browser data. Matched anywhere in
/// the resolved path, ignoring case.
const NEVER: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".password-store",
    "keychains",
    "credentials",
    // Thunderbird's profiles on Linux, and Codex's login.
    ".thunderbird",
    ".codex",
    // Chrome's and Edge's profiles on Linux (also in snap and Flatpak), and
    // GNOME's keyrings.
    "google-chrome",
    "google-chrome-beta",
    "google-chrome-unstable",
    "microsoft-edge",
    "microsoft-edge-beta",
    "microsoft-edge-dev",
    "keyrings",
    // Opera on macOS, and KDE's wallet.
    "com.operasoftware.opera",
    "kwalletd",
    // Where VS Code and the editors made from it keep their extensions' logins.
    "globalstorage",
    // Wallets that keep their data straight in the home folder.
    ".bitcoin",
    ".litecoin",
    ".dogecoin",
    ".dashcore",
    ".zcash",
    ".electrum",
    ".electrum-ltc",
    ".ethereum",
    ".walletwasabi",
    ".sparrow",
    ".armory",
    ".coinomi",
    // Trezor Suite's folder, wherever apps keep their data.
    "@trezor",
    // Telegram Desktop's login, also of a portable copy. Not `Telegram Desktop`,
    // which is where it saves downloads too.
    "tdata",
    // Pidgin's and Viber's accounts, and LastPass' command line.
    ".purple",
    ".viberpc",
    ".lpass",
    // Telegram, WhatsApp and 1Password on macOS (in `Group Containers`).
    "6n38vws5bx.ru.keepcoder.telegram",
    "group.net.whatsapp.whatsapp.shared",
    "2bua8c4s2c.com.1password",
];

/// Folders of wallets, messengers, mail and password managers, right in one of the
/// places where apps keep their data ([`is_app_data`]). Elsewhere a folder of that
/// name is the user's own.
const NEVER_APPS: &[&str] = &[
    // Wallets.
    "armory",
    "atomic",
    "bisq",
    "bitcoin",
    "coinomi",
    "daedalus mainnet",
    "dashcore",
    "dogecoin",
    "electrum",
    "electrum-ltc",
    "ethereum",
    "exodus",
    "guarda",
    "ledger live",
    "litecoin",
    "solana",
    "sparrow",
    "walletwasabi",
    "zcash",
    // Messengers and mail.
    "discord",
    "discordcanary",
    "discordptb",
    "element",
    "gajim",
    "line",
    "mattermost",
    "session",
    "signal",
    "signal beta",
    "slack",
    "threemadesktop",
    "thunderbird",
    "vesktop",
    "viberpc",
    "whatsapp",
    "wire",
    // Password managers and their command lines.
    "1password",
    "authy desktop",
    "bitwarden",
    "bitwarden cli",
    "dashlane",
    "enpass",
    "lastpass",
    "lpass",
    "nordpass",
    "op",
    "proton pass",
    "roboform",
];

/// How the folders of Windows Store apps with logins start, in `Packages`: WhatsApp,
/// Teams and Unigram. The others keep theirs in a `Roaming` of their own there.
const NEVER_PACKAGES: &[&str] = &["5319275a.whatsappdesktop", "msteams_", "38833ff26ba1d.unigram"];

/// File names that are logins, wherever they are.
const NEVER_FILES: &[&str] = &[
    ".git-credentials",
    ".netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    ".credentials.json",
    ".env",
    ".pgpass",
    "pgpass.conf",
    "application_default_credentials.json",
    "kubeconfig",
    "rclone.conf",
    ".boto",
    ".s3cfg",
    ".vault-token",
    // SSH keys kept outside `.ssh`.
    "id_rsa",
    "id_ecdsa",
    "id_ed25519",
    // What was typed in a terminal, tokens included.
    "consolehost_history.txt",
    ".bash_history",
    ".zsh_history",
    "fish_history",
    // Bitcoin Core's wallet, and those of the ones made from it.
    "wallet.dat",
    // Saved logins and their key in any browser made from Chromium or Firefox.
    "login data",
    "login data for account",
    "logins.json",
    "key4.db",
    "cookies.sqlite",
];

/// File extensions of password vaults (KeePass, Enpass, Buttercup, Password Safe, 1Password's
/// export), wallets (Monero's `.keys`), certificate and signing keys, and VPN and cluster logins.
const NEVER_EXTENSIONS: &[&str] = &[
    "kdbx",
    "kdb",
    "enpassdb",
    "bcup",
    "psafe3",
    "1pux",
    "wallet",
    "keys",
    "pem",
    "p12",
    "pfx",
    "jks",
    "keystore",
    "ppk",
    "ovpn",
    "kubeconfig",
];

/// Folder pairs for browser profiles, apps' logins and data (GitHub's CLI, Teams,
/// wallets' keys) and NectarLink's own data (its keys and tokens).
const NEVER_PAIRS: &[(&str, &str)] = &[
    (".config", "gh"),
    // Wallets' keys: Geth's on macOS, Foundry's, and Monero's in Documents or home.
    ("library", "ethereum"),
    ("ethereum", "keystore"),
    (".foundry", "keystores"),
    ("monero", "wallets"),
    // Messages on macOS, and older Teams and Skype.
    ("library", "messages"),
    ("microsoft", "teams"),
    ("microsoft", "microsoft teams"),
    ("microsoft", "skype for desktop"),
    (".mozilla", "firefox"),
    (".config", "opera"),
    (".config", "vivaldi"),
    ("local", "vivaldi"),
    ("application support", "vivaldi"),
    (".config", "gcloud"),
    ("roaming", "gcloud"),
    ("roaming", "github cli"),
    ("mozilla", "firefox"),
    // Windows' own vault, and the keys it's locked with.
    ("microsoft", "vault"),
    ("microsoft", "protect"),
    // Cookies in any browser made from Chromium.
    ("network", "cookies"),
    // Chromium's profile on Linux (Flatpak's config, snap's common), and
    // browsers whose macOS folder is a single name.
    (".config", "chromium"),
    ("config", "chromium"),
    ("common", "chromium"),
    ("application support", "chromium"),
    ("application support", "firefox"),
    ("application support", "microsoft edge"),
    ("thtbee", "nectarlink"),
    ("app.nectarlink", "nectarlink"),
];

/// Makers of browsers, and the first word of their folders: the test channels (`Chrome Beta`,
/// `Chrome SxS`, `Brave-Browser-Nightly`) and editions (`Opera GX Stable`) have one of their own.
const NEVER_BROWSERS: &[(&str, &str)] = &[
    ("google", "chrome"),
    ("microsoft", "edge"),
    ("opera software", "opera"),
    ("bravesoftware", "brave-browser"),
];

/// The path, resolved, if an agent may use it.
pub fn checked(raw: &str) -> Result<PathBuf, ActionError> {
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(ActionError::invalid(format!("{raw:?} isn't an absolute path.")));
    }
    // Windows takes other spellings of the two slashes too, so what it made of
    // them counts: only a path on a drive has a letter in front.
    let elsewhere = matches!(path.components().next(),
        Some(Component::Prefix(prefix)) if !matches!(prefix.kind(), Prefix::Disk(_)));
    if elsewhere || raw.starts_with(r"\\") || raw.starts_with("//") {
        return Err(ActionError::invalid("Network and device paths can't be used."));
    }
    let resolved = path
        .canonicalize()
        .map_err(|_| ActionError::new(crate::error::Code::NotFound, format!("{raw:?} doesn't exist.")))?;
    if is_private(&resolved) {
        return Err(ActionError::new(
            crate::error::Code::Denied,
            "That folder holds keys or logins, so agents can't use it.",
        ));
    }
    Ok(resolved)
}

/// Refuses a send when anything found inside the folders an agent named is
/// private: [`checked`] sees only the folder itself, so a home folder that
/// holds `.ssh` or a browser profile would otherwise go whole.
pub fn check_contents(files: &[nectarlink_core::OutgoingFile]) -> Result<(), ActionError> {
    let private =
        files.iter().any(|f| matches!(&f.source, nectarlink_core::FileSource::Path(p) if is_private(p)));
    if private {
        return Err(ActionError::new(
            crate::error::Code::Denied,
            "Something in that folder holds keys or logins, so agents can't send it.",
        ));
    }
    Ok(())
}

/// Whether what's in `folders` is what apps keep for themselves: `AppData` on Windows
/// (also a Store app's own), `~/.config` and `~/.local/share` on Linux (also in a snap),
/// a Flatpak's `~/.var/app/<id>/config` and `data`, and `Application Support` on macOS.
fn is_app_data(folders: &[String]) -> bool {
    let from_end = |n: usize| folders.iter().rev().nth(n).map_or("", String::as_str);
    match from_end(0) {
        "roaming" | ".config" | "application support" => true,
        "local" | "locallow" => matches!(from_end(1), "appdata" | "localcache"),
        "share" => from_end(1) == ".local",
        "config" | "data" => from_end(2) == "app" && from_end(3) == ".var",
        _ => false,
    }
}

pub(crate) fn is_private(path: &Path) -> bool {
    let names: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    if names.iter().any(|n| NEVER.contains(&n.as_str())) {
        return true;
    }
    if names.iter().enumerate().any(|(i, n)| {
        (NEVER_APPS.contains(&n.as_str()) && is_app_data(&names[..i]))
            || (i > 0 && names[i - 1] == "packages" && NEVER_PACKAGES.iter().any(|p| n.starts_with(p)))
    }) {
        return true;
    }
    if let Some(file) = names.last() {
        // `credentials.toml` (Cargo), `credentials.tfrc.json`, `credentials.json`…
        if NEVER_FILES.contains(&file.as_str())
            || file.starts_with(".env.")
            || file.starts_with("credentials.")
            // An Ethereum key: `UTC--<when>--<address>`.
            || file.starts_with("utc--")
        {
            return true;
        }
        if file
            .rsplit_once('.')
            .is_some_and(|(stem, ext)| !stem.is_empty() && NEVER_EXTENSIONS.contains(&ext))
        {
            return true;
        }
    }
    if names.iter().any(|n| n == "nectarlink" || n == ".nectarlink")
        && names
            .iter()
            .any(|n| matches!(n.as_str(), "appdata" | ".local" | ".config" | "application support"))
    {
        return true;
    }
    names.windows(2).any(|w| {
        NEVER_PAIRS.iter().any(|(a, b)| w[0] == *a && w[1] == *b)
            || NEVER_BROWSERS.iter().any(|(maker, browser)| {
                w[0] == *maker
                    && w[1]
                        .strip_prefix(browser)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '-']))
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_and_login_folders_are_refused() {
        for p in [
            "/home/bee/.ssh/id_ed25519",
            "/home/bee/.config/nectarlink/identity.key",
            "/home/bee/.mozilla/firefox/abc.default/logins.json",
            "/home/bee/.git-credentials",
            "/home/bee/.netrc",
            "/home/bee/.npmrc",
            "/home/bee/.pypirc",
            "/home/bee/project/.env",
            "/home/bee/project/.env.local",
            "/home/bee/project/.env.production",
            "/home/bee/project/.ENV",
            "/home/bee/.config/gh/hosts.yml",
            "/home/bee/.claude/.credentials.json",
            "/home/bee/.codex/auth.json",
            "/home/bee/Documents/Passwords.kdbx",
            "/home/bee/.config/Signal/config.json",
            "/home/bee/.thunderbird/abc.default/logins.json",
            "/home/bee/certs/server.pem",
            "/home/bee/.config/Thunderbird/../../.thunderbird/x/key4.db",
            "/home/bee/.config/google-chrome/Default/Login Data",
            "/home/bee/.config/chromium/Default/Cookies",
            "/home/bee/.config/microsoft-edge/Default/Login Data",
            "/home/bee/snap/chromium/common/chromium/Default/Cookies",
            "/home/bee/.var/app/com.google.Chrome/config/google-chrome/Default/Cookies",
            "/home/bee/.var/app/org.chromium.Chromium/config/chromium/Default/Cookies",
            "/Users/bee/Library/Application Support/Firefox/Profiles/x.default/logins.json",
            "/Users/bee/Library/Application Support/Microsoft Edge/Default/Login Data",
            "/Users/bee/Library/Application Support/Chromium/Default/Cookies",
            "/home/bee/.local/share/keyrings/login.keyring",
            "/home/bee/.cargo/credentials.toml",
            "/home/bee/.terraform.d/credentials.tfrc.json",
            "/home/bee/.config/gcloud/application_default_credentials.json",
            "/home/bee/.config/vivaldi/Default/Login Data",
            "/home/bee/.config/opera/Login Data",
            "/Users/bee/Library/Application Support/com.operasoftware.Opera/Login Data",
            "/home/bee/.local/share/kwalletd/kdewallet.kwl",
            "/Users/bee/Library/Application Support/Google/Chrome Beta/Default/History",
            "/Users/bee/Library/Application Support/BraveSoftware/Brave-Browser-Nightly/Default/History",
            // A browser nobody thought of.
            "/home/bee/.config/some-browser/Default/Login Data",
            "/home/bee/.config/some-browser/Default/Network/Cookies",
            "/home/bee/.some-browser/abc.default/key4.db",
            "/home/bee/.pgpass",
            "/home/bee/keys/upload.jks",
            "/home/bee/keys/release.keystore",
            "/home/bee/putty/server.ppk",
            "/home/bee/vpn/work.ovpn",
            "/home/bee/.config/Code/User/globalStorage/state.vscdb",
            "/Users/bee/Library/Application Support/Cursor/User/globalStorage/storage.json",
            "/home/bee/Documents/kubeconfig",
            "/home/bee/Documents/work.kubeconfig",
            "/home/bee/backup/application_default_credentials.json",
            "/home/bee/.config/rclone/rclone.conf",
            "/home/bee/backup/id_ed25519",
            "/home/bee/.bash_history",
            "/home/bee/.local/share/fish/fish_history",
        ] {
            assert!(is_private(Path::new(p)), "{p}");
        }
        for p in [
            "/home/bee/Documents/report.pdf",
            "/home/bee/Pictures/keys.jpg",
            "/home/bee/Documents/Slides.key",
            "/home/bee/Documents/signal/processing.py",
            "/home/bee/Documents/auth.json",
            "/home/bee/src/chromium/README.md",
            "/home/bee/Documents/firefox/notes.txt",
            "/home/bee/Music/Vivaldi/Spring.flac",
            "/home/bee/project/env.txt",
            "/home/bee/project/environment.json",
            "/home/bee/Documents/history.txt",
            "/home/bee/.config/Code/User/settings.json",
            "/home/bee/Documents/Microsoft/report.docx",
            "/home/bee/src/google/chromedriver/README.md",
            "/home/bee/Documents/Recipes/Cookies",
            "/home/bee/Documents/login data.txt",
        ] {
            assert!(!is_private(Path::new(p)), "{p}");
        }
        // Backslashes only separate folders on Windows.
        #[cfg(windows)]
        for p in [
            r"C:\Users\bee\AppData\Roaming\Nectarlink\api-token.json",
            r"C:\Users\bee\AppData\Local\Google\Chrome\User Data\Default\Login Data",
            r"C:\Users\bee\AppData\Roaming\GitHub CLI\hosts.yml",
            r"C:\Users\bee\AppData\Roaming\Opera Software\Opera Stable\Default\Login Data",
            r"C:\Users\bee\AppData\Roaming\Opera Software\Opera GX Stable\History",
            r"C:\Users\bee\AppData\Local\Google\Chrome Beta\User Data\Default\History",
            r"C:\Users\bee\AppData\Local\Google\Chrome SxS\User Data\Default\History",
            r"C:\Users\bee\AppData\Local\Microsoft\Edge Beta\User Data\Default\History",
            r"C:\Users\bee\AppData\Local\BraveSoftware\Brave-Browser-Beta\User Data\Default\History",
            r"C:\Users\bee\AppData\Roaming\gcloud\credentials.db",
            r"C:\Users\bee\AppData\Roaming\Code\User\globalStorage\storage.json",
            r"C:\Users\bee\AppData\Local\Microsoft\Vault\4BF4C442\Policy.vpol",
            r"C:\Users\bee\AppData\Roaming\Microsoft\Protect\S-1-5-21\key",
            r"C:\Users\bee\AppData\Roaming\Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt",
        ] {
            assert!(is_private(Path::new(p)), "{p}");
        }
        for p in [
            "/home/bee/Documents/report.pdf",
            r"C:\Users\bee\Pictures\cat.png",
            "/home/bee/nectarlink-src/README.md",
        ] {
            assert!(!is_private(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn wallets_messengers_and_password_managers_are_refused() {
        for p in [
            // Linux, plain, as a Flatpak and as a snap.
            "/home/bee/.electrum/wallets/default_wallet",
            "/home/bee/.bitcoin/wallets/main/wallet.dat",
            "/home/bee/.ethereum/keystore/UTC--2024-01-01T00-00-00.0Z--ab12",
            "/home/bee/.foundry/keystores/dev",
            "/home/bee/.config/solana/id.json",
            "/home/bee/.config/Exodus/exodus.wallet/seed.seco",
            "/home/bee/.config/@trezor/suite-desktop/config.json",
            "/home/bee/.local/share/TelegramDesktop/tdata/key_datas",
            "/home/bee/.var/app/org.telegram.desktop/data/TelegramDesktop/tdata/key_datas",
            "/home/bee/.var/app/org.electrum.electrum/.electrum/wallets/default_wallet",
            "/home/bee/.config/discord/Local Storage/leveldb/000003.log",
            "/home/bee/.var/app/com.discordapp.Discord/config/discord/Cookies",
            "/home/bee/snap/discord/current/.config/discord/Cookies",
            "/home/bee/snap/slack/current/.config/Slack/Cookies",
            "/home/bee/.var/app/org.signal.Signal/config/Signal/config.json",
            "/home/bee/.config/Element/IndexedDB/x",
            "/home/bee/.purple/accounts.xml",
            "/home/bee/.config/Bitwarden/data.json",
            "/home/bee/.var/app/com.bitwarden.desktop/config/Bitwarden/data.json",
            "/home/bee/snap/bitwarden/current/.config/Bitwarden/data.json",
            "/home/bee/.config/1Password/1password.sqlite",
            "/home/bee/.config/op/config",
            "/home/bee/.local/share/Enpass/x",
            // macOS.
            "/Users/bee/Library/Application Support/Bitcoin/wallets/x",
            "/Users/bee/Library/Application Support/Exodus/exodus.wallet/seed.seco",
            "/Users/bee/Library/Application Support/Ledger Live/app.json",
            "/Users/bee/Library/Ethereum/keystore/x",
            "/Users/bee/Library/Application Support/Telegram Desktop/tdata/key_datas",
            "/Users/bee/Library/Group Containers/6N38VWS5BX.ru.keepcoder.Telegram/x",
            "/Users/bee/Library/Group Containers/group.net.whatsapp.WhatsApp.shared/ChatStorage.sqlite",
            "/Users/bee/Library/Group Containers/2BUA8C4S2C.com.1password/x",
            "/Users/bee/Library/Containers/com.tinyspeck.slackmacgap/Data/Library/Application Support/Slack/Cookies",
            "/Users/bee/Library/Messages/chat.db",
            // Windows, written with slashes so it's checked everywhere.
            "/Users/bee/AppData/Roaming/Electrum/wallets/default_wallet",
            "/Users/bee/AppData/Local/Bitcoin/wallets/x",
            "/Users/bee/AppData/Roaming/atomic/Local Storage/leveldb/000003.log",
            "/Users/bee/AppData/Local/Coinomi/Coinomi/wallets/x",
            "/Users/bee/AppData/Roaming/Telegram Desktop/tdata/key_datas",
            "/Users/bee/AppData/Roaming/discord/Local Storage/leveldb/000003.log",
            "/Users/bee/AppData/Roaming/Slack/Local Storage/leveldb/000003.log",
            "/Users/bee/AppData/Local/Packages/5319275A.WhatsAppDesktop_cv1g1gvanyjgm/LocalState/x",
            "/Users/bee/AppData/Local/Packages/MSTeams_8wekyb3d8bbwe/LocalCache/x",
            "/Users/bee/AppData/Local/Packages/91750D7E.Slack_8she8kybcnzg4/LocalCache/Roaming/Slack/Cookies",
            "/Users/bee/AppData/Roaming/Bitwarden/data.json",
            "/Users/bee/AppData/Local/1Password/data/1password.sqlite",
            "/Users/bee/AppData/LocalLow/LastPass/x",
            // Kept somewhere else.
            "/mnt/backup/wallet.dat",
            "/home/bee/Documents/Monero/wallets/mine/mine",
            "/home/bee/Documents/mine.keys",
            "/home/bee/Documents/Vault.enpassdb",
            "/home/bee/Documents/export.1pux",
        ] {
            assert!(is_private(Path::new(p)), "{p}");
        }
        // The user's own files about them, and what those apps saved for the user.
        for p in [
            "/home/bee/Documents/Bitcoin/whitepaper.pdf",
            "/home/bee/work/data/bitcoin/prices.csv",
            "/home/bee/work/config/slack/channels.md",
            "/home/bee/work/share/element/logo.svg",
            "/home/bee/Pictures/discord/meme.png",
            "/home/bee/Downloads/Telegram Desktop/photo.jpg",
            "/Users/bee/Downloads/MSTeams_x64.msix",
            "/home/bee/src/keystore/mod.rs",
            "/home/bee/Music/Exodus/Track 1.flac",
            "/usr/local/bitcoin/readme.txt",
            "/Users/bee/AppData/Local/Temp/report.pdf",
        ] {
            assert!(!is_private(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn a_folder_with_keys_inside_is_refused() {
        let home = tempfile::tempdir().unwrap();
        let docs = home.path().join("Documents");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("report.txt"), "x").unwrap();
        let send = |p: &Path| {
            let root = checked(&p.to_string_lossy())?;
            check_contents(&nectarlink_core::outgoing_paths(&[root]).unwrap())
        };
        assert!(send(home.path()).is_ok());
        std::fs::create_dir_all(home.path().join(".ssh")).unwrap();
        std::fs::write(home.path().join(".ssh").join("id_ed25519"), "key").unwrap();
        assert_eq!(send(home.path()).unwrap_err().code, crate::error::Code::Denied, "the folder above .ssh");
        assert!(send(&docs).is_ok(), "a folder beside it");
        std::fs::write(docs.join("vault.kdbx"), "x").unwrap();
        assert!(send(&docs).is_err(), "a vault file inside");
    }

    #[test]
    fn relative_network_and_missing_paths_are_refused() {
        assert!(checked("relative/file.txt").is_err());
        let mut network = vec![r"\\server\share\x", "//server/share/x", r"\\?\C:\x", r"\\.\C:\x"];
        if cfg!(windows) {
            // The same share, to Windows; elsewhere a plain path that isn't there.
            network.push(r"/\server\share\x");
        }
        for path in network {
            assert_eq!(checked(path).unwrap_err().code, crate::error::Code::InvalidArguments, "{path}");
        }
        let missing = std::env::temp_dir().join("nectarlink-no-such-file-7f3a");
        assert!(checked(&missing.to_string_lossy()).is_err());
        let real = std::env::temp_dir();
        assert!(checked(&real.to_string_lossy()).is_ok());
    }
}
