// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// Maximum number of ignore pattern lines stored per folder sync rule.
pub const MAX_IGNORE_PATTERNS: usize = 500;
/// Maximum byte length of a single ignore pattern line.
pub const MAX_IGNORE_PATTERN_BYTES: usize = 512;

/// Splits a multiline ignore-pattern string into saved pattern lines.
/// Blank lines are dropped; `#` comments and pattern order are preserved.
pub fn parse_ignore_patterns(raw: &str) -> Vec<String> {
    raw.lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.trim().is_empty())
        .take(MAX_IGNORE_PATTERNS)
        .map(|line| {
            if line.len() <= MAX_IGNORE_PATTERN_BYTES {
                line.to_owned()
            } else {
                let mut end = MAX_IGNORE_PATTERN_BYTES;
                while end > 0 && !line.is_char_boundary(end) {
                    end -= 1;
                }
                line[..end].to_owned()
            }
        })
        .collect()
}

/// Validates a multiline ignore-pattern string with `ignore::gitignore`,
/// returning `(1-based line number, message)` for the first invalid pattern.
pub fn validate_ignore_patterns(raw: &str) -> Option<(usize, String)> {
    let mut builder = ignore::gitignore::GitignoreBuilder::new("");
    let _ = builder.case_insensitive(cfg!(windows));
    builder.allow_unclosed_class(false);
    for (idx, raw_line) in raw.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Err(err) = builder.add_line(None, line) {
            return Some((idx + 1, err.to_string()));
        }
    }
    if let Err(err) = builder.build() {
        return Some((1, err.to_string()));
    }
    None
}

/// Names owned by NectarLink itself that are never synced regardless of user
/// ignore patterns or `include_dotfiles`.
pub(super) fn is_internal_sync_name(name: &str) -> bool {
    name.starts_with(".nectarlink")
        || name.ends_with(".nectarlink.part")
        || name.ends_with(".nectarlink-part")
        || is_conflict_copy(name)
}

/// Whether this is the other version of a file changed on both sides (see
/// [`conflict_file_name`]).
pub(super) fn is_conflict_copy(name: &str) -> bool {
    name.contains(" (conflict-")
}

/// Collects literal ancestor directory prefixes that contain a dot-prefixed
/// segment from a negated (`!`) pattern, e.g. `!.config/settings.json` records
/// `.config` so traversal enters `.config` without descending into unrelated
/// dot-directories such as `.git`.
fn collect_dot_ancestors(pattern: &str, case_insensitive: bool, out: &mut HashSet<String>) {
    let trimmed = pattern.trim_start_matches('/').trim_end_matches('/');
    let parts: Vec<&str> = trimmed.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return;
    }
    let mut prefix = String::new();
    let mut saw_dot = false;
    for part in &parts[..parts.len() - 1] {
        if part.contains(['*', '?', '[', ']']) {
            break;
        }
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(part);
        if part.starts_with('.') {
            saw_dot = true;
        }
        if saw_dot {
            let key = if case_insensitive { sync_key(&prefix) } else { prefix.clone() };
            out.insert(key);
        }
    }
}

/// Compiled per-folder ignore and dotfile rules evaluated identically on both
/// the phone and PC listings.
#[derive(Debug, Clone)]
pub struct IgnoreMatcher {
    pub(super) user: ignore::gitignore::Gitignore,
    pub(super) include_dotfiles: bool,
    case_insensitive: bool,
    whitelisted_dot_ancestors: HashSet<String>,
}

impl Default for IgnoreMatcher {
    fn default() -> Self {
        Self::new(&[], false)
    }
}

impl IgnoreMatcher {
    /// Builds a matcher using platform case sensitivity (`true` on Windows).
    pub fn new(patterns: &[String], include_dotfiles: bool) -> Self {
        Self::with_case_insensitive(patterns, include_dotfiles, cfg!(windows))
    }

