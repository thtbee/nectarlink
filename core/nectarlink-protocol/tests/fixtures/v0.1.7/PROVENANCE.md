# Wire fixtures from `v0.1.7`

Bytes written by the encoders of the tagged release `v0.1.7`, read by `../../tagged_wire.rs`.

- Tag: `v0.1.7` (NectarLink 0.1.7, 2026-12-14), tag object `a29398ac6e7573c6a9b19ce0bc04b1bb0a7101c6`, commit `b2ec322dbc6664f6ba0aa6a5bb4b5160770ad344`.
- Encoders: that commit's `core/nectarlink-protocol` (`Envelope::new`, `Envelope::to_cbor`, `write_frame`, `video_packet_header`, `MirrorConfig::to_cbor`), with its own `Cargo.lock`: ciborium 0.2.2, serde 1.0.230, tokio 1.54.1.
- Toolchain: Rust `1.100.0`, as the tag's `rust-toolchain.toml` pins.

## How they were made

1. `git worktree add --detach <tmp> v0.1.7` (outside the refactor worktree).
2. Added the throwaway test below as `core/nectarlink-protocol/tests/dump_fixtures.rs` in that worktree (never committed).
3. Ran, through the build gate: `FIXTURE_OUT=<dir> cargo test --locked -p nectarlink-protocol --test dump_fixtures -j 2`.
4. Copied the `.bin` files here unchanged, then removed the worktree.

