// SPDX-License-Identifier: MPL-2.0

use nectarlink_core as core;

use super::*;

// ---- Conversions ----

impl ScreenLit {
    /// The `mirror.notice` code that says so.
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::PickedUp => core::MIRROR_NOTICE_SCREEN_LIT_HERE,
            Self::Alert => core::MIRROR_NOTICE_SCREEN_LIT_ALERT,
        }
    }
}

impl From<core::DeviceKind> for DeviceKind {
    fn from(kind: core::DeviceKind) -> Self {
        match kind {
            core::DeviceKind::Phone => DeviceKind::Phone,
            core::DeviceKind::Tablet => DeviceKind::Tablet,
            core::DeviceKind::Desktop => DeviceKind::Desktop,
            core::DeviceKind::Laptop => DeviceKind::Laptop,
            core::DeviceKind::Server => DeviceKind::Server,
            core::DeviceKind::Unknown => DeviceKind::Unknown,
        }
    }
}

impl From<DeviceKind> for core::DeviceKind {
    fn from(kind: DeviceKind) -> Self {
        match kind {
            DeviceKind::Phone => core::DeviceKind::Phone,
            DeviceKind::Tablet => core::DeviceKind::Tablet,
            DeviceKind::Desktop => core::DeviceKind::Desktop,
            DeviceKind::Laptop => core::DeviceKind::Laptop,
            DeviceKind::Server => core::DeviceKind::Server,
            DeviceKind::Unknown => core::DeviceKind::Unknown,
        }
    }
}

impl From<core::ScreenRect> for ScreenRect {
    fn from(r: core::ScreenRect) -> Self {
        ScreenRect { x: r.x, y: r.y, w: r.w, h: r.h }
    }
}

impl From<ScreenRect> for core::ScreenRect {
    fn from(r: ScreenRect) -> Self {
        core::ScreenRect { x: r.x, y: r.y, w: r.w, h: r.h }
    }
}

impl From<core::ScreenCorners> for ScreenCorners {
    fn from(c: core::ScreenCorners) -> Self {
        ScreenCorners { tl: c.tl, tr: c.tr, br: c.br, bl: c.bl }
    }
}

impl From<ScreenCorners> for core::ScreenCorners {
    fn from(c: ScreenCorners) -> Self {
        core::ScreenCorners { tl: c.tl, tr: c.tr, br: c.br, bl: c.bl }
    }
}

impl From<core::ScreenShape> for ScreenShape {
    fn from(s: core::ScreenShape) -> Self {
        ScreenShape {
            v: s.v,
            aspect: s.aspect,
            corners: s.corners.map(Into::into),
            cutouts: s.cutouts.into_iter().map(Into::into).collect(),
            cutout_path: s.cutout_path,
        }
    }
}

impl From<ScreenShape> for core::ScreenShape {
    fn from(s: ScreenShape) -> Self {
        core::ScreenShape {
            v: s.v,
            aspect: s.aspect,
            corners: s.corners.map(Into::into),
            cutouts: s.cutouts.into_iter().map(Into::into).collect(),
            cutout_path: s.cutout_path,
        }
    }
}

impl From<core::DeviceInfo> for DeviceInfo {
    fn from(i: core::DeviceInfo) -> Self {
        DeviceInfo {
            name: i.name,
            kind: i.kind.into(),
            os: i.os,
            os_version: i.os_ver,
            model: i.model,
            accent: i.accent,
            screen: i.screen.map(Into::into),
            install_id: i.install_id,
        }
    }
}

impl From<DeviceInfo> for core::DeviceInfo {
    fn from(i: DeviceInfo) -> Self {
        core::DeviceInfo {
            name: i.name,
            kind: i.kind.into(),
            os: i.os,
            os_ver: i.os_version,
            model: i.model,
            accent: i.accent,
            screen: i.screen.map(Into::into),
            install_id: i.install_id,
            app: None,
        }
        .sanitized()
    }
}

impl From<core::PowerLevel> for PowerLevel {
    fn from(p: core::PowerLevel) -> Self {
        match p.effective() {
            core::PowerLevel::Assist => PowerLevel::Assist,
            core::PowerLevel::Elevated => PowerLevel::Elevated,
            core::PowerLevel::NotApplicable => PowerLevel::NotApplicable,
            core::PowerLevel::Basic | core::PowerLevel::Unknown => PowerLevel::Basic,
        }
    }
}

