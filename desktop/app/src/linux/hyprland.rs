// SPDX-License-Identifier: GPL-3.0-or-later
//! Placing Nectar Island on Hyprland when layer-shell isn't there.
//!
//! Without layer-shell a Wayland client can't say where its window goes, and
//! Hyprland tiles a new one: the Island would take half the screen. So the app
//! asks Hyprland, through `hyprctl`, to float the Island's window, pin it to
//! every workspace and put it at the edge of its monitor, again each time the
//! window changes size (the Island's size setting). The window is a fixed
//! transparent area the pill is drawn in, so Hyprland's blur, shadow, border,
//! rounding, dimming, animation and opacity are switched off for it: they
//! would show as a frame around a pill that draws its own.
//!
//! Hyprland 0.55 and later take Lua for this (`hyprctl eval`); earlier ones
//! take the classic dispatchers. Which one is asked once.

use std::{
    process::Command,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use serde_json::Value;

/// Gap between the Island and the side of the usable area it is put at, in
/// logical pixels. The pill leaves room around itself inside its window, so
/// along the top and bottom the window goes right up to the edge.
const MARGIN: i32 = 8;

/// Whether this session is Hyprland's, as it sets for the programs it starts.
pub(crate) fn session() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty())
}

/// The window Hyprland shows for the Island.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Client {
    pub address: String,
    pub monitor: i64,
    pub floating: bool,
    pub pinned: bool,
}

/// A monitor in Hyprland's layout coordinates (logical pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Monitor {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// Space bars and panels take: left, top, right, bottom.
    pub reserved: [i32; 4],
}

/// This process's window titled `title`, from `hyprctl -j clients`. Matched by
/// process too: a second copy of the app has windows with the same class and title.
pub(crate) fn find_client(clients_json: &str, title: &str, pid: u32) -> Option<Client> {
    let clients: Value = serde_json::from_str(clients_json).ok()?;
    clients.as_array()?.iter().find_map(|c| {
        let named = c["class"].as_str() == Some("nectarlink")
            && c["title"].as_str() == Some(title)
            && c["pid"].as_u64() == Some(u64::from(pid));
        let address = c["address"].as_str().filter(|a| is_address(a))?;
        (named && c["mapped"].as_bool().unwrap_or(true)).then(|| Client {
            address: address.to_owned(),
            monitor: c["monitor"].as_i64().unwrap_or(0),
            floating: c["floating"].as_bool().unwrap_or(false),
            pinned: c["pinned"].as_bool().unwrap_or(false),
        })
    })
}

