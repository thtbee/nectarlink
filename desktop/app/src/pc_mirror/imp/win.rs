// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// How often sharing the screen looks whether Windows shows its secure
/// desktop (#1110), and how long it waits between looks while it does.
#[cfg(windows)]
pub(super) const DESKTOP_LOOK_EVERY: Duration = Duration::from_millis(200);

/// How long a status about the PC's desktop may take to go out to the phone.
#[cfg(windows)]
pub(super) const NOTICE_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(windows)]
pub(super) fn video_encoder_activations(
    output_subtype: windows::core::GUID,
    adapter: Option<u64>,
) -> windows::core::Result<Vec<Candidate>> {
    let input_info =
        MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
    let output_info =
        MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: output_subtype };
    let flags = if adapter.is_some() {
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
    } else {
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER
    };
    let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: MFTEnum2 returns a CoTaskMemAlloc array; take each interface before freeing it.
    unsafe {
        let mut attributes: Option<IMFAttributes> = None;
        if let Some(adapter) = adapter {
            MFCreateAttributes(&mut attributes, 1)?;
            attributes
                .as_ref()
                .ok_or_else(|| windows::core::Error::from(E_INVALIDARG))?
                .SetBlob(&MFT_ENUM_ADAPTER_LUID, &adapter.to_le_bytes())?;
        }
        MFTEnum2(
            MFT_CATEGORY_VIDEO_ENCODER,
            flags,
            Some(&input_info),
            Some(&output_info),
            attributes.as_ref(),
            &mut activates,
            &mut count,
        )?;
        let mut candidates = Vec::new();
        if !activates.is_null() {
            let entries = std::slice::from_raw_parts_mut(activates, count as usize);
            for entry in entries {
                if let Some(activation) = entry.take() {
                    let info = CandidateInfo {
                        clsid: activation.GetGUID(&MFT_TRANSFORM_CLSID_Attribute).unwrap_or_default(),
                        name: allocated_string(&activation, &MFT_FRIENDLY_NAME_Attribute).unwrap_or_default(),
                        adapter,
                    };
                    candidates.push(Candidate { source: CandidateSource::Activate(activation), info });
                }
            }
            CoTaskMemFree(Some(activates.cast()));
        }
        Ok(candidates)
    }
}

#[cfg(windows)]
fn create_video_encoder(
    codec: &str,
    subtype: windows::core::GUID,
    preferred_adapter: Option<u64>,
    configure: impl FnMut(IMFTransform) -> windows::core::Result<ScreenEncoder>,
) -> windows::core::Result<ScreenEncoder> {
    let surface = if preferred_adapter.is_some() { Surface::Gpu } else { Surface::Cpu };
    let candidates = video_encoder_candidates(subtype, preferred_adapter)?;
    let candidates = usable_now(candidates, codec, surface);
    if candidates.is_empty() {
        return Err(windows::core::Error::from(E_FAIL));
    }
    try_video_encoders(candidates, codec, surface, configure)
}

/// [`usable_candidates`] as the failure memory has it now.
#[cfg(windows)]
fn usable_now(candidates: Vec<Candidate>, codec: &str, surface: Surface) -> Vec<Candidate> {
    let (today, now) = (encoder_memory::today(), Instant::now());
    usable_candidates(candidates, codec, surface, adapter_identity, |key| {
        encoder_memory::with(|memory| memory.skip(key, today, now))
    })
}

/// The encoders for `subtype`: on `preferred_adapter` only, or on every
/// GPU and then in software.
#[cfg(windows)]
fn video_encoder_candidates(
    subtype: windows::core::GUID,
    preferred_adapter: Option<u64>,
) -> windows::core::Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    if let Some(luid) = preferred_adapter {
        match video_encoder_activations(subtype, Some(luid)) {
            Ok(found) => candidates.extend(found),
            Err(error) => {
                tracing::debug!(%error, adapter = luid, "GPU encoder enumeration failed")
            }
        }
        return Ok(candidates);
    }
    if let Ok(adapters) = video_adapters() {
        for adapter in adapters {
            match video_encoder_activations(subtype, Some(adapter.luid)) {
                Ok(found) => candidates.extend(found),
                Err(error) => {
                    tracing::debug!(%error, adapter = adapter.luid, "GPU encoder enumeration failed")
                }
            }
        }
    }
    match video_encoder_activations(subtype, None) {
        Ok(found) => candidates.extend(found),
        Err(error) if candidates.is_empty() => return Err(error),
        Err(error) => tracing::debug!(%error, "Software encoder enumeration failed"),
    }
    Ok(candidates)
}

/// `candidates` in order, each once (one listed for two GPUs is two),
/// leaving out the hardware encoders that failed on this PC. HEVC comes
/// from hardware only: H.264 in hardware, then in software, is better
/// than HEVC in software.
#[cfg(windows)]
pub(super) fn usable_candidates(
    candidates: Vec<Candidate>,
    codec: &str,
    surface: Surface,
    identity: impl Fn(u64) -> Option<Adapter>,
    skip: impl Fn(&EncoderKey) -> Option<Skip>,
) -> Vec<Candidate> {
    let mut seen = std::collections::HashSet::new();
    let mut usable = Vec::new();
    for candidate in candidates {
        let info = &candidate.info;
        if codec == "h265" && info.adapter.is_none() {
            continue;
        }
        if info.clsid != windows::core::GUID::zeroed() && !seen.insert((info.clsid.to_u128(), info.adapter)) {
            continue;
        }
        if let Some(reason) = encoder_key(info, codec, surface, &identity).and_then(|key| skip(&key)) {
            tracing::info!(
                codec,
                backend = info.name,
                reason = reason.as_str(),
                "skipping a video encoder that failed on this PC"
            );
            continue;
        }
        usable.push(candidate);
    }
    usable
}

/// How a hardware encoder is known to the failure memory. None for
/// software encoders and ones without a class ID.
#[cfg(windows)]
pub(super) fn encoder_key(
    info: &CandidateInfo,
    codec: &str,
    surface: Surface,
    identity: impl Fn(u64) -> Option<Adapter>,
) -> Option<EncoderKey> {
    let luid = info.adapter?;
    if info.clsid == windows::core::GUID::zeroed() {
        return None;
    }
    Some(EncoderKey {
        clsid: format!("{:?}", info.clsid),
        codec: codec.to_owned(),
        surface,
        luid,
        adapter: identity(luid),
    })
}

/// The GPU with `luid` as it stays across reboots: its IDs and driver
/// version. None when DXGI can't say.
#[cfg(windows)]
pub(super) fn adapter_identity(luid: u64) -> Option<Adapter> {
    static KNOWN: Mutex<Vec<(u64, Adapter)>> = Mutex::new(Vec::new());
    let known =
        |known: &Vec<(u64, Adapter)>| known.iter().find(|(id, _)| *id == luid).map(|(_, adapter)| *adapter);
    if let Some(adapter) = known(&KNOWN.lock().unwrap_or_else(|e| e.into_inner())) {
        return Some(adapter);
    }
    let found = video_adapters().ok()?.into_iter().find(|adapter| adapter.luid == luid)?;
    // SAFETY: plain DXGI queries on an owned adapter.
    let (desc, version) = unsafe {
        (found.adapter.GetDesc1().ok()?, found.adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok()?)
    };
    let version = version as u64;
    let adapter = Adapter {
        vendor: desc.VendorId,
        device: desc.DeviceId,
        subsys: desc.SubSysId,
        driver: [(version >> 48) as u16, (version >> 32) as u16, (version >> 16) as u16, version as u16],
    };
    let mut known_list = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known(&known_list).is_none() {
        known_list.push((luid, adapter));
    }
    Some(adapter)
}

/// Whether `code` says the encoder doesn't work, rather than that the
/// app stopped it or the GPU went away for a moment.
#[cfg(windows)]
fn is_encoder_fault(code: windows::core::HRESULT) -> bool {
    ![
        MF_E_OPERATION_CANCELLED,
        MF_E_SHUTDOWN,
        DXGI_ERROR_DEVICE_REMOVED,
        DXGI_ERROR_DEVICE_RESET,
        DXGI_ERROR_DEVICE_HUNG,
        E_OUTOFMEMORY,
    ]
    .contains(&code)
}

