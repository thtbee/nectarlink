// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

#[test]
fn a_private_copy_never_falls_back_to_an_unmarked_tool() {
    assert_eq!(super::fallback_writers(true), [("wl-copy", ["--sensitive"].as_slice())]);
    let plain: Vec<_> = super::fallback_writers(false).iter().map(|(program, _)| *program).collect();
    assert_eq!(plain, ["wl-copy", "xclip", "xsel"]);
    assert!(super::fallback_writers(false).iter().all(|(_, args)| !args.contains(&"--sensitive")));
}

#[test]
fn text_offers_carry_rich_types_and_private_hints() {
    let names = |offers: Vec<(String, Vec<u8>)>| offers.into_iter().map(|(m, _)| m).collect::<Vec<_>>();
    let plain = names(super::text_offers("hi", None, None, false));
    assert!(plain.contains(&"text/plain;charset=utf-8".to_owned()));
    assert!(!plain.iter().any(|m| is_private_offer(m)));

    let rich = names(super::text_offers("hi", Some("<b>hi</b>"), Some("{\\rtf1}"), false));
    assert!(rich.contains(&"text/html".to_owned()) && rich.contains(&"text/rtf".to_owned()));

    // What a password manager marks private stays marked, and carries nothing richer.
    let private = names(super::text_offers("pw", Some("<b>pw</b>"), None, true));
    assert!(is_private_offer(&private.join("\n")));
    assert!(!private.contains(&"text/html".to_owned()));
}

use super::*;

static TEST_LOCK: Mutex<()> = Mutex::new(());

/// [`report_if_changed`] for something copied just now, with a phone to send it to.
fn copied(clip: Clip, callback: impl FnOnce(Clip)) -> bool {
    report_if_changed(clip, Cue::Copied, true, Instant::now(), callback)
}

#[test]
fn cf_html_round_trips_utf8_fragment() {
    let fragment = "<p>Hello <b>world</b> · café 日本</p>";
    let encoded = encode_cf_html(fragment);
    assert_eq!(encoded.last(), Some(&0));
    let decoded = decode_cf_html(&encoded).expect("decoded fragment");
    assert_eq!(decoded, fragment);
}

#[test]
fn cf_html_falls_back_to_markers_when_offsets_invalid() {
    let raw = b"Version:0.9\r\nStartFragment:99999\r\nEndFragment:99999\r\n<html><body><!--StartFragment--><em>fallback</em><!--EndFragment--></body></html>\0";
    assert_eq!(decode_cf_html(raw).as_deref(), Some("<em>fallback</em>"));
}

#[test]
fn cf_rtf_round_trips_and_validates_prefix() {
    let rtf = "{\\rtf1\\ansi\\b Hello\\b0}";
    let encoded = encode_cf_rtf(rtf);
    assert_eq!(decode_cf_rtf(&encoded).as_deref(), Some(rtf));
    assert!(decode_cf_rtf(b"not rtf\0").is_none());
}

#[test]
fn failed_private_write_keeps_the_previous_copy() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write("previous").unwrap();
    let before = read();
    assert!(write_text_with("new", None, None, true, |_, _, _, _| Err("busy".into())).is_err());
    assert_eq!(read(), before);
    assert!(!copied(before, |_| panic!("previous copy echoed")));
}

#[test]
fn text_and_rich_text_round_trip_and_preserve_last_written_rich() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write("plain clip").expect("write plain");
    assert_eq!(read(), Clip::Text { text: "plain clip".to_string(), html: None, rtf: None });

    let html = "<p><b>Rich</b> clip</p>";
    let rtf = "{\\rtf1\\ansi{\\b Rich} clip}";
    write_rich("Rich clip", Some(html), Some(rtf)).expect("write rich");
    assert_eq!(
        read(),
        Clip::Text {
            text: "Rich clip".to_string(),
            html: Some(html.to_string()),
            rtf: Some(rtf.to_string()),
        }
    );

    // If a clipboard bridge echoes the same plain text without rich MIME
    // formats, LAST_WRITTEN_RICH preserves the HTML and RTF formats.
    write("Rich clip").expect("echo plain text");
    assert_eq!(
        read(),
        Clip::Text {
            text: "Rich clip".to_string(),
            html: Some(html.to_string()),
            rtf: Some(rtf.to_string()),
        }
    );

    // Writing private text marks the clipboard as Private and clears rich state.
    write_private("948271").expect("write private");
    assert_eq!(read(), Clip::Private);
    // Another app puts it back after a copy of its own: only that copy is one.
    assert!(copied(text_clip("a snippet"), |_| {}));
    assert!(!copied(text_clip("948271"), |_| panic!("a code is never sent")));
    assert!(LAST_WRITTEN_RICH.lock().unwrap_or_else(|e| e.into_inner()).is_none());
}

