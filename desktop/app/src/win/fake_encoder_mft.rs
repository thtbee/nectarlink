// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A fake asynchronous H.264 encoder MFT for tests. It keeps Microsoft's
//! rules for asynchronous MFTs the way vendor encoders (Intel, AMD) do, and
//! notes every call that breaks them:
//!
//! - nothing works until the client sets `MF_TRANSFORM_ASYNC_UNLOCK`;
//! - `ProcessInput` only once per `METransformNeedInput` the client has
//!   received, else `MF_E_NOTACCEPTING`;
//! - `ProcessOutput` only once per `METransformHaveOutput` the client has
//!   received, else `E_UNEXPECTED`;
//! - it can want several inputs before its first output (`depth`), and can
//!   answer its first `ProcessOutput` with `MF_E_TRANSFORM_STREAM_CHANGE`,
//!   which uses up that event: the output comes with the next one.
//!
//! It can also ask for several frames at once, refuse a frame it asked for,
//! give empty outputs, announce outputs late, report an error event, lose
//! its first keyframe to a stream change, and keep frames' textures after
//! letting go of their samples, as vendor encoders have been seen to.
//!
//! A late output is worked on on its own thread, as NVIDIA's encoders work
//! on a frame on a Media Foundation work queue thread, and being shut down
//! or released while that work is still going is noted too (#1449). A
//! drain completes only once it's all done.
//!
//! None of it needs a GPU, so the encoder driver in `pc_mirror` can be
//! tested against the behaviour of hardware this PC doesn't have.

#![allow(unsafe_code)]

use std::{
    collections::VecDeque,
    mem::ManuallyDrop,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, E_UNEXPECTED},
        Graphics::Direct3D11::ID3D11Texture2D,
        Media::MediaFoundation::{
            CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
            CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
            CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, ICodecAPI_Impl,
            IMFAsyncCallback, IMFAsyncResult, IMFAttributes, IMFDXGIBuffer, IMFMediaBuffer, IMFMediaEvent,
            IMFMediaEventGenerator, IMFMediaEventGenerator_Impl, IMFMediaEventQueue, IMFMediaType, IMFSample,
            IMFShutdown, IMFShutdown_Impl, IMFTransform, IMFTransform_Impl,
            MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS, MEError, METransformDrainComplete, METransformHaveOutput,
            METransformNeedInput, MF_E_INVALIDSTREAMNUMBER, MF_E_NO_MORE_TYPES, MF_E_NOTACCEPTING,
            MF_E_SHUTDOWN, MF_E_TRANSFORM_ASYNC_LOCKED, MF_E_TRANSFORM_STREAM_CHANGE,
            MF_E_TRANSFORM_TYPE_NOT_SET, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_MPEG_SEQUENCE_HEADER,
            MF_MT_SUBTYPE, MF_SA_D3D11_AWARE, MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK,
            MFCreateAttributes, MFCreateEventQueue, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
            MFMediaType_Video, MFSHUTDOWN_COMPLETED, MFSHUTDOWN_STATUS, MFSampleExtension_CleanPoint,
            MFT_INPUT_STREAM_INFO, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_COMMAND_FLUSH,
            MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_END_STREAMING,
            MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_TYPE, MFT_OUTPUT_DATA_BUFFER,
            MFT_OUTPUT_DATA_BUFFER_FORMAT_CHANGE, MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES,
            MFT_OUTPUT_STREAM_INFO, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFVideoFormat_H264,
        },
        System::{Com::StructuredStorage::PROPVARIANT, Variant::VARIANT},
    },
    core::{GUID, HRESULT, IUnknown, Interface, Ref, implement},
};

/// SPS and PPS for the stream, as an encoder puts them in the media type.
pub const SEQUENCE_HEADER: &[u8] =
    &[0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1e, 0xda, 0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80];
const IDR: &[u8] = &[0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00, 0x33];
const P_FRAME: &[u8] = &[0, 0, 0, 1, 0x41, 0x9a, 0x02, 0x04];