/// A string attribute, such as an MFT's friendly name.
#[cfg(windows)]
unsafe fn allocated_string(attributes: &IMFAttributes, key: &windows::core::GUID) -> Option<String> {
    let mut value = windows::core::PWSTR::null();
    let mut len = 0u32;
    // SAFETY: the string is allocated by Media Foundation and freed here once copied.
    unsafe {
        attributes.GetAllocatedString(key, &mut value, &mut len).ok()?;
        let text = value.to_string().ok();
        CoTaskMemFree(Some(value.0 as *const _));
        text
    }
}

/// An encoder that can be tried, and what it is.
#[cfg(windows)]
pub(super) struct Candidate {
    pub(super) source: CandidateSource,
    pub(super) info: CandidateInfo,
}

#[cfg(windows)]
pub(super) enum CandidateSource {
    Activate(IMFActivate),
    /// A test's own encoder.
    #[cfg(test)]
    Fake(Box<dyn Fn() -> windows::core::Result<IMFTransform>>),
}

#[cfg(windows)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CandidateInfo {
    /// The MFT's class (`MFT_TRANSFORM_CLSID_Attribute`).
    pub(super) clsid: windows::core::GUID,
    /// Its friendly name, as the vendor gives it.
    pub(super) name: String,
    /// The adapter it was listed for: a hardware encoder. None for software.
    pub(super) adapter: Option<u64>,
}

impl Candidate {
    pub(super) fn activate(&self) -> windows::core::Result<IMFTransform> {
        match &self.source {
            // SAFETY: activates the encoder this candidate stands for.
            CandidateSource::Activate(activation) => unsafe { activation.ActivateObject::<IMFTransform>() },
            #[cfg(test)]
            CandidateSource::Fake(make) => make(),
        }
    }

    fn activation(&self) -> Option<IMFActivate> {
        match &self.source {
            CandidateSource::Activate(activation) => Some(activation.clone()),
            #[cfg(test)]
            CandidateSource::Fake(_) => None,
        }
    }
}

/// While it lives, the hardware encoder it was made for is noted as in
/// use, so a crash inside it is known at the next start (#1282).
#[cfg(windows)]
pub(super) struct InUseNote(u64);

#[cfg(windows)]
impl Drop for InUseNote {
    fn drop(&mut self) {
        encoder_memory::with(|memory| memory.end_use(self.0));
    }
}

/// Notes the hardware encoder `info` stands for as in use, before it's
/// loaded. None for software encoders.
#[cfg(windows)]
fn note_in_use(info: &CandidateInfo, codec: &str, surface: Surface) -> Option<InUseNote> {
    let key = encoder_key(info, codec, surface, adapter_identity)?;
    let dll = encoder_dll(&info.clsid);
    encoder_memory::with(|memory| memory.begin_use(&key, dll)).map(InUseNote)
}

/// The file name of the DLL the encoder with `clsid` is registered in.
#[cfg(windows)]
fn encoder_dll(clsid: &windows::core::GUID) -> Option<String> {
    let path = platform::reg_string(
        windows::Win32::System::Registry::HKEY_CLASSES_ROOT,
        &format!(r"CLSID\{{{clsid:?}}}\InprocServer32"),
        "",
    )?;
    dll_file_name(&path)
}

/// `amdh264enc64.dll` from a registered DLL's path, however it's written.
#[cfg(windows)]
pub(super) fn dll_file_name(path: &str) -> Option<String> {
    let name = path.trim().trim_matches('"').rsplit(['\\', '/']).next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Tries `candidates` in order until one configures, and keeps the rest
/// for if it fails. Each hardware one is noted as in use for `codec` and
/// `surface` from before it's loaded until it's shut down.
#[cfg(windows)]
pub(super) fn try_video_encoders(
    candidates: Vec<Candidate>,
    codec: &str,
    surface: Surface,
    mut configure: impl FnMut(IMFTransform) -> windows::core::Result<ScreenEncoder>,
) -> windows::core::Result<ScreenEncoder> {
    let mut last_error = windows::core::Error::from(E_INVALIDARG);
    let mut candidates = candidates.into_iter();
    while let Some(candidate) = candidates.next() {
        let in_use = note_in_use(&candidate.info, codec, surface);
        let result = candidate.activate().and_then(&mut configure);
        match result {
            Ok(mut encoder) => {
                encoder.activation = candidate.activation();
                encoder.info = candidate.info;
                encoder.alternatives = candidates.collect();
                encoder.in_use = in_use;
                return Ok(encoder);
            }
            Err(error) => {
                tracing::debug!(%error, backend = candidate.info.name, "Video encoder candidate unavailable");
                last_error = error;
                if let Some(activation) = candidate.activation() {
                    // SAFETY: this failed candidate will not be used again.
                    let _ = unsafe { activation.ShutdownObject() };
                }
            }
        }
    }
    Err(last_error)
}

#[cfg(windows)]
#[windows::core::implement(IMFAsyncCallback)]
pub(super) struct EncoderEventCallback {
    cookie: u32,
    pub(super) sender: std::sync::mpsc::Sender<windows::core::Result<u32>>,
}

#[cfg(windows)]
impl IMFAsyncCallback_Impl for EncoderEventCallback_Impl {
    fn GetParameters(&self, _: *mut u32, _: *mut u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(&self, result: windows::core::Ref<IMFAsyncResult>) -> windows::core::Result<()> {
        // SAFETY: the global interface table marshals the generator into this callback's apartment.
        let event = unsafe {
            global_interface_table().and_then(|table| {
                let mut raw = std::ptr::null_mut();
                table.GetInterfaceFromGlobal(
                    self.cookie,
                    &<IMFMediaEventGenerator as windows::core::Interface>::IID,
                    &mut raw,
                )?;
                let generator = <IMFMediaEventGenerator as windows::core::Interface>::from_raw(raw);
                result.ok().and_then(|result| generator.EndGetEvent(result)).and_then(|event| {
                    let kind = event.GetType()?;
                    if kind == MEError.0 as u32 {
                        event.GetStatus()?.ok()?;
                    }
                    Ok(kind)
                })
            })
        };
        let _ = self.sender.send(event);
        Ok(())
    }
}

#[cfg(windows)]
unsafe fn global_interface_table() -> windows::core::Result<windows::Win32::System::Com::IGlobalInterfaceTable>
{
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    const CLSID_STD_GLOBAL_INTERFACE_TABLE: windows::core::GUID =
        windows::core::GUID::from_u128(0x00000323_0000_0000_c000_000000000046);
    unsafe { CoCreateInstance(&CLSID_STD_GLOBAL_INTERFACE_TABLE, None, CLSCTX_INPROC_SERVER) }
}

#[cfg(windows)]
pub(super) struct EncoderEvents {
    generator: IMFMediaEventGenerator,
    table: windows::Win32::System::Com::IGlobalInterfaceTable,
    cookie: u32,
    callback: IMFAsyncCallback,
    receiver: std::sync::mpsc::Receiver<windows::core::Result<u32>>,
    pub(super) pending: bool,
}

impl EncoderEvents {
    pub(super) fn new(generator: IMFMediaEventGenerator) -> windows::core::Result<Self> {
        // SAFETY: registers the interface so the callback can retrieve it in its own apartment.
        let table = unsafe { global_interface_table()? };
        let cookie = unsafe {
            table.RegisterInterfaceInGlobal(
                &generator,
                &<IMFMediaEventGenerator as windows::core::Interface>::IID,
            )?
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let callback = EncoderEventCallback { cookie, sender }.into();
        Ok(Self { generator, table, cookie, callback, receiver, pending: false })
    }

    /// Asks for the next event, unless a request is already out.
    fn arm(&mut self) -> windows::core::Result<()> {
        if !self.pending {
            // SAFETY: only one event request is pending at a time.
            unsafe { self.generator.BeginGetEvent(&self.callback, None)? };
            self.pending = true;
        }
        Ok(())
    }

    /// The next event, waiting up to `timeout` for it; with no wait, only
    /// one that has already arrived.
    fn receive(&mut self, timeout: Duration) -> windows::core::Result<Option<u32>> {
        self.arm()?;
        let event = if timeout.is_zero() {
            match self.receiver.try_recv() {
                Ok(event) => event,
                Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(None),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err(E_FAIL.into()),
            }
        } else {
            match self.receiver.recv_timeout(timeout) {
                Ok(event) => event,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Ok(None),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Err(E_FAIL.into()),
            }
        };
        self.pending = false;
        let kind = event?;
        // The next request goes out at once, so the events that come
        // between two frames are all here when the next frame is.
        self.arm()?;
        Ok(Some(kind))
    }

    /// Waits up to `timeout` for the request still out to come back, as
    /// it does once the encoder is shut down. Its callback then has left
    /// the encoder and let go of it, so the encoder isn't called from a
    /// work queue thread while it's released here (#1449).
    fn settle(&mut self, timeout: Duration) {
        if self.pending {
            let _ = self.receiver.recv_timeout(timeout);
            self.pending = false;
        }
    }
}

#[cfg(windows)]
impl Drop for EncoderEvents {
    fn drop(&mut self) {
        // SAFETY: this cookie is owned by this registration and is revoked once.
        let _ = unsafe { self.table.RevokeInterfaceFromGlobal(self.cookie) };
    }
}

/// Fields drop in order: everything holding the MFT goes before the D3D
/// device and its manager, so the MFT is released while they're valid.
#[cfg(windows)]
pub(crate) struct ScreenEncoder {
    pub(super) codec: String,
    pub(super) transform: IMFTransform,
    /// What made it, shut down with it.
    activation: Option<IMFActivate>,
    pub(super) info: CandidateInfo,
    async_events: Option<EncoderEvents>,
    /// When to feed and drain it, for an asynchronous encoder; counts for both kinds.
    pub(super) pump: Pump,
    /// The step that failed, once one has.
    pub(super) failure: Option<Stage>,
    /// The encoder's settings interface, when it has one: keyframes on demand and live
    /// bitrate changes without rebuilding the encoder.
    codec_api: Option<ICodecAPI>,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) output: OutputInfo,
    output_sample: Option<IMFSample>,
    seq_header: Vec<u8>,
    alternatives: Vec<Candidate>,
    /// See above.
    d3d_manager: Option<(ID3D11Device, IMFDXGIDeviceManager)>,
    /// Last: the encoder is in use until all of it is released (#1282).
    in_use: Option<InUseNote>,
}

#[cfg(windows)]
impl Drop for ScreenEncoder {
    fn drop(&mut self) {
        // An asynchronous encoder first finishes the frames its own
        // thread works on (#1449).
        if !self.finish_async() {
            tracing::debug!(
                backend = self.info.name,
                "video encoder didn't finish its frames before shutdown"
            );
        }
        // SAFETY: flushes, ends streaming and shuts down the MFT once, before
        // its interfaces are released. A hardware encoder keeps its GPU
        // session and the events asked for until it's shut down.
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                let _ = shutdown.Shutdown();
            }
            if let Some(events) = self.async_events.as_mut() {
                events.settle(TEARDOWN_EVENT);
            }
            if let Some(activation) = self.activation.take() {
                let _ = activation.ShutdownObject();
            }
        }
    }
}

