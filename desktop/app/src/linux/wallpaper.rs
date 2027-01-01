// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Desktop wallpaper seed color and Material You / Bloom scheme extraction on Linux.
//!
//! Discovers the current wallpaper across GNOME, Cinnamon, MATE, Budgie,
//! KDE Plasma, Hyprland (`hyprpaper`), Nitrogen, and `feh` (`~/.fehbg`),
//! downsamples it to [`palette::MAX_SAMPLE_SIDE`], and extracts perceptual
//! Material 3 tonal seeds and full artwork schemes.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use material_colors::color::Rgb;

use crate::palette;

use super::image;

const SAMPLE_MAX_DIM: u32 = palette::MAX_SAMPLE_SIDE;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Image { path: PathBuf, modified: Option<SystemTime>, len: u64 },
    Solid(Rgb),
}

static LAST: Mutex<Option<(Source, Option<Rgb>)>> = Mutex::new(None);

/// Returns the Material You seed color for the current desktop wallpaper,
/// caching the result until the wallpaper file changes.
pub fn seed() -> Option<Rgb> {
    let source = current_source()?;
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((prev, cached)) = last.as_ref()
        && prev == &source
    {
        return *cached;
    }
    let computed = match &source {
        Source::Image { path, .. } => seed_from_path(path),
        Source::Solid(rgb) => palette::seed_from_pixels(&[*rgb]),
    };
    *last = Some((source, computed));
    computed
}

fn current_source() -> Option<Source> {
    if let Some(path) = current_wallpaper_path()
        && let Ok(meta) = fs::metadata(&path)
        && meta.is_file()
    {
        return Some(Source::Image { path, modified: meta.modified().ok(), len: meta.len() });
    }
    gnome_solid_color().map(Source::Solid)
}

fn sample_grid(path: &Path) -> Option<(u32, u32, Vec<Rgb>)> {
    let bytes = fs::read(path).ok()?;
    let bitmap = image::decode(&bytes).ok()?;
    let scaled = image::scale_to(&bitmap, SAMPLE_MAX_DIM);
    let mut pixels = Vec::with_capacity((scaled.width * scaled.height) as usize);
    for chunk in scaled.bgra.as_chunks::<4>().0 {
        pixels.push(Rgb::new(chunk[2], chunk[1], chunk[0]));
    }
    Some((scaled.width, scaled.height, pixels))
}

pub fn seed_from_path(path: &Path) -> Option<Rgb> {
    let (w, h, pixels) = sample_grid(path)?;
    palette::seed_from_grid(&pixels, w, h)
}

