// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The daemon's config file, `node.toml` (docs/guide/headless.md).
//!
//! Every key is optional. A key the daemon doesn't know is an error that
//! names it, so a typo never turns into a silent default.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// The config file as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct NodeToml {
    name: Option<String>,
    data_dir: Option<String>,
    port: u16,
    lan: Option<bool>,
    away: bool,
    files: FilesToml,
    clipboard: ClipboardToml,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct FilesToml {
    folder: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct ClipboardToml {
    receive: ClipboardReceive,
    command: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ClipboardReceive {
    #[default]
    Off,
    File,
    Command,
}

/// What the daemon does with text a paired device puts on its clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ClipboardMode {
    /// It doesn't take text: other devices don't offer to send it.
    Off,
    /// Adds each text to the end of this file.
    File(PathBuf),
    /// Runs this program with these arguments, the text on its input. No
    /// shell reads them.
    Command(Vec<String>),
}

/// The daemon's settings, with every default filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DaemonConfig {
    /// The file read, if there was one.
    pub file: Option<PathBuf>,
    pub name: String,
    pub data_dir: PathBuf,
    /// Fixed UDP port (0: the one it had, or any).
    pub port: u16,
    pub lan: bool,
    pub away: bool,
    /// Where received files go.
    pub folder: PathBuf,
    pub clipboard: ClipboardMode,
}

/// Where the daemon looks for its config: `--config`, then
/// `NECTARLINK_CONFIG`, then `<config dir>/nectarlink/node.toml`. The
/// `bool` says whether it was named on purpose (then it must exist).
pub(crate) fn config_path(flag: Option<&Path>) -> Result<(PathBuf, bool)> {
    if let Some(path) = flag {
        return Ok((path.to_path_buf(), true));
    }
    if let Some(path) = std::env::var_os("NECTARLINK_CONFIG").filter(|p| !p.is_empty()) {
        return Ok((PathBuf::from(path), true));
    }
    let dir = dirs::config_dir().context("no config directory; name the config file with --config")?;
    Ok((dir.join("nectarlink").join("node.toml"), false))
}

/// Folders the defaults come from, so tests can pick their own.
#[derive(Debug, Clone)]
pub(crate) struct Defaults {
    pub home: Option<PathBuf>,
    pub data_local: Option<PathBuf>,
    pub hostname: Option<String>,
}

impl Defaults {
    pub(crate) fn of_this_computer() -> Self {
        Defaults {
            home: dirs::home_dir(),
            data_local: dirs::data_local_dir(),
            hostname: hostname::get().ok().and_then(|h| h.into_string().ok()).filter(|h| !h.is_empty()),
        }
    }
}

/// Reads the config file at `path` (missing is fine unless `required`).
/// `data_dir` overrides the file's (`--data-dir` / `NECTARLINK_DATA_DIR`).
pub(crate) fn load(
    path: &Path,
    required: bool,
    data_dir: Option<&Path>,
    defaults: &Defaults,
) -> Result<DaemonConfig> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !required => None,
        Err(e) => return Err(e).with_context(|| format!("can't read {}", path.display())),
    };
    let toml = match &text {
        Some(text) => parse(text).with_context(|| format!("{} isn't valid", path.display()))?,
        None => NodeToml::default(),
    };
    let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut config = resolve(toml, &base, defaults)?;
    config.file = text.is_some().then(|| path.to_path_buf());
    if let Some(dir) = data_dir {
        config.data_dir = dir.to_path_buf();
    }
    Ok(config)
}

fn parse(text: &str) -> Result<NodeToml> {
    toml::from_str(text).map_err(|e| anyhow::anyhow!("{}", e.to_string().trim_end()))
}