impl From<PowerLevel> for core::PowerLevel {
    fn from(p: PowerLevel) -> Self {
        match p {
            PowerLevel::Basic => core::PowerLevel::Basic,
            PowerLevel::Assist => core::PowerLevel::Assist,
            PowerLevel::Elevated => core::PowerLevel::Elevated,
            PowerLevel::NotApplicable => core::PowerLevel::NotApplicable,
        }
    }
}

impl From<core::Battery> for Battery {
    fn from(b: core::Battery) -> Self {
        Battery {
            level: b.level,
            charging: b.charging,
            plugged: b.plugged,
            full_in: b.full_in,
            cell_bars: b.cell_bars,
            cell_type: b.cell_type,
            wifi_bars: b.wifi_bars,
            unplug_at: b.unplug_at,
            plug_in_at: b.plug_in_at,
            saver: b.saver,
        }
    }
}

impl From<Battery> for core::Battery {
    fn from(b: Battery) -> Self {
        core::Battery {
            level: b.level.min(100),
            charging: b.charging,
            plugged: b.plugged,
            full_in: b.full_in,
            cell_bars: b.cell_bars,
            cell_type: b.cell_type,
            wifi_bars: b.wifi_bars,
            unplug_at: b.unplug_at,
            plug_in_at: b.plug_in_at,
            saver: b.saver,
        }
        .sanitized()
    }
}

impl From<LinkState> for Link {
    fn from(l: LinkState) -> Self {
        match l {
            LinkState::Offline { last_seen } => Link::Offline { last_seen },
            LinkState::Connecting => Link::Connecting,
            LinkState::Online { path, rtt_ms } => Link::Online {
                relayed: path == ConnectionPath::Relay,
                usb: path == ConnectionPath::Usb,
                bluetooth: path == ConnectionPath::Bluetooth,
                usb_network: path == ConnectionPath::UsbNetwork,
                rtt_ms,
            },
        }
    }
}

impl From<core::PairedDevice> for PairedDevice {
    fn from(d: core::PairedDevice) -> Self {
        PairedDevice {
            id: d.id.to_string(),
            info: d.info.into(),
            paired_at: d.paired_at,
            link: d.link.into(),
            can_wake: d.can_wake,
            reconnect: d.reconnect,
            bluetooth_only: d.bluetooth_only,
            bluetooth_only_there: d.bluetooth_only_there,
            can_be_bluetooth_only: d.can_be_bluetooth_only,
            removed_by_peer: d.removed_by_peer,
            too_old: d.too_old,
        }
    }
}

impl From<core::DiscoveredDevice> for DiscoveredDevice {
    fn from(d: core::DiscoveredDevice) -> Self {
        DiscoveredDevice { id: d.id.to_string(), name: d.name }
    }
}

impl From<core::LocalSendPeer> for LocalSendPeer {
    fn from(p: core::LocalSendPeer) -> Self {
        LocalSendPeer {
            id: p.id.to_string(),
            alias: p.alias,
            device_model: p.device_model,
            device_type: p.device_type,
            fingerprint: p.fingerprint,
            ip: p.ip,
            port: p.port,
            protocol: p.protocol,
        }
    }
}

impl From<core::PairingFailure> for PairingFailure {
    fn from(f: core::PairingFailure) -> Self {
        match f {
            core::PairingFailure::Rejected => PairingFailure::Rejected,
            core::PairingFailure::Declined => PairingFailure::Declined,
            core::PairingFailure::Cancelled => PairingFailure::Cancelled,
            core::PairingFailure::Expired => PairingFailure::Expired,
            core::PairingFailure::Unreachable => PairingFailure::Unreachable,
            core::PairingFailure::NotPairing => PairingFailure::NotPairing,
            core::PairingFailure::TooOld => PairingFailure::TooOld,
            core::PairingFailure::Other(message) => PairingFailure::Other { message },
        }
    }
}

