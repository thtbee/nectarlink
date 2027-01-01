// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! `VideoPlayer`: the phone's video playing in the Photos viewer
//! (`crate::video_player`). Its pictures show in a `VideoView` of `stream`.

use std::pin::Pin;

use cxx_qt::Threading;
use cxx_qt_lib::QString;

use crate::{state::Changes, video_player};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// The gallery item that's open, or "".
        #[qproperty(QString, item)]
        #[qproperty(QString, stream)]
        /// "opening", "waiting", "playing", "paused", "ended", "failed", or "".
        #[qproperty(QString, phase)]
        /// Why it failed: "offline", "away", "denied", "busy", "missing",
        /// "changed", "card", "decoder", "hevc" or "format".
        #[qproperty(QString, problem)]
        /// The video plays faster than the phone's connection brings it.
        #[qproperty(bool, slow)]
        /// Where it is and how long it lasts, in milliseconds.
        #[qproperty(f64, position)]
        #[qproperty(f64, duration)]
        /// Quarter turns clockwise to show the pictures upright.
        #[qproperty(i32, turns)]
        #[qproperty(bool, has_sound, cxx_name = "hasSound")]
        /// 0 to 1.
        #[qproperty(f64, volume)]
        #[qproperty(bool, muted)]
        type VideoPlayer = super::VideoPlayerRust;
    }

    impl cxx_qt::Threading for VideoPlayer {}
    impl cxx_qt::Initialize for VideoPlayer {}

    unsafe extern "RustQt" {
        /// Whether this video of the phone in Photos can play here. Older
        /// phones send whole files only.
        #[qinvokable]
        #[cxx_name = "canPlay"]
        fn can_play(self: &VideoPlayer, item: &QString) -> bool;
        #[qinvokable]
        fn open(self: &VideoPlayer, item: &QString);
        /// Plays on or pauses; starts over at the end, and tries again after
        /// it failed.
        #[qinvokable]
        fn toggle(self: &VideoPlayer);
        #[qinvokable]
        fn pause(self: &VideoPlayer);
        #[qinvokable]
        fn seek(self: &VideoPlayer, to: f64);
        #[qinvokable]
        #[cxx_name = "changeVolume"]
        fn change_volume(self: &VideoPlayer, volume: f64);
        #[qinvokable]
        fn mute(self: &VideoPlayer, muted: bool);
        #[qinvokable]
        fn close(self: &VideoPlayer);
    }
}

#[derive(Default)]
pub struct VideoPlayerRust {
    item: QString,
    stream: QString,
    phase: QString,
    problem: QString,
    slow: bool,
    position: f64,
    duration: f64,
    turns: i32,
    has_sound: bool,
    volume: f64,
    muted: bool,
}

impl cxx_qt::Initialize for qobject::VideoPlayer {
    fn initialize(self: Pin<&mut Self>) {
        let _step = crate::open_steps::step("VideoPlayer");
        super::subscribe(self.qt_thread(), Changes::VIDEO, Self::update_view);
        self.update_view();
    }
}

impl qobject::VideoPlayer {
    fn update_view(mut self: Pin<&mut Self>) {
        let view = video_player::view();
        // The stream before the item: a view made for it finds it there.
        self.as_mut().set_stream(QString::from(&view.stream));
        self.as_mut().set_turns(view.turns);
        self.as_mut().set_duration(view.duration_ms);
        self.as_mut().set_position(view.position_ms);
        self.as_mut().set_has_sound(view.has_sound);
        self.as_mut().set_volume(f64::from(view.volume));
        self.as_mut().set_muted(view.muted);
        self.as_mut().set_slow(view.slow);
        self.as_mut().set_problem(QString::from(view.problem));
        self.as_mut().set_phase(QString::from(view.phase));
        self.set_item(QString::from(&view.item));
    }

    pub fn can_play(&self, item: &QString) -> bool {
        video_player::can_play(&item.to_string())
    }

    pub fn open(&self, item: &QString) {
        video_player::open(&item.to_string());
    }

    pub fn toggle(&self) {
        video_player::toggle();
    }

    pub fn pause(&self) {
        video_player::pause();
    }

    pub fn seek(&self, to: f64) {
        video_player::seek(to);
    }

    pub fn change_volume(&self, volume: f64) {
        video_player::set_volume(volume as f32);
    }

    pub fn mute(&self, muted: bool) {
        video_player::set_muted(muted);
    }

    pub fn close(&self) {
        video_player::close();
    }
}