/// Settings for live streaming, set before the media types: no B-frames
/// or lookahead to wait on, low-delay rate control, a keyframe every 2 s.
/// An encoder that doesn't take one keeps its own.
#[cfg(windows)]
unsafe fn configure_codec_api(api: &ICodecAPI, fps: u32, bitrate: u32) {
    let rate_control = eAVEncCommonRateControlMode_LowDelayVBR.0 as u32;
    // SAFETY: ICodecAPI::SetValue with valid GUIDs and VARIANTs.
    unsafe {
        let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
        let _ = api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &VARIANT::from(0u32));
        let _ = api.SetValue(&CODECAPI_AVEncCommonRateControlMode, &VARIANT::from(rate_control));
        let _ = api
            .SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(bitrate.clamp(500_000, 20_000_000)));
        let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(fps.max(1) * 2));
    }
}

#[cfg(windows)]
impl ScreenEncoder {
    pub(crate) fn new_for_codec(
        codec: &str,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> windows::core::Result<Self> {
        ensure_mf_started()?;
        let subtype = match codec {
            "h264" => MFVideoFormat_H264,
            "h265" => MFVideoFormat_HEVC,
            _ => return Err(windows::core::Error::from(E_INVALIDARG)),
        };
        create_video_encoder(codec, subtype, None, |transform| {
            Self::from_transform(codec, transform, width, height, fps, bitrate, None)
        })
    }

    pub(crate) fn new_gpu(
        codec: &str,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        device: &ID3D11Device,
        adapter_luid: u64,
    ) -> windows::core::Result<Self> {
        ensure_mf_started()?;
        let subtype = match codec {
            "h264" => MFVideoFormat_H264,
            "h265" => MFVideoFormat_HEVC,
            _ => return Err(windows::core::Error::from(E_INVALIDARG)),
        };
        let mut token = 0u32;
        let mut manager: Option<IMFDXGIDeviceManager> = None;
        // SAFETY: creates a DXGI device manager bound to the caller's D3D11 device.
        unsafe {
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        }
        let manager = manager.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        // SAFETY: `device` is a live multithread-protected `ID3D11Device` and `token` came from `MFCreateDXGIDeviceManager`.
        unsafe { manager.ResetDevice(device, token)? };
        let gpu = (device.clone(), manager);
        create_video_encoder(codec, subtype, Some(adapter_luid), |transform| {
            Self::from_transform(codec, transform, width, height, fps, bitrate, Some(gpu.clone()))
        })
    }

    pub(crate) fn on_gpu(&self) -> bool {
        self.d3d_manager.is_some()
    }

    pub(crate) fn matches_gpu_device(&self, device: &ID3D11Device) -> bool {
        self.d3d_manager.as_ref().is_some_and(|(d, _)| d.as_raw() == device.as_raw())
    }

    pub(super) fn from_transform(
        codec: &str,
        transform: IMFTransform,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        d3d_manager: Option<(ID3D11Device, IMFDXGIDeviceManager)>,
    ) -> windows::core::Result<Self> {
        // SAFETY: Media Foundation COM calls with valid parameters.
        unsafe {
            let subtype = match codec {
                "h264" => MFVideoFormat_H264,
                "h265" => MFVideoFormat_HEVC,
                _ => return Err(windows::core::Error::from(E_INVALIDARG)),
            };
            let attributes = transform.GetAttributes().ok();
            let is_async = attributes
                .as_ref()
                .is_some_and(|attrs| attrs.GetUINT32(&MF_TRANSFORM_ASYNC).is_ok_and(|value| value != 0));
            if is_async {
                attributes
                    .as_ref()
                    .ok_or_else(|| windows::core::Error::from(E_INVALIDARG))?
                    .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            }
            if let Some(attrs) = attributes.as_ref() {
                let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            if let Some((_, manager)) = d3d_manager.as_ref() {
                let aware = attributes
                    .as_ref()
                    .is_some_and(|a| a.GetUINT32(&MF_SA_D3D11_AWARE).is_ok_and(|v| v != 0));
                if !aware {
                    return Err(windows::core::Error::from(E_FAIL));
                }
                transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            }

            // Hardware encoders size their frame queue (B-frames, lookahead)
            // when the types are set, so the settings go first.
            let codec_api: Option<ICodecAPI> = windows::core::Interface::cast(&transform).ok();
            if let Some(api) = codec_api.as_ref() {
                configure_codec_api(api, fps, bitrate);
            }

            let out_type: IMFMediaType = MFCreateMediaType()?;
            out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            out_type.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
            if codec == "h264" {
                let _ = out_type.SetUINT32(
                    &windows::Win32::Media::MediaFoundation::MF_MT_MPEG2_PROFILE,
                    windows::Win32::Media::MediaFoundation::eAVEncH264VProfile_Base.0 as u32,
                );
            } else {
                let _ = out_type.SetUINT32(
                    &windows::Win32::Media::MediaFoundation::MF_MT_MPEG2_PROFILE,
                    windows::Win32::Media::MediaFoundation::eAVEncH265VProfile_Main_420_8.0 as u32,
                );
            }
            out_type.SetUINT32(&MF_MT_AVG_BITRATE, bitrate.clamp(500_000, 20_000_000))?;
            out_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            out_type.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(width) << 32) | u64::from(height))?;
            out_type.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fps.max(1)) << 32) | 1)?;
            out_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
            transform.SetOutputType(0, Some(&out_type), 0)?;

            let in_type: IMFMediaType = MFCreateMediaType()?;
            in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            in_type.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(width) << 32) | u64::from(height))?;
            in_type.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(fps.max(1)) << 32) | 1)?;
            in_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
            if d3d_manager.is_none() {
                // Frames from memory come as 2D buffers with rows this long.
                in_type.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)?;
            }
            transform.SetInputType(0, Some(&in_type), 0)?;

            let seq_header =
                transform.GetOutputCurrentType(0).ok().and_then(|t| sequence_header(&t)).unwrap_or_default();

            let output = OutputInfo::of(&transform)?;
            let output_sample = if output.provides_samples { None } else { Some(output.allocate()?) };

            let async_events = if is_async {
                let mut events = EncoderEvents::new(windows::core::Interface::cast(&transform)?)?;
                // Listening before streaming starts, so its first request
                // for a frame is here by the first frame.
                events.arm()?;
                Some(events)
            } else {
                None
            };
            // Again for encoders that take these only once the types are set.
            // Periodic keyframes allow recovery after packet loss without restarting the encoder.
            if let Some(api) = codec_api.as_ref() {
                let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
                let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &VARIANT::from(fps.max(1) * 2));
            }

            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;

            Ok(Self {
                codec: codec.to_owned(),
                transform,
                d3d_manager,
                async_events,
                pump: Pump::default(),
                failure: None,
                codec_api,
                width,
                height,
                output,
                output_sample,
                seq_header,
                alternatives: Vec::new(),
                activation: None,
                info: CandidateInfo::default(),
                in_use: None,
            })
        }
    }

    /// Replaces a failed encoder with the next candidate that configures.
    /// The failed one is shut down first: two hardware sessions at once is
    /// more than some GPUs allow. False, with `slot` empty, when none is left.
    pub(super) fn next_encoder(
        slot: &mut Option<Self>,
        codec: &str,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> bool {
        let Some(mut failed) = slot.take() else {
            return false;
        };
        // What failed since they were listed is left out too.
        let candidates = usable_now(std::mem::take(&mut failed.alternatives), codec, failed.surface());
        let d3d_manager = failed.d3d_manager.clone();
        drop(failed);
        let surface = if d3d_manager.is_some() { Surface::Gpu } else { Surface::Cpu };
        match try_video_encoders(candidates, codec, surface, |transform| {
            Self::from_transform(codec, transform, width, height, fps, bitrate, d3d_manager.clone())
        }) {
            Ok(encoder) => {
                *slot = Some(encoder);
                true
            }
            Err(_) => false,
        }
    }

    /// Asks for the next frame to be a keyframe. False when the encoder can't, so the
    /// caller must rebuild it instead.
    pub(crate) fn request_keyframe(&self) -> bool {
        // SAFETY: ICodecAPI::SetValue with a valid GUID and VARIANT.
        self.codec_api.as_ref().is_some_and(|api| {
            unsafe { api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32)) }.is_ok()
        })
    }

    /// Changes the target bitrate in place. False when the encoder can't.
    pub(crate) fn set_bitrate(&self, bitrate: u32) -> bool {
        // SAFETY: ICodecAPI::SetValue with a valid GUID and VARIANT.
        self.codec_api.as_ref().is_some_and(|api| {
            unsafe { api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(bitrate)) }.is_ok()
        })
    }

    /// Feeds one NV12 frame (`width * height * 3 / 2` bytes) and drains encoded
    /// Annex-B H.264 or H.265 access units `(is_keyframe, bytes)`.
    pub(crate) fn encode(
        &mut self,
        nv12: &[u8],
        hns: i64,
        dur_hns: i64,
        stop: &AtomicBool,
    ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
        let expected = (self.width as usize) * (self.height as usize) * 3 / 2;
        if nv12.len() < expected {
            return Ok(Vec::new());
        }
        // SAFETY: Media Foundation sample creation and MFT ProcessInput/ProcessOutput.
        unsafe {
            let sample = make_nv12_sample(&nv12[..expected], self.width, self.height, hns, dur_hns)?;
            self.encode_sample(&sample, dur_hns, stop)
        }
    }

    /// Feeds one GPU NV12 frame without CPU readback and drains encoded
    /// Annex-B H.264 or H.265 access units `(is_keyframe, bytes)`. The
    /// frame's texture is used again only once the encoder lets go of it.
    pub(crate) fn encode_surface(
        &mut self,
        mut frame: PooledFrame,
        hns: i64,
        dur_hns: i64,
        stop: &AtomicBool,
    ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
        // SAFETY: wraps the frame's texture in a DXGI surface buffer and submits it to the MFT.
        unsafe {
            let sample = make_dxgi_sample(&mut frame, hns, dur_hns)?;
            self.encode_sample(&sample, dur_hns, stop)
        }
    }

    /// Collects what the encoder has ready without feeding it a frame:
    /// for a tick with no texture free for one.
    pub(crate) fn collect(&mut self, stop: &AtomicBool) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
        if stop.load(Ordering::Relaxed) {
            return Err(MF_E_OPERATION_CANCELLED.into());
        }
        let mut out = Vec::new();
        if self.async_events.is_some() {
            // The frame this tick had no texture: one that holds them all
            // is given up on like one that stopped asking for frames.
            self.pump.no_frame(Instant::now());
            self.poll_events(Duration::ZERO)?;
            // SAFETY: one ProcessOutput per HaveOutput event.
            unsafe { self.serve_outputs(&mut out)? };
            self.check_pump()?;
        }
        Ok(out)
    }

    /// The encoder's class, as logged (`code=`).
    fn clsid_text(&self) -> String {
        format!("{:?}", self.info.clsid)
    }

    pub(super) fn kind(&self) -> &'static str {
        if self.async_events.is_some() { "async" } else { "sync" }
    }

    /// Logs the encoder's first output: it works. Which encoder and GPU
    /// it is goes as numbers, a driver's version too: as text it reads
    /// like an address, which the log hides.
    pub(super) fn log_ready(&self) {
        let counts = self.pump.counts();
        let gpu = self.info.adapter.and_then(adapter_identity);
        tracing::info!(
            codec = self.codec,
            backend = self.info.name,
            code = self.clsid_text(),
            format = self.surface().as_str(),
            kind = self.kind(),
            vendor = gpu.map(|gpu| gpu.vendor),
            gpu_device = gpu.map(|gpu| gpu.device),
            drv_a = gpu.map(|gpu| gpu.driver[0]),
            drv_b = gpu.map(|gpu| gpu.driver[1]),
            drv_c = gpu.map(|gpu| gpu.driver[2]),
            drv_d = gpu.map(|gpu| gpu.driver[3]),
            ms = self.pump.time_to_first_output().unwrap_or_default().as_millis() as u64,
            inputs = counts.inputs,
            empty_outputs = counts.empty_outputs,
            stream_changes = counts.stream_changes,
            "video encoder ready"
        );
    }

    pub(super) fn surface(&self) -> Surface {
        if self.d3d_manager.is_some() { Surface::Gpu } else { Surface::Cpu }
    }

    pub(super) fn memory_key(&self) -> Option<EncoderKey> {
        encoder_key(&self.info, &self.codec, self.surface(), adapter_identity)
    }

    /// The encoder works: it's no longer one that failed.
    fn remember_success(&self) {
        if let Some(key) = self.memory_key() {
            encoder_memory::with(|memory| memory.record_success(&key));
        }
    }

    /// Logs a failure and, when the encoder failed before its first
    /// frame, remembers it so it isn't tried again for nothing.
    pub(crate) fn note_failure(&self, error: &windows::core::Error) {
        self.log_failure(error);
        let Some(stage) = self.failure else {
            return;
        };
        if self.pump.started() || !is_encoder_fault(error.code()) {
            return;
        }
        if let Some(key) = self.memory_key() {
            let today = encoder_memory::today();
            encoder_memory::with(|memory| {
                memory.record_failure(&key, stage.as_str(), error.code().0, today, Instant::now())
            });
        }
    }

    /// Logs which step failed and what the encoder had done by then.
    pub(super) fn log_failure(&self, error: &windows::core::Error) {
        let counts = self.pump.counts();
        let gpu = self.info.adapter.and_then(adapter_identity);
        tracing::warn!(
            codec = self.codec,
            backend = self.info.name,
            code = self.clsid_text(),
            format = self.surface().as_str(),
            kind = self.kind(),
            vendor = gpu.map(|gpu| gpu.vendor),
            gpu_device = gpu.map(|gpu| gpu.device),
            drv_a = gpu.map(|gpu| gpu.driver[0]),
            drv_b = gpu.map(|gpu| gpu.driver[1]),
            drv_c = gpu.map(|gpu| gpu.driver[2]),
            drv_d = gpu.map(|gpu| gpu.driver[3]),
            state = self.failure.map_or("unknown", Stage::as_str),
            error = %error,
            started = self.pump.started(),
            inputs = counts.inputs,
            outputs = counts.outputs,
            empty_outputs = counts.empty_outputs,
            need_inputs = counts.need_inputs,
            have_outputs = counts.have_outputs,
            stream_changes = counts.stream_changes,
            skipped = counts.skipped,
            "video encoder failed"
        );
    }

    pub(super) fn fail(&mut self, stage: Stage, error: windows::core::Error) -> windows::core::Error {
        self.failure = Some(stage);
        error
    }

    unsafe fn encode_sample(
        &mut self,
        sample: &IMFSample,
        dur_hns: i64,
        stop: &AtomicBool,
    ) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
        let mut out = Vec::new();
        // SAFETY: Media Foundation MFT ProcessInput/ProcessOutput on live COM interfaces.
        unsafe {
            if self.async_events.is_some() {
                self.encode_async(sample, dur_hns, stop, &mut out)?;
            } else {
                self.encode_sync(sample, &mut out)?;
            }
        }
        Ok(out)
    }

    /// Feeds `sample` if the encoder asked for a frame, and collects every
    /// output it announced. One call of each per event, never more.
    unsafe fn encode_async(
        &mut self,
        sample: &IMFSample,
        dur_hns: i64,
        stop: &AtomicBool,
        out: &mut Vec<(bool, Vec<u8>)>,
    ) -> windows::core::Result<()> {
        if stop.load(Ordering::Relaxed) {
            return Err(MF_E_OPERATION_CANCELLED.into());
        }
        // One budget for this frame: waiting for the encoder to ask for it,
        // then for its output, so an encoder that answers at once has it
        // out on this tick.
        let deadline = Instant::now() + output_wait(dur_hns);
        // SAFETY: one ProcessInput per NeedInput event, one ProcessOutput per HaveOutput event.
        unsafe {
            self.poll_events(Duration::ZERO)?;
            self.serve_outputs(out)?;
            while !self.pump.wants_input() && self.wait_for_events(deadline, stop)? {
                self.serve_outputs(out)?;
            }
            let now = Instant::now();
            if self.pump.take_input(now) {
                match self.transform.ProcessInput(0, sample, 0) {
                    Ok(()) => self.pump.fed(now),
                    Err(e) if e.code() == MF_E_NOTACCEPTING => self.pump.input_refused(now),
                    Err(e) => return Err(self.fail(Stage::ProcessInput, e)),
                }
                let before = self.pump.counts().outputs;
                while self.pump.counts().outputs == before && self.wait_for_events(deadline, stop)? {
                    self.serve_outputs(out)?;
                }
            }
        }
        self.check_pump()
    }

    /// Fails if the encoder is stuck. One that has given back only empty
    /// outputs for a while (a still screen) is asked for a keyframe
    /// first, and given up on only if that doesn't come either.
    fn check_pump(&mut self) -> windows::core::Result<()> {
        let now = Instant::now();
        if self.pump.quiet_keyframe_due(now) {
            self.request_keyframe();
            self.pump.quiet_keyframe_asked(now);
        }
        if let Err(stage) = self.pump.check(now) {
            return Err(self.fail(stage, ERROR_TIMEOUT.to_hresult().into()));
        }
        Ok(())
    }

    /// Waits a moment for events, until `deadline`. False once it's passed.
    fn wait_for_events(&mut self, deadline: Instant, stop: &AtomicBool) -> windows::core::Result<bool> {
        if stop.load(Ordering::Relaxed) {
            return Err(MF_E_OPERATION_CANCELLED.into());
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(false);
        }
        // Short waits, so a stop is noticed.
        self.poll_events(left.min(Duration::from_millis(5)))?;
        Ok(true)
    }

    /// Takes in the encoder's events: the first waiting up to `timeout`,
    /// then all that have already arrived.
    pub(super) fn poll_events(&mut self, timeout: Duration) -> windows::core::Result<()> {
        let Some(events) = self.async_events.as_mut() else {
            return Ok(());
        };
        let mut wait = timeout;
        loop {
            match events.receive(wait) {
                Ok(Some(kind)) => self.pump.on_event(if kind == METransformNeedInput.0 as u32 {
                    Event::NeedInput
                } else if kind == METransformHaveOutput.0 as u32 {
                    Event::HaveOutput
                } else {
                    Event::Other
                }),
                Ok(None) => return Ok(()),
                Err(error) => {
                    self.failure = Some(Stage::Event);
                    return Err(error);
                }
            }
            wait = Duration::ZERO;
        }
    }

    /// One `ProcessOutput` for each output event received.
    unsafe fn serve_outputs(&mut self, out: &mut Vec<(bool, Vec<u8>)>) -> windows::core::Result<()> {
        while self.pump.take_output() {
            // SAFETY: allowed by the output event just taken.
            if unsafe { self.process_output(out)? } == OutputStep::StreamChange {
                // That used up the event: the frame comes with the next one.
                self.pump.stream_change();
            }
        }
        Ok(())
    }

    /// Lets an asynchronous encoder that's going away finish the frames
    /// it has in hand: the end of the stream, a drain, and each output it
    /// then announces taken, until it says the drain is complete. Its own
    /// work queue thread works on those frames, and shutting it down and
    /// releasing it under that work crashed inside NVIDIA's (#1449).
    /// False if it didn't finish within `TEARDOWN_DRAIN`.
    fn finish_async(&mut self) -> bool {
        if self.async_events.is_none() {
            return true;
        }
        // SAFETY: messages an asynchronous MFT takes at any time; after the
        // first it asks for no more frames.
        let asked = unsafe {
            self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0).is_ok()
                && self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0).is_ok()
        };
        if !asked {
            return false;
        }
        let deadline = Instant::now() + TEARDOWN_DRAIN;
        let mut discarded = Vec::new();
        loop {
            // An output that fails says nothing about the other frames, which
            // may still be worked on. Each try uses up an event, so this ends.
            // SAFETY: one ProcessOutput per HaveOutput event.
            while unsafe { self.serve_outputs(&mut discarded) }.is_err() {}
            discarded.clear();
            let Some(events) = self.async_events.as_mut() else {
                return false;
            };
            match events.receive(deadline.saturating_duration_since(Instant::now())) {
                Ok(Some(kind)) if kind == METransformDrainComplete.0 as u32 => return true,
                Ok(Some(kind)) if kind == METransformHaveOutput.0 as u32 => {
                    self.pump.on_event(Event::HaveOutput)
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => return false,
            }
        }
    }

    /// A synchronous encoder (Microsoft's software one): feed, then drain
    /// until it wants more.
    unsafe fn encode_sync(
        &mut self,
        sample: &IMFSample,
        out: &mut Vec<(bool, Vec<u8>)>,
    ) -> windows::core::Result<()> {
        // SAFETY: a synchronous MFT takes ProcessInput and ProcessOutput at any time.
        unsafe {
            let now = Instant::now();
            match self.transform.ProcessInput(0, sample, 0) {
                Ok(()) => {}
                Err(e) if e.code() == MF_E_NOTACCEPTING => {
                    self.drain_sync(out)?;
                    if let Err(e) = self.transform.ProcessInput(0, sample, 0) {
                        return Err(self.fail(Stage::ProcessInput, e));
                    }
                }
                Err(e) => return Err(self.fail(Stage::ProcessInput, e)),
            }
            self.pump.fed(now);
            self.drain_sync(out)
        }
    }

    unsafe fn drain_sync(&mut self, out: &mut Vec<(bool, Vec<u8>)>) -> windows::core::Result<()> {
        // A synchronous MFT may be asked again after a stream change; the
        // cap is for one that keeps saying it has output and gives none.
        for _ in 0..64 {
            // SAFETY: a synchronous MFT takes ProcessOutput at any time.
            if unsafe { self.process_output(out)? } == OutputStep::NeedMoreInput {
                return Ok(());
            }
        }
        Ok(())
    }

    /// One `ProcessOutput` call.
    pub(super) unsafe fn process_output(
        &mut self,
        out: &mut Vec<(bool, Vec<u8>)>,
    ) -> windows::core::Result<OutputStep> {
        // SAFETY: MFT output draining with reused pre-allocated or MFT-provided sample.
        unsafe {
            let allocated = if self.output.provides_samples {
                None
            } else {
                let s = match self.output_sample.take() {
                    Some(s) => s,
                    None => self.output.allocate()?,
                };
                if let Ok(b) = s.GetBufferByIndex(0) {
                    let _ = b.SetCurrentLength(0);
                }
                Some(s)
            };
            let mut data = MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(allocated),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            };
            let mut status = 0u32;
            let res = self.transform.ProcessOutput(0, std::slice::from_mut(&mut data), &mut status);
            let sample = ManuallyDrop::take(&mut data.pSample);
            let _ = ManuallyDrop::take(&mut data.pEvents);

            match res {
                Ok(()) => {
                    let Some(sample) = sample else {
                        // Nothing this time (a frame skipped on a still
                        // screen): it's still working.
                        self.pump.empty_output(Instant::now());
                        return Ok(OutputStep::Empty);
                    };
                    let packet = self.extract_packet(&sample);
                    if !self.output.provides_samples {
                        self.output_sample = Some(sample);
                    }
                    match packet {
                        Ok(Some((keyframe, bytes))) => {
                            let now = Instant::now();
                            self.pump.output(now);
                            if self.pump.counts().outputs == 1 {
                                self.log_ready();
                                self.remember_success();
                            }
                            if keyframe {
                                self.pump.keyframe_sent();
                            }
                            if self.pump.keyframe_out() {
                                out.push((keyframe, bytes));
                            } else if self.pump.keyframe_due(now) {
                                // The phone can't start from this one. Asked
                                // again until one comes: an encoder may take the
                                // request and not act on it.
                                self.request_keyframe();
                                self.pump.keyframe_asked(now);
                            }
                            Ok(OutputStep::Frame)
                        }
                        Ok(None) => {
                            self.pump.empty_output(Instant::now());
                            Ok(OutputStep::Empty)
                        }
                        Err(e) => Err(self.fail(Stage::ProcessOutput, e)),
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                    if !self.output.provides_samples
                        && let Some(s) = sample
                    {
                        self.output_sample = Some(s);
                    }
                    Ok(OutputStep::NeedMoreInput)
                }
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let header = self.seq_header.clone();
                    if let Err(e) = self.take_new_output_type() {
                        return Err(self.fail(Stage::StreamChange, e));
                    }
                    if self.seq_header != header {
                        // Frames before the next keyframe need parameters
                        // the phone doesn't have yet.
                        self.pump.stream_restarted();
                    }
                    // Some encoders lose the keyframe they had with the old
                    // type, and the phone needs one with the new parameters.
                    self.request_keyframe();
                    self.pump.keyframe_asked(Instant::now());
                    Ok(OutputStep::StreamChange)
                }
                Err(e) => {
                    if !self.output.provides_samples
                        && let Some(s) = sample
                    {
                        self.output_sample = Some(s);
                    }
                    Err(self.fail(Stage::ProcessOutput, e))
                }
            }
        }
    }

    /// The encoded frame in `sample`, with the parameter sets in front of
    /// a keyframe that lacks them. A keyframe is one the encoder marks as
    /// a clean point, or that holds an IDR (for HEVC, IRAP) picture.
    unsafe fn extract_packet(
        &mut self,
        sample: &IMFSample,
    ) -> windows::core::Result<Option<(bool, Vec<u8>)>> {
        // SAFETY: locks the sample's contiguous buffer and unlocks it before returning.
        unsafe {
            let clean = sample.GetUINT32(&MFSampleExtension_CleanPoint).map(|v| v != 0).unwrap_or(false);
            let buf: IMFMediaBuffer = sample.ConvertToContiguousBuffer()?;
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            buf.Lock(&mut ptr, None, Some(&mut len))?;
            let slice = std::slice::from_raw_parts(ptr, len as usize);
            let is_idr = clean
                || match self.codec.as_str() {
                    "h265" => has_h265_irap(slice),
                    _ => has_h264_idr(slice),
                };
            let has_parameters = match self.codec.as_str() {
                "h265" => has_h265_parameters(slice),
                _ => has_h264_sps(slice),
            };
            let mut bytes = Vec::new();
            if is_idr && !has_parameters {
                if self.seq_header.is_empty()
                    && let Ok(cur_out) = self.transform.GetOutputCurrentType(0)
                    && let Some(header) = sequence_header(&cur_out)
                {
                    self.seq_header = header;
                }
                bytes.extend_from_slice(&self.seq_header);
            }
            bytes.extend_from_slice(slice);
            buf.Unlock()?;
            Ok((!bytes.is_empty()).then_some((is_idr, bytes)))
        }
    }

    /// After `MF_E_TRANSFORM_STREAM_CHANGE`: sets the output type the
    /// encoder now offers and reads its new sequence header and stream info.
    unsafe fn take_new_output_type(&mut self) -> windows::core::Result<()> {
        let subtype = match self.codec.as_str() {
            "h265" => MFVideoFormat_HEVC,
            _ => MFVideoFormat_H264,
        };
        // SAFETY: Media Foundation media type negotiation on a live MFT.
        unsafe {
            let mut first = None;
            let mut chosen = None;
            for index in 0..32 {
                let Ok(offered) = self.transform.GetOutputAvailableType(0, index) else {
                    break;
                };
                if offered.GetGUID(&MF_MT_SUBTYPE).is_ok_and(|g| g == subtype) {
                    chosen = Some(offered);
                    break;
                }
                first.get_or_insert(offered);
            }
            let new_type = chosen.or(first).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            self.transform.SetOutputType(0, Some(&new_type), 0)?;
            let header = sequence_header(&new_type)
                .or_else(|| self.transform.GetOutputCurrentType(0).ok().and_then(|t| sequence_header(&t)));
            if let Some(header) = header {
                self.seq_header = header;
            }
            self.output_sample = None;
            self.output = OutputInfo::of(&self.transform)?;
            Ok(())
        }
    }
}