#[test]
fn read_for_paste_returns_private_text() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write_private("secret").expect("write_private");
    assert_eq!(read(), Clip::Private);
    assert_eq!(read_for_paste(), Clip::Text { text: "secret".into(), html: None, rtf: None });
}

#[test]
fn image_png_round_trips() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let bmp = Bitmap { width: 4, height: 4, bgra: [0x42, 0x84, 0xC6, 0xFF].repeat(16) };
    let png = image::encode_png(&bmp).expect("encode png");
    write_image("image/png", &png).expect("write image");
    let read_png = read_image_png().expect("read_image_png");
    let decoded = image::decode(&read_png).expect("decode round-trip png");
    assert_eq!(decoded, bmp);
}

#[test]
fn a_jpeg_goes_out_as_its_own_bytes_before_the_png() {
    let bmp = Bitmap { width: 4, height: 4, bgra: [0x42, 0x84, 0xC6, 0xFF].repeat(16) };
    let jpeg = image::encode_jpeg(&bmp, 90).expect("encode jpeg");
    let png = image::encode_png(&bmp).expect("encode png");

    let offers = image_offers(&png, original_jpeg(&jpeg));
    let types: Vec<&str> = offers.iter().map(|(mime, _)| mime.as_str()).collect();
    assert_eq!(types, ["image/jpeg", "image/png"]);
    assert_eq!(offers[0].1, jpeg);
    assert_eq!(offers[1].1, png);
}

#[test]
fn a_png_or_other_image_goes_out_as_png_only() {
    let bmp = Bitmap { width: 4, height: 4, bgra: [0x42, 0x84, 0xC6, 0xFF].repeat(16) };
    let png = image::encode_png(&bmp).expect("encode png");
    assert_eq!(original_jpeg(&png), None);
    // A HEIC or WebP named image/jpeg by its caller isn't a JPEG.
    assert_eq!(original_jpeg(b"\0\0\0\x18ftypheic"), None);
    assert_eq!(original_jpeg(b"RIFF\0\0\0\0WEBPVP8 "), None);
    assert_eq!(image_offers(&png, None), [("image/png".to_owned(), png.clone())]);
}

#[test]
fn a_jpeg_written_reads_back_as_png() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let bmp = Bitmap { width: 8, height: 8, bgra: [0x42, 0x84, 0xC6, 0xFF].repeat(64) };
    let jpeg = image::encode_jpeg(&bmp, 90).expect("encode jpeg");
    write_image("image/jpeg", &jpeg).expect("write image");
    let read_png = read_image_png().expect("read_image_png");
    assert!(read_png.starts_with(PNG_MAGIC));
    let decoded = image::decode(&read_png).expect("decode png");
    assert_eq!((decoded.width, decoded.height), (8, 8));
}

