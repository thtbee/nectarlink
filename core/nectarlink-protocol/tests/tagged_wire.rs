// SPDX-License-Identifier: MPL-2.0
//! Wire bytes written by the tagged releases `v0.1.0` and `v0.1.7`, read with
//! today's code.
//!
//! The fixtures under `tests/fixtures/<tag>/` were made by each tag's own
//! encoders (see `PROVENANCE.md` there), so they don't share a single line of
//! code with this crate as it is now. `wire_compat.rs` checks today's envelope
//! against a frozen copy while both use today's body types; these bytes also
//! catch a renamed or retyped body field.
//!
//! Each fixture is one exchange as it goes out on the wire: a control frame,
//! or a whole stream (header frame, body frames, then raw bytes or video
//! packets). For each one this test checks that:
//!
//! - today's readers take it apart frame by frame and packet by packet, with
//!   nothing left over;
//! - every body decodes to the exact values the tag encoded (fields added
//!   since then come out at their defaults) and passes today's validity checks;
//! - today's encoders, given the same values, write the very same bytes.

use nectarlink_protocol::{
    Envelope, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION, PacketKind, VideoPacket, decode_frame,
    messages::{
        ClipImage, ClipSet, DeviceInfo, DeviceKind, FileEntry, FilesOffer, Hello, HelloUpdate, MirrorConfig,
        MirrorStart, PowerLevel, RecordingMarker, ScreenCorners, ScreenRect, ScreenShape, StreamHeader, clip,
        files, mirror, types,
    },
    negotiate_version, read_frame, read_video_packet, video_packet_header, write_frame,
};

/// The release a fixture comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    V0_1_0,
    V0_1_7,
}

impl Tag {
    fn since_0_1_7(self) -> bool {
        self == Tag::V0_1_7
    }
}

/// One fixture file: its name and bytes.
struct Fixture {
    name: &'static str,
    bytes: &'static [u8],
}

macro_rules! fixtures {
    ($tag:literal: $($name:literal),+ $(,)?) => {
        &[$(Fixture { name: $name, bytes: include_bytes!(concat!("fixtures/", $tag, "/", $name)) }),+]
    };
}

const V0_1_0: &[Fixture] = fixtures!("v0.1.0":
    "hello.bin",
    "hello_update.bin",
    "mirror_start.bin",
    "mirror_video_stream.bin",
    "files_send_stream.bin",
    "files_send_recording_stream.bin",
    "clip_set.bin",
    "clip_image_stream.bin",
);

const V0_1_7: &[Fixture] = fixtures!("v0.1.7":
    "hello.bin",
    "hello_update.bin",
    "mirror_start.bin",
    "mirror_video_stream.bin",
    "files_send_stream.bin",
    "files_send_recording_stream.bin",
    "clip_set.bin",
    "clip_image_stream.bin",
);

fn fixture(tag: Tag, name: &str) -> &'static [u8] {
    let set = match tag {
        Tag::V0_1_0 => V0_1_0,
        Tag::V0_1_7 => V0_1_7,
    };
    set.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no fixture {name} for {tag:?}")).bytes
}

// ---- The values each tag encoded (PROVENANCE.md lists the same) ----

fn caps() -> Vec<String> {
    ["clip", "clip.image", "files", "mirror.capture", "mirror.input"].map(String::from).to_vec()
}

fn device() -> DeviceInfo {
    DeviceInfo {
        name: "Fixture Phone".into(),
        kind: DeviceKind::Phone,
        os: "android".into(),
        os_ver: "14".into(),
        model: Some("Pixel 8".into()),
        accent: Some(0xFF67_50A4),
        screen: Some(ScreenShape {
            v: 1,
            aspect: 0.5,
            corners: Some(ScreenCorners { tl: 0.125, tr: 0.125, br: 0.0625, bl: 0.0625 }),
            cutouts: vec![ScreenRect { x: 0.4375, y: 0.0, w: 0.125, h: 0.03125 }],
            cutout_path: None,
        }),
        install_id: Some("0123456789abcdef0123456789abcdef".into()),
        app: None,
    }
}

const LOCALSEND: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