/// What one `ProcessOutput` call gave.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OutputStep {
    Frame,
    /// It succeeded with nothing in it.
    Empty,
    NeedMoreInput,
    StreamChange,
}

/// The parameter sets in a media type (`MF_MT_MPEG_SEQUENCE_HEADER`), if any.
#[cfg(windows)]
fn sequence_header(media_type: &IMFMediaType) -> Option<Vec<u8>> {
    // SAFETY: reads a blob attribute into a buffer of its size.
    unsafe {
        let len = media_type.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER).ok().filter(|&len| len > 0)?;
        let mut buf = vec![0u8; len as usize];
        media_type.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut buf, None).ok()?;
        Some(buf)
    }
}

/// How an encoder hands out its output.
#[cfg(windows)]
#[derive(Clone, Copy, Debug)]
pub(super) struct OutputInfo {
    /// It allocates the output samples (it must, or it can): pass none.
    pub(super) provides_samples: bool,
    pub(super) size: u32,
    /// The buffer alignment it needs, in bytes (0 or 1 for none).
    pub(super) alignment: u32,
}

#[cfg(windows)]
impl OutputInfo {
    pub(super) unsafe fn of(transform: &IMFTransform) -> windows::core::Result<Self> {
        // SAFETY: reads the output stream info of a configured MFT.
        let info = unsafe { transform.GetOutputStreamInfo(0)? };
        let provides =
            (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32;
        Ok(Self {
            provides_samples: info.dwFlags & provides != 0,
            size: info.cbSize.max(256 * 1024),
            alignment: info.cbAlignment,
        })
    }

    /// A reusable output sample with one buffer of the size and alignment asked for.
    pub(super) unsafe fn allocate(&self) -> windows::core::Result<IMFSample> {
        // SAFETY: allocates an IMFSample backed by a single IMFMediaBuffer.
        unsafe {
            let sample: IMFSample = MFCreateSample()?;
            let buffer: IMFMediaBuffer = if self.alignment > 1 {
                // Takes the alignment minus one (MF_16_BYTE_ALIGNMENT is 15).
                MFCreateAlignedMemoryBuffer(self.size, self.alignment.next_power_of_two() - 1)?
            } else {
                MFCreateMemoryBuffer(self.size)?
            };
            sample.AddBuffer(&buffer)?;
            Ok(sample)
        }
    }
}

/// An NV12 frame (`width * height * 3 / 2` bytes) as a sample, in a 2D
/// buffer as video frames should be; a plain buffer if that fails.
#[cfg(windows)]
pub(super) unsafe fn make_nv12_sample(
    nv12: &[u8],
    width: u32,
    height: u32,
    hns: i64,
    dur_hns: i64,
) -> windows::core::Result<IMFSample> {
    // SAFETY: Media Foundation buffer calls; copies stay within the locked buffer.
    unsafe {
        let buf = match nv12_2d_buffer(nv12, width, height) {
            Ok(buf) => buf,
            Err(error) => {
                tracing::debug!(%error, "2D video buffer unavailable; using a plain one");
                let buf: IMFMediaBuffer = MFCreateMemoryBuffer(nv12.len() as u32)?;
                let mut dst = std::ptr::null_mut();
                buf.Lock(&mut dst, None, None)?;
                std::ptr::copy_nonoverlapping(nv12.as_ptr(), dst, nv12.len());
                buf.Unlock()?;
                buf.SetCurrentLength(nv12.len() as u32)?;
                buf
            }
        };
        let sample: IMFSample = MFCreateSample()?;
        sample.AddBuffer(&buf)?;
        sample.SetSampleTime(hns)?;
        sample.SetSampleDuration(dur_hns.max(1))?;
        Ok(sample)
    }
}

/// Copies a packed NV12 frame into a new 2D buffer, row by row at the
/// buffer's own pitch.
#[cfg(windows)]
unsafe fn nv12_2d_buffer(nv12: &[u8], width: u32, height: u32) -> windows::core::Result<IMFMediaBuffer> {
    let (w, h) = (width as usize, height as usize);
    if nv12.len() < w * h * 3 / 2 || !h.is_multiple_of(2) {
        return Err(E_INVALIDARG.into());
    }
    // SAFETY: the copies are bounds-checked against the locked buffer's length and pitch.
    unsafe {
        let buf = MFCreate2DMediaBuffer(width, height, MFVideoFormat_NV12.data1, false)?;
        let two_d: IMF2DBuffer2 = buf.cast()?;
        let mut scanline0 = std::ptr::null_mut();
        let mut pitch = 0i32;
        let mut start = std::ptr::null_mut();
        let mut len = 0u32;
        two_d.Lock2DSize(MF2DBuffer_LockFlags_Write, &mut scanline0, &mut pitch, &mut start, &mut len)?;
        let fits = usize::try_from(pitch).is_ok_and(|pitch| {
            pitch >= w
                && scanline0 >= start
                && (scanline0 as usize - start as usize) + pitch * (h + h / 2) <= len as usize
        });
        if !fits {
            let _ = two_d.Unlock2D();
            return Err(E_FAIL.into());
        }
        let pitch = pitch as usize;
        // The Y plane, then the interleaved UV plane right after it at the same pitch.
        for row in 0..h + h / 2 {
            std::ptr::copy_nonoverlapping(nv12.as_ptr().add(row * w), scanline0.add(row * pitch), w);
        }
        two_d.Unlock2D()?;
        buf.SetCurrentLength(two_d.GetContiguousLength()?)?;
        Ok(buf)
    }
}

#[cfg(windows)]
unsafe fn make_dxgi_sample(
    frame: &mut PooledFrame,
    hns: i64,
    dur_hns: i64,
) -> windows::core::Result<IMFSample> {
    // SAFETY: wraps the texture in a DXGI surface buffer and attaches sample timing.
    unsafe {
        let buf: IMFMediaBuffer =
            MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, frame.texture(), 0, false)?;
        if let Ok(two_d) = buf.cast::<IMF2DBuffer>()
            && let Ok(len) = two_d.GetContiguousLength()
        {
            let _ = buf.SetCurrentLength(len);
        }
        // A tracked sample says when the encoder has let go of it, and the
        // texture is free again then. Without one, it's free once this
        // call is done, as before.
        let tracked = MFCreateTrackedSample().ok();
        let sample: IMFSample = match tracked.as_ref() {
            Some(tracked) => tracked.cast()?,
            None => MFCreateSample()?,
        };
        sample.AddBuffer(&buf)?;
        sample.SetSampleTime(hns)?;
        sample.SetSampleDuration(dur_hns.max(1))?;
        if let Some(tracked) = tracked
            && let Some(busy) = frame.hand_off()
        {
            let released: IMFAsyncCallback = FrameReleased { busy: Arc::clone(&busy) }.into();
            if tracked.SetAllocator(&released, None).is_err() {
                busy.store(false, Ordering::Release);
            }
        }
        Ok(sample)
    }
}