#[test]
fn smaller_png_option_scales_only_png_offer_and_keeps_original_jpeg() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Wide strip exceeding 2048 px on the longest edge while keeping encode fast.
    let wide = Bitmap { width: 2400, height: 16, bgra: [0x30, 0x60, 0x90, 0xFF].repeat(2400 * 16) };
    let jpeg = image::encode_jpeg(&wide, 90).expect("encode jpeg");
    let decoded_wide = image::decode(&jpeg).expect("decode jpeg");

    // Off (default): full-size PNG and original JPEG.
    let (full_png, _) = prepare_image_png("image/jpeg", &jpeg, &decoded_wide, false).expect("full png");
    let full_decoded = image::decode(&full_png).expect("decode full png");
    assert_eq!((full_decoded.width, full_decoded.height), (2400, 16));

    // On: only image/png is scaled to longest edge <= 2048 px; JPEG stays exact original bytes.
    let (small_png, small_fp) =
        prepare_image_png("image/jpeg", &jpeg, &decoded_wide, true).expect("small png");
    let small_decoded = image::decode(&small_png).expect("decode small png");
    assert_eq!(small_decoded.width, MAX_SMALLER_PNG_EDGE);
    assert_eq!(small_decoded.height, 13);
    assert_eq!(small_fp, fnv(&small_decoded.bgra));

    let offers = image_offers(&small_png, original_jpeg(&jpeg));
    assert_eq!(offers[0].0, "image/jpeg");
    assert_eq!(offers[0].1, jpeg, "JPEG offer stays the original full-resolution bytes");
    assert_eq!(offers[1].0, "image/png");
    assert_eq!(offers[1].1, small_png);

    // Portrait photo exceeding 2048 px scales height to 2048 px.
    let tall = Bitmap { width: 16, height: 2400, bgra: [0x20, 0x40, 0x80, 0xFF].repeat(16 * 2400) };
    let tall_png = image::encode_png(&tall).expect("encode tall png");
    let (scaled_tall_png, _) =
        prepare_image_png("image/png", &tall_png, &tall, true).expect("scaled tall png");
    let scaled_tall = image::decode(&scaled_tall_png).expect("decode scaled tall png");
    assert_eq!((scaled_tall.width, scaled_tall.height), (13, MAX_SMALLER_PNG_EDGE));

    // Already at or below 2048 px: untouched even when the setting is on.
    let exact = Bitmap { width: 2048, height: 16, bgra: [0x10, 0x20, 0x30, 0xFF].repeat(2048 * 16) };
    let exact_png = image::encode_png(&exact).expect("encode exact png");
    let (kept_png, _) = prepare_image_png("image/png", &exact_png, &exact, true).expect("kept png");
    assert_eq!(kept_png, exact_png);

    // Full write_image_with_options records the scaled PNG fingerprint so the watcher won't echo it.
    write_image_with_options("image/jpeg", &jpeg, true).expect("write smaller image");
    let read_png = read_image_png().expect("read_image_png");
    let read_bmp = image::decode(&read_png).expect("decode read png");
    assert_eq!((read_bmp.width, read_bmp.height), (MAX_SMALLER_PNG_EDGE, 13));
    assert_eq!(
        LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()).map(|last| last.what),
        Some(Fingerprint::Image(fnv(&read_bmp.bgra)))
    );
}

#[test]
fn file_uri_encoding_and_write_read_files_round_trip() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = PathBuf::from("/path/with spaces/doc #1 (final).pdf");
    let uri = to_file_uri(&path);
    assert_eq!(uri, "file:///path/with%20spaces/doc%20%231%20%28final%29.pdf");
    assert_eq!(from_file_uri(&uri), Some(path.clone()));
    assert_eq!(
        from_file_uri("file://localhost/home/alice/notes%202.txt"),
        Some(PathBuf::from("/home/alice/notes 2.txt"))
    );
    assert_eq!(from_file_uri("# comment line"), None);
    // A backslash is an ordinary letter in a name here.
    let odd = PathBuf::from("/tmp/a\\b.txt");
    assert_eq!(to_file_uri(&odd), "file:///tmp/a%5Cb.txt");
    assert_eq!(from_file_uri(&to_file_uri(&odd)), Some(odd));

    let paths = vec![PathBuf::from("/tmp/nectarlink_a.txt"), PathBuf::from("/tmp/nectarlink dir/b café.png")];
    let list = format_uri_list(&paths);
    assert_eq!(parse_uri_list(&list), paths);

    assert!(!write_files(&[]));
    assert!(write_files(&paths));
    assert_eq!(read_files(), Some(paths));
}

#[test]
fn loop_prevention_fingerprint_deduplicates_writes_and_copies() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write("from phone").expect("write from phone");

    // Because write() updated LAST_REPORTED, the watcher must not
    // echo "from phone" back to the phone (even with CRLF differences).
    let mut reported = Vec::new();
    assert!(!copied(Clip::Text { text: "from phone\r\n".into(), html: None, rtf: None }, |c| {
        reported.push(c)
    }));
    let _ = write("from phone");
    assert!(!copied(Clip::Text { text: "from phone".into(), html: None, rtf: None }, |c| {
        reported.push(c)
    }));
    assert!(reported.is_empty());

    // When new user content appears on the PC, it is reported exactly once.
    let user_clip = Clip::Text { text: "copied on PC".into(), html: None, rtf: None };
    assert!(copied(user_clip.clone(), |c| reported.push(c)));
    assert!(!copied(user_clip, |c| reported.push(c)));
    assert_eq!(reported.len(), 1);

    // Pre-existing clipboard contents when start() runs must be seeded into
    // LAST_REPORTED so the first clipboard event does not send stale content.
    *LAST_CLIP.lock().unwrap_or_else(|e| e.into_inner()) =
        Clip::Text { text: "already on clipboard before launch".into(), html: None, rtf: None };
    *LAST_REPORTED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    seed_initial_clipboard();
    assert!(!copied(read(), |c| reported.push(c)));
    assert_eq!(reported.len(), 1);
}