/// Fills in the defaults and checks what goes together. Relative paths are
/// read from `base`, the config file's folder; `~` is the home folder.
fn resolve(toml: NodeToml, base: &Path, defaults: &Defaults) -> Result<DaemonConfig> {
    let path = |raw: &str, key: &str| -> Result<PathBuf> {
        if raw.trim().is_empty() {
            bail!("{key} is empty");
        }
        let expanded = expand_home(raw, defaults.home.as_deref())
            .with_context(|| format!("{key}: there's no home folder for ~"))?;
        Ok(if expanded.is_absolute() { expanded } else { base.join(expanded) })
    };
    let name = match toml.name {
        Some(name) if name.trim().is_empty() => bail!("name is empty"),
        Some(name) => name.trim().to_owned(),
        None => defaults.hostname.clone().unwrap_or_else(|| "NectarLink server".into()),
    };
    let data_dir = match toml.data_dir.as_deref() {
        Some(raw) => path(raw, "data_dir")?,
        None => defaults
            .data_local
            .as_ref()
            .context("no local data folder; set data_dir")?
            .join("Nectarlink")
            .join("node"),
    };
    let folder = match toml.files.folder.as_deref() {
        Some(raw) => path(raw, "files.folder")?,
        None => defaults.home.as_ref().context("no home folder; set files.folder")?.join("NectarLink"),
    };
    let clipboard = match (toml.clipboard.receive, toml.clipboard.command.is_empty()) {
        (ClipboardReceive::Off, true) => ClipboardMode::Off,
        (ClipboardReceive::File, true) => ClipboardMode::File(folder.join("clipboard.txt")),
        (ClipboardReceive::Command, false) => {
            if toml.clipboard.command[0].trim().is_empty() {
                bail!("clipboard.command starts with an empty program name");
            }
            ClipboardMode::Command(toml.clipboard.command)
        }
        (ClipboardReceive::Command, true) => {
            bail!("clipboard.receive is \"command\" but clipboard.command is empty")
        }
        (_, false) => bail!("clipboard.command is set but clipboard.receive isn't \"command\""),
    };
    Ok(DaemonConfig {
        file: None,
        name,
        data_dir,
        port: toml.port,
        lan: toml.lan.unwrap_or(true),
        away: toml.away,
        folder,
        clipboard,
    })
}

/// `~` and `~/…` (or `~\…`) become the home folder; anything else stays.
/// `None` when it needs a home folder and there's none.
fn expand_home(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw == "~" {
        return home.map(Path::to_path_buf);
    }
    match raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        Some(rest) => home.map(|h| h.join(rest)),
        None => Some(PathBuf::from(raw)),
    }
}