fn hello(tag: Tag) -> Hello {
    Hello {
        proto: 0,
        min: 0,
        app: match tag {
            Tag::V0_1_0 => "0.1.0".into(),
            Tag::V0_1_7 => "0.1.7".into(),
        },
        device: device(),
        caps: caps(),
        power: PowerLevel::Assist,
        localsend: tag.since_0_1_7().then(|| LOCALSEND.into()),
        account: None,
        computer: None,
    }
}

fn hello_update(tag: Tag) -> HelloUpdate {
    HelloUpdate {
        caps: Some(caps()),
        power: Some(PowerLevel::Elevated),
        device: None,
        allows: tag.since_0_1_7().then(|| vec!["clipboard".into(), "files".into()]),
        usb_only: None,
        bluetooth_only: None,
    }
}

/// `mirror.start`, sent as request 3. 0.1.0 asks for the screen; 0.1.7 asks
/// for an app window, with the fields 0.1.0 doesn't have.
fn mirror_start(tag: Tag) -> MirrorStart {
    let base = MirrorStart {
        max_size: 1920,
        fps: 60,
        bitrate: 8_000_000,
        audio: true,
        session: mirror::SCREEN,
        app: None,
        stay_awake: true,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: None,
        window: None,
        no_prompt: false,
        notification_key: None,
        camera: false,
        monitor: None,
        continue_open: false,
        run: None,
    };
    match tag {
        Tag::V0_1_0 => base,
        Tag::V0_1_7 => MirrorStart {
            audio: false,
            session: 2,
            app: Some("com.example.notes".into()),
            stay_awake: false,
            app_user: Some(10),
            no_prompt: true,
            notification_key: Some("0|com.example.notes|42|null|10101".into()),
            ..base
        },
    }
}

const MIRROR_REQUEST_ID: u64 = 3;

fn mirror_config(tag: Tag) -> MirrorConfig {
    match tag {
        Tag::V0_1_0 => MirrorConfig {
            codec: mirror::H264.into(),
            width: 1080,
            height: 2400,
            session: mirror::SCREEN,
            display: None,
        },
        Tag::V0_1_7 => MirrorConfig {
            codec: mirror::H265.into(),
            width: 1080,
            height: 2400,
            session: 2,
            display: Some(7),
        },
    }
}

const KEYFRAME: (u64, &[u8]) =
    (1_000_000, &[0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x1F, 0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00]);
const FRAME: (u64, &[u8]) = (1_016_666, &[0, 0, 0, 1, 0x41, 0x9A, 0x02, 0x10]);

fn files_offer(tag: Tag) -> FilesOffer {
    FilesOffer {
        id: "fixture-transfer-0001".into(),
        files: vec![
            FileEntry {
                name: "notes.txt".into(),
                size: 1234,
                folder: None,
                blake3: Some("af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262".into()),
            },
            FileEntry {
                name: "photo.jpg".into(),
                size: 5_000_000_000,
                folder: Some("Trip/Day 1".into()),
                blake3: None,
            },
        ],
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
        share_on_arrival: tag.since_0_1_7(),
    }
}

fn recording_offer() -> FilesOffer {
    FilesOffer {
        id: "fixture-recording-0002".into(),
        files: vec![FileEntry { name: "Recording 1.m4a".into(), size: 480_000, folder: None, blake3: None }],
        recording: true,
        markers: vec![
            RecordingMarker { at_ms: 0, label: None },
            RecordingMarker { at_ms: 61_500, label: Some("Chorus".into()) },
        ],
        open_on_arrival: false,
        share_on_arrival: false,
    }
}

fn clip_set(tag: Tag) -> ClipSet {
    ClipSet {
        text: "h\u{e9}llo, w\u{f6}rld \u{2713}".into(),
        html: Some("<b>h\u{e9}llo</b>".into()),
        rtf: tag.since_0_1_7().then(|| "{\\rtf1 hello}".into()),
        sensitive: tag.since_0_1_7(),
        no_history: tag.since_0_1_7(),
    }
}

/// The clipboard image's bytes: a PNG signature, then 0 to 23.
fn image_bytes() -> Vec<u8> {
    [&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &(0u8..24).collect::<Vec<u8>>()].concat()
}

fn clip_image(tag: Tag) -> ClipImage {
    ClipImage { mime: "image/png".into(), size: image_bytes().len() as u64, no_history: tag.since_0_1_7() }
}