impl From<core::PairingUnreached> for PairingUnreached {
    fn from(why: core::PairingUnreached) -> Self {
        match why {
            core::PairingUnreached::NoNetwork => PairingUnreached::NoNetwork,
            core::PairingUnreached::OtherNetwork => PairingUnreached::OtherNetwork,
            core::PairingUnreached::ShutOut => PairingUnreached::ShutOut,
            core::PairingUnreached::NoAnswer => PairingUnreached::NoAnswer,
        }
    }
}

impl From<core::LiveSegment> for LiveSegment {
    fn from(s: core::LiveSegment) -> Self {
        LiveSegment { length: s.length, color: s.color }
    }
}

impl From<LiveSegment> for core::LiveSegment {
    fn from(s: LiveSegment) -> Self {
        core::LiveSegment { length: s.length, color: s.color }
    }
}

impl From<core::LivePoint> for LivePoint {
    fn from(p: core::LivePoint) -> Self {
        LivePoint { position: p.position, color: p.color }
    }
}

impl From<LivePoint> for core::LivePoint {
    fn from(p: LivePoint) -> Self {
        core::LivePoint { position: p.position, color: p.color }
    }
}

impl From<core::NotificationLive> for NotificationLive {
    fn from(l: core::NotificationLive) -> Self {
        NotificationLive {
            v: l.v,
            progress: l.progress,
            max: l.max,
            indeterminate: l.indeterminate,
            chip: l.chip,
            segments: l.segments.into_iter().map(Into::into).collect(),
            points: l.points.into_iter().map(Into::into).collect(),
            chronometer: l.chronometer,
            countdown: l.countdown,
        }
    }
}

impl From<NotificationLive> for core::NotificationLive {
    fn from(l: NotificationLive) -> Self {
        core::NotificationLive {
            v: l.v,
            progress: l.progress,
            max: l.max,
            indeterminate: l.indeterminate,
            chip: l.chip,
            segments: l.segments.into_iter().map(Into::into).collect(),
            points: l.points.into_iter().map(Into::into).collect(),
            chronometer: l.chronometer,
            countdown: l.countdown,
        }
    }
}

impl From<core::TaskNotify> for TaskNotify {
    fn from(t: core::TaskNotify) -> Self {
        TaskNotify {
            id: t.id,
            title: t.title,
            active: t.active,
            elapsed_ms: t.elapsed_ms,
            exit_code: t.exit_code,
        }
    }
}

impl From<TaskNotify> for core::TaskNotify {
    fn from(t: TaskNotify) -> Self {
        core::TaskNotify {
            id: t.id,
            title: t.title,
            active: t.active,
            elapsed_ms: t.elapsed_ms,
            exit_code: t.exit_code,
        }
    }
}

impl From<core::NotificationChatMessage> for NotificationChatMessage {
    fn from(m: core::NotificationChatMessage) -> Self {
        NotificationChatMessage {
            sender: m.sender,
            text: m.text,
            time: m.time,
            self_sent: m.self_sent,
            avatar: m.avatar,
        }
    }
}

impl From<NotificationChatMessage> for core::NotificationChatMessage {
    fn from(m: NotificationChatMessage) -> Self {
        core::NotificationChatMessage {
            sender: m.sender,
            text: m.text,
            time: m.time,
            self_sent: m.self_sent,
            avatar: m.avatar,
        }
    }
}

