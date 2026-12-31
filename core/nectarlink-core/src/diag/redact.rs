// SPDX-License-Identifier: MPL-2.0
//! Keeping this device's details out of log text.
//!
//! Every piece of text the log writes goes through [`text`]: the folders that
//! name the person using the device (their home folder, which has their user
//! name in it, and the app's own folders) become `<home>`, `<data>` and so
//! on, and network addresses become what kind of address they are
//! (`lan-v4:53319`, `public-v4`) rather than the address. Email addresses,
//! network and Bluetooth hardware addresses and machine names
//! (`Bees-MacBook.local`, `DESKTOP-7QK2L1M`) become `<email>`, `<mac>`,
//! `<host>.local` and `<host>`. The helpers
//! [`peer`], [`path`] and [`addr`] give the same forms for values logged on
//! purpose.

use std::{
    net::{IpAddr, SocketAddr},
    path::Path,
    sync::OnceLock,
};

use nectarlink_protocol::DeviceId;

/// Folders to name rather than spell out, longest first.
struct Roots(Vec<(String, &'static str)>);

static ROOTS: OnceLock<Roots> = OnceLock::new();

/// Tells the log which folders are this device's: `data` is the app's data
/// folder. The home folder, the temporary folder and the app's own folder are
/// found here. Only the first call counts.
pub fn init_roots(data: &Path) {
    let mut roots = Vec::new();
    let install = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_owned));
    for (dir, name) in [
        (Some(data.to_owned()), "<data>"),
        (install, "<install>"),
        (Some(std::env::temp_dir()), "<temp>"),
        (home(), "<home>"),
    ] {
        let Some(dir) = dir else { continue };
        let dir = dir.to_string_lossy().trim_end_matches(['/', '\\']).to_owned();
        // A root like `/` or `C:` would turn every path into nonsense.
        if dir.len() >= 4 {
            roots.push((dir, name));
        }
    }
    let _ = ROOTS.set(Roots::new(roots));
}

fn home() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into)
}

impl Roots {
    fn new(mut roots: Vec<(String, &'static str)>) -> Roots {
        // Both slash styles: Qt and some tools write C:/Users/... on Windows.
        let mut both = Vec::new();
        for (dir, name) in roots.drain(..) {
            let other = if dir.contains('\\') { dir.replace('\\', "/") } else { dir.replace('/', "\\") };
            if other != dir {
                both.push((other, name));
            }
            both.push((dir, name));
        }
        both.sort_by_key(|(dir, _)| std::cmp::Reverse(dir.len()));
        Roots(both)
    }

    fn replace(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for (dir, name) in &self.0 {
            out = replace_ignoring_case(&out, dir, name);
        }
        out
    }
}

/// `text` with every `needle` replaced, ignoring ASCII case on Windows
/// (`C:\users\Bee` is the same folder there).
fn replace_ignoring_case(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_owned();
    }
    let matches = |hay: &str| if cfg!(windows) { hay.eq_ignore_ascii_case(needle) } else { hay == needle };
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let end = i + needle.len();
        if end <= text.len() && text.is_char_boundary(end) && matches(&text[i..end]) {
            out.push_str(with);
            i = end;
        } else {
            let c = text[i..].chars().next().unwrap_or_default();
            out.push(c);
            i += c.len_utf8().max(1);
        }
    }
    out
}

/// `text` as the log may write it: this device's folders named, the user's
/// own files and folders cut down to what kind of file they are, network
/// addresses replaced by their kind, and control characters (which could
/// fake extra log lines) shown as spaces.
pub fn text(text: &str) -> String {
    let named = match ROOTS.get() {
        Some(roots) => roots.replace(text),
        None => text.to_owned(),
    };
    let masked = mask_addresses(&collapse_paths(&named));
    masked.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

#[derive(Clone, Copy)]
enum PathPrefix {
    /// `<home>`
    Home,
    /// `<data>/incoming`, `<data>/queue_staging` or `<data>/texts-backup` (either separator).
    DataSubdir(&'static str),
    /// Any other absolute user path.
    Other,
}

/// If `text` starts with `<data>/incoming`, `<data>/queue_staging` or
/// `<data>/texts-backup` (with either `/` or `\`, ending there or followed by a
/// separator), returns that subfolder name. Backup databases are named after
/// the phone.
fn data_user_subdir(text: &str) -> Option<&'static str> {
    let after_data = text.strip_prefix("<data>")?;
    let after_sep = after_data.strip_prefix(['\\', '/'])?;
    for subdir in ["incoming", "queue_staging", "texts-backup"] {
        if let Some(rest) = strip_prefix_dir(after_sep, subdir)
            && (rest.is_empty() || rest.starts_with(['\\', '/']))
        {
            return Some(subdir);
        }
    }
    None
}

fn strip_prefix_dir<'a>(text: &'a str, dir: &str) -> Option<&'a str> {
    let head = text.get(..dir.len())?;
    let matches = if cfg!(windows) { head.eq_ignore_ascii_case(dir) } else { head == dir };
    matches.then(|| &text[dir.len()..])
}