fn stream_header(svc: &str, op: &str, v: u32) -> StreamHeader {
    StreamHeader { svc: svc.into(), op: op.into(), v }
}

// ---- Reading a fixture with today's code ----

/// What is left of a fixture, read the way a receiver reads its stream.
struct Wire {
    name: String,
    rest: &'static [u8],
}

impl Wire {
    fn new(tag: Tag, name: &str) -> Self {
        Wire { name: format!("{tag:?}/{name}"), rest: fixture(tag, name) }
    }

    /// The next frame, as an envelope. The sync and async frame readers must
    /// agree on it.
    async fn envelope(&mut self) -> Envelope {
        let (payload, used) = decode_frame(self.rest)
            .unwrap_or_else(|e| panic!("{}: decode_frame: {e}", self.name))
            .unwrap_or_else(|| panic!("{}: decode_frame: incomplete frame", self.name));
        let payload = payload.to_vec();
        let before = self.rest.len();
        let read = read_frame(&mut self.rest)
            .await
            .unwrap_or_else(|e| panic!("{}: read_frame: {e}", self.name))
            .unwrap_or_else(|| panic!("{}: read_frame: end of stream", self.name));
        assert_eq!(read, payload, "{}: read_frame and decode_frame disagree", self.name);
        assert_eq!(before - self.rest.len(), used, "{}: frame length", self.name);
        Envelope::from_cbor(&read).unwrap_or_else(|e| panic!("{}: envelope: {e}", self.name))
    }

    async fn body<T: serde::de::DeserializeOwned>(&mut self, expected: &'static str) -> (Envelope, T) {
        let env = self.envelope().await;
        let body = env.expect_body(expected).unwrap_or_else(|e| panic!("{}: {expected}: {e}", self.name));
        (env, body)
    }

    async fn video(&mut self) -> VideoPacket {
        read_video_packet(&mut self.rest)
            .await
            .unwrap_or_else(|e| panic!("{}: read_video_packet: {e}", self.name))
            .unwrap_or_else(|| panic!("{}: read_video_packet: end of stream", self.name))
    }

    fn rest(self) -> &'static [u8] {
        self.rest
    }

    fn finish(self) {
        assert!(self.rest.is_empty(), "{}: {} bytes left over", self.name, self.rest.len());
    }
}

fn ids(env: &Envelope) -> (Option<u64>, Option<u64>) {
    (env.id, env.re)
}

async fn reads_hello(tag: Tag) {
    let mut wire = Wire::new(tag, "hello.bin");
    let (env, got) = wire.body::<Hello>(types::HELLO).await;
    wire.finish();
    assert_eq!(ids(&env), (None, None));
    assert_eq!(got, hello(tag));
    // Sanitizing rounds the screen's geometry but keeps everything this sent.
    let clean = got.device.clone().sanitized();
    assert_eq!((&clean.name, &clean.os, &clean.model), (&got.device.name, &got.device.os, &got.device.model));
    assert_eq!(clean.install_id, got.device.install_id);
    assert!(clean.screen.is_some_and(|s| s.cutouts.len() == 1 && s.corners.is_some()));
    assert_eq!(negotiate_version((PROTOCOL_VERSION, MIN_PROTOCOL_VERSION), (got.proto, got.min)), Some(0));
    assert_eq!(got.localsend_fingerprint(), tag.since_0_1_7().then_some(LOCALSEND));
}

async fn reads_hello_update(tag: Tag) {
    let mut wire = Wire::new(tag, "hello_update.bin");
    let (env, got) = wire.body::<HelloUpdate>(types::HELLO_UPDATE).await;
    wire.finish();
    assert_eq!(ids(&env), (None, None));
    assert_eq!(got, hello_update(tag));
}

async fn reads_mirror_start(tag: Tag) {
    let mut wire = Wire::new(tag, "mirror_start.bin");
    let (env, got) = wire.body::<MirrorStart>(types::MIRROR_START).await;
    wire.finish();
    assert_eq!(ids(&env), (Some(MIRROR_REQUEST_ID), None));
    assert_eq!(got, mirror_start(tag));
    assert!(got.is_valid(), "{tag:?}: mirror.start is no longer valid: {got:?}");
}

