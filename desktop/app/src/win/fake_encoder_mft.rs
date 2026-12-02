// SPDX-License-Identifier: GPL-3.0-or-later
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
//! None of it needs a GPU, so the encoder driver in `pc_mirror` can be
//! tested against the behaviour of hardware this PC doesn't have.

use std::{
    collections::VecDeque,
    mem::ManuallyDrop,
    sync::{Arc, Mutex},
};

use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_NOTIMPL, E_UNEXPECTED},
        Media::MediaFoundation::{
            CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
            CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
            CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, ICodecAPI_Impl,
            IMFAsyncCallback, IMFAsyncResult, IMFAttributes, IMFMediaEvent, IMFMediaEventGenerator,
            IMFMediaEventGenerator_Impl, IMFMediaEventQueue, IMFMediaType, IMFSample, IMFShutdown,
            IMFShutdown_Impl, IMFTransform, IMFTransform_Impl, MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS,
            METransformHaveOutput, METransformNeedInput, MF_E_INVALIDSTREAMNUMBER, MF_E_NO_MORE_TYPES,
            MF_E_NOTACCEPTING, MF_E_SHUTDOWN, MF_E_TRANSFORM_ASYNC_LOCKED, MF_E_TRANSFORM_STREAM_CHANGE,
            MF_E_TRANSFORM_TYPE_NOT_SET, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_MPEG_SEQUENCE_HEADER,
            MF_MT_SUBTYPE, MF_SA_D3D11_AWARE, MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK,
            MFCreateAttributes, MFCreateEventQueue, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
            MFMediaType_Video, MFSHUTDOWN_COMPLETED, MFSHUTDOWN_STATUS, MFSampleExtension_CleanPoint,
            MFT_INPUT_STREAM_INFO, MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_TYPE,
            MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_DATA_BUFFER_FORMAT_CHANGE,
            MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES, MFT_OUTPUT_STREAM_INFO,
            MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFVideoFormat_H264,
        },
        System::{Com::StructuredStorage::PROPVARIANT, Variant::VARIANT},
    },
    core::{GUID, HRESULT, IUnknown, Ref, implement},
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
        }
    }
}

/// What a fake saw, for the test to check. Shared with the test, so it can
/// be read after the encoder is gone.
#[derive(Debug, Default)]
pub struct FakeLog {
    /// Calls in order: `SetOutputType`, `SetInputType`, `codecapi:<name>`,
    /// `shutdown`.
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
}

struct State {
    need_input_credits: u32,
    have_output_credits: u32,
    /// Inputs taken that no output has come out for yet.
    buffered: u32,
    changed: bool,
    shut_down: bool,
    frame: u64,
    output_type: Option<IMFMediaType>,
    input_type: Option<IMFMediaType>,
    held: VecDeque<IMFSample>,
}

#[implement(IMFTransform, IMFMediaEventGenerator, IMFShutdown, ICodecAPI)]
pub struct FakeEncoder {
    config: FakeConfig,
    log: Arc<Mutex<FakeLog>>,
    state: Mutex<State>,
    queue: IMFMediaEventQueue,
    attributes: IMFAttributes,
}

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
                frame: 0,
                output_type: None,
                input_type: None,
                held: VecDeque::new(),
            }),
            queue,
            attributes,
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
        if state.shut_down {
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

    fn payload(&self, frame: u64) -> Vec<u8> {
        if frame > 0 {
            return P_FRAME.to_vec();
        }
        // After a stream change the parameter sets are in the media type
        // only, as Intel's encoders do; otherwise in the frame.
        let mut bytes = if self.config.stream_change { Vec::new() } else { SEQUENCE_HEADER.to_vec() };
        bytes.extend_from_slice(IDR);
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
        if message == MFT_MESSAGE_NOTIFY_START_OF_STREAM {
            let mut state = self.state();
            self.send(&mut state, METransformNeedInput.0 as u32);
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
        if self.config.hold > 0 {
            state.held.push_back(sample.clone());
            while state.held.len() > self.config.hold {
                state.held.pop_front();
            }
        }
        let held = state.held.len();
        {
            let mut log = self.log();
            log.inputs += 1;
            log.held = held;
        }
        state.buffered += 1;
        if state.buffered >= self.config.depth {
            state.buffered -= 1;
            self.send(&mut state, METransformHaveOutput.0 as u32);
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
        // SAFETY: the caller passes one writable output buffer and status.
        let buffer = unsafe { &mut *buffers };
        if self.config.stream_change && !state.changed {
            state.changed = true;
            self.log().stream_changes += 1;
            buffer.dwStatus |= MFT_OUTPUT_DATA_BUFFER_FORMAT_CHANGE.0 as u32;
            // The output itself comes with the next event.
            self.send(&mut state, METransformHaveOutput.0 as u32);
            return Err(MF_E_TRANSFORM_STREAM_CHANGE.into());
        }
        let frame = state.frame;
        state.frame += 1;
        let payload = self.payload(frame);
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
                    sample.AddBuffer(&MFCreateMemoryBuffer(payload.len() as u32)?)?;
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
            sample.SetUINT32(&MFSampleExtension_CleanPoint, u32::from(frame == 0))?;
            sample.SetSampleTime(frame as i64 * 333_333)?;
            if allocates {
                buffer.pSample = ManuallyDrop::new(Some(sample));
            }
            *status = 0;
        }
        self.log().outputs += 1;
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
        self.log().held = 0;
        // SAFETY: shuts down the live event queue once.
        unsafe { self.queue.Shutdown() }
    }

    fn GetShutdownStatus(&self) -> windows::core::Result<MFSHUTDOWN_STATUS> {
        if self.state().shut_down { Ok(MFSHUTDOWN_COMPLETED) } else { Err(MF_E_SHUTDOWN.into()) }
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