#[test]
fn password_manager_mime_hint_detection() {
    let normal_targets = "TIMESTAMP\nTARGETS\ntext/plain\ntext/plain;charset=utf-8\n";
    assert!(!is_private_offer(normal_targets));

    let kde_targets = "TARGETS\nx-kde-passwordManagerHint\ntext/plain\n";
    assert!(is_private_offer(kde_targets));
    assert!(is_kde_secret_value(b"secret\n"));
    assert!(is_kde_secret_value(b"secret\0"));
    assert!(!is_kde_secret_value(b"public"));

    let gnome_targets = "text/plain\nx-gnome-privacy-hint\n";
    assert!(is_private_offer(gnome_targets));
}

#[test]
fn plain_text_fallback_skips_read_when_privacy_check_required() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut called = false;
    let clip = read_plain_text_fallback(true, false, || {
        called = true;
        Some("fallback secret".into())
    });
    assert_eq!(clip, None);
    assert!(!called, "plain-text fallback must not read when MIME targets are unavailable");

    let mut called_gnome = false;
    let gnome_clip = read_plain_text_fallback(false, true, || {
        called_gnome = true;
        Some("fallback plain".into())
    });
    assert_eq!(gnome_clip, None);
    assert!(!called_gnome);

    let allowed = read_plain_text_fallback(false, false, || Some("fallback plain".into()));
    assert_eq!(allowed, Some(Clip::Text { text: "fallback plain".into(), html: None, rtf: None }));

    let file_uri = read_plain_text_fallback(false, false, || Some("file:///tmp/example.txt".into()));
    assert_eq!(file_uri, Some(Clip::Empty));
}

#[test]
fn copied_files_uri_list_is_not_treated_as_text_clip() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let targets = "text/plain\ntext/uri-list\n";
    assert!(has_copied_files_mime(targets));
    let gnome_targets = "x-special/gnome-copied-files\nUTF8_STRING\n";
    assert!(has_copied_files_mime(gnome_targets));

    assert!(is_copied_file_uri_text(
        "file:///home/jochen/Downloads/Nectarlink/PXL_20261016_130349832.MP.jpg\r\n"
    ));
    assert!(is_copied_file_uri_text(
        "copy\nfile:///home/jochen/Downloads/Nectarlink/PXL_20261016_130349832.MP.jpg"
    ));
    assert!(!is_copied_file_uri_text("Check out file:///tmp/a.txt and https://example.com"));

    // After write_files, read() must return Clip::Empty (so send_now falls through to
    // read_files() and the background watcher never echoes file:///... as text).
    let paths = vec![PathBuf::from("/home/jochen/Downloads/Nectarlink/PXL_20261016_130349832.MP.jpg")];
    assert!(write_files(&paths));
    assert_eq!(read(), Clip::Empty);
    let mut reported = Vec::new();
    assert!(!copied(
        Clip::Text {
            text: "file:///home/jochen/Downloads/Nectarlink/PXL_20261016_130349832.MP.jpg".into(),
            html: None,
            rtf: None,
        },
        |c| reported.push(c)
    ));
    assert!(reported.is_empty());
}

fn print(text: &str) -> Fingerprint {
    fingerprint(&Clip::Text { text: text.into(), html: None, rtf: None }).unwrap()
}

#[test]
fn old_pc_text_seen_after_a_write_that_went_nowhere_isnt_a_new_copy() {
    let now = Instant::now();
    let (phone, old, other) = (print("from the phone"), print("old on the PC"), print("copied now"));
    let last = Reported::written(phone, now);
    let seen = |print, stale| classify(print, Cue::Look, Some(&last), stale, now);
    // The phone's text is what we last wrote; the PC still shows its old text.
    assert_eq!(seen(old, Some(&old)), Seen::Stale);
    // Something really copied since still goes.
    assert!(matches!(seen(other, Some(&old)), Seen::New(_)));
    // The write landed after all.
    assert_eq!(seen(phone, Some(&old)), Seen::Same);
    // Elsewhere nothing's stale, so copying the old text again goes too.
    assert!(matches!(seen(old, None), Seen::New(_)));
}