/// How the fake behaves.
#[derive(Clone, Copy, Debug)]
pub struct FakeConfig {
    /// Inputs it takes before the first output: 1 for an encoder that answers
    /// each frame at once (NVIDIA's do), more for one that buffers.
    pub depth: u32,
    /// Answers the first `ProcessOutput` with `MF_E_TRANSFORM_STREAM_CHANGE`
    /// and puts the sequence header in the new output type.
    pub stream_change: bool,
    /// Allocates its own output samples (`MFT_OUTPUT_STREAM_PROVIDES_SAMPLES`).
    pub provides_samples: bool,
    /// Can allocate them, or fill the client's (`MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES`).
    pub can_provide: bool,
    /// The output buffer alignment it asks for, in bytes.
    pub alignment: u32,
    /// Keeps the last this many input samples, as an encoder that still reads
    /// a frame while it takes the next ones.
    pub hold: usize,
    /// Keeps the textures of the last this many GPU frames but lets go of
    /// their samples and buffers at once: still reading frames it released.
    pub keep_textures: usize,
    /// Frames it asks for at the start (Intel's ask for several).
    pub need_burst: u32,
    /// Refuses this many of the frames it asked for (`MF_E_NOTACCEPTING`),
    /// the first ones. A refused request is used up.
    pub refuse_first: u32,
    /// Asks for another frame after refusing one, instead of with the next
    /// frame it takes.
    pub ask_after_refusal: bool,
    /// Its outputs are empty for this long after the first frame went in,
    /// as frames skipped on a still screen.
    pub empty_for: Duration,
    /// Announces each output this long after its frame went in.
    pub output_delay: Duration,
    /// Sends an `MEError` event after this many frames.
    pub error_after: Option<u32>,
    /// Every `ProcessOutput` fails, as after its GPU device was lost.
    pub fail_outputs: bool,
    /// The stream change loses the first keyframe: frames after it are
    /// P-frames until a keyframe is asked for.
    pub drop_idr_on_change: bool,
    /// The frame the stream change comes at (0: the first output).
    pub stream_change_at: u64,
    /// Outputs between a keyframe being asked for and the keyframe.
    pub keyframe_after: u32,
    /// Takes requests for a keyframe and does nothing with them.
    pub ignore_keyframe_requests: bool,
    /// The screen goes still this long after the first frame went in: its
    /// outputs are empty from then on, but for a keyframe asked for.
    pub still_after: Option<Duration>,
}

impl Default for FakeConfig {
    fn default() -> Self {
        Self {
            depth: 1,
            stream_change: false,
            provides_samples: true,
            can_provide: false,
            alignment: 0,
            hold: 0,
            keep_textures: 0,
            need_burst: 1,
            refuse_first: 0,
            ask_after_refusal: false,
            empty_for: Duration::ZERO,
            output_delay: Duration::ZERO,
            error_after: None,
            fail_outputs: false,
            drop_idr_on_change: false,
            stream_change_at: 0,
            keyframe_after: 0,
            ignore_keyframe_requests: false,
            still_after: None,
        }
    }
}

/// What a fake saw, for the test to check. Shared with the test, so it can
/// be read after the encoder is gone.
#[derive(Debug, Default)]
pub struct FakeLog {
    /// Calls in order: `SetOutputType`, `SetInputType`, `codecapi:<name>`,
    /// the messages `end_of_stream`, `drain`, `flush` and `end_streaming`,
    /// `drain_complete` when it sent that, `shutdown`, `released` when the
    /// last reference went, and `stream_change` when it answered with one.
    pub calls: Vec<String>,
    /// Broken async MFT rules.
    pub violations: Vec<&'static str>,
    pub inputs: u32,
    pub outputs: u32,
    pub need_inputs_sent: u32,
    pub have_outputs_sent: u32,
    pub stream_changes: u32,
    /// Outputs written into a sample the client passed.
    pub client_samples: u32,
    pub shutdowns: u32,
    /// How many input samples it holds now.
    pub held: usize,
    /// The texture behind each GPU frame that went in.
    pub input_textures: Vec<usize>,
    pub refused: u32,
    pub empty_outputs: u32,
    /// Outputs that were keyframes.
    pub keyframes: u32,
    /// The frame the stream changed at.
    pub changed_at: Option<u64>,
    /// The thread its last reference was released on.
    pub released_on: Option<std::thread::ThreadId>,
}