fn format_data_subdir_path(path: &str, subdir: &str) -> String {
    let sep = if path.contains('\\') { '\\' } else { '/' };
    let prefix_len = "<data>".len() + 1 + subdir.len();
    let mut out = String::with_capacity(prefix_len + 16);
    out.push_str("<data>");
    out.push(sep);
    out.push_str(subdir);
    // The staging folder itself names nothing more.
    if path.trim_start_matches('/').len() > prefix_len + 1 {
        out.push(sep);
        out.push('…');
        out.push(sep);
        out.push_str(&file_kind(path));
    }
    out
}

/// Cuts every user-named path in `text` down to its kind: `<home>\…\<file>.jpg`
/// under the home folder, `<data>\incoming\…\<file>.jpg` and
/// `<data>\queue_staging\…\<file>.jpg` under transfer staging folders, and
/// `<file>.jpg` anywhere else outside the app's own folders. A path is taken
/// to run to the next quote, line break, `: `, `, `, `; ` or ` -> `, or to the
/// end, since paths may have spaces in them ([`path_len`]); when that swallows
/// words after a path, those go too, which errs on the side of writing less.
fn collapse_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let at_boundary = i == 0
            || text[..i]
                .ends_with(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '=' | '(' | '[' | '`'));
        let in_file_url = text.get(i.saturating_sub(7)..i).is_some_and(|s| s.eq_ignore_ascii_case("file://"));
        let start = if in_file_url {
            file_url_path_start(rest)
        } else if at_boundary {
            path_start(rest)
        } else {
            None
        };
        if let Some(kind) = start {
            let len = path_len(rest, text[..i].chars().next_back());
            let path = &rest[..len];
            if is_build_path(path) {
                out.push_str(path);
            } else {
                match kind {
                    PathPrefix::Home => {
                        let sep = if path.contains('\\') { '\\' } else { '/' };
                        out.push_str("<home>");
                        // The home folder itself names nothing more.
                        if path.trim_start_matches('/').len() > "<home>".len() + 1 {
                            out.push(sep);
                            out.push('…');
                            out.push(sep);
                            out.push_str(&file_kind(path));
                        }
                    }
                    PathPrefix::DataSubdir(subdir) => {
                        out.push_str(&format_data_subdir_path(path, subdir));
                    }
                    PathPrefix::Other => out.push_str(&file_kind(path)),
                }
            }
            i += len;
            continue;
        }
        let c = rest.chars().next().unwrap_or_default();
        out.push(c);
        i += c.len_utf8().max(1);
    }
    out
}

/// Whether a user-named path starts `text`: `Home` for one under `<home>`,
/// `DataSubdir` for one under `<data>/incoming` or `<data>/queue_staging`,
/// and `Other` for any other absolute path outside the app's own folders.
fn path_start(text: &str) -> Option<PathPrefix> {
    let b = text.as_bytes();
    if let Some(after) = text.strip_prefix("<home>") {
        return (after.is_empty() || after.starts_with(['\\', '/'])).then_some(PathPrefix::Home);
    }
    if let Some(subdir) = data_user_subdir(text) {
        return Some(PathPrefix::DataSubdir(subdir));
    }
    // Android's names for a file: `content://...`, `primary:Documents/a.pdf`, and those a
    // save leaves beside it, which have its name at their end.
    if ["content://", ".nectarlink-old-", ".nectarlink-part-"].iter().any(|start| text.starts_with(start))
        || document_id(text)
    {
        return Some(PathPrefix::Other);
    }
    // C:\ or C:/
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        return Some(PathPrefix::Other);
    }
    // \\server\share
    if text.starts_with(r"\\") && b.get(2).is_some_and(u8::is_ascii_alphanumeric) {
        return Some(PathPrefix::Other);
    }
    // /home/..., /media/... : two parts at least, so `/os2` or `1/2` aren't paths.
    if b.first() == Some(&b'/') && b.get(1).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'.') {
        let first_part = text[1..].split(['/', ' ', ':', ',', '"', '\'']).next().unwrap_or("");
        if text[1 + first_part.len()..].starts_with('/') {
            return Some(PathPrefix::Other);
        }
    }
    None
}