/// Frees a pooled frame's texture once the encoder has let go of its sample.
#[cfg(windows)]
#[windows::core::implement(IMFAsyncCallback)]
pub(super) struct FrameReleased {
    pub(super) busy: Arc<AtomicBool>,
}

#[cfg(windows)]
impl IMFAsyncCallback_Impl for FrameReleased_Impl {
    fn GetParameters(&self, _: *mut u32, _: *mut u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Invoke(&self, _: windows::core::Ref<IMFAsyncResult>) -> windows::core::Result<()> {
        self.busy.store(false, Ordering::Release);
        Ok(())
    }
}

#[cfg(windows)]
pub(super) fn new_pc_encoder(
    codec: &str,
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
) -> Result<ScreenEncoder, String> {
    ScreenEncoder::new_for_codec(codec, width, height, fps, bitrate).map_err(|error| error.to_string())
}

#[cfg(windows)]
pub(super) fn new_pc_gpu_encoder_with_fallback(
    codec: &mut String,
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
    device: &ID3D11Device,
    adapter_luid: u64,
) -> Result<ScreenEncoder, String> {
    match ScreenEncoder::new_gpu(codec, width, height, fps, bitrate, device, adapter_luid) {
        Ok(encoder) => Ok(encoder),
        Err(error) if codec == "h265" => {
            tracing::info!(%error, "HEVC GPU screen encoder unavailable; trying H.264 GPU encoder");
            match ScreenEncoder::new_gpu("h264", width, height, fps, bitrate, device, adapter_luid) {
                Ok(encoder) => {
                    *codec = "h264".into();
                    Ok(encoder)
                }
                Err(h264_error) => Err(h264_error.to_string()),
            }
        }
        Err(error) => Err(error.to_string()),
    }
}

/// `src_tex` scaled and converted to NV12 in a texture the encoder
/// doesn't hold; None while it holds them all.
#[cfg(windows)]
pub(super) fn convert_to_gpu_nv12(
    gpu_nv12: &mut Option<GpuFrameConverter>,
    device: &ID3D11Device,
    src_tex: &ID3D11Texture2D,
    dst_w: u32,
    dst_h: u32,
) -> windows::core::Result<Option<PooledFrame>> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: valid D3D11 texture interface.
    unsafe { src_tex.GetDesc(&mut desc) };
    let src_size = (desc.Width, desc.Height);
    let dst_size = (dst_w, dst_h);
    if !gpu_nv12.as_ref().is_some_and(|conv| conv.matches(device, src_size, dst_size)) {
        *gpu_nv12 = Some(GpuFrameConverter::nv12(device, src_size, dst_size)?);
    }
    gpu_nv12.as_mut().ok_or_else(|| windows::core::Error::from(E_FAIL))?.convert_pooled(src_tex, None)
}