struct State {
    need_input_credits: u32,
    have_output_credits: u32,
    /// Inputs taken that no output has come out for yet.
    buffered: u32,
    changed: bool,
    shut_down: bool,
    /// Since `MFT_MESSAGE_NOTIFY_END_OF_STREAM`, until the next start.
    ended: bool,
    frame: u64,
    output_type: Option<IMFMediaType>,
    input_type: Option<IMFMediaType>,
    held: VecDeque<IMFSample>,
    kept_textures: VecDeque<ID3D11Texture2D>,
    /// A keyframe was asked for: outputs to go before it.
    keyframe_in: Option<u32>,
    first_input: Option<Instant>,
    refused: u32,
    empty: u32,
}

/// The event queue, for the thread that announces outputs late. Media
/// Foundation's event queues may be used from any thread.
struct QueueRef(IMFMediaEventQueue);

// SAFETY: IMFMediaEventQueue is free-threaded.
unsafe impl Send for QueueRef {}

#[implement(IMFTransform, IMFMediaEventGenerator, IMFShutdown, ICodecAPI)]
pub struct FakeEncoder {
    config: FakeConfig,
    log: Arc<Mutex<FakeLog>>,
    state: Mutex<State>,
    queue: IMFMediaEventQueue,
    attributes: IMFAttributes,
    /// Late outputs still being worked on on their own threads.
    in_flight: Arc<AtomicU32>,
}

// SAFETY: windows 0.100+ no longer marks COM interfaces `Send` or `Sync`.
// `queue` (`MFCreateEventQueue`) and `attributes` (`MFCreateAttributes`) are
// free-threaded Media Foundation objects, safe to call from several threads at
// once. The media types, samples and textures in `state` are only reached
// through its `Mutex`, one thread at a time. `QueueRef` above rests on the same
// fact about the event queue.
unsafe impl Send for FakeEncoder {}
unsafe impl Sync for FakeEncoder {}

impl std::fmt::Debug for FakeEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeEncoder").field("config", &self.config).finish_non_exhaustive()
    }
}

impl FakeEncoder {
    /// A new fake and the log it writes to. Media Foundation must be started.
    pub fn create(config: FakeConfig) -> (IMFTransform, Arc<Mutex<FakeLog>>) {
        Self::create_with_log(config, Arc::new(Mutex::new(FakeLog::default())))
    }

