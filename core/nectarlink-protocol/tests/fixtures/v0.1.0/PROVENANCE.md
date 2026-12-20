# Wire fixtures from `v0.1.0`

Bytes written by the encoders of the tagged release `v0.1.0`, read by `../../tagged_wire.rs`.

- Tag: `v0.1.0` (Nectarlink 0.1.0 "Pollen", 2026-10-14), tag object `f791639c78a6b9876afef15ad03e374a9d9323a4`, commit `80ed7adba4b6fbbd273568fbb870f810dc2d844e`.
- Encoders: that commit's `core/nectarlink-protocol` (`Envelope::new`, `Envelope::to_cbor`, `write_frame`, `video_packet_header`, `MirrorConfig::to_cbor`), with its own `Cargo.lock`: ciborium 0.2.2, serde 1.0.229, tokio 1.53.2.
- Toolchain: The tag's `rust-toolchain.toml` names only `stable`, so it was run with the installed `1.100.0` (`cargo +1.100.0`); the encoders are serde/ciborium code, which the compiler version does not change.

## How they were made

1. `git worktree add --detach <tmp> v0.1.0` (outside the refactor worktree).
2. Added the throwaway test below as `core/nectarlink-protocol/tests/dump_fixtures.rs` in that worktree (never committed).
3. Ran, through the build gate: `FIXTURE_OUT=<dir> cargo +1.100.0 test --locked -p nectarlink-protocol --test dump_fixtures -j 2`.
4. Copied the `.bin` files here unchanged, then removed the worktree.