async fn reads_mirror_video_stream(tag: Tag) {
    let mut wire = Wire::new(tag, "mirror_video_stream.bin");
    let (_, header) = wire.body::<StreamHeader>(types::STREAM).await;
    assert_eq!(header, stream_header(mirror::SERVICE, mirror::OP_VIDEO, mirror::VERSION));

    let config = wire.video().await;
    assert_eq!((config.kind, config.time_us), (PacketKind::Config, 0));
    let got = MirrorConfig::from_cbor(&config.data).expect("mirror config");
    assert_eq!(got, mirror_config(tag));
    assert!(got.is_valid());

    let key = wire.video().await;
    assert_eq!((key.kind, key.time_us, key.data.as_slice()), (PacketKind::Keyframe, KEYFRAME.0, KEYFRAME.1));
    let frame = wire.video().await;
    assert_eq!((frame.kind, frame.time_us, frame.data.as_slice()), (PacketKind::Frame, FRAME.0, FRAME.1));

    let mut rest = wire.rest();
    assert_eq!(read_video_packet(&mut rest).await.expect("clean end"), None);
}

async fn reads_files_send_stream(tag: Tag) {
    let mut wire = Wire::new(tag, "files_send_stream.bin");
    let (_, header) = wire.body::<StreamHeader>(types::STREAM).await;
    assert_eq!(header, stream_header(files::SERVICE, files::OP_SEND, files::VERSION));
    let (env, offer) = wire.body::<FilesOffer>(files::OFFER).await;
    wire.finish();
    assert_eq!(ids(&env), (None, None));
    assert!(offer == files_offer(tag), "{tag:?}: files.offer decoded to {offer:?}");
    assert!(offer.is_valid());
    assert_eq!(offer.total_size(), 5_000_001_234);
}

async fn reads_files_send_recording_stream(tag: Tag) {
    let mut wire = Wire::new(tag, "files_send_recording_stream.bin");
    let (_, header) = wire.body::<StreamHeader>(types::STREAM).await;
    assert_eq!(header, stream_header(files::SERVICE, files::OP_SEND, files::VERSION));
    let (_, offer) = wire.body::<FilesOffer>(files::OFFER).await;
    wire.finish();
    assert!(offer == recording_offer(), "{tag:?}: recording offer decoded to {offer:?}");
    assert!(offer.is_valid());
}

async fn reads_clip_set(tag: Tag) {
    let mut wire = Wire::new(tag, "clip_set.bin");
    let (env, got) = wire.body::<ClipSet>(types::CLIP_SET).await;
    wire.finish();
    assert_eq!(ids(&env), (None, None));
    assert!(got == clip_set(tag), "{tag:?}: clip.set decoded to {got:?}");
    assert!(got.is_valid());
}

async fn reads_clip_image_stream(tag: Tag) {
    let mut wire = Wire::new(tag, "clip_image_stream.bin");
    let (_, header) = wire.body::<StreamHeader>(types::STREAM).await;
    assert_eq!(header, stream_header(clip::SERVICE, clip::OP_IMAGE, clip::VERSION));
    let (_, image) = wire.body::<ClipImage>(clip::IMAGE).await;
    assert_eq!(image, clip_image(tag));
    assert!(image.is_valid());
    let rest = wire.rest();
    assert_eq!(rest.len() as u64, image.size);
    assert_eq!(rest, image_bytes().as_slice());
}

async fn reads_every_fixture(tag: Tag) {
    reads_hello(tag).await;
    reads_hello_update(tag).await;
    reads_mirror_start(tag).await;
    reads_mirror_video_stream(tag).await;
    reads_files_send_stream(tag).await;
    reads_files_send_recording_stream(tag).await;
    reads_clip_set(tag).await;
    reads_clip_image_stream(tag).await;
}

// ---- Writing the same values with today's code ----

async fn frame(out: &mut Vec<u8>, env: Envelope) {
    write_frame(out, &env.to_cbor()).await.expect("write_frame");
}

fn packet(out: &mut Vec<u8>, kind: PacketKind, time_us: u64, data: &[u8]) {
    out.extend_from_slice(&video_packet_header(kind, time_us, data.len()).expect("packet header"));
    out.extend_from_slice(data);
}