impl DaemonConfig {
    /// The settings as `nectarlink daemon --check` prints them.
    pub(crate) fn describe(&self) -> String {
        let file = match &self.file {
            Some(file) => file.display().to_string(),
            None => "none (using the defaults)".into(),
        };
        let clipboard = match &self.clipboard {
            ClipboardMode::Off => "not taken".to_owned(),
            ClipboardMode::File(path) => format!("added to {}", path.display()),
            ClipboardMode::Command(argv) => format!("given to {}", argv.join(" ")),
        };
        let port = if self.port == 0 { "any".to_owned() } else { self.port.to_string() };
        let on = |b: bool| if b { "on" } else { "off" };
        format!(
            "Config file:    {file}\n\
             Name:           {}\n\
             Data folder:    {}\n\
             Received files: {}\n\
             Clipboard text: {clipboard}\n\
             UDP port:       {port}\n\
             Local network:  {}\n\
             Away (relays):  {}\n",
            self.name,
            self.data_dir.display(),
            self.folder.display(),
            on(self.lan),
            on(self.away),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Defaults {
        Defaults {
            home: Some(PathBuf::from("/home/sam")),
            data_local: Some(PathBuf::from("/home/sam/.local/share")),
            hostname: Some("nas".into()),
        }
    }

    fn read(text: &str) -> Result<DaemonConfig> {
        resolve(parse(text)?, Path::new("/etc/nectarlink"), &defaults())
    }

    #[test]
    fn an_empty_file_gives_the_defaults() {
        let config = read("").unwrap();
        assert_eq!(
            config,
            DaemonConfig {
                file: None,
                name: "nas".into(),
                data_dir: PathBuf::from("/home/sam/.local/share/Nectarlink/node"),
                port: 0,
                lan: true,
                away: false,
                folder: PathBuf::from("/home/sam/NectarLink"),
                clipboard: ClipboardMode::Off,
            }
        );
    }

    #[test]
    fn every_key_is_read() {
        let config = read(
            r#"
            name = " Attic NAS "
            data_dir = "/var/lib/nectarlink"
            port = 41641
            lan = false
            away = true
            [files]
            folder = "~/Inbox"
            [clipboard]
            receive = "command"
            command = ["/usr/local/bin/keep clip", "--from", "nectarlink"]
            "#,
        )
        .unwrap();
        assert_eq!(config.name, "Attic NAS");
        assert_eq!(config.data_dir, PathBuf::from("/var/lib/nectarlink"));
        assert_eq!(config.port, 41641);
        assert!(!config.lan);
        assert!(config.away);
        assert_eq!(config.folder, PathBuf::from("/home/sam").join("Inbox"));
        assert_eq!(
            config.clipboard,
            ClipboardMode::Command(vec![
                "/usr/local/bin/keep clip".into(),
                "--from".into(),
                "nectarlink".into()
            ])
        );
    }

    #[test]
    fn clipboard_text_can_go_to_a_file_in_the_files_folder() {
        let config = read("[files]\nfolder = \"/srv/inbox\"\n[clipboard]\nreceive = \"file\"\n").unwrap();
        assert_eq!(config.clipboard, ClipboardMode::File(PathBuf::from("/srv/inbox/clipboard.txt")));
    }

    #[test]
    fn relative_paths_are_read_from_the_config_folder() {
        let config = read("data_dir = \"state\"\n[files]\nfolder = \"inbox\"\n").unwrap();
        assert_eq!(config.data_dir, Path::new("/etc/nectarlink").join("state"));
        assert_eq!(config.folder, Path::new("/etc/nectarlink").join("inbox"));
    }

    #[test]
    fn an_unknown_key_is_named() {
        let error = format!("{:#}", read("[files]\nfolde = \"/srv\"\n").unwrap_err());
        assert!(error.contains("folde"), "{error}");
        let error = format!("{:#}", read("storage = true\n").unwrap_err());
        assert!(error.contains("storage"), "{error}");
    }

    #[test]
    fn clipboard_settings_must_agree() {
        assert!(read("[clipboard]\nreceive = \"command\"\n").is_err());
        assert!(read("[clipboard]\ncommand = [\"/bin/cat\"]\n").is_err());
        assert!(read("[clipboard]\nreceive = \"command\"\ncommand = [\"\"]\n").is_err());
        assert!(read("[clipboard]\nreceive = \"sometimes\"\n").is_err());
        assert!(read("name = \"  \"\n").is_err());
        assert!(read("[files]\nfolder = \"\"\n").is_err());
    }

    #[test]
    fn home_is_expanded_only_at_the_start() {
        let home = Some(Path::new("/home/sam"));
        assert_eq!(expand_home("~", home), Some(PathBuf::from("/home/sam")));
        assert_eq!(expand_home("~/a", home), Some(Path::new("/home/sam").join("a")));
        assert_eq!(expand_home("/srv/~/a", home), Some(PathBuf::from("/srv/~/a")));
        assert_eq!(expand_home("~sam/a", home), Some(PathBuf::from("~sam/a")));
        assert_eq!(expand_home("~/a", None), None);
    }

    #[test]
    fn a_missing_file_is_fine_unless_it_was_named() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("node.toml");
        let config = load(&missing, false, None, &defaults()).unwrap();
        assert_eq!(config.file, None);
        assert!(load(&missing, true, None, &defaults()).is_err());

        std::fs::write(&missing, "name = \"box\"\n").unwrap();
        let override_dir = dir.path().join("elsewhere");
        let config = load(&missing, true, Some(&override_dir), &defaults()).unwrap();
        assert_eq!(config.file.as_deref(), Some(missing.as_path()));
        assert_eq!(config.name, "box");
        assert_eq!(config.data_dir, override_dir);
    }
}