/// Whether `text` starts with a document's ID as Android's own storage writes it: `primary:`,
/// or an SD card's `1A2B-3C4D:`, and right after it the path.
fn document_id(text: &str) -> bool {
    let Some((volume, path)) = text.split_once(':') else { return false };
    let card = || {
        volume.len() == 9
            && volume
                .bytes()
                .enumerate()
                .all(|(at, b)| if at == 4 { b == b'-' } else { b.is_ascii_hexdigit() })
    };
    (volume == "primary" || card()) && path.starts_with(|c: char| !c.is_whitespace())
}

/// [`path_start`] for what follows `file://`: `/home/...`, `/C:/...` (or
/// `/<home>/...` once named) for a local file, `server/share/...` for a
/// network one.
fn file_url_path_start(text: &str) -> Option<PathPrefix> {
    let local = text.strip_prefix('/').filter(|p| p.starts_with('<') || p.as_bytes().get(1) == Some(&b':'));
    match local {
        Some(path) => path_start(path),
        None if text.starts_with(|c: char| c.is_ascii_alphanumeric()) => Some(PathPrefix::Other),
        None => path_start(text),
    }
}

/// Whether `path` is where the app was built rather than anything on this
/// device: a panic's location in a library (`…/.cargo/registry/src/…`), in
/// Rust itself (`/rustc/<hash>/…`) or in our own code (`/nectarlink-src/…`, which
/// scripts/build-paths.py puts there).
fn is_build_path(path: &str) -> bool {
    path.starts_with("/rustc/")
        || path.starts_with("/nectarlink-src/")
        || path.replace('\\', "/").contains("/.cargo/registry/")
}

/// How far the path at the start of `text` runs, which comes after `before`: a path in
/// quotes ends at the same quote. A comma, a semicolon or a quote can also be in a name
/// (`Invoice, Dr Smith.pdf`): the path goes on when more of one follows it.
fn path_len(text: &str, before: Option<char>) -> usize {
    let mut from = 0;
    while let Some(end) = next_end(&text[from..], before) {
        let at = from + end.at;
        if !end.maybe || !path_goes_on(&text[at + end.len..], before) {
            return at;
        }
        from = at + end.len;
    }
    text.len()
}

/// Where a path may end.
struct End {
    at: usize,
    len: usize,
    /// It can be in a name as well.
    maybe: bool,
}

/// The first place in `text` where a path that comes after `before` may end.
fn next_end(text: &str, before: Option<char>) -> Option<End> {
    let find = |end: &str, maybe| text.find(end).map(|at| End { at, len: end.len(), maybe });
    // One between two letters is in a name (`Mum's results.pdf`), not the end of a quote.
    let ends_quote = |at: usize| {
        let before = text[..at].chars().next_back();
        let after = text[at + 1..].chars().next();
        !(before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphanumeric))
    };
    let quote = || {
        let at = text.match_indices('\'').map(|(at, _)| at).find(|at| ends_quote(*at))?;
        Some(End { at, len: 1, maybe: true })
    };
    [
        find("\n", false),
        find(": ", false),
        find(" -> ", false),
        find(", ", true),
        find("; ", true),
        find("\"", before != Some('"')),
        if before == Some('\'') { quote() } else { None },
    ]
    .into_iter()
    .flatten()
    .min_by_key(|end| end.at)
}

/// Whether `rest`, up to where the path has to end, has more of it: another folder, or a
/// file's name. Not when another path starts there, which is one of its own.
fn path_goes_on(mut rest: &str, before: Option<char>) -> bool {
    loop {
        let end = next_end(rest, before);
        let piece = &rest[..end.as_ref().map_or(rest.len(), |end| end.at)];
        if path_start(piece.trim_start()).is_some() {
            return false;
        }
        if piece.contains(['\\', '/']) || piece.split_whitespace().any(is_file_name) {
            return true;
        }
        match end {
            Some(end) if end.maybe => rest = &rest[end.at + end.len..],
            _ => return false,
        }
    }
}

/// Whether `word` ends as a file's name does: `Smith.pdf`, but not `0.1.9`.
fn is_file_name(word: &str) -> bool {
    let word = word.trim_end_matches(|c: char| !c.is_alphanumeric());
    word.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && (1..=8).contains(&ext.len())
            && ext.bytes().all(|b| b.is_ascii_alphanumeric())
            && ext.bytes().any(|b| b.is_ascii_alphabetic())
    })
}

/// `<file>.ext` for a path whose last part has a short plain extension,
/// else `<file>`.
fn file_kind(path: &str) -> String {
    let last = path.rsplit(['\\', '/']).next().unwrap_or("");
    match last.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && (1..=8).contains(&ext.len())
                && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            format!("<file>.{}", ext.to_ascii_lowercase())
        }
        _ => "<file>".to_owned(),
    }
}