pub fn artwork_scheme_from_path(path: &Path) -> Option<String> {
    let (w, h, pixels) = sample_grid(path)?;
    palette::extract_artwork_scheme_rgb(&pixels, w, h, Some(&path.to_string_lossy()))
        .map(|s| s.to_json().to_string())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) =
                ((bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16))
        {
            out.push(((hi << 4) | lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn expand_tilde(path_str: &str) -> PathBuf {
    if let Some(rest) = path_str.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    if let Some(rest) = path_str.strip_prefix("$HOME/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(path_str)
}

/// Parses a `gsettings get` output value (such as `'file:///usr/share/backgrounds/my%20wall.png'`)
/// into a decoded local [`PathBuf`].
pub fn parse_gsettings_wallpaper_uri(raw: &str) -> Option<PathBuf> {
    let trimmed = raw
        .trim()
        .strip_prefix("@as ")
        .unwrap_or(raw.trim())
        .trim()
        .trim_matches('\'')
        .trim_matches('"')
        .trim();
    if trimmed.is_empty() || trimmed == "none" {
        return None;
    }
    let without_scheme = trimmed.strip_prefix("file://").unwrap_or(trimmed);
    let decoded = percent_decode(without_scheme);
    let cleaned = decoded.trim();
    if cleaned.is_empty() { None } else { Some(expand_tilde(cleaned)) }
}

/// The wallpaper in Plasma's `plasma-org.kde.plasma.desktop-appletsrc`: a
/// picture, or the folder of one of Plasma's own. The file also keeps screens,
/// activities and slideshows that aren't in use any more, so the one that fits
/// best counts: the kind of wallpaper in use, on the `activity` in use, on the
/// first screen. `None` too when the first screen shows pictures and none was
/// ever chosen for it: Plasma's default (see [`plasma_default`]).
pub fn parse_kde_wallpaper_config(content: &str, activity: Option<&str>) -> Option<PathBuf> {
    // The group names of the line before, `[Containments][1][Wallpaper]...`.
    let groups = |line: &str| -> Option<Vec<String>> {
        let inner = line.strip_prefix('[')?.strip_suffix(']')?;
        Some(inner.split("][").map(str::to_owned).collect())
    };
    // For each containment: its settings by name.
    let mut screens: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut images: Vec<(String, String, PathBuf)> = Vec::new();
    let mut group = Vec::new();
    for line in content.lines().map(str::trim) {
        if let Some(names) = groups(line) {
            group = names;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        match group.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["Containments", id] => {
                screens.entry(id.to_owned()).or_default().insert(key.to_owned(), value.to_owned());
            }
            ["Containments", id, "Wallpaper", plugin, "General"] if key == "Image" => {
                if let Some(path) = parse_gsettings_wallpaper_uri(value) {
                    images.push((id.to_owned(), plugin.to_owned(), path));
                }
            }
            _ => {}
        }
    }
    let fits = |id: &str, plugin: &str| {
        let is = |key: &str, wanted: &str| {
            screens.get(id).and_then(|settings| settings.get(key)).is_some_and(|value| value == wanted)
        };
        (
            is("wallpaperplugin", plugin),
            activity.is_some_and(|now| is("activityId", now)),
            is("lastScreen", "0"),
        )
    };
    let best = images.into_iter().max_by_key(|(id, plugin, _)| fits(id, plugin));
    let in_use = (true, true, true);
    let default_shown = screens.keys().any(|id| fits(id, "org.kde.image") == in_use);
    match best {
        Some((id, plugin, _)) if default_shown && fits(&id, &plugin) != in_use => None,
        best => best.map(|(_, _, path)| path),
    }
}

/// `key` in `group` of a KDE settings file.
fn kde_value<'a>(content: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    content.lines().map(str::trim).find_map(|line| {
        if line.starts_with('[') {
            inside = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) == Some(group);
            return None;
        }
        let (name, value) = line.split_once('=').filter(|_| inside)?;
        (name.trim() == key && !value.trim().is_empty()).then(|| value.trim())
    })
}

/// The wallpaper Plasma shows until one is chosen, which its settings don't
/// name: the one of the global theme in use, or Plasma's own, "Next". Looked up
/// in the settings folders `config` and the data folders `data`, first to last.
fn plasma_default(config: &[PathBuf], data: &[PathBuf]) -> Option<PathBuf> {
    // A name in these files becomes part of a path.
    let plain = |name: &str| !name.contains('/') && !name.starts_with('.');
    let theme = config
        .iter()
        .filter_map(|dir| fs::read_to_string(dir.join("kdeglobals")).ok())
        .find_map(|globals| kde_value(&globals, "KDE", "LookAndFeelPackage").map(str::to_owned))
        .filter(|name| plain(name))
        .unwrap_or_else(|| "org.kde.breeze.desktop".into());
    let named = data
        .iter()
        .filter_map(|dir| {
            fs::read_to_string(dir.join("plasma/look-and-feel").join(&theme).join("contents/defaults")).ok()
        })
        .find_map(|defaults| kde_value(&defaults, "Wallpaper", "Image").map(str::to_owned))
        .filter(|name| plain(name));
    named
        .into_iter()
        .chain(["Next".to_owned()])
        .find_map(|name| data.iter().map(|dir| dir.join("wallpapers").join(&name)).find(|path| path.exists()))
}

/// The folders in the list `name`, or in `or` when it isn't set.
fn folders(name: &str, or: &str) -> Vec<PathBuf> {
    let list = std::env::var(name).ok().filter(|list| !list.is_empty()).unwrap_or_else(|| or.to_owned());
    std::env::split_paths(&list).filter(|dir| dir.is_absolute()).collect()
}

/// The activity in use, from Plasma's `kactivitymanagerdrc`.
fn parse_kde_activity(content: &str) -> Option<&str> {
    content.lines().find_map(|line| line.trim().strip_prefix("currentActivity=")).map(str::trim)
}

/// `path`, or for the folder of one of Plasma's wallpapers its largest picture.
fn picture_at(path: PathBuf) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path);
    }
    fs::read_dir(path.join("contents/images"))
        .ok()?
        .flatten()
        .filter(|entry| entry.path().is_file())
        .max_by_key(|entry| entry.metadata().map_or(0, |meta| meta.len()))
        .map(|entry| entry.path())
}

