// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! How this PC goes quiet while a phone plays its sound (#1909).
//!
//! PipeWire takes what's recorded from an output before its volume and mute, so
//! muting it is enough (`crate::pc_mute`), unless an output is set up to apply
//! them (`monitor.channel-volumes`, as virtual ones are). PulseAudio takes it
//! after them: a muted output records as silence. There the sound goes to an
//! output of NectarLink's own instead, which plays nowhere and is recorded.
//!
//! That one is taken away again by a small shell that waits for NectarLink to
//! let go of a pipe, so it also goes when NectarLink crashes or is killed.

use std::{
    process::{Child, Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

/// The name of NectarLink's own output.
pub const NAME: &str = "nectarlink_phone";

/// How often apps that play past it are looked for.
const GATHER_EVERY: Duration = Duration::from_secs(2);

/// Waits for its input to end, then makes the output from before (`$2`) the
/// default again, unless another one than ours (`$1`) was chosen meanwhile, and
/// takes ours (module `$3`) away. What still plays there moves to the default.
/// Signals don't stop it: a service that ends gets them along with NectarLink.
const PUT_BACK: &str = r#"trap '' TERM HUP INT
cat >/dev/null
[ "$(pactl get-default-sink)" = "$1" ] && pactl set-default-sink "$2"
pactl unload-module "$3""#;

/// How to keep an output quiet and still record what it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Muting it: what's recorded keeps its sound.
    Mute,
    /// Playing into [`OwnOutput`] instead.
    OwnOutput,
    /// Neither works: it stays as it is.
    Leave,
}

fn pactl(args: &[&str]) -> Option<String> {
    super::run_cmd_timeout("pactl", args, Duration::from_secs(1))
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The output that's the default now; `None` when `pactl` can't say (before 15).
pub fn default_sink() -> Option<String> {
    pactl(&["get-default-sink"])
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty() && !name.starts_with('-') && !name.starts_with('@'))
}

/// The way for `sink`, the default output.
pub fn way(sink: Option<&str>) -> Way {
    match pactl(&["info"]) {
        Some(info) => way_from(&info, sink, || pactl(&["list", "sinks"])),
        // PipeWire without PulseAudio's tools.
        None if super::audio::speaker_state().is_some() => Way::Mute,
        None => Way::Leave,
    }
}

fn way_from(info: &str, sink: Option<&str>, sinks: impl Fn() -> Option<String>) -> Way {
    let server = info.lines().find_map(|line| line.trim().strip_prefix("Server Name:")).unwrap_or_default();
    let pipewire = server.contains("PipeWire");
    match sink {
        // A leftover of ours, about to go.
        Some(NAME) => Way::Leave,
        Some(_) if !pipewire => Way::OwnOutput,
        Some(sink) if sinks().is_some_and(|sinks| records_after_mute(&sinks, sink)) => Way::Leave,
        _ if pipewire => Way::Mute,
        _ => Way::Leave,
    }
}

/// Whether `pactl list sinks` says that what's recorded from `sink` goes
/// through its volume and mute.
fn records_after_mute(sinks: &str, sink: &str) -> bool {
    let mut this = false;
    for line in sinks.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("Name:") {
            this = name.trim() == sink;
        } else if this && line == r#"monitor.channel-volumes = "true""# {
            return true;
        }
    }
    false
}

/// The names in `pactl list short sinks`.
fn sink_names(short: &str) -> Vec<String> {
    short.lines().filter_map(|line| line.split('\t').nth(1)).map(str::to_owned).collect()
}

/// The IDs in `pactl list short sink-inputs` of what plays on `sink`.
fn playing_on<'a>(short_sinks: &str, short_inputs: &'a str, sink: &str) -> Vec<&'a str> {
    let number = short_sinks.lines().find_map(|line| {
        let mut fields = line.split('\t');
        let number = fields.next()?;
        (fields.next()? == sink).then_some(number)
    });
    let Some(number) = number else { return Vec::new() };
    short_inputs
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let input = fields.next()?;
            (fields.next()? == number).then_some(input)
        })
        .collect()
}

/// Moves what plays on `sink` to ours. Most apps follow the default output by
/// themselves, but one the user once moved by hand stays where it was put.
fn gather(sink: &str) {
    let Some(inputs) = pactl(&["list", "short", "sink-inputs"]).filter(|inputs| !inputs.trim().is_empty())
    else {
        return;
    };
    let Some(sinks) = pactl(&["list", "short", "sinks"]) else { return };
    for input in playing_on(&sinks, &inputs, sink) {
        let _ = pactl(&["move-sink-input", input, NAME]);
    }
}

/// NectarLink's own output as the default one, until dropped.
#[derive(Debug)]
pub struct OwnOutput {
    /// Runs [`PUT_BACK`] once its input is closed.
    put_back: Child,
    /// The outputs there were when it came.
    others: Vec<String>,
    /// Ends the thread that gathers when dropped.
    gathering: Option<Sender<()>>,
}