/// Replaces each word of `text` that is an IP address, with or without a
/// port, by its kind, and each email address, hardware address or machine
/// name by what it is ([`word_kind`]). Words end at spaces and at
/// `,;()"'<>={}`, and brackets around one don't count as part of it.
fn mask_addresses(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            out.push_str(&mask_word(word));
            word.clear();
        }
    };
    for c in text.chars() {
        if c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '"' | '\'' | '<' | '>' | '=' | '{' | '}')
        {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn mask_word(word: &str) -> String {
    // Trailing punctuation from a sentence ("at 10.0.0.2.") isn't part of it.
    let trimmed = word.trim_end_matches(['.', ':', '!', '?']);
    let tail = &word[trimmed.len()..];
    if let Some(kind) = word_kind(trimmed) {
        return format!("{kind}{tail}");
    }
    // A list's brackets around an address: `[10.0.0.2:1`.
    let inner = trimmed.trim_start_matches('[').trim_end_matches(']');
    if inner.len() < trimmed.len()
        && let Some(kind) = word_kind(inner)
    {
        let start = trimmed.len() - trimmed.trim_start_matches('[').len();
        let end = trimmed.len() - trimmed.trim_end_matches(']').len();
        return format!("{}{kind}{}{tail}", &trimmed[..start], &trimmed[trimmed.len() - end..]);
    }
    // Inside a longer word: `http://10.0.0.2:1/x`, `10.0.0.0/24`, `fe80::1%wlan0`.
    let mut out = String::with_capacity(word.len());
    let mut from = 0;
    for (at, sep) in word.match_indices(['/', '%']).chain([(word.len(), "")]) {
        let part = &word[from..at];
        out.push_str(&address_kind(part.trim_end_matches(['.', ':'])).unwrap_or_else(|| part.to_owned()));
        out.push_str(sep);
        from = at + sep.len();
    }
    out
}

/// What `word` is written as, when it's something that identifies a person
/// or a machine: an IP address's kind, `<email>`, `<mac>` for a network or
/// Bluetooth hardware address, `<host>.local` for a machine's name on the
/// local network and `<host>` for a name Windows made up (`DESKTOP-7QK2L1M`).
fn word_kind(word: &str) -> Option<String> {
    if let Some(kind) = address_kind(word) {
        return Some(kind);
    }
    if is_email(word) {
        return Some("<email>".to_owned());
    }
    if is_hardware_address(word) {
        return Some("<mac>".to_owned());
    }
    machine_name(word)
}

/// `name@domain.tld`, also after a scheme (`mailto:`).
fn is_email(word: &str) -> bool {
    let Some((local, domain)) = word.rsplit_once('@') else { return false };
    let local = local.rsplit(':').next().unwrap_or(local);
    let Some((_, tld)) = domain.rsplit_once('.') else { return false };
    !local.is_empty()
        && local.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-'))
        && domain
            .split('.')
            .all(|label| !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-'))
        && tld.chars().count() >= 2
        && tld.chars().all(char::is_alphabetic)
}

/// Six two-digit hex groups split by `:` or `-`: `AA:BB:CC:DD:EE:FF`.
fn is_hardware_address(word: &str) -> bool {
    let sep = if word.contains(':') { ':' } else { '-' };
    let mut groups = 0;
    for group in word.split(sep) {
        if group.len() != 2 || !group.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        groups += 1;
    }
    groups == 6
}

/// A machine's name, with its port kept if it has one: `<host>.local` for
/// `Bees-MacBook.local`, `<host>` for Windows' made-up names
/// (`DESKTOP-`/`LAPTOP-` and seven letters or digits, `WIN-` and eleven).
fn machine_name(word: &str) -> Option<String> {
    let (host, port) = match word.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            (host, Some(port))
        }
        _ => (word, None),
    };
    let masked = if is_local_name(host) {
        "<host>.local"
    } else if is_windows_name(host) {
        "<host>"
    } else {
        return None;
    };
    Some(match port {
        Some(port) => format!("{masked}:{port}"),
        None => masked.to_owned(),
    })
}