Each file is one exchange as it goes out on the wire, frames as `write_frame` writes them (a LEB128 length, then the envelope's CBOR).

| File | Bytes | SHA-256 | What it is |
| :--- | ---: | :--- | :--- |
| `clip_image_stream.bin` | 107 | `2dbd3033ec680db569322fd5409cc45d86118a4dd633dfc221c7f1e98a4fb347` | a clipboard image stream: the `stream` header frame (`clip`/`image`/1), one `clip.image` frame, then the 32 raw image bytes. |
| `clip_set.bin` | 59 | `771960f53ed1d8f381c297c32bddaad80e12d6a7bb2e0d8cf8b19718537b527d` | control stream: one frame, `clip.set` (no `id`), body `ClipSet`. |
| `files_send_recording_stream.bin` | 171 | `c51d2148d4c64b8ffd86685466abd4323c2557305b69c048f27183251836c694` | a file stream: the `stream` header frame (`files`/`send`/1), then one `files.offer` frame for a voice recording with markers. |
| `files_send_stream.bin` | 232 | `97a054f19e83f76ebdc71e9f8899406c3b627824e8d7b16ec5e9edddbe43f93e` | a file stream: the `stream` header frame (`files`/`send`/1), then one `files.offer` frame. |
| `hello.bin` | 319 | `eb6a594e8d0e2ee24ff7ca8df9d004b7199c10be5a1e6f8b4ca2d07c813567fb` | control stream: one frame, `hello` (no `id`), body `Hello`. |
| `hello_update.bin` | 91 | `dfba8cc1c33dbf5262a71a7dee66c049aee4b4c4dbf4d428d6c07c47a6b10b4f` | control stream: one frame, `hello.update` (no `id`), body `HelloUpdate`. |
| `mirror_start.bin` | 83 | `ba46f656156d48434f04f6c51bae779fbd1590e521fc1e9ae05baed65feed6d1` | control stream: one frame, `mirror.start` with `id: 3`, body `MirrorStart`. |
| `mirror_video_stream.bin` | 140 | `27abf271b6b2a6e81c94f91208e54304e8c77667af39965e40a95325788015b9` | a mirror stream: the `stream` header frame (`mirror`/`video`/1), then three video packets: config (time 0, data = `MirrorConfig::to_cbor()`), keyframe (time 1000000), frame (time 1016666). |

## Values

- `Hello`: `proto: 0`, `min: 0`, `app: "0.1.0"`, `caps: ["clip", "clip.image", "files", "mirror.capture", "mirror.input"]`, `power: Assist`, and `device`:
  `name: "Fixture Phone"`, `kind: Phone`, `os: "android"`, `os_ver: "14"`, `model: "Pixel 8"`, `accent: 0xFF6750A4`,
  `screen: { v: 1, aspect: 0.5, corners: { tl: 0.125, tr: 0.125, br: 0.0625, bl: 0.0625 }, cutouts: [{ x: 0.4375, y: 0.0, w: 0.125, h: 0.03125 }] }`,
  `install_id: "0123456789abcdef0123456789abcdef"`.
- `HelloUpdate`: `caps` as in `Hello`, `power: Elevated`, no `device`.
- `MirrorStart` (request `id: 3`): `max_size: 1920`, `fps: 60`, `bitrate: 8000000`, `audio: true`, `session: 0` (the screen), no `app`, `stay_awake: true`, `screen_off: false`.
- `MirrorConfig`: `codec: "h264"`, `width: 1080`, `height: 2400`, `session: 0`.
- Keyframe data: `00 00 00 01 67 42 C0 1F 00 00 00 01 65 88 84 00`; frame data: `00 00 00 01 41 9A 02 10`.
- `FilesOffer`: `id: "fixture-transfer-0001"`, files `notes.txt` (1234 bytes, `blake3: af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262`) and `photo.jpg` (5000000000 bytes, `folder: "Trip/Day 1"`), `recording: false`, no markers, `open_on_arrival: false`.
- Recording `FilesOffer`: `id: "fixture-recording-0002"`, one file `Recording 1.m4a` (480000 bytes), `recording: true`, markers `{ at_ms: 0 }` and `{ at_ms: 61500, label: "Chorus" }`, `open_on_arrival: false`.
- `ClipSet`: `text: "héllo, wörld ✓"`, `html: "<b>héllo</b>"`, no `rtf`.
- `ClipImage`: `mime: "image/png"`, `size: 32`; the image bytes are the PNG signature `89 50 4E 47 0D 0A 1A 0A` followed by `00` to `17`.

## Not in v0.1.0

These fields don't exist at this tag, so these fixtures can't carry them (the `v0.1.7` fixtures do). Today's code reads them as absent, which the test asserts:

- `Hello::localsend`, `HelloUpdate::allows`.
- `MirrorStart::{watch, sound_only, display, app_user, window, no_prompt, notification_key}` (and `camera`, added after 0.1.7).
- `MirrorConfig::display`.
- `FilesOffer::share_on_arrival`.
- `ClipSet::{sensitive, no_history}`, `ClipImage::no_history`.

Every message type and stream used here exists at `v0.1.0`; nothing was skipped.

## The dumper

```rust
// Throwaway: dumps wire fixtures with this tag's own encoders. Not committed.

use std::path::PathBuf;

use nectarlink_protocol::{
    Envelope, PacketKind,
    messages::{
        ClipImage, ClipSet, DeviceInfo, DeviceKind, FileEntry, FilesOffer, Hello, HelloUpdate, MirrorConfig,
        MirrorStart, PowerLevel, RecordingMarker, ScreenCorners, ScreenRect, ScreenShape, StreamHeader, clip,
        files, mirror, types,
    },
    video_packet_header, write_frame,
};

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(std::env::var("FIXTURE_OUT").expect("FIXTURE_OUT"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn frame(out: &mut Vec<u8>, env: Envelope) {
    write_frame(out, &env.to_cbor()).await.unwrap();
}

fn packet(out: &mut Vec<u8>, kind: PacketKind, time_us: u64, data: &[u8]) {
    out.extend_from_slice(&video_packet_header(kind, time_us, data.len()).unwrap());
    out.extend_from_slice(data);
}

fn caps() -> Vec<String> {
    ["clip", "clip.image", "files", "mirror.capture", "mirror.input"].map(String::from).to_vec()
}

#[tokio::test]
async fn dump() {
    let dir = out_dir();
    let save = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();

    let device = DeviceInfo {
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
    };

    let mut out = Vec::new();
    let hello = Hello { proto: 0, min: 0, app: "0.1.0".into(), device, caps: caps(), power: PowerLevel::Assist };
    frame(&mut out, Envelope::new(types::HELLO, &hello).unwrap()).await;
    save("hello.bin", &out);

    let mut out = Vec::new();
    let update = HelloUpdate { caps: Some(caps()), power: Some(PowerLevel::Elevated), device: None };
    frame(&mut out, Envelope::new(types::HELLO_UPDATE, &update).unwrap()).await;
    save("hello_update.bin", &out);

    let mut out = Vec::new();
    let start = MirrorStart {
        max_size: 1920,
        fps: 60,
        bitrate: 8_000_000,
        audio: true,
        session: mirror::SCREEN,
        app: None,
        stay_awake: true,
        screen_off: false,
    };
    frame(&mut out, Envelope::new(types::MIRROR_START, &start).unwrap().with_id(3)).await;
    save("mirror_start.bin", &out);

    let mut out = Vec::new();
    let header = StreamHeader { svc: mirror::SERVICE.into(), op: mirror::OP_VIDEO.into(), v: mirror::VERSION };
    frame(&mut out, Envelope::new(types::STREAM, &header).unwrap()).await;
    let config = MirrorConfig { codec: mirror::H264.into(), width: 1080, height: 2400, session: mirror::SCREEN };
    packet(&mut out, PacketKind::Config, 0, &config.to_cbor());
    packet(&mut out, PacketKind::Keyframe, 1_000_000, &[0, 0, 0, 1, 0x67, 0x42, 0xC0, 0x1F, 0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00]);
    packet(&mut out, PacketKind::Frame, 1_016_666, &[0, 0, 0, 1, 0x41, 0x9A, 0x02, 0x10]);
    save("mirror_video_stream.bin", &out);

    let mut out = Vec::new();
    let header = StreamHeader { svc: files::SERVICE.into(), op: files::OP_SEND.into(), v: files::VERSION };
    frame(&mut out, Envelope::new(types::STREAM, &header).unwrap()).await;
    let offer = FilesOffer {
        id: "fixture-transfer-0001".into(),
        files: vec![
            FileEntry {
                name: "notes.txt".into(),
                size: 1234,
                folder: None,
                blake3: Some("af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262".into()),
            },
            FileEntry { name: "photo.jpg".into(), size: 5_000_000_000, folder: Some("Trip/Day 1".into()), blake3: None },
        ],
        recording: false,
        markers: Vec::new(),
        open_on_arrival: false,
    };
    frame(&mut out, Envelope::new(files::OFFER, &offer).unwrap()).await;
    save("files_send_stream.bin", &out);

    let mut out = Vec::new();
    frame(&mut out, Envelope::new(types::STREAM, &header).unwrap()).await;
    let recording = FilesOffer {
        id: "fixture-recording-0002".into(),
        files: vec![FileEntry { name: "Recording 1.m4a".into(), size: 480_000, folder: None, blake3: None }],
        recording: true,
        markers: vec![
            RecordingMarker { at_ms: 0, label: None },
            RecordingMarker { at_ms: 61_500, label: Some("Chorus".into()) },
        ],
        open_on_arrival: false,
    };
    frame(&mut out, Envelope::new(files::OFFER, &recording).unwrap()).await;
    save("files_send_recording_stream.bin", &out);

    let mut out = Vec::new();
    let clip_set = ClipSet { text: "h\u{e9}llo, w\u{f6}rld \u{2713}".into(), html: Some("<b>h\u{e9}llo</b>".into()), rtf: None };
    frame(&mut out, Envelope::new(types::CLIP_SET, &clip_set).unwrap()).await;
    save("clip_set.bin", &out);

    let mut out = Vec::new();
    let header = StreamHeader { svc: clip::SERVICE.into(), op: clip::OP_IMAGE.into(), v: clip::VERSION };
    frame(&mut out, Envelope::new(types::STREAM, &header).unwrap()).await;
    let image_bytes: Vec<u8> =
        [&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &(0u8..24).collect::<Vec<u8>>()].concat();
    let image = ClipImage { mime: "image/png".into(), size: image_bytes.len() as u64 };
    frame(&mut out, Envelope::new(clip::IMAGE, &image).unwrap()).await;
    out.extend_from_slice(&image_bytes);
    save("clip_image_stream.bin", &out);
}
```