fn text_clip(text: &str) -> Clip {
    Clip::Text { text: text.into(), html: None, rtf: None }
}

#[test]
fn the_same_text_copied_again_is_sent_again() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let start = Instant::now();
    let at =
        |secs, cue, clip: Clip| report_if_changed(clip, cue, true, start + Duration::from_secs(secs), |_| {});
    assert!(at(0, Cue::Copied, text_clip("an address")));
    assert!(!at(1, Cue::Copied, text_clip("an address")), "one copy, written in steps");
    assert!(!at(600, Cue::Look, text_clip("an address")), "a window that got the focus copied nothing");
    assert!(at(601, Cue::Copied, text_clip("an address")));

    // Its app closed, and a clipboard manager kept the text.
    assert!(!at(900, Cue::Copied, Clip::Empty));
    assert!(!at(901, Cue::Copied, text_clip("an address")));
    // Cleared and copied again by hand.
    assert!(!at(1000, Cue::Copied, Clip::Empty));
    assert!(at(1010, Cue::Copied, text_clip("an address")));
}

#[test]
fn a_text_copied_while_no_phone_was_there_isnt_taken_for_sent() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let start = Instant::now();
    let at = |secs, wanted| {
        let now = start + Duration::from_secs(secs);
        report_if_changed(text_clip("for the phone"), Cue::Copied, wanted, now, |_| {})
    };
    assert!(!at(0, false));
    assert!(at(1, true), "copied again once it's back, however soon");
    assert!(!at(2, true));
}

/// Whether these clipboard targets carry a password manager's privacy hint,
/// the way the clipboard watcher checks them.
fn is_private_offer(targets: &str) -> bool {
    has_gnome_privacy_hint(targets) || has_kde_password_hint(targets)
}

fn encode_cf_html(fragment: &str) -> Vec<u8> {
    const PREFIX: &str = "<!DOCTYPE html><html><body><!--StartFragment-->";
    const SUFFIX: &str = "<!--EndFragment--></body></html>";
    const HEADER_TEMPLATE: &str = concat!(
        "Version:0.9\r\n",
        "StartHTML:0000000000\r\n",
        "EndHTML:0000000000\r\n",
        "StartFragment:0000000000\r\n",
        "EndFragment:0000000000\r\n",
    );

    let start_html = HEADER_TEMPLATE.len();
    let start_fragment = start_html + PREFIX.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + SUFFIX.len();

    let header = format!(
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n"
    );
    debug_assert_eq!(header.len(), start_html);

    let mut out = Vec::with_capacity(end_html + 1);
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(PREFIX.as_bytes());
    out.extend_from_slice(fragment.as_bytes());
    out.extend_from_slice(SUFFIX.as_bytes());
    out.push(0);
    out
}

fn encode_cf_rtf(rtf: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(rtf.len() + 1);
    out.extend_from_slice(rtf.as_bytes());
    out.push(0);
    out
}

#[test]
fn clipboard_helper_reads_large_output_and_bounds_hanging_tools() {
    // Large output (> 128 KiB pipe buffer) must succeed without deadlocking.
    let large = run_clipboard_cmd(
        "/bin/sh",
        &["-c", "dd if=/dev/zero bs=4096 count=40 2>/dev/null"],
        Duration::from_secs(3),
    )
    .expect("large helper output");
    assert_eq!(large.len(), 4096 * 40);

    // Hanging read helper times out promptly and is killed/reaped.
    let started = Instant::now();
    assert!(run_clipboard_cmd("/bin/sh", &["-c", "sleep 30"], Duration::from_millis(80)).is_none());
    assert!(started.elapsed() < Duration::from_secs(2));

    // Hanging write helper times out promptly and is killed/reaped.
    let started = Instant::now();
    let err = pipe_to_cmd_timeout("/bin/sh", &["-c", "sleep 30"], b"payload", Duration::from_millis(80))
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    assert!(started.elapsed() < Duration::from_secs(2));
}