impl From<core::NotificationConversation> for NotificationConversation {
    fn from(c: core::NotificationConversation) -> Self {
        NotificationConversation {
            v: c.v,
            id: c.id,
            unnamed: c.unnamed,
            title: c.title,
            group: c.group,
            avatar: c.avatar,
            messages: c.messages.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<NotificationConversation> for core::NotificationConversation {
    fn from(c: NotificationConversation) -> Self {
        core::NotificationConversation {
            v: c.v,
            id: c.id,
            unnamed: c.unnamed,
            title: c.title,
            group: c.group,
            avatar: c.avatar,
            messages: c.messages.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<core::SmsAttachment> for SmsAttachment {
    fn from(a: core::SmsAttachment) -> Self {
        SmsAttachment { mime: a.mime, data: a.data }
    }
}

impl From<SmsAttachment> for core::SmsAttachment {
    fn from(a: SmsAttachment) -> Self {
        core::SmsAttachment { mime: a.mime, data: a.data }
    }
}

impl From<core::Notification> for Notification {
    fn from(n: core::Notification) -> Self {
        Notification {
            key: n.key,
            app: n.app,
            app_name: n.app_name,
            title: n.title,
            text: n.text,
            sub: n.sub,
            when: n.when,
            actions: n
                .actions
                .into_iter()
                .map(|a| NotificationAction { id: a.id, title: a.title, reply: a.reply })
                .collect(),
            silent: n.silent,
            ongoing: n.ongoing,
            sounded: n.sounded,
            lock_screen: Some(n.lock_screen.into()),
            icon: n.icon,
            image: n.image,
            live: n.live.map(Into::into),
            conversation: n.conversation.map(Into::into),
        }
    }
}

impl From<Notification> for core::Notification {
    fn from(n: Notification) -> Self {
        core::Notification {
            key: n.key,
            app: n.app,
            app_name: n.app_name,
            title: n.title,
            text: n.text,
            sub: n.sub,
            when: n.when,
            actions: n
                .actions
                .into_iter()
                .map(|a| core::NotificationAction { id: a.id, title: a.title, reply: a.reply })
                .collect(),
            silent: n.silent,
            ongoing: n.ongoing,
            sounded: n.sounded,
            lock_screen: n.lock_screen.map(Into::into).unwrap_or_default(),
            icon: n.icon,
            image: n.image,
            live: n.live.map(Into::into),
            conversation: n.conversation.map(Into::into),
        }
    }
}

impl From<core::PhotoBackupState> for PhotoBackup {
    fn from(s: core::PhotoBackupState) -> Self {
        PhotoBackup {
            step: match s.step {
                core::PhotoBackupStep::Off => PhotoBackupStep::Off,
                core::PhotoBackupStep::Waiting => PhotoBackupStep::Waiting,
                core::PhotoBackupStep::Wifi => PhotoBackupStep::Wifi,
                core::PhotoBackupStep::Looking => PhotoBackupStep::Looking,
                core::PhotoBackupStep::Copying => PhotoBackupStep::Copying,
                core::PhotoBackupStep::Done => PhotoBackupStep::Done,
                core::PhotoBackupStep::Denied => PhotoBackupStep::Denied,
                core::PhotoBackupStep::Full => PhotoBackupStep::Full,
                core::PhotoBackupStep::Folder => PhotoBackupStep::Folder,
                core::PhotoBackupStep::Failed => PhotoBackupStep::Failed,
                core::PhotoBackupStep::Unknown => PhotoBackupStep::Unknown,
            },
            videos: s.videos,
            left: s.left,
            copied: s.copied,
            held: s.held,
            finished: s.finished,
        }
    }
}

impl From<core::RecordingMarker> for RecordingMarker {
    fn from(m: core::RecordingMarker) -> Self {
        RecordingMarker { at_ms: m.at_ms, label: m.label }
    }
}

impl From<RecordingMarker> for core::RecordingMarker {
    fn from(m: RecordingMarker) -> Self {
        core::RecordingMarker { at_ms: m.at_ms, label: m.label }
    }
}

impl From<core::Transfer> for Transfer {
    fn from(t: core::Transfer) -> Self {
        Transfer {
            id: t.id,
            device_id: t.device.to_string(),
            direction: match t.direction {
                core::Direction::Outgoing => TransferDirection::Outgoing,
                core::Direction::Incoming => TransferDirection::Incoming,
            },
            names: t.names,
            files: u32::try_from(t.files).unwrap_or(u32::MAX),
            total: t.total,
            done: t.done,
            reading: t.reading,
            status: match t.state {
                core::TransferState::Requested => TransferStatus::Requested,
                core::TransferState::Waiting => TransferStatus::Waiting,
                core::TransferState::Running => TransferStatus::Running,
                core::TransferState::Paused => TransferStatus::Paused,
                core::TransferState::Done { saved } => TransferStatus::Done {
                    saved: saved.into_iter().map(|p| p.to_string_lossy().into_owned()).collect(),
                },
                core::TransferState::Failed(failure) => TransferStatus::Failed {
                    reason: match failure {
                        core::TransferFailure::Denied => "denied",
                        core::TransferFailure::Unreachable => "unreachable",
                        core::TransferFailure::NoSpace => "noSpace",
                        core::TransferFailure::Interrupted => "interrupted",
                        core::TransferFailure::Integrity => "integrity",
                        core::TransferFailure::ShareAgain => "shareAgain",
                        core::TransferFailure::NoSpaceToWait => "noSpaceToWait",
                        core::TransferFailure::Other(_) => "other",
                    }
                    .into(),
                },
                core::TransferState::Cancelled => TransferStatus::Cancelled,
            },
            recording: t.recording,
            markers: t.markers.into_iter().map(Into::into).collect(),
            open_on_arrival: t.open_on_arrival,
            share_on_arrival: t.share_on_arrival,
        }
    }
}

pub(super) fn file_to_send(file: FileToSend) -> Result<core::OutgoingFile> {
    Ok(match file {
        FileToSend::Path { name, path, folder } => {
            core::OutgoingFile { name, folder, source: core::FileSource::Path(path.into()) }
        }
        FileToSend::Uri { name, uri, folder } => {
            core::OutgoingFile { name, folder, source: core::FileSource::Uri(uri) }
        }
        #[cfg(unix)]
        FileToSend::Fd { name, fd, folder } => {
            use std::os::fd::FromRawFd;
            if fd < 0 {
                return Err(NectarlinkError::Internal { reason: "invalid file descriptor".into() });
            }
            // SAFETY: the caller hands over an open descriptor it no longer
            // uses (documented on `FileToSend::Fd`); the File closes it.
            #[allow(unsafe_code)]
            let file = unsafe { std::fs::File::from_raw_fd(fd) };
            core::OutgoingFile { name, folder, source: core::FileSource::File(file) }
        }
        #[cfg(not(unix))]
        FileToSend::Fd { .. } => {
            return Err(NectarlinkError::Internal {
                reason: "file descriptors exist only on Android".into(),
            });
        }
    })
}

/// Converts every item first so all valid descriptors are owned by `File` (and
/// closed on drop) even when one item or a later check fails.
pub(super) fn files_to_send(files: Vec<FileToSend>) -> Result<Vec<core::OutgoingFile>> {
    let mut out = Vec::with_capacity(files.len());
    let mut first_err: Option<NectarlinkError> = None;
    for f in files {
        match file_to_send(f) {
            Ok(outgoing) => out.push(outgoing),
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    if let Some(err) = first_err {
        return Err(err);
    }
    Ok(out)
}

fn upgrade(u: core::features::Upgrade) -> Upgrade {
    let (action, target) = u.action.describe();
    Upgrade { action: action.into(), target, minutes: u.effort.minutes() }
}

impl From<FeatureState> for FeatureStatus {
    fn from(state: FeatureState) -> Self {
        match state {
            FeatureState::Available => FeatureStatus::Available,
            FeatureState::Partial { limit, upgrade: u } => {
                FeatureStatus::Partial { limit: limit.into(), upgrade: u.map(upgrade) }
            }
            FeatureState::Locked { upgrade: u } => FeatureStatus::Locked { upgrade: upgrade(u) },
            FeatureState::Unsupported { reason } => FeatureStatus::Unsupported { reason: reason.describe() },
        }
    }
}

pub(super) fn features(matrix: &CapabilityMatrix) -> Vec<Feature> {
    matrix.features.iter().map(|(id, state)| Feature { id: (*id).into(), status: (*state).into() }).collect()
}

impl Event {
    pub(super) fn from_node(event: NodeEvent) -> Option<Self> {
        Some(match event {
            NodeEvent::DeviceAdded(device) => Event::DeviceAdded { device: device.into() },
            NodeEvent::DeviceRemoved(id) => Event::DeviceRemoved { id: id.to_string() },
            NodeEvent::LinkChanged { device, link } => {
                Event::LinkChanged { id: device.to_string(), link: link.into() }
            }
            NodeEvent::PeerInfoChanged { device, info } => {
                Event::PeerInfoChanged { id: device.to_string(), info: info.into() }
            }
            NodeEvent::PeerPowerChanged { device, power } => {
                Event::PeerPowerChanged { id: device.to_string(), power: power.into() }
            }
            NodeEvent::PermissionAsked { device, what } => {
                Event::PermissionAsked { id: device.to_string(), what }
            }
            NodeEvent::WifiOffered { device, offer } => {
                Event::WifiOffered { id: device.to_string(), offer: offer.into() }
            }
            NodeEvent::WifiOfferEnded { device, offer } => {
                Event::WifiOfferEnded { id: device.to_string(), offer: offer.to_string() }
            }
            NodeEvent::WifiShareEnded { device, offer, end } => {
                Event::WifiShareEnded { id: device.to_string(), offer: offer.to_string(), end: end.into() }
            }
            NodeEvent::UpdateHint { device, channel, version } => {
                Event::UpdateHint { id: device.to_string(), channel, version }
            }
            NodeEvent::Battery { device, battery } => {
                Event::Battery { id: device.to_string(), battery: battery.into() }
            }
            NodeEvent::Ring { device, on } => Event::Ring { id: device.to_string(), on },
            NodeEvent::RemoteRing { device, on } => Event::RemoteRing { id: device.to_string(), on },
            NodeEvent::Discovered(device) => Event::Discovered { device: device.into() },
            NodeEvent::DiscoveryExpired(id) => Event::DiscoveryExpired { id: id.to_string() },
            NodeEvent::Pairing(PairingEvent::SasCode { peer, code, device, asked }) => {
                Event::PairingCode { peer: peer.to_string(), code, device: device.into(), asked }
            }
            NodeEvent::Pairing(PairingEvent::Paired(device)) => Event::Paired { device: device.into() },
            NodeEvent::Pairing(PairingEvent::Failed(failure)) => {
                Event::PairingFailed { failure: failure.into() }
            }
            NodeEvent::Capabilities(matrix) => {
                Event::Capabilities { id: matrix.device.to_string(), features: features(&matrix) }
            }
            NodeEvent::NotificationsReset { device, items } => Event::NotificationsReset {
                id: device.to_string(),
                items: items.into_iter().map(Into::into).collect(),
            },
            NodeEvent::NotificationPosted { device, notification } => {
                Event::NotificationPosted { id: device.to_string(), notification: notification.into() }
            }
            NodeEvent::NotificationRemoved { device, key } => {
                Event::NotificationRemoved { id: device.to_string(), key }
            }
            NodeEvent::ClipboardReceived { device } => Event::ClipboardReceived { id: device.to_string() },
            NodeEvent::ClipboardHistoryChanged => Event::ClipboardHistoryChanged,
            NodeEvent::Transfer(t) => Event::Transfer { transfer: t.into() },
            NodeEvent::MediaChanged { device, players } => Event::MediaChanged {
                id: device.to_string(),
                players: players.into_iter().map(Into::into).collect(),
            },
            NodeEvent::PhotoAdded { device, photo } => {
                Event::PhotoAdded { id: device.to_string(), photo_id: photo.id }
            }
            NodeEvent::Call { device, call } => {
                Event::CallChanged { id: device.to_string(), call_id: call.id }
            }
            NodeEvent::CallLogChanged { device } => Event::CallLogChanged { id: device.to_string() },
            NodeEvent::ContactsChanged { device } => Event::ContactsChanged { id: device.to_string() },
            NodeEvent::DiagLogAsked { device } => Event::DiagLogAsked { id: device.to_string() },
            NodeEvent::DiagLog { device, nonce, lines } => {
                let shared = lines.is_some();
                if !peer_log_arrived(device, nonce, lines) {
                    return None;
                }
                Event::ReportLogArrived { id: device.to_string(), shared }
            }
            NodeEvent::SmsChanged { device, thread } => Event::SmsChanged { id: device.to_string(), thread },
            NodeEvent::PhotosChanged { device } => Event::PhotosChanged { id: device.to_string() },
            // Phones ask; no phone is asked.
            NodeEvent::PhotoBackupWanted { .. } => return None,
            NodeEvent::PhotoBackup { device, state } => {
                Event::PhotoBackup { id: device.to_string(), backup: state.into() }
            }
            NodeEvent::PhotoBackupSending { device, sent, total, over } => {
                Event::PhotoBackupSending { id: device.to_string(), sent, total, over }
            }
            NodeEvent::Mirroring { device, session, on } => {
                Event::Mirroring { id: device.to_string(), session, on }
            }
            NodeEvent::MirrorNotice { device, session: core::MIRROR_SCREEN, code }
                if code == core::MIRROR_NOTICE_PC_CAPTURE_FAILED =>
            {
                Event::PcMirrorCaptureFailed { id: device.to_string() }
            }
            NodeEvent::MirrorNotice { device, session: core::MIRROR_SCREEN, code }
                if code == core::MIRROR_NOTICE_PC_REFUSED =>
            {
                Event::PcMirrorRefused { id: device.to_string() }
            }
            NodeEvent::MirrorNotice { device, session: core::MIRROR_SCREEN, code }
                if code == core::MIRROR_NOTICE_WEBCAM_IN_USE || code == core::MIRROR_NOTICE_MIC_IN_USE =>
            {
                Event::OtherPhoneInUse {
                    id: device.to_string(),
                    camera: code == core::MIRROR_NOTICE_WEBCAM_IN_USE,
                }
            }
            NodeEvent::MirrorNotice { device, session: core::MIRROR_SCREEN, code }
                if code == core::MIRROR_NOTICE_PC_SECURE_SCREEN
                    || code == core::MIRROR_NOTICE_PC_LOCKED
                    || code == core::MIRROR_NOTICE_PC_DESKTOP_BACK =>
            {
                Event::PcMirrorSecureScreen {
                    id: device.to_string(),
                    on: code != core::MIRROR_NOTICE_PC_DESKTOP_BACK,
                    locked: code == core::MIRROR_NOTICE_PC_LOCKED,
                }
            }
            NodeEvent::SecureDesktopActive { device, session_id, width, height, yes_to_sign } => Event::SecureDesktopActive {
                id: device.to_string(),
                session_id: session_id.to_vec(),
                width,
                height,
                yes_to_sign,
            },
            NodeEvent::SecureDesktopFrame { device, session_id, width, height, jpeg } => {
                Event::SecureDesktopFrame {
                    id: device.to_string(),
                    session_id: session_id.to_vec(),
                    width,
                    height,
                    jpeg,
                }
            }
            NodeEvent::SecureDesktopLive { device, session_id, live } => {
                Event::SecureDesktopLive { id: device.to_string(), session_id: session_id.to_vec(), live }
            }
            NodeEvent::SecureDesktopEnded { device, session_id, reason } => Event::SecureDesktopEnded {
                id: device.to_string(),
                session_id: session_id.to_vec(),
                reason,
            },
            NodeEvent::SecureDesktopEnrollAsk { device, replaces_pin, retry } => {
                Event::SecureDesktopEnrollAsk { id: device.to_string(), replaces_pin, retry }
            }
            NodeEvent::SecureDesktopEnrollEnded { device, enrolled, reason } => {
                Event::SecureDesktopEnrollEnded { id: device.to_string(), enrolled, reason }
            }
            NodeEvent::PhoneScreenOver { device, why } => {
                Event::PhoneScreenOver { id: device.to_string(), why: why.into() }
            }
            NodeEvent::PhoneScreenTouchBlocked { device } => {
                Event::PhoneScreenTouchBlocked { id: device.to_string() }
            }
            NodeEvent::Webcam { device, on, .. } => Event::Webcam { id: device.to_string(), on },
            NodeEvent::CameraCaptureRequested { .. }
            | NodeEvent::CameraCaptureReceived { .. }
            | NodeEvent::CameraCaptureCancelled { .. }
            | NodeEvent::PcMirrorRequested { .. }
            // Shown on PCs only.
            | NodeEvent::MirrorNotice { .. }
            | NodeEvent::MirrorEnded { .. }
            // A phone's microphone arrives on PCs only.
            | NodeEvent::Mic { .. } => return None,
            NodeEvent::RemoteInputRequested { device } => {
                Event::RemoteInputRequested { id: device.to_string() }
            }
            NodeEvent::PhoneToggles { device, toggles } => {
                Event::PhoneToggles { id: device.to_string(), toggles: toggles.into() }
            }
            NodeEvent::WakeInfoChanged { device, can_wake } => {
                Event::WakeInfoChanged { id: device.to_string(), can_wake }
            }
            NodeEvent::Proximity { device, view } => {
                Event::Proximity { id: device.to_string(), view: view.map(Into::into) }
            }
            // A PC's "moves away" rules: nothing for a phone.
            NodeEvent::PhoneWalked { .. } => return None,
            // Another phone's wallpaper: only a PC shows one.
            NodeEvent::Wallpaper { .. } => return None,
            NodeEvent::ProximityAsked { pc } => Event::ProximityAsked { id: pc.to_string() },
            NodeEvent::ReconnectChanged { device, on } => {
                Event::ReconnectChanged { id: device.to_string(), on }
            }
            NodeEvent::BluetoothOnlyChanged { device, on, there, possible } => {
                Event::BluetoothOnlyChanged { id: device.to_string(), on, there, possible }
            }
            NodeEvent::RemovedByPeer { device, removed } => {
                Event::RemovedByPeer { id: device.to_string(), removed }
            }
            NodeEvent::TooOldChanged { device, too_old } => {
                Event::TooOldChanged { id: device.to_string(), too_old }
            }
            NodeEvent::NetworkStuck => Event::NetworkStuck,
            NodeEvent::LanAnnouncementChanged => Event::LanAnnouncementChanged,
            NodeEvent::DoorbellChanged { device, set: false } => {
                Event::DoorbellEnded { id: device.to_string() }
            }
            // About a phone that sleeps: only PCs show, wake and wait for one.
            NodeEvent::DoorbellChanged { set: true, .. } | NodeEvent::Visited { .. } => return None,
            NodeEvent::AsleepChanged { .. } | NodeEvent::QueueDropped { .. } => return None,
            NodeEvent::DeckLayout { device, layout } => {
                Event::DeckLayout { id: device.to_string(), layout: layout.into() }
            }
            NodeEvent::DeckState { device, state } => {
                Event::DeckState { id: device.to_string(), state: state.into() }
            }
            NodeEvent::PcOutputs { device, outputs } => Event::PcOutputs {
                id: device.to_string(),
                outputs: outputs.into_iter().map(Into::into).collect(),
            },
            NodeEvent::PadRumble { device, strong, weak } => {
                Event::PadRumble { id: device.to_string(), strong, weak }
            }
            NodeEvent::PcBacklights { device, backlights } => Event::PcBacklights {
                id: device.to_string(),
                backlights: backlights.into_iter().map(Into::into).collect(),
            },
            NodeEvent::StorageRequested { device } => Event::StorageRequested { id: device.to_string() },
            NodeEvent::StorageChanged { device, path } => {
                Event::StorageChanged { id: device.to_string(), path }
            }
            NodeEvent::TimelineChanged => Event::TimelineChanged,
            NodeEvent::ChatReceived { device, id, text } => {
                Event::ChatReceived { id: device.to_string(), note_id: id, text }
            }
            NodeEvent::ChatChanged { device, id, text } => {
                Event::ChatChanged { id: device.to_string(), note_id: id, text }
            }
            NodeEvent::LocalSendChanged => Event::LocalSendChanged,
            NodeEvent::QueueChanged => Event::QueueChanged,
            NodeEvent::QueueDroppedOnUnpair { peer, peer_name, dropped_count } => {
                Event::QueueDroppedOnUnpair {
                    device_id: peer.to_string(),
                    device_name: peer_name,
                    dropped_count,
                }
            }
            NodeEvent::PcAudioFrame { device, sample_rate, channels, pcm } => {
                Event::PcAudioFrame { device: device.to_string(), sample_rate, channels, pcm }
            }
            NodeEvent::CallAudioUplink { device, pcm } => Event::CallAudioUplink { device: device.to_string(), pcm },
            NodeEvent::CallAudioTestUplink { device, pcm } => {
                Event::CallAudioTestUplink { device: device.to_string(), pcm }
            }
            NodeEvent::CallAudioTestEnded { device } => Event::CallAudioTestEnded { device: device.to_string() },
        })
    }
}

pub(super) fn parse_id(id: &str) -> Result<DeviceId> {
    id.parse().map_err(|_| NectarlinkError::InvalidDeviceId)
}
