// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

#[uniffi::export]
impl NectarlinkNode {
    /// Opens this phone's screen stream to a PC that asked (after the user
    /// agreed).
    pub async fn mirror_open(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.mirror_open(id).await?))) }).await
    }

    /// `mirror_open`, or with `audio` `mirror_open_audio`, for the mirroring `session` with
    /// number `run` (`MirrorOptions.run`). Fails when the PC has stopped that one meanwhile.
    pub async fn mirror_open_run(
        &self,
        pc_id: String,
        session: u32,
        audio: bool,
        run: Option<u64>,
    ) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(
            async move { Ok(Arc::new(MirrorStream(node.mirror_open_run(id, session, audio, run).await?))) },
        )
        .await
    }

    /// Asks a paired phone or tablet for its screen (docs/protocol/mirror.md
    /// §10). Null once it asks its user: its picture then comes as a PC's
    /// does, and `PhoneScreenOver` says when it's over. Otherwise why nobody
    /// is asked there.
    pub async fn phone_screen_ask(&self, peer_id: String, max_size: u32) -> Result<Option<PhoneScreenEnd>> {
        let id = parse_id(&peer_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.phone_screen_ask(id, max_size).await?.map(Into::into)) }).await
    }

    /// Stops looking at that phone's screen, or waiting for it.
    pub async fn phone_screen_leave(&self, peer_id: String) -> Result<()> {
        let id = parse_id(&peer_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.phone_screen_leave(id).await;
            Ok(())
        })
        .await
    }

    /// A finger, a key or text for the phone shown here.
    pub async fn phone_screen_input(&self, peer_id: String, input: MirrorInputEvent) -> Result<()> {
        let id = parse_id(&peer_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.phone_screen_input(id, input.into()).await?) }).await
    }

    /// Someone on this phone answered question `ask`. True when a yes counts:
    /// ask Android for the capture then.
    pub async fn phone_screen_answer(&self, ask: u64, yes: bool) -> Result<bool> {
        let node = self.node.clone();
        self.run(async move { Ok(node.phone_screen_answer(ask, yes).await) }).await
    }

    /// Opens this phone's screen stream for `ask`, after its yes and Android's.
    pub async fn phone_screen_open(&self, ask: u64) -> Result<Arc<MirrorStream>> {
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.phone_screen_open(ask).await?))) }).await
    }

    /// Ends showing this phone's screen, or the question about it: `ask`, or
    /// whichever there is.
    pub fn phone_screen_end(&self, ask: Option<u64>, why: PhoneScreenStop) {
        self.node.phone_screen_end(ask, why.into());
    }

    /// Opens this phone's sound stream to a PC that asked for it with the
    /// screen.
    pub async fn mirror_open_audio(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.mirror_open_audio(id).await?))) }).await
    }

    /// The Elevated helper's taps and keys are refused by this phone (Xiaomi,
    /// until USB debugging (Security settings) is on): tells the PC showing
    /// mirroring `session`, so it can say what to turn on.
    pub async fn mirror_input_blocked(&self, pc_id: String, session: u32) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_notice(id, session, core::MIRROR_NOTICE_INPUT_BLOCKED).await.map_err(Into::into)
        })
        .await
    }

    /// `pc_id` asked for the app's Send in mirroring `session` and got a plain
    /// Enter, as Assist is off here: tells it, so it can say what to turn on.
    pub async fn mirror_send_needs_assist(&self, pc_id: String, session: u32) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_notice(id, session, core::MIRROR_NOTICE_SEND_NEEDS_ASSIST).await.map_err(Into::into)
        })
        .await
    }

    /// An Enter from `pc_id` in mirroring `session` left its text in a box with
    /// a Send button beside it: tells it, so it can ask whether Enter should send.
    pub async fn mirror_enter_by_send(&self, pc_id: String, session: u32) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_notice(id, session, core::MIRROR_NOTICE_ENTER_BY_SEND).await.map_err(Into::into)
        })
        .await
    }

    /// This phone's user has to say yes first: to `pc_id` typing here (session
    /// 0), or to its app window `session` (with its `run`), which nobody answered in time.
    pub async fn mirror_asks_first(&self, pc_id: String, session: u32, run: Option<u64>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_notice_run(id, session, core::MIRROR_NOTICE_ASKS_FIRST, run).await.map_err(Into::into)
        })
        .await
    }

    /// Nobody here can be asked about the app window `session` of `pc_id` now:
    /// this app's notifications are off.
    pub async fn mirror_cant_ask(&self, pc_id: String, session: u32, run: Option<u64>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_notice_run(id, session, core::MIRROR_NOTICE_CANT_ASK, run).await.map_err(Into::into)
        })
        .await
    }

    /// The screen `pc_id` waits for isn't shown, while something else is on
    /// between the two as session 0, which a stop would end.
    pub async fn mirror_declined(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            let run = node.mirror_given(id, core::MIRROR_SCREEN);
            node.mirror_notice_run(id, core::MIRROR_SCREEN, core::MIRROR_NOTICE_DECLINED, run)
                .await
                .map_err(Into::into)
        })
        .await
    }

    /// The screen or sound `pc_id` waits for doesn't come: it stops waiting. What this phone sees
    /// of that PC goes on, where both go by numbers.
    pub async fn mirror_refused(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_end_given(id, core::MIRROR_SCREEN).await;
            Ok(())
        })
        .await
    }

    /// This phone lit its own screen, which `pc_id` had turned off while it
    /// mirrors it, on the phone (#1424): tells that PC why, so it shows the
    /// screen on for the rest of this mirroring.
    pub async fn mirror_screen_lit(&self, pc_id: String, why: ScreenLit) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(
            async move { node.mirror_notice(id, core::MIRROR_SCREEN, why.code()).await.map_err(Into::into) },
        )
        .await
    }

    /// Tells a paired PC how loud to play this phone's sound (`0..=100`, #577):
    /// the phone's volume keys while its sound plays there.
    pub async fn mirror_volume(&self, pc_id: String, level: u8) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.mirror_volume(id, level).await?) }).await
    }

    /// Tells a paired PC that mirroring or remote keyboard input on `session` has stopped (`mirror.stop`).
    pub async fn mirror_stop(&self, pc_id: String, session: u32) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_stop(id, session).await;
            Ok(())
        })
        .await
    }

    /// Tells a paired PC that an app window (`session`) ended, and why when
    /// it's worth showing there (`mirror.stop` with `reason`: its app
    /// couldn't start). Over 300 bytes is cut short.
    pub async fn mirror_end(&self, pc_id: String, session: u32, reason: Option<String>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_end(id, session, reason).await;
            Ok(())
        })
        .await
    }

    /// `mirror_end` for the app window's mirroring with number `run` (`MirrorOptions.run`): the
    /// PC keeps a window that it has started over since.
    pub async fn mirror_end_run(
        &self,
        pc_id: String,
        session: u32,
        run: Option<u64>,
        reason: Option<String>,
    ) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_end_run(id, session, run, reason).await;
            Ok(())
        })
        .await
    }

    /// Stops the screen, webcam or player of a paired PC that `start_pc_mirror` asked for last.
    /// What the PC sees and hears of this phone goes on, where both go by numbers.
    pub async fn stop_pc_mirror(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_stop_asked(id, core::MIRROR_SCREEN).await;
            Ok(())
        })
        .await
    }

    /// Asks a paired PC to stream its screen to this phone (`mirror.start`, `session == 0`),
    /// or with `watch`, what that PC player plays, with its sound (Play on phone, after the
    /// PC offered it). With `sound` (Sound on phone), the PC's sound comes with its screen,
    /// from a PC that offers `mirror.capture.sound`; any other sends the screen alone.
    /// With `camera`, the PC's webcam instead of its screen, from a PC that offers
    /// `mirror.camera` (view only, no sound).
    #[allow(clippy::too_many_arguments)]
    pub async fn start_pc_mirror(
        &self,
        pc_id: String,
        max_size: u32,
        fps: u32,
        bitrate: u32,
        watch: Option<String>,
        display: Option<u32>,
        sound: bool,
        window: Option<String>,
        camera: bool,
    ) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        let options = core::MirrorStart {
            max_size,
            fps,
            bitrate,
            audio: !camera && (watch.is_some() || sound),
            session: core::MIRROR_SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch,
            sound_only: false,
            display,
            app_user: None,
            window,
            no_prompt: false,
            notification_key: None,
            camera,
            monitor: None,
            continue_open: false,
            run: None,
        };
        self.run(async move { Ok(node.mirror_start(id, options).await?) }).await
    }

    /// Asks a paired PC that offers `mirror.monitor.phone` to make this device a monitor of its
    /// own, `width` by `height` pixels, and to stream that one (`mirror.start` with `monitor`).
    /// Asked again with another size, as after the device turned, it changes to that.
    /// `Unsupported` for any other PC, which would show a screen it already has.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_pc_monitor(
        &self,
        pc_id: String,
        max_size: u32,
        fps: u32,
        bitrate: u32,
        sound: bool,
        width: u32,
        height: u32,
    ) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        let options = core::MirrorStart {
            max_size,
            fps,
            bitrate,
            audio: sound,
            session: core::MIRROR_SCREEN,
            app: None,
            stay_awake: false,
            screen_off: false,
            watch: None,
            sound_only: false,
            display: None,
            app_user: None,
            window: None,
            no_prompt: false,
            notification_key: None,
            camera: false,
            monitor: Some(core::MirrorMonitor { width, height }),
            continue_open: false,
            run: None,
        };
        self.run(async move { Ok(node.mirror_start(id, options).await?) }).await
    }

    pub async fn pc_windows(&self, pc_id: String) -> Result<Vec<PcWindow>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            Ok(node
                .mirror_windows(id)
                .await?
                .into_iter()
                .map(|w| PcWindow { id: w.id, title: w.title, preview: w.preview })
                .collect())
        })
        .await
    }

    /// A paired PC's screens, the main one first, to pick the one to view;
    /// empty from a PC that only shares its main one (#442).
    pub async fn pc_displays(&self, pc_id: String, want_previews: bool) -> Result<Vec<PcDisplay>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            Ok(node
                .mirror_displays_with_previews(id, want_previews)
                .await?
                .into_iter()
                .enumerate()
                .map(|(index, d)| PcDisplay {
                    number: d.shown_number(index),
                    name: d.name,
                    id: d.id,
                    width: d.width,
                    height: d.height,
                    primary: d.primary,
                    preview: d.preview,
                })
                .collect())
        })
        .await
    }

    /// Asks a paired PC for a fresh keyframe on its screen stream (`mirror.keyframe`).
    pub async fn request_pc_mirror_keyframe(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mirror_keyframe(id, core::MIRROR_SCREEN).await;
            Ok(())
        })
        .await
    }

    /// Sends touch, scroll, key, or text input to a paired PC's mirrored screen (`mirror.input`).
    pub async fn send_pc_mirror_input(&self, pc_id: String, input: MirrorInputEvent) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        let input: core::MirrorInput = input.into();
        self.run(async move { Ok(node.mirror_input(id, core::MIRROR_SCREEN, input).await?) }).await
    }

    /// Sends this phone's stylus to a paired PC whose screen it views, as
    /// that PC's pen tablet (`mirror.pen`): `samples` oldest first. Returns
    /// without waiting for the network, so the app can call it for every pen
    /// event as it comes, in order. `Unsupported` for a PC without `mirror.pen`.
    pub fn send_pc_mirror_pen(&self, pc_id: String, samples: Vec<PenSample>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let samples: Vec<core::PenSample> = samples.into_iter().map(Into::into).collect();
        Ok(self.node.mirror_pen(id, &samples)?)
    }

    /// Preferred webcam codecs accepted by the connected PC, with H.264 as fallback.
    pub fn webcam_codecs(&self, pc_id: String) -> Result<Vec<String>> {
        Ok(self.node.webcam_codecs(parse_id(&pc_id)?)?)
    }

    /// Screen codecs accepted by the connected receiver, with H.264 fallback.
    pub fn mirror_codecs(&self, pc_id: String) -> Result<Vec<String>> {
        Ok(self.node.mirror_codecs(parse_id(&pc_id)?)?)
    }

    /// Opens this phone's camera stream to a paired PC (`docs/protocol/webcam.md`).
    pub async fn webcam_open(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.webcam_open(id).await?))) }).await
    }

    /// Opens this phone's microphone stream to a paired PC (`docs/protocol/mic.md`):
    /// a config packet (`mirror_audio_config`) first, then 16-bit PCM.
    pub async fn mic_open(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.mic_open(id).await?))) }).await
    }

    /// Opens the call's other party to a paired PC (`call.audio`, `downlink`):
    /// a config packet (`mirror_audio_config(16000, 1)`) first, then 16-bit PCM.
    pub async fn call_audio_open(&self, pc_id: String) -> Result<Arc<MirrorStream>> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(Arc::new(MirrorStream(node.call_audio_open(id, false).await?))) }).await
    }

    /// Gives the call's sound back to the phone and tells the PC.
    pub async fn call_audio_stop(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.call_audio_stop(id).await;
            Ok(())
        })
        .await
    }

    /// The phone's system stopped letting it reach the call's sound while the
    /// call went on: the sound is back on the phone, and the PC is told why.
    /// `detail` is what the phone saw of it (which way failed and how), for
    /// both devices' logs.
    pub async fn call_audio_lost(&self, pc_id: String, detail: Option<String>) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.call_audio_lost(id, detail).await;
            Ok(())
        })
        .await
    }

    /// Stops this phone's microphone stream to a paired PC and tells the PC.
    pub async fn mic_stop(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.mic_stop(id).await;
            Ok(())
        })
        .await
    }

    /// Stops this phone's webcam stream to a paired PC and tells the PC.
    pub async fn webcam_stop(&self, pc_id: String) -> Result<()> {
        let id = parse_id(&pc_id)?;
        let node = self.node.clone();
        self.run(async move {
            node.webcam_stop(id).await;
            Ok(())
        })
        .await
    }

    // ---- Continuity Camera ----

    /// Sends a captured photo or scanned document from this phone to a requesting PC.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_camera_capture_result(
        &self,
        pc_id: String,
        request_id: String,
        mode: String,
        file_name: String,
        mime: String,
        width: u32,
        height: u32,
        data: Vec<u8>,
    ) -> Result<()> {
        let peer = parse_id(&pc_id)?;
        let mode = match mode.as_str() {
            "photo" => core::CameraCaptureMode::Photo,
            "scan" => core::CameraCaptureMode::Scan,
            other => {
                return Err(NectarlinkError::Internal { reason: format!("unknown capture mode {other:?}") });
            }
        };
        let meta = core::CameraCaptureResultMeta {
            request_id,
            mode,
            file_name,
            mime,
            size: data.len() as u64,
            width,
            height,
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.send_camera_capture_result(peer, meta, data).await?) }).await
    }

    /// Cancels an in-flight Continuity Camera capture request on either side.
    pub async fn cancel_camera_capture(
        &self,
        peer_id: String,
        request_id: String,
        reason: Option<String>,
    ) -> Result<()> {
        let peer = parse_id(&peer_id)?;
        let node = self.node.clone();
        self.run(async move { Ok(node.cancel_camera_capture(peer, request_id, reason).await?) }).await
    }

    /// Requests a Continuity Camera capture (`mode` is `"photo"` or `"scan"`) from a paired phone.
    pub async fn request_camera_capture(
        &self,
        peer_id: String,
        request_id: String,
        mode: String,
    ) -> Result<()> {
        let peer = parse_id(&peer_id)?;
        let mode = match mode.as_str() {
            "photo" => core::CameraCaptureMode::Photo,
            "scan" => core::CameraCaptureMode::Scan,
            other => {
                return Err(NectarlinkError::Internal { reason: format!("unknown capture mode {other:?}") });
            }
        };
        let node = self.node.clone();
        self.run(async move { Ok(node.request_camera_capture(peer, request_id, mode).await?) }).await
    }
}