/// Parses `~/.fehbg` shell script contents to extract the wallpaper file path.
pub fn parse_fehbg_wallpaper(content: &str) -> Option<PathBuf> {
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.contains("feh") {
            continue;
        }
        // Extract the last single- or double-quoted token, or the last whitespace token.
        if let Some(end_quote) = line.rfind('\'')
            && let Some(start_quote) = line[..end_quote].rfind('\'')
        {
            let token = line[start_quote + 1..end_quote].trim();
            if !token.is_empty() && !token.starts_with('-') {
                return Some(expand_tilde(token));
            }
        }
        if let Some(end_quote) = line.rfind('"')
            && let Some(start_quote) = line[..end_quote].rfind('"')
        {
            let token = line[start_quote + 1..end_quote].trim();
            if !token.is_empty() && !token.starts_with('-') {
                return Some(expand_tilde(token));
            }
        }
        if let Some(last) = line.split_whitespace().next_back() {
            let token = last.trim_matches('\'').trim_matches('"');
            if !token.is_empty() && !token.starts_with('-') && token != "feh" {
                return Some(expand_tilde(token));
            }
        }
    }
    None
}

/// Parses `~/.config/nitrogen/bg-saved.cfg` contents to extract the `file=` wallpaper path.
pub fn parse_nitrogen_wallpaper(content: &str) -> Option<PathBuf> {
    for line in content.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("file=") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(expand_tilde(trimmed));
            }
        }
    }
    None
}

/// Parses `~/.config/hypr/hyprpaper.conf` contents to extract the `wallpaper = monitor,path` entry.
pub fn parse_hyprpaper_wallpaper(content: &str) -> Option<PathBuf> {
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("wallpaper") {
            let rest = rest.trim_start();
            if let Some(rhs) = rest.strip_prefix('=') {
                let rhs = rhs.trim();
                let path_part = match rhs.split_once(',') {
                    Some((_, path)) => path.trim(),
                    None => rhs,
                };
                let unquoted = path_part.trim_matches('\'').trim_matches('"').trim();
                if !unquoted.is_empty() {
                    return Some(expand_tilde(unquoted));
                }
            }
        }
    }
    None
}

/// Where a wallpaper is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Gnome,
    Cinnamon,
    Mate,
    Plasma,
    Hyprpaper,
    Nitrogen,
    Feh,
}

/// The places to look on the desktop `XDG_CURRENT_DESKTOP` names, its own
/// first. GNOME's settings and those made from them are often installed on
/// other desktops too, with a wallpaper nobody sees there: they count only on
/// their own, and where the desktop isn't known.
fn places(current: &str) -> Vec<Place> {
    use Place::*;
    let current = current.to_ascii_lowercase();
    let any = |names: &[&str]| current.split(':').any(|name| names.contains(&name));
    let elsewhere = [Hyprpaper, Nitrogen, Feh];
    let own: &[Place] = if any(&["kde"]) {
        &[Plasma]
    } else if any(&["x-cinnamon", "cinnamon"]) {
        &[Cinnamon]
    } else if any(&["mate"]) {
        &[Mate]
    } else if current.is_empty() || any(&["gnome", "gnome-classic", "unity", "budgie", "pantheon"]) {
        &[Gnome, Cinnamon, Mate, Plasma]
    } else {
        &[]
    };
    own.iter().copied().chain(elsewhere).collect()
}