/// `name.local`, mDNS's names for machines on the local network.
fn is_local_name(host: &str) -> bool {
    const SUFFIX: &str = ".local";
    let Some(cut) = host.len().checked_sub(SUFFIX.len()) else { return false };
    if !host.is_char_boundary(cut) || !host[cut..].eq_ignore_ascii_case(SUFFIX) {
        return false;
    }
    let name = &host[..cut];
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// A name Windows gives a PC when it's set up: `DESKTOP-7QK2L1M`.
fn is_windows_name(host: &str) -> bool {
    let Some((prefix, rest)) = host.split_once('-') else { return false };
    let len = match prefix {
        "DESKTOP" | "LAPTOP" => 7,
        "WIN" => 11,
        _ => return false,
    };
    rest.len() == len && rest.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// What kind of address `word` is, when it's one: `ip`, `ip:port`,
/// `[v6]` or `[v6]:port`.
fn address_kind(word: &str) -> Option<String> {
    if let Ok(sa) = word.parse::<SocketAddr>() {
        return Some(addr(sa));
    }
    if let Ok(ip) = word.parse::<IpAddr>() {
        return Some(ip_kind(ip).to_owned());
    }
    let v6 = word.strip_prefix('[')?.strip_suffix(']')?;
    v6.parse::<IpAddr>().ok().map(|ip| ip_kind(ip).to_owned())
}

/// A paired device as the log writes it: the short form of its ID.
pub fn peer(id: &DeviceId) -> String {
    id.short()
}

/// A file or folder as the log writes it: inside one of this device's
/// folders, that folder's name and the rest (`<data>\cache\x.bin`), except
/// transfer staging folders (`<data>\incoming\…\<file>.jpg`,
/// `<data>\queue_staging\…\<file>.jpg`); anywhere else, only what kind of file
/// it is (`<file>.jpg`), since its name and folders are the user's.
pub fn path(path: &Path) -> String {
    redact_path_with(path, ROOTS.get())
}

fn redact_path_with(path: &Path, roots: Option<&Roots>) -> String {
    let full = path.to_string_lossy();
    if let Some(roots) = roots {
        let named = roots.replace(&full);
        if let Some(subdir) = data_user_subdir(&named) {
            return format_data_subdir_path(&named, subdir);
        }
        // Only a path that starts inside a known app folder keeps its
        // name; under <home> the rest is the user's own folders and files.
        let app_owned = ["<data>", "<install>", "<temp>"].iter().any(|r| named.starts_with(r));
        if app_owned {
            return text(&named);
        }
    }
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric()) => {
            format!("<file>.{}", ext.to_ascii_lowercase())
        }
        _ => "<file>".to_owned(),
    }
}

/// A network address as the log writes it: its kind and port.
pub fn addr(addr: SocketAddr) -> String {
    format!("{}:{}", ip_kind(addr.ip()), addr.port())
}