    /// A new fake writing to `log`, which several fakes can share to show
    /// what order things happened in.
    pub fn create_with_log(
        config: FakeConfig,
        log: Arc<Mutex<FakeLog>>,
    ) -> (IMFTransform, Arc<Mutex<FakeLog>>) {
        // SAFETY: plain Media Foundation object creation.
        let (queue, attributes) = unsafe {
            let queue = MFCreateEventQueue().expect("event queue");
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 4).expect("attributes");
            let attributes: IMFAttributes = attributes.expect("attributes");
            attributes.SetUINT32(&MF_TRANSFORM_ASYNC, 1).expect("async attribute");
            attributes.SetUINT32(&MF_SA_D3D11_AWARE, 0).expect("D3D11 attribute");
            (queue, attributes)
        };
        let fake = FakeEncoder {
            config,
            log: Arc::clone(&log),
            state: Mutex::new(State {
                need_input_credits: 0,
                have_output_credits: 0,
                buffered: 0,
                changed: false,
                shut_down: false,
                ended: false,
                frame: 0,
                output_type: None,
                input_type: None,
                held: VecDeque::new(),
                kept_textures: VecDeque::new(),
                keyframe_in: None,
                first_input: None,
                refused: 0,
                empty: 0,
            }),
            queue,
            attributes,
            in_flight: Arc::default(),
        };
        (fake.into(), log)
    }

    fn log(&self) -> std::sync::MutexGuard<'_, FakeLog> {
        self.log.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn unlocked(&self) -> windows::core::Result<()> {
        // SAFETY: reads an attribute of a live attribute store.
        let unlocked = unsafe { self.attributes.GetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK) }.is_ok_and(|v| v != 0);
        if unlocked {
            Ok(())
        } else {
            self.log().violations.push("used before MF_TRANSFORM_ASYNC_UNLOCK");
            Err(MF_E_TRANSFORM_ASYNC_LOCKED.into())
        }
    }

    fn send(&self, state: &mut State, kind: u32) {
        if state.shut_down || (state.ended && kind == METransformNeedInput.0 as u32) {
            return;
        }
        // SAFETY: queues an event with no value on a live event queue.
        let queued =
            unsafe { self.queue.QueueEventParamVar(kind, &GUID::zeroed(), HRESULT(0), std::ptr::null()) };
        if queued.is_err() {
            return;
        }
        let mut log = self.log();
        if kind == METransformNeedInput.0 as u32 {
            log.need_inputs_sent += 1;
        } else if kind == METransformHaveOutput.0 as u32 {
            log.have_outputs_sent += 1;
        }
    }

    /// Announces an output now, or after `output_delay` from another thread.
    fn send_output(&self, state: &mut State) {
        if self.config.output_delay.is_zero() {
            self.send(state, METransformHaveOutput.0 as u32);
            return;
        }
        if state.shut_down {
            return;
        }
        let queue = QueueRef(self.queue.clone());
        let log = Arc::clone(&self.log);
        let delay = self.config.output_delay;
        let in_flight = Arc::clone(&self.in_flight);
        in_flight.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let queue = queue;
            // SAFETY: queues an event with no value; fails harmlessly once shut down.
            let queued = unsafe {
                queue.0.QueueEventParamVar(
                    METransformHaveOutput.0 as u32,
                    &GUID::zeroed(),
                    HRESULT(0),
                    std::ptr::null(),
                )
            };
            if queued.is_ok() {
                log.lock().unwrap_or_else(|e| e.into_inner()).have_outputs_sent += 1;
            }
            // The work goes on a moment after its event, as a vendor
            // encoder's work item does.
            std::thread::sleep(Duration::from_millis(5));
            in_flight.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Announces what it still holds, then `METransformDrainComplete` once
    /// the work on its own threads is done.
    fn drain(&self, state: &mut State) {
        for _ in 0..std::mem::take(&mut state.buffered) {
            self.send_output(state);
        }
        if state.shut_down {
            return;
        }
        let queue = QueueRef(self.queue.clone());
        let log = Arc::clone(&self.log);
        let in_flight = Arc::clone(&self.in_flight);
        std::thread::spawn(move || {
            let queue = queue;
            let until = Instant::now() + Duration::from_secs(5);
            while in_flight.load(Ordering::SeqCst) > 0 && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            // SAFETY: queues an event with no value; fails harmlessly once shut down.
            let queued = unsafe {
                queue.0.QueueEventParamVar(
                    METransformDrainComplete.0 as u32,
                    &GUID::zeroed(),
                    HRESULT(0),
                    std::ptr::null(),
                )
            };
            if queued.is_ok() {
                log.lock().unwrap_or_else(|e| e.into_inner()).calls.push("drain_complete".into());
            }
        });
    }

    /// Notes being shut down or released while its own threads still work.
    fn check_idle(&self, violation: &'static str) {
        if self.in_flight.load(Ordering::SeqCst) > 0 {
            self.log().violations.push(violation);
        }
    }

    /// The texture behind a GPU frame, if it is one.
    fn texture_of(buffer: &IMFMediaBuffer) -> Option<ID3D11Texture2D> {
        let dxgi: IMFDXGIBuffer = buffer.cast().ok()?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: asks a live DXGI buffer for its texture, which then owns the reference.
        unsafe {
            dxgi.GetResource(&ID3D11Texture2D::IID, &mut raw).ok()?;
            Some(ID3D11Texture2D::from_raw(raw))
        }
    }

    /// An event the client received: each one allows one call.
    fn delivered(&self, event: &IMFMediaEvent) {
        // SAFETY: reads the type of a live event.
        let Ok(kind) = (unsafe { event.GetType() }) else {
            return;
        };
        let mut state = self.state();
        if kind == METransformNeedInput.0 as u32 {
            state.need_input_credits += 1;
        } else if kind == METransformHaveOutput.0 as u32 {
            state.have_output_credits += 1;
        }
    }

    /// The type an encoder offers after it has started, with the sequence
    /// header once the stream change gave it one.
    fn available_type(&self, state: &State) -> windows::core::Result<IMFMediaType> {
        // SAFETY: plain media type construction.
        unsafe {
            let media_type = MFCreateMediaType()?;
            media_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            media_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            if let Some(Ok(size)) = state.output_type.as_ref().map(|t| t.GetUINT64(&MF_MT_FRAME_SIZE)) {
                media_type.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
            }
            if state.changed {
                media_type.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, SEQUENCE_HEADER)?;
            }
            Ok(media_type)
        }
    }

    /// Frame `frame`, its number as its last byte so tests can tell frames
    /// apart.
    fn payload(&self, keyframe: bool, frame: u64) -> Vec<u8> {
        let mut bytes = if !keyframe {
            P_FRAME.to_vec()
        } else {
            // After a stream change the parameter sets are in the media type
            // only, as Intel's encoders do; otherwise in the frame.
            let mut bytes = if self.config.stream_change { Vec::new() } else { SEQUENCE_HEADER.to_vec() };
            bytes.extend_from_slice(IDR);
            bytes
        };
        bytes.push(frame as u8);
        bytes
    }
}