fn new(t: &str, body: &impl serde::Serialize) -> Envelope {
    Envelope::new(t, body).expect("encodes")
}

/// Every fixture, written by today's encoders from the values above.
async fn written_today(tag: Tag) -> Vec<(&'static str, Vec<u8>)> {
    let mut all = Vec::new();

    let mut out = Vec::new();
    frame(&mut out, new(types::HELLO, &hello(tag))).await;
    all.push(("hello.bin", out));

    let mut out = Vec::new();
    frame(&mut out, new(types::HELLO_UPDATE, &hello_update(tag))).await;
    all.push(("hello_update.bin", out));

    let mut out = Vec::new();
    frame(&mut out, new(types::MIRROR_START, &mirror_start(tag)).with_id(MIRROR_REQUEST_ID)).await;
    all.push(("mirror_start.bin", out));

    let mut out = Vec::new();
    frame(&mut out, new(types::STREAM, &stream_header(mirror::SERVICE, mirror::OP_VIDEO, mirror::VERSION)))
        .await;
    packet(&mut out, PacketKind::Config, 0, &mirror_config(tag).to_cbor());
    packet(&mut out, PacketKind::Keyframe, KEYFRAME.0, KEYFRAME.1);
    packet(&mut out, PacketKind::Frame, FRAME.0, FRAME.1);
    all.push(("mirror_video_stream.bin", out));

    let files_header = stream_header(files::SERVICE, files::OP_SEND, files::VERSION);
    let mut out = Vec::new();
    frame(&mut out, new(types::STREAM, &files_header)).await;
    frame(&mut out, new(files::OFFER, &files_offer(tag))).await;
    all.push(("files_send_stream.bin", out));

    let mut out = Vec::new();
    frame(&mut out, new(types::STREAM, &files_header)).await;
    frame(&mut out, new(files::OFFER, &recording_offer())).await;
    all.push(("files_send_recording_stream.bin", out));

    let mut out = Vec::new();
    frame(&mut out, new(types::CLIP_SET, &clip_set(tag))).await;
    all.push(("clip_set.bin", out));

    let mut out = Vec::new();
    frame(&mut out, new(types::STREAM, &stream_header(clip::SERVICE, clip::OP_IMAGE, clip::VERSION))).await;
    frame(&mut out, new(clip::IMAGE, &clip_image(tag))).await;
    out.extend_from_slice(&image_bytes());
    all.push(("clip_image_stream.bin", out));

    all
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

async fn writes_every_fixture_byte_for_byte(tag: Tag) {
    let written = written_today(tag).await;
    let set = match tag {
        Tag::V0_1_0 => V0_1_0,
        Tag::V0_1_7 => V0_1_7,
    };
    assert_eq!(written.len(), set.len(), "{tag:?}: every fixture is written");
    for (name, bytes) in written {
        assert_eq!(
            hex(&bytes),
            hex(fixture(tag, name)),
            "{tag:?}/{name}: today's bytes differ from the tag's"
        );
    }
}

#[tokio::test]
async fn reads_what_v0_1_0_wrote() {
    reads_every_fixture(Tag::V0_1_0).await;
}

#[tokio::test]
async fn reads_what_v0_1_7_wrote() {
    reads_every_fixture(Tag::V0_1_7).await;
}

#[tokio::test]
async fn writes_what_v0_1_0_wrote() {
    writes_every_fixture_byte_for_byte(Tag::V0_1_0).await;
}

#[tokio::test]
async fn writes_what_v0_1_7_wrote() {
    writes_every_fixture_byte_for_byte(Tag::V0_1_7).await;
}

/// A fixture cut short anywhere is refused or reads as incomplete, never as
/// a different message.
#[tokio::test]
async fn truncated_control_frames_never_decode() {
    for tag in [Tag::V0_1_0, Tag::V0_1_7] {
        for name in ["hello.bin", "hello_update.bin", "mirror_start.bin", "clip_set.bin"] {
            let bytes = fixture(tag, name);
            for cut in 0..bytes.len() {
                if let Ok(Some((payload, _))) = decode_frame(&bytes[..cut]) {
                    panic!(
                        "{tag:?}/{name}: {cut} of {} bytes decoded as a {} byte frame",
                        bytes.len(),
                        payload.len()
                    );
                }
            }
        }
    }
}