/// An address Hyprland gives a window: `0x` and hex digits. Checked because it goes into a command.
fn is_address(address: &str) -> bool {
    address.strip_prefix("0x").is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Monitor `id`, from `hyprctl -j monitors`; sizes are divided by the scale to be logical.
/// Hyprland reports the output's mode, not turned by its `transform`: a quarter turn
/// (90 or 270 degrees, flipped or not: 1, 3, 5, 7) swaps width and height.
pub(crate) fn find_monitor(monitors_json: &str, id: i64) -> Option<Monitor> {
    let monitors: Value = serde_json::from_str(monitors_json).ok()?;
    let m = monitors.as_array()?.iter().find(|m| m["id"].as_i64() == Some(id))?;
    let scale = m["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0);
    let logical = |key: &str| (m[key].as_f64().unwrap_or(0.0) / scale).round() as i32;
    let reserved = |i: usize| m["reserved"][i].as_i64().unwrap_or(0) as i32;
    let turned = matches!(m["transform"].as_i64(), Some(1 | 3 | 5 | 7));
    let (width, height) = if turned { ("height", "width") } else { ("width", "height") };
    Some(Monitor {
        x: m["x"].as_i64()? as i32,
        y: m["y"].as_i64()? as i32,
        width: logical(width),
        height: logical(height),
        reserved: [reserved(0), reserved(1), reserved(2), reserved(3)],
    })
}

/// The size, in Hyprland's logical pixels, of a window the app lays out at
/// `wanted` pixels: Qt multiplies every window by `QT_SCALE_FACTOR`, which is
/// how the App size setting scales the app.
pub(crate) fn window_size(wanted: i32, scale_factor: f64) -> i32 {
    let factor = if scale_factor.is_finite() && scale_factor > 0.0 { scale_factor } else { 1.0 };
    (f64::from(wanted) * factor).round() as i32
}

/// The factor Qt scales windows by, from its environment.
fn scale_factor() -> f64 {
    std::env::var("QT_SCALE_FACTOR").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(1.0)
}

/// Where the Island's top-left corner goes for its `edge` (`"top"` or
/// `"bottom"`) and `position` (`"left"`, `"center"` or `"right"`), kept
/// inside the area the bars leave.
pub(crate) fn target(monitor: Monitor, width: i32, height: i32, edge: &str, position: &str) -> (i32, i32) {
    let [left, top, right, bottom] = monitor.reserved;
    let area_x = monitor.x + left;
    let area_width = monitor.width - left - right;
    let x = match position {
        "left" => area_x + MARGIN,
        "right" => area_x + area_width - width - MARGIN,
        _ => area_x + (area_width - width) / 2,
    };
    let y = if edge == "bottom" { monitor.y + monitor.height - bottom - height } else { monitor.y + top };
    (x.max(monitor.x), y.max(monitor.y))
}

/// What is switched off or set for the window: Lua's property name, the
/// classic `setprop` name and the value for each.
const PLAIN: &[(&str, &str, &str)] = &[
    ("no_blur", "noblur", "1"),
    ("no_shadow", "noshadow", "1"),
    ("border_size", "bordersize", "0"),
    ("rounding", "rounding", "0"),
    ("no_anim", "noanim", "1"),
    ("no_dim", "nodim", "1"),
    ("opacity", "alpha", "1"),
];

/// Which way Hyprland takes commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Api {
    /// `hyprctl eval`, Hyprland's Lua.
    Lua,
    /// `hyprctl --batch` of the classic dispatchers.
    Classic,
}

/// The `hyprctl` arguments that float, pin, size and move the window.
pub(crate) fn commands(api: Api, client: &Client, x: i32, y: i32, width: i32, height: i32) -> Vec<String> {
    let a = &client.address;
    match api {
        Api::Lua => {
            let plain: String = PLAIN
                .iter()
                .map(|(prop, _, value)| {
                    format!(
                        "hl.dispatch(hl.dsp.window.set_prop({{ window = w, prop = '{prop}', value = '{value}' }})); "
                    )
                })
                .collect();
            vec![
                "eval".to_owned(),
                format!(
                    "local w = 'address:{a}'; \
                     hl.dispatch(hl.dsp.window.float({{ action = 'on', window = w }})); \
                     hl.dispatch(hl.dsp.window.pin({{ action = 'on', window = w }})); \
                     {plain}\
                     hl.dispatch(hl.dsp.window.resize({{ x = {width}, y = {height}, relative = false, window = w }})); \
                     hl.dispatch(hl.dsp.window.move({{ x = {x}, y = {y}, relative = false, window = w }}))"
                ),
            ]
        }
        Api::Classic => {
            let mut steps = Vec::new();
            if !client.floating {
                steps.push(format!("dispatch setfloating address:{a}"));
            }
            // `pin` toggles, so it is only sent when the window isn't pinned.
            if !client.pinned {
                steps.push(format!("dispatch pin address:{a}"));
            }
            steps.extend(PLAIN.iter().map(|(_, prop, value)| format!("setprop address:{a} {prop} {value}")));
            steps.push(format!("dispatch resizewindowpixel exact {width} {height},address:{a}"));
            steps.push(format!("dispatch movewindowpixel exact {x} {y},address:{a}"));
            vec!["--batch".to_owned(), steps.join(" ; ")]
        }
    }
}

fn hyprctl(args: &[&str]) -> Option<String> {
    let out = Command::new("hyprctl").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Whether this Hyprland takes Lua: only one that does has `eval`.
fn api() -> Api {
    static API: OnceLock<Api> = OnceLock::new();
    *API.get_or_init(|| match hyprctl(&["eval", "return 1"]) {
        Some(out) if out.trim() == "ok" => Api::Lua,
        _ => Api::Classic,
    })
}

/// Whether Hyprland took every command: it answers `ok` to each one, and `error: ...` or
/// the like to one it didn't, with `hyprctl` exiting 0 either way.
pub(crate) fn accepted(output: &str) -> bool {
    let mut lines = output.lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
    lines.peek().is_some() && lines.all(|l| l == "ok")
}

/// Why the Island couldn't be placed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    /// `hyprctl` isn't there or didn't answer.
    NoHyprctl,
    /// No Island window yet: it hasn't been mapped.
    NoWindow,
    /// Hyprland refused the commands.
    Refused,
}

/// Floats, pins and places the Island's window, laid out `width` by `height`
/// pixels. Blocks on `hyprctl`: keep it off the GUI thread.
fn place_now(title: &str, width: i32, height: i32, edge: &str, position: &str) -> Result<(), Error> {
    let factor = scale_factor();
    let (width, height) = (window_size(width, factor), window_size(height, factor));
    let clients = hyprctl(&["-j", "clients"]).ok_or(Error::NoHyprctl)?;
    let client = find_client(&clients, title, std::process::id()).ok_or(Error::NoWindow)?;
    let monitors = hyprctl(&["-j", "monitors"]).ok_or(Error::NoHyprctl)?;
    let monitor = find_monitor(&monitors, client.monitor).ok_or(Error::NoWindow)?;
    let (x, y) = target(monitor, width, height, edge, position);
    let args = commands(api(), &client, x, y, width, height);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = hyprctl(&args).ok_or(Error::NoHyprctl)?;
    if accepted(&output) {
        Ok(())
    } else {
        tracing::debug!(output = %output.trim(), "Hyprland refused the Nectar Island commands");
        Err(Error::Refused)
    }
}

/// Places the Island's window, on a thread of its own. The Island resizes in
/// bursts, so a request that a newer one has overtaken is dropped.
pub(crate) fn place_island(title: String, width: i32, height: i32, edge: String, position: String) {
    static LATEST: AtomicU64 = AtomicU64::new(0);
    static BUSY: Mutex<()> = Mutex::new(());
    let mine = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    tracing::debug!(%title, width, height, %edge, %position, "placing Nectar Island on Hyprland");
    std::thread::spawn(move || {
        let _turn = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if LATEST.load(Ordering::SeqCst) != mine {
            return;
        }
        // The window is mapped a moment after Qt shows it: look a few times.
        for attempt in 0..10 {
            match place_now(&title, width, height, &edge, &position) {
                Err(Error::NoWindow) if attempt < 9 => {
                    std::thread::sleep(std::time::Duration::from_millis(40));
                    if LATEST.load(Ordering::SeqCst) != mine {
                        return;
                    }
                }
                Err(e) => {
                    tracing::debug!(error = ?e, "couldn't place Nectar Island on Hyprland");
                    return;
                }
                Ok(()) => {
                    tracing::debug!("placed Nectar Island on Hyprland");
                    return;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENTS: &str = r#"[
        {"address":"0x55aa01","mapped":true,"hidden":false,"at":[82,32],"size":[906,1032],"workspace":{"id":4,"name":"4"},
         "floating":false,"monitor":0,"class":"nectarlink","title":"NectarLink","pinned":false,"pid":4242},
        {"address":"0x55aa02","mapped":true,"hidden":false,"at":[990,24],"size":[906,1032],"workspace":{"id":4,"name":"4"},
         "floating":true,"monitor":1,"class":"nectarlink","title":"Nectar Island - PiP","pinned":false,"pid":4242},
        {"address":"0x55aa03","mapped":true,"class":"kitty","title":"Nectar Island - PiP","floating":false,"monitor":0,"pinned":false,"pid":9},
        {"address":"0x55aa04","mapped":true,"class":"nectarlink","title":"Nectar Island - PiP","floating":false,"monitor":0,"pinned":false,"pid":777}
    ]"#;

    const MONITORS: &str = r#"[
        {"id":0,"name":"eDP-1","width":1920,"height":1080,"x":0,"y":0,"scale":1.0,"reserved":[60,10,10,10]},
        {"id":1,"name":"DP-1","width":3840,"height":2160,"x":1920,"y":-200,"scale":2.0,"reserved":[0,30,0,0]},
        {"id":2,"name":"DP-2","width":1920,"height":1080,"x":0,"y":1080,"scale":1.0,"transform":3,"reserved":[0,0,0,0]},
        {"id":3,"name":"DP-3","width":1920,"height":1080,"x":0,"y":0,"scale":1.0,"transform":2,"reserved":[0,0,0,0]}
    ]"#;

    #[test]
    fn finds_the_islands_own_window_by_class_and_title() {
        let island = find_client(CLIENTS, "Nectar Island - PiP", 4242).unwrap();
        assert_eq!(
            island,
            Client { address: "0x55aa02".to_owned(), monitor: 1, floating: true, pinned: false }
        );
        // The main window and another program's window with the same title aren't it.
        assert_eq!(find_client(CLIENTS, "NectarLink", 4242).unwrap().address, "0x55aa01");
        assert_eq!(find_client(CLIENTS, "Nectar Island", 4242).map(|c| c.address), None);
        assert_eq!(find_client("not json", "NectarLink", 4242), None);
        assert_eq!(find_client("{}", "NectarLink", 4242), None);
        // Another copy of the app has a window with the same class and title: each finds its own.
        assert_eq!(find_client(CLIENTS, "Nectar Island - PiP", 777).unwrap().address, "0x55aa04");
        assert_eq!(find_client(CLIENTS, "Nectar Island - PiP", 1), None);
    }

    #[test]
    fn an_unmapped_window_or_a_bad_address_is_ignored() {
        let unmapped = r#"[{"address":"0x1","mapped":false,"class":"nectarlink","title":"T","pid":5}]"#;
        assert_eq!(find_client(unmapped, "T", 5), None);
        let injected = r#"[{"address":"0x1'); os.exit() --","class":"nectarlink","title":"T","pid":5}]"#;
        assert_eq!(find_client(injected, "T", 5), None);
        assert!(is_address("0x55aa02"));
        assert!(!is_address("55aa02") && !is_address("0x") && !is_address("0xzz"));
    }

    #[test]
    fn monitors_are_in_logical_pixels() {
        assert_eq!(
            find_monitor(MONITORS, 0),
            Some(Monitor { x: 0, y: 0, width: 1920, height: 1080, reserved: [60, 10, 10, 10] })
        );
        let scaled = find_monitor(MONITORS, 1).unwrap();
        assert_eq!((scaled.x, scaled.y, scaled.width, scaled.height), (1920, -200, 1920, 1080));
        assert_eq!(find_monitor(MONITORS, 7), None);
    }

    #[test]
    fn only_ok_answers_count_as_taken() {
        assert!(accepted("ok"));
        assert!(accepted("ok\n"));
        assert!(accepted("ok\nok\nok"));
        assert!(!accepted(""));
        assert!(!accepted("error: attempt to index a nil value"));
        assert!(!accepted("ok\nerror: no such window"));
        assert!(!accepted("unknown request"));
    }

    #[test]
    fn a_monitor_turned_a_quarter_is_taller_than_it_is_wide() {
        // Portrait: Hyprland reports the 1920x1080 mode, the output is 1080x1920.
        let portrait = find_monitor(MONITORS, 2).unwrap();
        assert_eq!((portrait.width, portrait.height), (1080, 1920));
        // Centered on the 1080-wide output, and on it.
        let (x, _) = target(portrait, 400, 104, "top", "center");
        assert_eq!(x, (1080 - 400) / 2);
        let (x, _) = target(portrait, 400, 104, "top", "right");
        assert!(x + 400 <= 1080);
        // Turned half a way round, or not at all, keeps the mode's own size.
        let upside_down = find_monitor(MONITORS, 3).unwrap();
        assert_eq!((upside_down.width, upside_down.height), (1920, 1080));
    }

    #[test]
    fn places_the_island_inside_the_area_the_bars_leave() {
        let m = find_monitor(MONITORS, 0).unwrap();
        // Centered in 60..1910, below the top bar space.
        assert_eq!(target(m, 360, 48, "top", "center"), (60 + (1850 - 360) / 2, 10));
        assert_eq!(target(m, 360, 48, "top", "left"), (68, 10));
        assert_eq!(target(m, 360, 48, "top", "right"), (60 + 1850 - 360 - 8, 10));
        assert_eq!(target(m, 360, 48, "bottom", "center").1, 1080 - 10 - 48);
        // A card that grows keeps its center, so it moves left as it widens.
        let narrow = target(m, 200, 48, "top", "center").0;
        let wide = target(m, 400, 120, "top", "center").0;
        assert_eq!(narrow - wide, 100);
    }

    /// The window is as big as its Island size and App size make it, and its
    /// middle is the middle of the area the bars leave, for every combination.
    #[test]
    fn stays_centered_at_every_island_size_and_app_size() {
        let m = find_monitor(MONITORS, 0).unwrap();
        let [left, _, right, _] = m.reserved;
        let middle = f64::from(m.x + left) + f64::from(m.width - left - right) / 2.0;
        // Small, Normal and Large Island sizes, at the design size of 400 by 104.
        for island in [85, 100, 125] {
            for app in [1.0, 1.25, 1.5, 2.0] {
                let wanted_w = (400.0_f64 * f64::from(island) / 100.0).round() as i32;
                let wanted_h = (104.0_f64 * f64::from(island) / 100.0).round() as i32;
                let (w, h) = (window_size(wanted_w, app), window_size(wanted_h, app));
                let (x, y) = target(m, w, h, "top", "center");
                let center = f64::from(x) + f64::from(w) / 2.0;
                assert!(
                    (center - middle).abs() <= 0.5,
                    "island {island}% app {app}: centered at {center}, not {middle}"
                );
                assert_eq!(y, m.y + m.reserved[1], "island {island}% app {app} sits flush with the top");
                assert!(
                    x >= m.x && x + w <= m.x + m.width,
                    "island {island}% app {app} stays on the monitor"
                );
            }
        }
    }

    #[test]
    fn the_window_is_as_big_as_the_settings_make_it() {
        assert_eq!(window_size(340, 1.0), 340);
        assert_eq!(window_size(400, 1.0), 400);
        assert_eq!(window_size(500, 1.0), 500);
        assert_eq!(window_size(400, 1.25), 500);
        assert_eq!(window_size(104, 1.5), 156);
        // A factor that makes no sense is ignored.
        assert_eq!(window_size(400, 0.0), 400);
        assert_eq!(window_size(400, f64::NAN), 400);
        assert_eq!(window_size(400, -2.0), 400);
    }

    #[test]
    fn a_window_wider_than_the_monitor_stays_on_it() {
        let m = find_monitor(MONITORS, 0).unwrap();
        assert_eq!(target(m, 5000, 48, "top", "center").0, 0);
        let second = find_monitor(MONITORS, 1).unwrap();
        assert_eq!(target(second, 360, 48, "top", "center"), (1920 + (1920 - 360) / 2, -200 + 30));
    }

    #[test]
    fn lua_commands_float_pin_size_and_move_in_one_call() {
        let c = Client { address: "0x55aa02".to_owned(), monitor: 0, floating: false, pinned: false };
        let args = commands(Api::Lua, &c, 750, 18, 360, 48);
        assert_eq!(args[0], "eval");
        for want in [
            "'address:0x55aa02'",
            "hl.dsp.window.float({ action = 'on', window = w })",
            "hl.dsp.window.pin({ action = 'on', window = w })",
            "set_prop({ window = w, prop = 'no_blur', value = '1' })",
            "set_prop({ window = w, prop = 'no_shadow', value = '1' })",
            "set_prop({ window = w, prop = 'border_size', value = '0' })",
            "set_prop({ window = w, prop = 'rounding', value = '0' })",
            "set_prop({ window = w, prop = 'no_anim', value = '1' })",
            "set_prop({ window = w, prop = 'opacity', value = '1' })",
            "resize({ x = 360, y = 48, relative = false, window = w })",
            "move({ x = 750, y = 18, relative = false, window = w })",
        ] {
            assert!(args[1].contains(want), "missing {want} in {}", args[1]);
        }
    }

    #[test]
    fn classic_commands_only_toggle_what_isnt_set() {
        let mut c = Client { address: "0xab".to_owned(), monitor: 0, floating: false, pinned: false };
        let all = commands(Api::Classic, &c, 10, 20, 300, 40);
        assert_eq!(all[0], "--batch");
        assert_eq!(
            all[1],
            "dispatch setfloating address:0xab ; dispatch pin address:0xab ; \
             setprop address:0xab noblur 1 ; setprop address:0xab noshadow 1 ; setprop address:0xab bordersize 0 ; \
             setprop address:0xab rounding 0 ; setprop address:0xab noanim 1 ; setprop address:0xab nodim 1 ; \
             setprop address:0xab alpha 1 ; \
             dispatch resizewindowpixel exact 300 40,address:0xab ; dispatch movewindowpixel exact 10 20,address:0xab"
        );
        c.floating = true;
        c.pinned = true;
        let placed = commands(Api::Classic, &c, 10, 20, 300, 40);
        assert!(!placed[1].contains("setfloating") && !placed[1].contains("dispatch pin"));
        assert!(placed[1].contains("movewindowpixel exact 10 20"));
    }
}