Each file is one exchange as it goes out on the wire, frames as `write_frame` writes them (a LEB128 length, then the envelope's CBOR).

| File | Bytes | SHA-256 | What it is |
| :--- | ---: | :--- | :--- |
| `clip_image_stream.bin` | 119 | `9339d96da8076d245305da970230616dce28c6acef6b847dd67fe8f1128162c4` | a clipboard image stream: the `stream` header frame (`clip`/`image`/1), one `clip.image` frame, then the 32 raw image bytes. |
| `clip_set.bin` | 100 | `217f65697847d451e4cb53703daf1f9a097accd8b125d5fb84073fbd68e1b138` | control stream: one frame, `clip.set` (no `id`), body `ClipSet`. |
| `files_send_recording_stream.bin` | 171 | `c51d2148d4c64b8ffd86685466abd4323c2557305b69c048f27183251836c694` | a file stream: the `stream` header frame (`files`/`send`/1), then one `files.offer` frame for a voice recording with markers. |
| `files_send_stream.bin` | 250 | `f386243812d8ab67560630c9cb8d9d49a7fda03bb454d61023bbba818dbc9adb` | a file stream: the `stream` header frame (`files`/`send`/1), then one `files.offer` frame. |
| `hello.bin` | 395 | `f5ee217ef62631391912f4f2d2e55194f33bd7a062bf74314bea732c0efef641` | control stream: one frame, `hello` (no `id`), body `Hello`. |
| `hello_update.bin` | 115 | `8eb39962e09b272dd0c941f90774e14951b43de350bf9f842b603e9b2d56011d` | control stream: one frame, `hello.update` (no `id`), body `HelloUpdate`. |
| `mirror_start.bin` | 167 | `8eaadb59b5adecfd080f1de1b66fa78d9450f25cdd0b8f5789e92a200adcfe65` | control stream: one frame, `mirror.start` with `id: 3`, body `MirrorStart`. |
| `mirror_video_stream.bin` | 149 | `b1772982c6073495ce17ba94eecabe0c43ab5f46a34c17286ecd2ee3f4ffeca8` | a mirror stream: the `stream` header frame (`mirror`/`video`/1), then three video packets: config (time 0, data = `MirrorConfig::to_cbor()`), keyframe (time 1000000), frame (time 1016666). |

## Values

The same values as `../v0.1.0/PROVENANCE.md`, except `app: "0.1.7"`, plus the fields that exist from 0.1.7 set to values other than their defaults:

- `Hello::localsend: "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"`.
- `HelloUpdate::allows: ["clipboard", "files"]`.
- `MirrorStart` (request `id: 3`) asks for an app window instead of the screen: `max_size: 1920`, `fps: 60`, `bitrate: 8000000`, `audio: false`, `session: 2`, `app: "com.example.notes"`, `stay_awake: false`, `screen_off: false`, `app_user: 10`, `no_prompt: true`, `notification_key: "0|com.example.notes|42|null|10101"`; `watch`, `display` and `window` absent, `sound_only: false`.
- `MirrorConfig`: `codec: "h265"`, `width: 1080`, `height: 2400`, `session: 2`, `display: 7`.
- `FilesOffer::share_on_arrival: true` (the recording offer keeps it `false`, so `files_send_recording_stream.bin` is byte-identical to the `v0.1.0` one).
- `ClipSet`: `rtf: "{\rtf1 hello}"`, `sensitive: true`, `no_history: true`.
- `ClipImage::no_history: true`.

Not in v0.1.7: `MirrorStart::camera` (added on `main` after the tag); today's code reads it as `false`.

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
    let hello = Hello {
        proto: 0,
        min: 0,
        app: "0.1.7".into(),
        device,
        caps: caps(),
        power: PowerLevel::Assist,
        localsend: Some("9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08".into()),
    };
    frame(&mut out, Envelope::new(types::HELLO, &hello).unwrap()).await;
    save("hello.bin", &out);

    let mut out = Vec::new();
    let update = HelloUpdate { caps: Some(caps()), power: Some(PowerLevel::Elevated), device: None,
        allows: Some(vec!["clipboard".into(), "files".into()]),
    };
    frame(&mut out, Envelope::new(types::HELLO_UPDATE, &update).unwrap()).await;
    save("hello_update.bin", &out);

    let mut out = Vec::new();
    let start = MirrorStart {
        max_size: 1920,
        fps: 60,
        bitrate: 8_000_000,
        audio: false,
        session: 2,
        app: Some("com.example.notes".into()),
        stay_awake: false,
        screen_off: false,
        watch: None,
        sound_only: false,
        display: None,
        app_user: Some(10),
        window: None,
        no_prompt: true,
        notification_key: Some("0|com.example.notes|42|null|10101".into()),
    };
    frame(&mut out, Envelope::new(types::MIRROR_START, &start).unwrap().with_id(3)).await;
    save("mirror_start.bin", &out);

    let mut out = Vec::new();
    let header = StreamHeader { svc: mirror::SERVICE.into(), op: mirror::OP_VIDEO.into(), v: mirror::VERSION };
    frame(&mut out, Envelope::new(types::STREAM, &header).unwrap()).await;
    let config =
        MirrorConfig { codec: mirror::H265.into(), width: 1080, height: 2400, session: 2, display: Some(7) };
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
        share_on_arrival: true,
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
        share_on_arrival: false,
    };
    frame(&mut out, Envelope::new(files::OFFER, &recording).unwrap()).await;
    save("files_send_recording_stream.bin", &out);

    let mut out = Vec::new();
    let clip_set = ClipSet {
        text: "h\u{e9}llo, w\u{f6}rld \u{2713}".into(), html: Some("<b>h\u{e9}llo</b>".into()),
        rtf: Some("{\\rtf1 hello}".into()),
        sensitive: true,
        no_history: true,
    };
    frame(&mut out, Envelope::new(types::CLIP_SET, &clip_set).unwrap()).await;
    save("clip_set.bin", &out);

    let mut out = Vec::new();
    let header = StreamHeader { svc: clip::SERVICE.into(), op: clip::OP_IMAGE.into(), v: clip::VERSION };
    frame(&mut out, Envelope::new(types::STREAM, &header).unwrap()).await;
    let image_bytes: Vec<u8> =
        [&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..], &(0u8..24).collect::<Vec<u8>>()].concat();
    let image = ClipImage { mime: "image/png".into(), size: image_bytes.len() as u64, no_history: true };
    frame(&mut out, Envelope::new(clip::IMAGE, &image).unwrap()).await;
    out.extend_from_slice(&image_bytes);
    save("clip_image_stream.bin", &out);
}
```