impl OwnOutput {
    /// Takes the sound that plays on `sink`, the default output, off it.
    /// `None` when that doesn't work; everything is as it was then.
    pub fn take(sink: &str) -> Option<OwnOutput> {
        let others = sink_names(&pactl(&["list", "short", "sinks"])?);
        if others.iter().any(|name| name == NAME) {
            return None;
        }
        let name = format!("sink_name={NAME}");
        let module = pactl(&[
            "load-module",
            "module-null-sink",
            &name,
            "rate=48000",
            "channels=2",
            "sink_properties=device.description=NectarLink",
        ])?;
        let module = module.trim();
        let put_back = Command::new("sh")
            .args(["-c", PUT_BACK, "sh", NAME, sink, module])
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let put_back = match put_back {
            Ok(child) => child,
            Err(e) => {
                tracing::info!(error = %e, "can't look after an output of NectarLink's own");
                let _ = pactl(&["unload-module", module]);
                return None;
            }
        };
        let mut own = OwnOutput { put_back, others, gathering: None };
        // PulseAudio remembers the volume and mute of an output by its name.
        let _ = pactl(&["set-sink-volume", NAME, "100%"]);
        let _ = pactl(&["set-sink-mute", NAME, "0"]);
        // Dropped on failure, which takes it away again.
        pactl(&["set-default-sink", NAME])?;
        let (end, ended) = mpsc::channel::<()>();
        let sink = sink.to_owned();
        nectarlink_core::threads::spawn("phone-output", move || {
            loop {
                gather(&sink);
                if !matches!(ended.recv_timeout(GATHER_EVERY), Err(RecvTimeoutError::Timeout)) {
                    return;
                }
            }
        });
        own.gathering = Some(end);
        tracing::info!("this PC plays into an output of its own while a phone plays its sound");
        Some(own)
    }

    /// Whether `sink`, the default one now, was there to choose all along:
    /// then someone chose it, rather than plugged it in.
    pub fn was_chosen(&self, sink: &str) -> bool {
        self.others.iter().any(|name| name == sink)
    }
}

impl Drop for OwnOutput {
    fn drop(&mut self) {
        drop(self.gathering.take());
        drop(self.put_back.stdin.take());
        // The default output is asked for next, so it's waited for, but not
        // for long: a sound server that hangs mustn't hold NectarLink up.
        let since = Instant::now();
        while matches!(self.put_back.try_wait(), Ok(None)) && since.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PULSE: &str =
        "Server String: /run/user/1000/pulse/native\nServer Name: pulseaudio\nServer Version: 15.99.1\n";
    const PIPEWIRE: &str = "Server Name: PulseAudio (on PipeWire 1.4.9)\nServer Version: 15.0.0\n";
    const SINKS: &str = "Sink #50\n\tState: RUNNING\n\tName: speakers\n\tProperties:\n\t\tdevice.api = \"alsa\"\n\
        Sink #51\n\tName: virtual\n\tProperties:\n\t\tmonitor.channel-volumes = \"true\"\n";

    #[test]
    fn a_mute_only_where_the_recording_keeps_its_sound() {
        let sinks = || Some(SINKS.to_owned());
        assert_eq!(way_from(PIPEWIRE, Some("speakers"), sinks), Way::Mute);
        assert_eq!(way_from(PIPEWIRE, Some("virtual"), sinks), Way::Leave);
        assert_eq!(way_from(PIPEWIRE, None, sinks), Way::Mute);
        assert_eq!(way_from(PULSE, Some("speakers"), sinks), Way::OwnOutput);
        assert_eq!(way_from(PULSE, None, sinks), Way::Leave, "which output isn't known");
        assert_eq!(way_from(PULSE, Some(NAME), sinks), Way::Leave, "never one on top of another");
    }

    #[test]
    fn only_what_plays_on_the_speakers_is_moved() {
        let sinks = "1\tspeakers\tmodule-alsa-card.c\ts16le 2ch 48000Hz\tRUNNING\n\
            11\thdmi\tmodule-alsa-card.c\ts16le 2ch 48000Hz\tIDLE\n";
        let inputs = "40\t1\t90\tprotocol-native.c\tfloat32le 2ch 48000Hz\n\
            41\t11\t91\tprotocol-native.c\tfloat32le 2ch 48000Hz\n\
            42\t1\t92\tprotocol-native.c\ts16le 2ch 44100Hz\n";
        assert_eq!(sink_names(sinks), ["speakers", "hdmi"]);
        assert_eq!(playing_on(sinks, inputs, "speakers"), ["40", "42"]);
        assert!(playing_on(sinks, inputs, "gone").is_empty());
    }

    /// Takes the sound for real, then lets go as a crash does: needs PulseAudio
    /// 15 or later running, and changes the default output for a moment.
    #[test]
    #[ignore = "needs a PulseAudio server"]
    fn the_output_from_before_is_the_default_again() {
        let before = default_sink().expect("a default output");
        assert_eq!(way(Some(&before)), Way::OwnOutput, "a PulseAudio server");
        let own = OwnOutput::take(&before).expect("an output of our own");
        assert_eq!(default_sink().as_deref(), Some(NAME));
        assert!(own.was_chosen(&before));
        drop(own);
        assert_eq!(default_sink(), Some(before));
        assert!(!sink_names(&pactl(&["list", "short", "sinks"]).unwrap()).iter().any(|name| name == NAME));
    }
}