fn current_desktop_places() -> Vec<Place> {
    places(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
}

fn wallpaper_from(place: Place) -> Option<PathBuf> {
    let setting = |schema: &str, keys: [&str; 2]| {
        keys.into_iter()
            .filter_map(|key| parse_gsettings_wallpaper_uri(&super::gsettings_get(schema, key)?))
            .find(|path| path.is_file())
    };
    let uris = || {
        if super::system_dark() {
            ["picture-uri-dark", "picture-uri"]
        } else {
            ["picture-uri", "picture-uri-dark"]
        }
    };
    let config = |name: &str| fs::read_to_string(dirs::config_dir()?.join(name)).ok();
    match place {
        Place::Gnome => setting("org.gnome.desktop.background", uris()),
        Place::Cinnamon => setting("org.cinnamon.desktop.background", uris()),
        Place::Mate => setting("org.mate.background", ["picture-filename", "picture-uri"]),
        Place::Plasma => {
            let activities = config("kactivitymanagerdrc").unwrap_or_default();
            let settings = config("plasma-org.kde.plasma.desktop-appletsrc")?;
            parse_kde_wallpaper_config(&settings, parse_kde_activity(&activities)).or_else(|| {
                let own = dirs::config_dir();
                let configs = own.iter().flat_map(|dir| [dir.clone(), dir.join("kdedefaults")]);
                let configs: Vec<_> = configs.chain(folders("XDG_CONFIG_DIRS", "/etc/xdg")).collect();
                let data: Vec<_> = dirs::data_dir()
                    .into_iter()
                    .chain(folders("XDG_DATA_DIRS", "/usr/local/share:/usr/share"))
                    .collect();
                plasma_default(&configs, &data)
            })
        }
        Place::Hyprpaper => parse_hyprpaper_wallpaper(&config("hypr/hyprpaper.conf")?),
        Place::Nitrogen => parse_nitrogen_wallpaper(&config("nitrogen/bg-saved.cfg")?),
        Place::Feh => parse_fehbg_wallpaper(&fs::read_to_string(dirs::home_dir()?.join(".fehbg")).ok()?),
    }
}

fn current_wallpaper_path() -> Option<PathBuf> {
    current_desktop_places().into_iter().find_map(|place| picture_at(wallpaper_from(place)?))
}

fn gnome_solid_color() -> Option<Rgb> {
    if !current_desktop_places().contains(&Place::Gnome) {
        return None;
    }
    parse_hex_rgb(&super::gsettings_get("org.gnome.desktop.background", "primary-color")?)
}

fn parse_hex_rgb(raw: &str) -> Option<Rgb> {
    let trimmed = raw.trim().trim_matches('\'').trim_matches('"').trim();
    let hex = trimmed.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Rgb::new(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gsettings_wallpaper_uri_with_quotes_and_percent_encoding() {
        assert_eq!(
            parse_gsettings_wallpaper_uri("'file:///usr/share/backgrounds/warty%20final%20ubuntu.png'"),
            Some(PathBuf::from("/usr/share/backgrounds/warty final ubuntu.png"))
        );
        assert_eq!(
            parse_gsettings_wallpaper_uri("\"/home/user/Pictures/wall.jpg\""),
            Some(PathBuf::from("/home/user/Pictures/wall.jpg"))
        );
        assert_eq!(parse_gsettings_wallpaper_uri("''"), None);
        assert_eq!(parse_gsettings_wallpaper_uri("'none'"), None);
    }

    #[test]
    fn parses_kde_plasma_wallpaper_config() {
        let sample = "\
[Containments][1][Wallpaper][org.kde.image][General]
Image=file:///usr/share/wallpapers/Next/contents/images/5120x2880.png
SlidePaths=/usr/share/wallpapers
";
        assert_eq!(
            parse_kde_wallpaper_config(sample, None),
            Some(PathBuf::from("/usr/share/wallpapers/Next/contents/images/5120x2880.png"))
        );
    }

    #[test]
    fn plasmas_wallpaper_is_the_one_in_use() {
        let config = "\
[Containments][1]
activityId=now
lastScreen=0
wallpaperplugin=org.kde.image

[Containments][1][Wallpaper][org.kde.image][General]
Image=/usr/share/wallpapers/Next/

[Containments][1][Wallpaper][org.kde.slideshow][General]
Image=/home/me/old-slide.jpg

[Containments][8]
activityId=before
lastScreen=0
wallpaperplugin=org.kde.image

[Containments][8][Wallpaper][org.kde.image][General]
Image=file:///home/me/before.png

[Containments][9]
activityId=now
lastScreen=1
wallpaperplugin=org.kde.image

[Containments][9][Wallpaper][org.kde.image][General]
Image=file:///home/me/second-screen.png
";
        let activity = parse_kde_activity("[activities]\nnow=Default\n\n[main]\ncurrentActivity=now\n");
        assert_eq!(activity, Some("now"));
        assert_eq!(
            parse_kde_wallpaper_config(config, activity),
            Some(PathBuf::from("/usr/share/wallpapers/Next/"))
        );
    }

    #[test]
    fn plasmas_default_isnt_another_activitys_picture() {
        let config = "\
[Containments][1]
activityId=now
lastScreen=0
wallpaperplugin=org.kde.image

[Containments][8]
activityId=before
lastScreen=0
wallpaperplugin=org.kde.image

[Containments][8][Wallpaper][org.kde.image][General]
Image=file:///home/me/before.png
";
        assert_eq!(parse_kde_wallpaper_config(config, Some("now")), None);
        assert_eq!(
            parse_kde_wallpaper_config(config, Some("before")),
            Some(PathBuf::from("/home/me/before.png"))
        );
    }

    #[test]
    fn plasmas_default_is_the_global_themes() {
        let dir = tempfile::tempdir().unwrap();
        let (config, data) = (dir.path().join("config"), dir.path().join("data"));
        let wallpaper = |name: &str| data.join("wallpapers").join(name);
        let look = |theme: &str| {
            let contents = data.join("plasma/look-and-feel").join(theme).join("contents");
            fs::create_dir_all(&contents).unwrap();
            contents.join("defaults")
        };
        let found = || plasma_default(std::slice::from_ref(&config), std::slice::from_ref(&data));
        fs::create_dir_all(&config).unwrap();
        assert_eq!(found(), None);

        fs::create_dir_all(wallpaper("Next")).unwrap();
        fs::create_dir_all(wallpaper("Flow")).unwrap();
        assert_eq!(found(), Some(wallpaper("Next")));
        fs::write(look("org.kde.breeze.desktop"), "[Wallpaper]\nImage=Flow\n").unwrap();
        assert_eq!(found(), Some(wallpaper("Flow")), "Breeze, when no theme was chosen");

        fs::create_dir_all(wallpaper("Mountain")).unwrap();
        fs::write(look("mine"), "[kdeglobals][KDE]\nImage=no\n\n[Wallpaper]\nImage=Mountain\n").unwrap();
        fs::write(config.join("kdeglobals"), "[General]\nx=1\n[KDE]\nLookAndFeelPackage=mine\n").unwrap();
        assert_eq!(found(), Some(wallpaper("Mountain")));
        fs::write(look("mine"), "[Wallpaper]\nImage=../../elsewhere\n").unwrap();
        assert_eq!(found(), Some(wallpaper("Next")), "never outside the wallpapers");
    }

    #[test]
    fn a_plasma_wallpapers_folder_gives_its_largest_picture() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(picture_at(dir.path().to_path_buf()), None);
        let images = dir.path().join("contents/images");
        fs::create_dir_all(&images).unwrap();
        fs::write(images.join("1080x1920.png"), [0; 10]).unwrap();
        fs::write(images.join("5120x2880.png"), [0; 100]).unwrap();
        assert_eq!(picture_at(dir.path().to_path_buf()), Some(images.join("5120x2880.png")));
        assert_eq!(picture_at(images.join("1080x1920.png")), Some(images.join("1080x1920.png")));
    }

    #[test]
    fn a_desktops_own_wallpaper_comes_first() {
        assert_eq!(places("KDE")[0], Place::Plasma);
        assert!(!places("KDE").contains(&Place::Gnome));
        assert_eq!(places("ubuntu:GNOME")[0], Place::Gnome);
        assert_eq!(places("X-Cinnamon")[0], Place::Cinnamon);
        assert_eq!(places("Hyprland"), [Place::Hyprpaper, Place::Nitrogen, Place::Feh]);
        assert!(!places("XFCE").contains(&Place::Gnome));
        assert_eq!(places("").len(), 7, "an unknown desktop: everywhere");
    }

    #[test]
    fn parses_fehbg_nitrogen_and_hyprpaper_configs() {
        let fehbg = "#!/bin/sh\nfeh --no-fehbg --bg-fill '/home/alice/wallpapers/forest lake.png' \n";
        assert_eq!(
            parse_fehbg_wallpaper(fehbg),
            Some(PathBuf::from("/home/alice/wallpapers/forest lake.png"))
        );

        let nitrogen = "[xin_-1]\nfile=/home/alice/Pictures/sunset.jpg\nmode=4\nbgcolor=#000000\n";
        assert_eq!(
            parse_nitrogen_wallpaper(nitrogen),
            Some(PathBuf::from("/home/alice/Pictures/sunset.jpg"))
        );

        let hyprpaper = "\
preload = /home/alice/wall.png
# monitor wallpaper
wallpaper = DP-1, /home/alice/wall.png
";
        assert_eq!(parse_hyprpaper_wallpaper(hyprpaper), Some(PathBuf::from("/home/alice/wall.png")));
    }

    #[test]
    fn extracts_seed_and_artwork_scheme_from_png_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("vibrant.png");
        let width = 32u32;
        let height = 32u32;
        let mut bgra = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            // Vibrant cobalt blue in BGRA order
            bgra.extend_from_slice(&[220, 90, 30, 255]);
        }
        let png = image::encode_png(&image::Bitmap { width, height, bgra }).expect("encode_png");
        fs::write(&path, png).expect("write png");

        let seed = seed_from_path(&path).expect("seed_from_path");
        assert!(seed.blue > seed.red);

        let scheme_json = artwork_scheme_from_path(&path).expect("artwork_scheme_from_path");
        assert!(scheme_json.contains("primary"));
    }
}