/// Encodes a GPU frame, or with every texture held by the encoder,
/// collects what it has ready so it lets go of some.
#[cfg(windows)]
pub(super) fn encode_gpu_frame(
    enc: &mut ScreenEncoder,
    frame: Option<PooledFrame>,
    hns: i64,
    dur_hns: i64,
    stop: &AtomicBool,
) -> windows::core::Result<Vec<(bool, Vec<u8>)>> {
    match frame {
        Some(frame) => enc.encode_surface(frame, hns, dur_hns, stop),
        None => enc.collect(stop),
    }
}

#[cfg(windows)]
pub(super) fn primary_screen_dimensions() -> (u32, u32) {
    // SAFETY: Win32 GDI device context and system metrics calls with balanced ReleaseDC.
    unsafe {
        let hdc = GetDC(None);
        let pw = if !hdc.is_invalid() { GetDeviceCaps(Some(hdc), DESKTOPHORZRES) } else { 0 };
        let ph = if !hdc.is_invalid() { GetDeviceCaps(Some(hdc), DESKTOPVERTRES) } else { 0 };
        if !hdc.is_invalid() {
            let _ = ReleaseDC(None, hdc);
        }
        (
            if pw > 0 { pw as u32 } else { GetSystemMetrics(SM_CXSCREEN).max(640) as u32 },
            if ph > 0 { ph as u32 } else { GetSystemMetrics(SM_CYSCREEN).max(480) as u32 },
        )
    }
}