/// What kind of address `ip` is, without the address.
pub fn ip_kind(ip: IpAddr) -> &'static str {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            if v4.is_loopback() {
                "loopback"
            } else if v4.is_unspecified() {
                "any-v4"
            } else if v4.is_private() {
                "lan-v4"
            } else if v4.is_link_local() {
                "link-local-v4"
            } else if a == 100 && (64..128).contains(&b) {
                // Carrier-grade NAT, and Tailscale.
                "cgnat"
            } else if v4.is_multicast() || v4.is_broadcast() {
                "multicast-v4"
            } else {
                "public-v4"
            }
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            if let Some(v4) = v6.to_ipv4_mapped() {
                ip_kind(IpAddr::V4(v4))
            } else if v6.is_loopback() {
                "loopback"
            } else if v6.is_unspecified() {
                "any-v6"
            } else if first & 0xfe00 == 0xfc00 {
                "lan-v6"
            } else if first & 0xffc0 == 0xfe80 {
                "link-local-v6"
            } else if v6.is_multicast() {
                "multicast-v6"
            } else {
                "public-v6"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Roots {
        let home = if cfg!(windows) { r"C:\Users\Alice" } else { "/home/alice" };
        let data = if cfg!(windows) {
            r"C:\Users\Alice\AppData\Local\Nectarlink"
        } else {
            "/home/alice/.local/share/nectarlink"
        };
        Roots::new(vec![(home.into(), "<home>"), (data.into(), "<data>")])
    }

    #[test]
    fn the_users_folders_are_named_not_spelled_out() {
        let r = roots();
        if cfg!(windows) {
            assert_eq!(
                r.replace(r"adb=C:\Users\Alice\AppData\Local\Android\Sdk\platform-tools\adb.exe"),
                r"adb=<home>\AppData\Local\Android\Sdk\platform-tools\adb.exe"
            );
            assert_eq!(r.replace(r"c:\users\alice\AppData\Local\Nectarlink\logs"), r"<data>\logs");
            assert_eq!(r.replace("C:/Users/Alice/Pictures"), "<home>/Pictures");
        } else {
            assert_eq!(r.replace("/home/alice/.local/share/nectarlink/logs"), "<data>/logs");
            assert_eq!(r.replace("open /home/alice/Pictures failed"), "open <home>/Pictures failed");
        }
    }

    #[test]
    fn addresses_become_their_kind() {
        assert_eq!(mask_addresses("dialing 192.168.1.20:53319 now"), "dialing lan-v4:53319 now");
        assert_eq!(mask_addresses("relay at 203.0.113.9."), "relay at public-v4.");
        assert_eq!(mask_addresses("tailscale 100.101.5.6"), "tailscale cgnat");
        assert_eq!(mask_addresses("v6 [2001:db8::1]:443, done"), "v6 public-v6:443, done");
        assert_eq!(mask_addresses("ula fd12:3456::1"), "ula lan-v6");
        assert_eq!(mask_addresses("addrs=[10.0.0.2:1, 10.0.0.3:2]"), "addrs=[lan-v4:1, lan-v4:2]");
        assert_eq!(mask_addresses("get http://192.168.1.5:53317/x"), "get http://lan-v4:53317/x");
        assert_eq!(mask_addresses("route 192.168.1.0/24 via /192.168.1.5"), "route lan-v4/24 via /lan-v4");
        assert_eq!(mask_addresses("scope fe80::1%wlan0"), "scope link-local-v6%wlan0");
        assert_eq!(mask_addresses("see https://x.com/a/b 1/2"), "see https://x.com/a/b 1/2");
        // Versions and times aren't addresses.
        assert_eq!(mask_addresses("version 0.1.6 at 12:30:01"), "version 0.1.6 at 12:30:01");
    }

    #[test]
    fn the_users_files_become_their_kind() {
        let home = if cfg!(windows) { r"C:\Users\Alice" } else { "/home/alice" };
        let roots = Roots::new(vec![(home.into(), "<home>")]);
        let named = |t: &str| collapse_paths(&roots.replace(t));
        if cfg!(windows) {
            assert_eq!(
                named(r"create C:\Users\Alice\My Videos\clip one.MP4: Access is denied. (os error 5)"),
                r"create <home>\…\<file>.mp4: Access is denied. (os error 5)"
            );
            assert_eq!(named(r"adb=C:\Users\Alice"), "adb=<home>");
        } else {
            assert_eq!(
                named("create /home/alice/My Videos/clip one.MP4: denied"),
                "create <home>/…/<file>.mp4: denied"
            );
        }
        assert_eq!(named(r"open D:\Photos\Trip\IMG_1.jpg: not found"), "open <file>.jpg: not found");
        assert_eq!(named(r#"can't read "/media/usb/Notes/diary.txt""#), r#"can't read "<file>.txt""#);
        assert_eq!(named("missing /mnt/backup/Plans for Q3"), "missing <file>");
        assert_eq!(named("open /mnt/usb/Mum's results.pdf"), "open <file>.pdf");
        assert_eq!(named("can't read '/mnt/usb/a.pdf' now"), "can't read '<file>.pdf' now");
        assert_eq!(named(r"\\nas\share\cv.pdf, retrying"), "<file>.pdf, retrying");
        // Codes, URLs and source locations aren't the user's paths.
        assert_eq!(named("io:NotFound/os2"), "io:NotFound/os2");
        assert_eq!(named("see https://x.com/a/b"), "see https://x.com/a/b");
        assert_eq!(named("at core/src/node.rs:12:5"), "at core/src/node.rs:12:5");
        let registry = r"at C:\Users\runner\.cargo\registry\src\index\iroh-1.0\src\lib.rs:9:1";
        assert_eq!(named(registry), registry);
        for built in [
            "at /.cargo/registry/src/index/iroh-1.0/src/lib.rs:9:1",
            r"at /.cargo\registry\src\index\iroh-1.0\src\lib.rs:9:1",
            "at /nectarlink-src/core/nectarlink-core/src/node/mod.rs:9:1",
            r"at /nectarlink-src\core\nectarlink-core\src\node\mod.rs:9:1",
        ] {
            assert_eq!(named(built), built);
        }
    }

    #[test]
    fn a_name_with_commas_semicolons_spaces_or_quotes_is_hidden_whole() {
        for (line, masked) in [
            (r"can't save D:\Docs\Invoice, Dr Smith.pdf (os error 5)", "can't save <file>"),
            (r"open D:\Smith, John\cv.pdf: not found", "open <file>.pdf: not found"),
            ("open /mnt/usb/a, b; c, d.txt: denied", "open <file>.txt: denied"),
            ("open /mnt/usb/Plans; March/Old, new/x.odt, retrying", "open <file>.odt, retrying"),
            ("can't read '/mnt/usb/The boys' trip.pdf' now", "can't read '<file>.pdf' now"),
            ("open /mnt/usb/The boys' trip.pdf: denied", "open <file>.pdf: denied"),
            (r#"open /mnt/usb/say "hi", Ann.txt: denied"#, "open <file>.txt: denied"),
            // What follows a path stays, and a second path is one of its own.
            ("open /mnt/usb/a.pdf, retrying in 5 s", "open <file>.pdf, retrying in 5 s"),
            ("open /mnt/usb/a.pdf; version 0.1.9", "open <file>.pdf; version 0.1.9"),
            ("copy /mnt/usb/a.pdf, /mnt/usb/b.txt", "copy <file>.pdf, <file>.txt"),
            (r#"copy "/mnt/usb/a.pdf" to "/mnt/usb/b.txt""#, r#"copy "<file>.pdf" to "<file>.txt""#),
        ] {
            assert_eq!(collapse_paths(line), masked, "{line}");
        }
    }

    #[test]
    fn androids_names_for_a_file_are_hidden() {
        for (line, masked) in [
            (
                "can't write: Missing file for primary:Docs/Dr Smith.pdf at /storage/x/y",
                "can't write: Missing file for <file>",
            ),
            ("no access to content://com.app/tree/primary%3ADocs/document/a.pdf", "no access to <file>.pdf"),
            ("Document 1A2B-3C4D:Private/cv.pdf: gone", "Document <file>.pdf: gone"),
            ("it's kept as .nectarlink-old-0f3c-Dr Smith.pdf", "it's kept as <file>.pdf"),
            ("primary: none, 12:30:01 and 1A2B-3C4D", "primary: none, 12:30:01 and 1A2B-3C4D"),
        ] {
            assert_eq!(collapse_paths(line), masked, "{line}");
        }
    }

    #[test]
    fn the_users_files_in_file_urls_become_their_kind() {
        let home = if cfg!(windows) { r"C:\Users\Alice" } else { "/home/alice" };
        let roots = Roots::new(vec![(home.into(), "<home>"), ("/opt/NectarLink".into(), "<install>")]);
        let named = |t: &str| collapse_paths(&roots.replace(t));
        let in_home = if cfg!(windows) {
            "file:///C:/Users/Alice/My Pictures/a b.PNG"
        } else {
            "file:///home/alice/My Pictures/a b.PNG"
        };
        assert_eq!(
            named(&format!("can't load {in_home}: denied")),
            "can't load file://<home>/…/<file>.png: denied"
        );
        assert_eq!(named("open file:///media/usb/Notes/diary.txt"), "open file://<file>.txt");
        assert_eq!(
            named("open FILE:///D:/Photos/Trip/IMG_1.jpg: not found"),
            "open FILE://<file>.jpg: not found"
        );
        assert_eq!(named("file://nas/share/cv.pdf, retrying"), "file://<file>.pdf, retrying");
        // The app's own folders, and other URLs, stay as they are.
        assert_eq!(named("file:///opt/NectarLink/qml/Main.qml:3"), "file://<install>/qml/Main.qml:3");
        assert_eq!(named("see https://x.com/a/b"), "see https://x.com/a/b");
        assert_eq!(named("file://"), "file://");
    }

    #[test]
    fn email_addresses_are_masked() {
        assert_eq!(mask_addresses("signed in as bee.smith+nl@example.co.uk."), "signed in as <email>.");
        assert_eq!(mask_addresses("to=<bee@example.com>, sent"), "to=<<email>>, sent");
        assert_eq!(mask_addresses("open mailto:bee@example.com"), "open <email>");
        // Not addresses: no domain, or no top-level domain made of letters.
        assert_eq!(mask_addresses("@everyone and bee@localhost"), "@everyone and bee@localhost");
        assert_eq!(mask_addresses("pkg@1.2.3"), "pkg@1.2.3");
    }

    #[test]
    fn hardware_addresses_are_masked() {
        assert_eq!(mask_addresses("bonded AA:BB:CC:DD:EE:0F."), "bonded <mac>.");
        assert_eq!(mask_addresses("wifi 3c-22-fb-01-02-03 up"), "wifi <mac> up");
        assert_eq!(mask_addresses("devices=[AA:BB:CC:DD:EE:FF]"), "devices=[<mac>]");
        // Times, dates and IPv6 aren't.
        assert_eq!(mask_addresses("at 12:30:01 on 2026-12-07"), "at 12:30:01 on 2026-12-07");
        assert_eq!(mask_addresses("v6 fe80::1"), "v6 link-local-v6");
    }

    #[test]
    fn machine_names_are_masked() {
        assert_eq!(mask_addresses("resolved Bees-MacBook-Pro.local"), "resolved <host>.local");
        assert_eq!(mask_addresses("query bees-pc.local:5353 failed"), "query <host>.local:5353 failed");
        assert_eq!(mask_addresses("hostname DESKTOP-7QK2L1M, ok"), "hostname <host>, ok");
        assert_eq!(mask_addresses("LAPTOP-AB12CD3: up"), "<host>: up");
        assert_eq!(mask_addresses("server WIN-1A2B3C4D5E6"), "server <host>");
        // Words that only look a little like one stay.
        assert_eq!(mask_addresses("the .local suffix"), "the .local suffix");
        assert_eq!(mask_addresses("desktop-entry and WIN-ARM64"), "desktop-entry and WIN-ARM64");
    }

    #[test]
    fn control_characters_cant_fake_a_log_line() {
        assert_eq!(text("a\nW core \"fake\"\r"), "a W core \"fake\" ");
    }

    #[test]
    fn a_users_file_shows_only_its_kind() {
        assert_eq!(path(Path::new("/somewhere/Holiday Photos/IMG_2041.JPG")), "<file>.jpg");
        assert_eq!(path(Path::new("/somewhere/secret-plans")), "<file>");
    }

    #[test]
    fn incoming_and_queue_staging_paths_are_collapsed_for_both_separators() {
        // collapse_paths with forward and backslashes
        assert_eq!(
            collapse_paths("failed to open <data>/incoming/t1/Holiday Photo.JPG: denied"),
            "failed to open <data>/incoming/…/<file>.jpg: denied"
        );
        assert_eq!(
            collapse_paths(r"failed to open <data>\incoming\t1\Holiday Photo.JPG: denied"),
            r"failed to open <data>\incoming\…\<file>.jpg: denied"
        );
        assert_eq!(
            collapse_paths("staged <data>/queue_staging/q9/tax_return.PDF, done"),
            "staged <data>/queue_staging/…/<file>.pdf, done"
        );
        assert_eq!(
            collapse_paths(r"staged <data>\queue_staging\q9\notes"),
            r"staged <data>\queue_staging\…\<file>"
        );
        assert_eq!(collapse_paths("dir=<data>/incoming"), "dir=<data>/incoming");
        assert_eq!(collapse_paths(r"dir=<data>\queue_staging"), r"dir=<data>\queue_staging");
        assert_eq!(
            collapse_paths("file:///<data>/incoming/t1/clip.MP4"),
            "file://<data>/incoming/…/<file>.mp4"
        );
        assert_eq!(
            collapse_paths("unable to open database file: <data>/texts-backup/AB12CD34EF56.db"),
            "unable to open database file: <data>/texts-backup/…/<file>.db"
        );
        assert_eq!(
            collapse_paths(r"open <data>\texts-backup\AB12CD34EF56.db-journal: denied"),
            r"open <data>\texts-backup\…\<file>: denied"
        );
        // Other folders under <data> stay readable.
        assert_eq!(collapse_paths("open <data>/logs/app.log: ok"), "open <data>/logs/app.log: ok");
        assert_eq!(collapse_paths(r"open <data>\cache\x.bin: ok"), r"open <data>\cache\x.bin: ok");
        assert_eq!(collapse_paths("open <data>/incoming2/x.bin"), "open <data>/incoming2/x.bin");

        // path() helper with configured <data> root for both slash styles
        let r = roots();
        let data_slash = if cfg!(windows) {
            "C:/Users/Alice/AppData/Local/Nectarlink"
        } else {
            "/home/alice/.local/share/nectarlink"
        };
        let data_backslash = if cfg!(windows) {
            r"C:\Users\Alice\AppData\Local\Nectarlink"
        } else {
            r"\home\alice\.local\share\nectarlink"
        };
        assert_eq!(
            redact_path_with(Path::new(&format!("{data_slash}/incoming/peer1/a, b.PNG")), Some(&r)),
            "<data>/incoming/…/<file>.png"
        );
        assert_eq!(
            redact_path_with(Path::new(&format!("{data_backslash}\\incoming\\peer1\\a, b.PNG")), Some(&r)),
            r"<data>\incoming\…\<file>.png"
        );
        assert_eq!(
            redact_path_with(Path::new(&format!("{data_slash}/queue_staging/q1/invoice.pdf")), Some(&r)),
            "<data>/queue_staging/…/<file>.pdf"
        );
        assert_eq!(
            redact_path_with(Path::new(&format!("{data_backslash}\\queue_staging\\q1\\invoice")), Some(&r)),
            r"<data>\queue_staging\…\<file>"
        );
        assert_eq!(
            redact_path_with(Path::new(&format!("{data_slash}/logs/app.log")), Some(&r)),
            "<data>/logs/app.log"
        );
    }

    #[test]
    fn case_is_ignored_only_where_the_file_system_does() {
        let out = replace_ignoring_case("X ABC y", "abc", "<r>");
        assert_eq!(out, if cfg!(windows) { "X <r> y" } else { "X ABC y" });
        assert_eq!(replace_ignoring_case("é abc é", "abc", "<r>"), "é <r> é");
    }
}