    /// Builds a matcher with explicit case sensitivity.
    pub fn with_case_insensitive(
        patterns: &[String],
        include_dotfiles: bool,
        case_insensitive: bool,
    ) -> Self {
        let mut builder = ignore::gitignore::GitignoreBuilder::new("");
        let _ = builder.case_insensitive(case_insensitive);
        builder.allow_unclosed_class(false);
        let mut whitelisted_dot_ancestors = HashSet::new();
        for raw in patterns {
            let line = raw.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            if builder.add_line(None, line).is_ok()
                && !include_dotfiles
                && let Some(rest) = line.strip_prefix('!')
            {
                collect_dot_ancestors(rest, case_insensitive, &mut whitelisted_dot_ancestors);
            }
        }
        let user = builder.build().unwrap_or_else(|_| ignore::gitignore::Gitignore::empty());
        Self { user, include_dotfiles, case_insensitive, whitelisted_dot_ancestors }
    }

    /// Whether `rel_path` (slash-separated, relative to the synced folder root)
    /// is excluded from synchronization.
    pub fn is_ignored(&self, rel_path: &str, is_dir: bool) -> bool {
        let parts: Vec<&str> = rel_path.split('/').filter(|p| !p.is_empty()).collect();
        if parts.is_empty() {
            return false;
        }
        // Gitignore invariant: once a user ignore rule excludes an ancestor
        // directory (such as `build/` or `.git/`), nothing inside it can be
        // re-included by a later `!` rule.
        let mut prefix = String::new();
        for part in &parts[..parts.len() - 1] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if self.user.matched(Path::new(&prefix), true).is_ignore() {
                return true;
            }
        }
        match self.user.matched(Path::new(rel_path), is_dir) {
            ignore::Match::Ignore(_) => return true,
            ignore::Match::Whitelist(_) => return false,
            ignore::Match::None => {}
        }
        if self.include_dotfiles {
            return false;
        }
        // Default dotfile rule: skip any dot-prefixed component unless that
        // component (or the full path above) was explicitly whitelisted with `!`.
        prefix.clear();
        for (idx, part) in parts.iter().enumerate() {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if part.starts_with('.') {
                let seg_is_dir = is_dir || idx + 1 < parts.len();
                if !self.user.matched(Path::new(&prefix), seg_is_dir).is_whitelist() {
                    return true;
                }
            }
        }
        false
    }

    /// Whether directory traversal should descend into `rel_dir`.
    /// Directories matched by a user ignore pattern (such as `build/` or `.git/`)
    /// are pruned immediately; a dot-directory excluded only by the default
    /// dotfile rule is entered only when a `!` pattern targets a path inside it.
    pub fn should_descend_dir(&self, rel_dir: &str) -> bool {
        if self.user.matched_path_or_any_parents(Path::new(rel_dir), true).is_ignore() {
            return false;
        }
        if !self.is_ignored(rel_dir, true) {
            return true;
        }
        let key = if self.case_insensitive { sync_key(rel_dir) } else { rel_dir.to_owned() };
        self.whitelisted_dot_ancestors.contains(&key)
    }
}

/// Sync keys of files and pruned directories excluded by [`IgnoreMatcher`] during
/// a scan, so newly-ignored entries stop syncing without ever being deleted on
/// the other side (even when casing differs across filesystems).
#[derive(Debug, Default, Clone)]
pub(super) struct IgnoredEntries {
    pub(super) files: HashSet<String>,
    pub(super) dirs: HashSet<String>,
}

impl IgnoredEntries {
    pub(super) fn extend(&mut self, other: Self) {
        self.files.extend(other.files);
        self.dirs.extend(other.dirs);
    }

    pub(super) fn covers_key(&self, key: &str, matcher: &IgnoreMatcher) -> bool {
        if self.files.contains(key) || matcher.is_ignored(key, false) {
            return true;
        }
        self.dirs
            .iter()
            .any(|dir| key == dir || key.strip_prefix(dir.as_str()).is_some_and(|rest| rest.starts_with('/')))
    }
}