/// Captures the primary desktop monitor into `bgra` scaled to `(dst_w, dst_h)`,
/// with the pointer, and returns the current physical screen dimensions
/// `(src_w, src_h)`. With `region` (physical screen pixels), captures only
/// that, without the pointer (Play on phone), and returns its size.
#[cfg(windows)]
pub(super) fn capture_screen(
    region: Option<RECT>,
    dst_w: u32,
    dst_h: u32,
    bgra: &mut Vec<u8>,
) -> Option<(u32, u32)> {
    capture_rect(region.map(|r| (r, false)), dst_w, dst_h, bgra)
}

/// One scaled frame for the source picker, without starting a video stream.
#[cfg(windows)]
pub(crate) fn display_thumbnail(display: platform::displays::Display) -> Vec<u8> {
    let scale = (144.0 / f64::from(display.width())).min(96.0 / f64::from(display.height())).min(1.0);
    let width = ((f64::from(display.width()) * scale).round() as u32).max(1);
    let height = ((f64::from(display.height()) * scale).round() as u32).max(1);
    let mut bgra = Vec::new();
    if display.current_area() != Some(display.rect)
        || capture_screen(Some(display.rect), width, height, &mut bgra).is_none()
        || display.current_area() != Some(display.rect)
    {
        return Vec::new();
    }
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    let bitmap = platform::image::Bitmap { width, height, bgra };
    platform::image::encode_png(&bitmap)
        .ok()
        .filter(|bytes| bytes.len() <= nectarlink_protocol::messages::mirror::MAX_PREVIEW_BYTES)
        .unwrap_or_default()
}