/// What a paste into Chat offers of a clipboard with these types and data.
fn offered(clipboard: &[(&str, &[u8])]) -> Option<crate::chat_paste::Copied> {
    let targets: Vec<_> = clipboard.iter().map(|(mime, _)| *mime).collect();
    copied_in(&targets.join("\n"), |mime| {
        clipboard.iter().find(|(m, _)| *m == mime).map(|(_, data)| data.to_vec()).unwrap_or_default()
    })
}

#[test]
fn chat_offers_copied_files_and_not_their_names() {
    use crate::chat_paste::Copied;
    let files = Some(Copied::Files(vec!["/home/bee/a b.pdf".into(), "/home/bee/trip".into()]));
    let uris: &[u8] = b"file:///home/bee/a%20b.pdf\r\nfile:///home/bee/trip\r\n";
    // Dolphin, and Nautilus with the paths as text.
    assert_eq!(offered(&[("text/uri-list", uris), ("application/x-kde-cutselection", b"0")]), files);
    let paths: &[u8] = b"/home/bee/a b.pdf\n/home/bee/trip";
    assert_eq!(offered(&[("text/plain;charset=utf-8", paths), ("text/uri-list", uris)]), files);
    let gnome: &[u8] = b"copy\nfile:///home/bee/a%20b.pdf\nfile:///home/bee/trip";
    assert_eq!(offered(&[("x-special/gnome-copied-files", gnome)]), files);
    // A picture's file goes as the file it is.
    assert_eq!(offered(&[("image/png", b"small"), ("text/uri-list", uris)]), files);
    // A web address is text.
    assert_eq!(offered(&[("text/uri-list", b"https://nectarlink.org"), ("text/plain", b"NectarLink")]), None);
}

#[test]
fn chat_offers_a_copied_picture_unless_theres_text() {
    use crate::chat_paste::Copied;
    let bitmap = Bitmap { width: 2, height: 1, bgra: vec![0, 0, 255, 255, 255, 0, 0, 255] };
    let png = image::encode_png(&bitmap).unwrap();
    let picture = Some(Copied::Picture(Image::Png(png.clone())));
    assert_eq!(offered(&[("image/png", &png)]), picture);
    assert_eq!(offered(&[("text/html", b"<img src='x'>"), ("image/png", &png)]), picture);
    assert_eq!(offered(&[("text/plain", b" \n"), ("image/png", &png)]), picture);
    assert_eq!(offered(&[("text/plain", b"A1\tB1"), ("image/png", &png)]), None);
    let jpeg = image::encode_jpeg(&bitmap, 90).unwrap();
    assert!(matches!(offered(&[("image/jpeg", &jpeg)]), Some(Copied::Picture(Image::Png(_)))));
    assert_eq!(offered(&[("image/jpeg", b"broken")]), None);
    assert_eq!(offered(&[("text/plain", b"hello")]), None);
    assert_eq!(offered(&[]), None);
}

#[test]
fn chat_never_offers_a_private_copy() {
    let read_only_the_mark = |targets: &str, mark: &'static [u8]| {
        copied_in(targets, |mime| {
            assert_eq!(mime, "x-kde-passwordManagerHint", "nothing else is read");
            mark.to_vec()
        })
    };
    for kind in ["text/uri-list", "image/png"] {
        for mark in [
            "x-gnome-privacy-hint",
            "ExcludeClipboardContentFromMonitorProcessing",
            "Clipboard Viewer Ignore",
        ] {
            assert_eq!(read_only_the_mark(&format!("{kind}\n{mark}"), b""), None);
        }
        for mark in [b"secret".as_slice(), b"", b"secret\0"] {
            assert_eq!(read_only_the_mark(&format!("{kind}\nx-kde-passwordManagerHint"), mark), None);
        }
    }
    assert!(offered(&[("text/uri-list", b"file:///a"), ("x-kde-passwordManagerHint", b"public")]).is_some());
}

#[test]
fn copied_files_are_offered_the_way_file_managers_read_them() {
    let paths = [PathBuf::from("/home/bee/a b.pdf"), PathBuf::from("/home/bee/trip")];
    let offers = file_offers(&paths, &format_uri_list(&paths));
    for (mime, bytes) in &offers {
        assert_eq!(parse_uri_list(std::str::from_utf8(bytes).unwrap()), paths, "{mime}");
    }
    let gnome = offers.iter().find(|(mime, _)| mime == "x-special/gnome-copied-files").unwrap();
    assert_eq!(gnome.1, b"copy\nfile:///home/bee/a%20b.pdf\nfile:///home/bee/trip");
}