fn codec_api_name(api: &GUID) -> &'static str {
    [
        (CODECAPI_AVLowLatencyMode, "low_latency"),
        (CODECAPI_AVEncMPVDefaultBPictureCount, "b_frames"),
        (CODECAPI_AVEncCommonRateControlMode, "rate_control"),
        (CODECAPI_AVEncMPVGOPSize, "gop"),
        (CODECAPI_AVEncCommonMeanBitRate, "bitrate"),
        (CODECAPI_AVEncVideoForceKeyFrame, "keyframe"),
    ]
    .into_iter()
    .find(|(guid, _)| guid == api)
    .map_or("other", |(_, name)| name)
}

impl IMFTransform_Impl for FakeEncoder_Impl {
    fn GetStreamLimits(
        &self,
        a: *mut u32,
        b: *mut u32,
        c: *mut u32,
        d: *mut u32,
    ) -> windows::core::Result<()> {
        // SAFETY: the caller passes writable u32s.
        unsafe {
            *a = 1;
            *b = 1;
            *c = 1;
            *d = 1;
        }
        Ok(())
    }

    fn GetStreamCount(&self, inputs: *mut u32, outputs: *mut u32) -> windows::core::Result<()> {
        // SAFETY: the caller passes writable u32s.
        unsafe {
            *inputs = 1;
            *outputs = 1;
        }
        Ok(())
    }