/// What the phone views: the screen at `area` (another screen than the
/// main one, #442) or else the main one, with the pointer.
#[cfg(windows)]
pub(super) fn capture_shown(area: Option<RECT>, dst_w: u32, dst_h: u32, bgra: &mut Vec<u8>) -> bool {
    capture_rect(area.map(|a| (a, true)), dst_w, dst_h, bgra).is_some()
}

/// [`capture_screen`], with `region`'s flag saying whether to draw the
/// pointer there (a whole screen) or not (a player's window).
#[cfg(windows)]
fn capture_rect(
    region: Option<(RECT, bool)>,
    dst_w: u32,
    dst_h: u32,
    bgra: &mut Vec<u8>,
) -> Option<(u32, u32)> {
    let pointer = region.is_none_or(|(_, pointer)| pointer);
    let region = region.map(|(r, _)| r);
    // SAFETY: Win32 GDI device context and bitmap calls with balanced cleanup.
    unsafe {
        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            return None;
        }
        let (src_x, src_y, src_w, src_h) = match region {
            Some(r) => (r.left, r.top, (r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32),
            None => {
                let phys_w = GetDeviceCaps(Some(hdc_screen), DESKTOPHORZRES);
                let phys_h = GetDeviceCaps(Some(hdc_screen), DESKTOPVERTRES);
                let w = if phys_w > 0 { phys_w } else { GetSystemMetrics(SM_CXSCREEN) }.max(1) as u32;
                let h = if phys_h > 0 { phys_h } else { GetSystemMetrics(SM_CYSCREEN) }.max(1) as u32;
                (0, 0, w, h)
            }
        };

        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        if hdc_mem.is_invalid() {
            let _ = ReleaseDC(None, hdc_screen);
            return None;
        }
        let hbm = CreateCompatibleBitmap(hdc_screen, dst_w as i32, dst_h as i32);
        if hbm.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(None, hdc_screen);
            return None;
        }
        let old = SelectObject(hdc_mem, hbm.into());
        if old.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            let _ = DeleteObject(hbm.into());
            let _ = ReleaseDC(None, hdc_screen);
            return None;
        }
        let _ = SetStretchBltMode(hdc_mem, HALFTONE);
        let ok = StretchBlt(
            hdc_mem,
            0,
            0,
            dst_w as i32,
            dst_h as i32,
            Some(hdc_screen),
            src_x,
            src_y,
            src_w as i32,
            src_h as i32,
            SRCCOPY,
        )
        .as_bool();

        // Draw the mouse cursor at its scaled position so the phone user sees where they point.
        let mut ci = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            flags: Default::default(),
            hCursor: Default::default(),
            ptScreenPos: POINT::default(),
        };
        if pointer && GetCursorInfo(&mut ci).is_ok() && (ci.flags.0 & CURSOR_SHOWING.0) != 0 {
            // The image's top-left, so its hotspot lands on the pointer's spot.
            let (hx, hy) = cursor_hotspot(ci.hCursor);
            let cx = (((ci.ptScreenPos.x - src_x) as i64) * (dst_w as i64) / (src_w as i64)) as i32 - hx;
            let cy = (((ci.ptScreenPos.y - src_y) as i64) * (dst_h as i64) / (src_h as i64)) as i32 - hy;
            let _ = DrawIconEx(hdc_mem, cx, cy, ci.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
        }

        let needed = (dst_w as usize) * (dst_h as usize) * 4;
        bgra.resize(needed, 0);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dst_w as i32,
                biHeight: -(dst_h as i32), // Top-down DIB.
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: needed as u32,
                ..Default::default()
            },
            ..Default::default()
        };

        // GetDIBits requires the captured bitmap to be detached from the drawing DC.
        let detached = SelectObject(hdc_mem, old) == hbm.into();
        let _ = DeleteDC(hdc_mem);
        let lines = if ok && detached {
            GetDIBits(
                hdc_screen,
                hbm,
                0,
                dst_h,
                Some(bgra.as_mut_ptr().cast()),
                &mut bmi,
                windows::Win32::Graphics::Gdi::DIB_RGB_COLORS,
            )
        } else {
            0
        };
        let _ = DeleteObject(hbm.into());
        let _ = ReleaseDC(None, hdc_screen);

        if lines == dst_h as i32 { Some((src_w, src_h)) } else { None }
    }
}

#[cfg(windows)]
pub(super) type CaptureError = &'static str;

/// Why a phone can't be a monitor: nothing makes one here.
#[cfg(windows)]
pub(super) const NO_VIRTUAL_MONITOR: CaptureError = "there is no virtual monitor for the phone";

/// Whether it ended because there's no screen to be a phone's monitor.
#[cfg(windows)]
pub(super) fn has_no_monitor(error: &CaptureError) -> bool {
    *error == NO_VIRTUAL_MONITOR
}