    fn GetStreamIDs(&self, _: u32, _: *mut u32, _: u32, _: *mut u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetInputStreamInfo(&self, _: u32, info: *mut MFT_INPUT_STREAM_INFO) -> windows::core::Result<()> {
        // SAFETY: the caller passes a writable struct.
        unsafe { *info = MFT_INPUT_STREAM_INFO::default() };
        Ok(())
    }

    fn GetOutputStreamInfo(&self, stream: u32) -> windows::core::Result<MFT_OUTPUT_STREAM_INFO> {
        if stream != 0 {
            return Err(MF_E_INVALIDSTREAMNUMBER.into());
        }
        let mut flags = 0;
        if self.config.provides_samples {
            flags |= MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32;
        }
        if self.config.can_provide {
            flags |= MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0 as u32;
        }
        Ok(MFT_OUTPUT_STREAM_INFO {
            dwFlags: flags,
            cbSize: if self.config.provides_samples { 0 } else { 64 * 1024 },
            cbAlignment: self.config.alignment,
        })
    }

    fn GetAttributes(&self) -> windows::core::Result<IMFAttributes> {
        Ok(self.attributes.clone())
    }

    fn GetInputStreamAttributes(&self, _: u32) -> windows::core::Result<IMFAttributes> {
        Err(E_NOTIMPL.into())
    }

    fn GetOutputStreamAttributes(&self, _: u32) -> windows::core::Result<IMFAttributes> {
        Err(E_NOTIMPL.into())
    }

    fn DeleteInputStream(&self, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn AddInputStreams(&self, _: u32, _: *const u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetInputAvailableType(&self, _: u32, _: u32) -> windows::core::Result<IMFMediaType> {
        Err(MF_E_NO_MORE_TYPES.into())
    }

    fn GetOutputAvailableType(&self, stream: u32, index: u32) -> windows::core::Result<IMFMediaType> {
        if stream != 0 {
            return Err(MF_E_INVALIDSTREAMNUMBER.into());
        }
        if index > 0 {
            return Err(MF_E_NO_MORE_TYPES.into());
        }
        let state = self.state();
        self.available_type(&state)
    }

    fn SetInputType(&self, _: u32, media_type: Ref<IMFMediaType>, _: u32) -> windows::core::Result<()> {
        self.log().calls.push("SetInputType".into());
        self.state().input_type = media_type.cloned();
        Ok(())
    }

    fn SetOutputType(&self, _: u32, media_type: Ref<IMFMediaType>, _: u32) -> windows::core::Result<()> {
        self.log().calls.push("SetOutputType".into());
        self.state().output_type = media_type.cloned();
        Ok(())
    }

    fn GetInputCurrentType(&self, _: u32) -> windows::core::Result<IMFMediaType> {
        self.state().input_type.clone().ok_or_else(|| MF_E_TRANSFORM_TYPE_NOT_SET.into())
    }

    fn GetOutputCurrentType(&self, _: u32) -> windows::core::Result<IMFMediaType> {
        self.state().output_type.clone().ok_or_else(|| MF_E_TRANSFORM_TYPE_NOT_SET.into())
    }

    fn GetInputStatus(&self, _: u32) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn GetOutputStatus(&self) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn SetOutputBounds(&self, _: i64, _: i64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn ProcessEvent(&self, _: u32, _: Ref<IMFMediaEvent>) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn ProcessMessage(&self, message: MFT_MESSAGE_TYPE, _: usize) -> windows::core::Result<()> {
        self.unlocked()?;
        let mut state = self.state();
        if message == MFT_MESSAGE_NOTIFY_START_OF_STREAM {
            state.ended = false;
            for _ in 0..self.config.need_burst.max(1) {
                self.send(&mut state, METransformNeedInput.0 as u32);
            }
            return Ok(());
        }
        let name = match message {
            MFT_MESSAGE_NOTIFY_END_OF_STREAM => {
                state.ended = true;
                state.need_input_credits = 0;
                "end_of_stream"
            }
            MFT_MESSAGE_COMMAND_DRAIN => "drain",
            MFT_MESSAGE_COMMAND_FLUSH => {
                state.buffered = 0;
                state.held.clear();
                "flush"
            }
            MFT_MESSAGE_NOTIFY_END_STREAMING => "end_streaming",
            _ => return Ok(()),
        };
        self.log().calls.push(name.into());
        if message == MFT_MESSAGE_COMMAND_DRAIN {
            self.drain(&mut state);
        }
        Ok(())
    }

    fn ProcessInput(&self, _: u32, sample: Ref<IMFSample>, _: u32) -> windows::core::Result<()> {
        self.unlocked()?;
        let sample = sample.ok()?;
        let mut state = self.state();
        if state.need_input_credits == 0 {
            self.log().violations.push("ProcessInput without METransformNeedInput");
            return Err(MF_E_NOTACCEPTING.into());
        }
        state.need_input_credits -= 1;
        state.first_input.get_or_insert_with(Instant::now);
        if state.refused < self.config.refuse_first {
            // The request is used up; a new one comes with the next frame
            // taken, or right away with `ask_after_refusal`.
            state.refused += 1;
            self.log().refused += 1;
            if self.config.ask_after_refusal {
                self.send(&mut state, METransformNeedInput.0 as u32);
            }
            return Err(MF_E_NOTACCEPTING.into());
        }
        // SAFETY: reads the first buffer of a live sample.
        let buffer = unsafe { sample.GetBufferByIndex(0) }.ok();
        if let Some(texture) = buffer.as_ref().and_then(FakeEncoder::texture_of) {
            self.log().input_textures.push(texture.as_raw() as usize);
            if self.config.keep_textures > 0 {
                state.kept_textures.push_back(texture);
                while state.kept_textures.len() > self.config.keep_textures {
                    state.kept_textures.pop_front();
                }
            }
        }
        if self.config.hold > 0 {
            state.held.push_back(sample.clone());
            while state.held.len() > self.config.hold {
                state.held.pop_front();
            }
        }
        let held = state.held.len();
        let inputs = {
            let mut log = self.log();
            log.inputs += 1;
            log.held = held;
            log.inputs
        };
        if self.config.error_after.is_some_and(|after| inputs >= after) {
            // SAFETY: queues an error event with no value on a live event queue.
            let _ = unsafe {
                self.queue.QueueEventParamVar(MEError.0 as u32, &GUID::zeroed(), E_FAIL, std::ptr::null())
            };
            return Ok(());
        }
        state.buffered += 1;
        if state.buffered >= self.config.depth {
            state.buffered -= 1;
            self.send_output(&mut state);
        }
        self.send(&mut state, METransformNeedInput.0 as u32);
        Ok(())
    }

    fn ProcessOutput(
        &self,
        _: u32,
        count: u32,
        buffers: *mut MFT_OUTPUT_DATA_BUFFER,
        status: *mut u32,
    ) -> windows::core::Result<()> {
        self.unlocked()?;
        if count != 1 || buffers.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let mut state = self.state();
        if state.have_output_credits == 0 {
            self.log().violations.push("ProcessOutput without METransformHaveOutput");
            return Err(E_UNEXPECTED.into());
        }
        state.have_output_credits -= 1;
        if self.config.fail_outputs {
            return Err(E_FAIL.into());
        }
        // SAFETY: the caller passes one writable output buffer and status.
        let buffer = unsafe { &mut *buffers };
        if self.config.stream_change && !state.changed && state.frame >= self.config.stream_change_at {
            state.changed = true;
            let frame = state.frame;
            self.log().changed_at = Some(frame);
            if self.config.drop_idr_on_change {
                // The keyframe it had is gone with the old type.
                state.frame += 1;
            }
            {
                let mut log = self.log();
                log.stream_changes += 1;
                log.calls.push("stream_change".into());
            }
            buffer.dwStatus |= MFT_OUTPUT_DATA_BUFFER_FORMAT_CHANGE.0 as u32;
            // The output itself comes with the next event.
            self.send(&mut state, METransformHaveOutput.0 as u32);
            return Err(MF_E_TRANSFORM_STREAM_CHANGE.into());
        }
        let still = self
            .config
            .still_after
            .is_some_and(|after| state.first_input.is_some_and(|at| at.elapsed() >= after))
            && state.keyframe_in != Some(0);
        let empty = still || state.first_input.is_some_and(|at| at.elapsed() < self.config.empty_for);
        let asked = !empty && state.keyframe_in == Some(0);
        if !empty && let Some(left) = state.keyframe_in.as_mut() {
            *left = left.saturating_sub(1);
        }
        let keyframe = !empty && (state.frame == 0 || asked);
        if keyframe {
            state.keyframe_in = None;
        }
        let payload = if empty {
            state.empty += 1;
            Vec::new()
        } else {
            state.frame += 1;
            self.payload(keyframe, state.frame - 1)
        };
        // SAFETY: Media Foundation buffer calls on live objects; the copy
        // stays inside the locked buffer's maximum length.
        unsafe {
            let client = buffer.pSample.as_ref().cloned();
            if client.is_some() && self.config.provides_samples {
                self.log().violations.push("a client sample for an encoder that provides its own");
                return Err(E_INVALIDARG.into());
            }
            let allocates = client.is_none();
            let sample = match client {
                Some(sample) => sample,
                None if self.config.provides_samples || self.config.can_provide => {
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&MFCreateMemoryBuffer(payload.len().max(1) as u32)?)?;
                    sample
                }
                None => {
                    self.log().violations.push("ProcessOutput without a sample to fill");
                    return Err(E_INVALIDARG.into());
                }
            };
            let media = sample.GetBufferByIndex(0)?;
            let mut ptr = std::ptr::null_mut();
            let mut max = 0u32;
            media.Lock(&mut ptr, Some(&mut max), None)?;
            if (max as usize) < payload.len() {
                media.Unlock()?;
                return Err(E_INVALIDARG.into());
            }
            if !allocates {
                self.log().client_samples += 1;
                if self.config.alignment > 1 && !(ptr as usize).is_multiple_of(self.config.alignment as usize)
                {
                    self.log().violations.push("an output buffer without the alignment asked for");
                }
            }
            std::ptr::copy_nonoverlapping(payload.as_ptr(), ptr, payload.len());
            media.Unlock()?;
            media.SetCurrentLength(payload.len() as u32)?;
            sample.SetUINT32(&MFSampleExtension_CleanPoint, u32::from(keyframe))?;
            sample.SetSampleTime(state.frame as i64 * 333_333)?;
            if allocates {
                buffer.pSample = ManuallyDrop::new(Some(sample));
            }
            *status = 0;
        }
        let mut log = self.log();
        log.outputs += 1;
        log.empty_outputs += u32::from(empty);
        log.keyframes += u32::from(keyframe);
        Ok(())
    }
}

impl IMFMediaEventGenerator_Impl for FakeEncoder_Impl {
    fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> windows::core::Result<IMFMediaEvent> {
        // SAFETY: forwards to the live event queue.
        let event = unsafe { self.queue.GetEvent(flags.0) }?;
        self.delivered(&event);
        Ok(event)
    }

    fn BeginGetEvent(
        &self,
        callback: Ref<IMFAsyncCallback>,
        state: Ref<IUnknown>,
    ) -> windows::core::Result<()> {
        // SAFETY: forwards to the live event queue.
        unsafe { self.queue.BeginGetEvent(callback.as_ref(), state.as_ref()) }
    }

    fn EndGetEvent(&self, result: Ref<IMFAsyncResult>) -> windows::core::Result<IMFMediaEvent> {
        // SAFETY: forwards to the live event queue.
        let event = unsafe { self.queue.EndGetEvent(result.as_ref()) }?;
        self.delivered(&event);
        Ok(event)
    }

    fn QueueEvent(
        &self,
        kind: u32,
        extended: *const GUID,
        status: HRESULT,
        value: *const PROPVARIANT,
    ) -> windows::core::Result<()> {
        // SAFETY: forwards to the live event queue.
        unsafe { self.queue.QueueEventParamVar(kind, extended, status, value) }
    }
}

impl IMFShutdown_Impl for FakeEncoder_Impl {
    fn Shutdown(&self) -> windows::core::Result<()> {
        self.check_idle("shut down while its own thread works on a frame");
        let mut state = self.state();
        {
            let mut log = self.log();
            log.shutdowns += 1;
            log.calls.push("shutdown".into());
        }
        if state.shut_down {
            return Err(MF_E_SHUTDOWN.into());
        }
        state.shut_down = true;
        state.held.clear();
        state.kept_textures.clear();
        self.log().held = 0;
        // SAFETY: shuts down the live event queue once.
        unsafe { self.queue.Shutdown() }
    }

    fn GetShutdownStatus(&self) -> windows::core::Result<MFSHUTDOWN_STATUS> {
        if self.state().shut_down { Ok(MFSHUTDOWN_COMPLETED) } else { Err(MF_E_SHUTDOWN.into()) }
    }
}

impl Drop for FakeEncoder {
    fn drop(&mut self) {
        self.check_idle("released while its own thread works on a frame");
        let mut log = self.log();
        log.calls.push("released".into());
        log.released_on = Some(std::thread::current().id());
    }
}

impl ICodecAPI_Impl for FakeEncoder_Impl {
    fn IsSupported(&self, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn IsModifiable(&self, _: *const GUID) -> HRESULT {
        HRESULT(0)
    }

    fn GetParameterRange(
        &self,
        _: *const GUID,
        _: *mut VARIANT,
        _: *mut VARIANT,
        _: *mut VARIANT,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetParameterValues(
        &self,
        _: *const GUID,
        _: *mut *mut VARIANT,
        _: *mut u32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetDefaultValue(&self, _: *const GUID) -> windows::core::Result<VARIANT> {
        Err(E_NOTIMPL.into())
    }

    fn GetValue(&self, _: *const GUID) -> windows::core::Result<VARIANT> {
        Err(E_NOTIMPL.into())
    }

    fn SetValue(&self, api: *const GUID, _: *const VARIANT) -> windows::core::Result<()> {
        if api.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: checked for null; the caller passes a GUID.
        let name = codec_api_name(unsafe { &*api });
        self.log().calls.push(format!("codecapi:{name}"));
        if name == "keyframe" && !self.config.ignore_keyframe_requests {
            let mut state = self.state();
            if state.keyframe_in.is_none() {
                state.keyframe_in = Some(self.config.keyframe_after);
            }
        }
        Ok(())
    }

    fn RegisterForEvent(&self, _: *const GUID, _: isize) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn UnregisterForEvent(&self, _: *const GUID) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetAllDefaults(&self) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetValueWithNotify(
        &self,
        _: *const GUID,
        _: *const VARIANT,
        _: *mut *mut GUID,
        _: *mut u32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetAllDefaultsWithNotify(&self, _: *mut *mut GUID, _: *mut u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetAllSettings(&self, _: Ref<windows::Win32::System::Com::IStream>) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetAllSettings(&self, _: Ref<windows::Win32::System::Com::IStream>) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetAllSettingsWithNotify(
        &self,
        _: Ref<windows::Win32::System::Com::IStream>,
        _: *mut *mut GUID,
        _: *mut u32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}
