// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

#[test]
fn stay_awake_is_shown_for_full_screen_and_app_windows_that_need_it() {
    assert!(shows_stay_awake(MIRROR_SCREEN, android_release("14")));
    assert!(!shows_stay_awake(1, android_release("17.1")));
    assert!(!shows_stay_awake(1, android_release("14")));
    assert!(shows_stay_awake(1, android_release("13")));
    assert!(shows_stay_awake(1, android_release("")));
}

#[test]
fn zoom_moves_in_steps_and_stops_at_what_the_phone_takes() {
    assert_eq!(zoomed(100, 1), 110);
    assert_eq!(zoomed(100, -2), 80);
    assert_eq!(zoomed(190, 3), 200);
    assert_eq!(zoomed(60, -5), 50);
}

/// A size without extra pixels: what a light quality or the relay sends.
fn plain(width: u32, height: u32, scale: f64, zoom: u32, max_size: u32) -> (u32, u32, Option<u32>) {
    resize_target((width, height), scale, zoom, max_size, true, false)
}

/// A size at Balanced or Sharper on the local network, to a phone that reads a density.
fn sharp(width: u32, height: u32, scale: f64) -> (u32, u32, Option<u32>) {
    resize_target((width, height), scale, 100, OPTIONS.max_size, true, true)
}

#[test]
fn a_window_on_a_100_percent_screen_gets_extra_pixels_at_the_same_text_size() {
    // Twice the pixels at twice the density, as far as 1920 pixels go.
    assert_eq!(sharp(420, 860, 1.0), (840, 1720, Some(320)));
    assert_eq!(sharp(960, 600, 1.0), (1920, 1200, Some(320)));
    // #1832's window: 532x1182 at 160 before.
    assert_eq!(sharp(532, 1183, 1.0), (798, 1774, Some(240)));
    assert_eq!(sharp(1280, 720, 1.0), (1920, 1080, Some(240)));
    assert_eq!(sharp(1500, 900, 1.0), (1874, 1124, Some(200)));
    // No step fits: the window's own pixels, never a little more than them.
    assert_eq!(sharp(1800, 1000, 1.0), (1800, 1000, Some(160)));
    assert_eq!(sharp(2400, 1200, 1.0), (1920, 960, Some(128)));
    // The zoom still goes on top, within what a phone takes.
    assert_eq!(resize_target((420, 860), 1.0, 200, 1920, true, true), (840, 1720, Some(640)));
    assert_eq!(resize_target((420, 860), 1.0, 50, 1920, true, true), (840, 1720, Some(160)));
    assert_eq!(resize_target((420, 860), f64::NAN, 100, 1920, true, true), (840, 1720, Some(320)));
}

#[test]
fn scaled_screens_get_extra_pixels_up_to_twice_the_windows_size() {
    assert_eq!(sharp(420, 860, 1.25), (788, 1612, Some(300)));
    assert_eq!(sharp(532, 1183, 1.25), (830, 1848, Some(250)));
    assert_eq!(sharp(1400, 900, 1.25), (1750, 1124, Some(200)));
    assert_eq!(sharp(420, 860, 1.5), (788, 1612, Some(300)));
    assert_eq!(sharp(1200, 800, 1.5), (1800, 1200, Some(240)));
    // From 175% on, the screen's own pixels are enough.
    for scale in [1.75, 2.0, 3.0] {
        assert_eq!(sharp(420, 860, scale), plain(420, 860, scale, 100, 1920), "{scale}");
    }
}

#[test]
fn extra_pixels_never_take_any_away_and_keep_the_apps_layout() {
    for scale in [1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5] {
        for long in (240..=2600).step_by(20) {
            for (width, height) in [(long, long * 9 / 16), (long * 9 / 20, long)] {
                let (w, h, dpi) = sharp(width, height, scale);
                let (own_w, own_h, own_dpi) = plain(width, height, scale, 100, 1920);
                assert!(w >= own_w && h >= own_h, "{width}x{height} at {scale}");
                assert!(w.max(h) <= 1920 && w % 2 == 0 && h % 2 == 0, "{width}x{height} at {scale}");
                // The app lays out for the same width: pixels over density.
                let dp = |px: u32, dpi: Option<u32>| f64::from(px) * 160.0 / f64::from(dpi.unwrap());
                // Below 240 pixels a side is made larger, so those can't be compared.
                if own_w > 240 && own_h > 240 {
                    let off = dp(w, dpi) / dp(own_w, own_dpi) - 1.0;
                    assert!(off.abs() < 0.012, "{width}x{height} at {scale}: {off}");
                }
            }
        }
    }
}

#[test]
fn dragging_a_window_changes_its_density_only_at_the_steps() {
    // Another density makes apps start their screen again (see EXTRA_PIXELS).
    let mut seen: Vec<Option<u32>> = (400..=1920).map(|long| sharp(400, long, 1.0).2).collect();
    seen.dedup();
    assert_eq!(seen, [Some(320), Some(240), Some(200), Some(160)]);
}

#[test]
fn only_balanced_and_sharper_on_the_local_network_get_extra_pixels() {
    for quality in [Quality::Balanced, Quality::Sharper, Quality::Adaptive(0)] {
        assert!(extra_pixels(quality, false), "{quality:?}");
        assert!(!extra_pixels(quality, true), "{quality:?} over the relay");
    }
    for quality in [Quality::Smoother, Quality::Adaptive(1), Quality::Adaptive(2)] {
        assert!(!extra_pixels(quality, false), "{quality:?}");
    }
    assert_eq!(plain(532, 1183, 1.0, 100, 1920), (532, 1182, Some(160)), "as light as before");
}

#[test]
fn app_window_resize_uses_pc_scaling_and_zoom() {
    assert_eq!(plain(1200, 800, 1.0, 100, 1920), (1200, 800, Some(160)));
    assert_eq!(plain(1200, 800, 1.25, 100, 1920), (1500, 1000, Some(200)));
    assert_eq!(plain(1200, 800, 1.5, 100, 1920), (1800, 1200, Some(240)));
    assert_eq!(plain(1200, 800, 1.5, 120, 1920), (1800, 1200, Some(288)));
    assert_eq!(plain(1200, 800, 1.5, 50, 1920), (1800, 1200, Some(120)));
    assert_eq!(plain(1200, 800, 1.0, 50, 1920), (1200, 800, Some(80)));
}

#[test]
fn app_window_resize_caps_pixels_and_keeps_density_proportional() {
    // 1200x800 logical at 200% wants 2400x1600; cap at 1920 (0.8x) scales 320 dpi to 256.
    assert_eq!(plain(1200, 800, 2.0, 100, 1920), (1920, 1280, Some(256)));
    // 2000x1200 logical at 150% wants 3000x1800; cap at 1920 (0.64x) scales 240 dpi to 154.
    assert_eq!(plain(2000, 1200, 1.5, 100, 1920), (1920, 1152, Some(154)));
    // Density clamps to protocol bounds (72..=1000) and invalid scales fall back to 1.0.
    assert_eq!(plain(3000, 2000, 1.0, 50, 1920), (1920, 1280, Some(72)));
    assert_eq!(plain(400, 600, 4.0, 200, 4096), (1600, 2400, Some(1000)));
    assert_eq!(plain(1200, 800, 0.0, 100, 1920), (1200, 800, Some(160)));
    assert_eq!(plain(1200, 800, f64::NAN, 100, 1920), (1200, 800, Some(160)));
    // Odd physical pixels stay even for hardware encoders.
    assert_eq!(plain(401, 601, 1.0, 100, 1920), (400, 600, Some(160)));
}

#[test]
fn app_window_resize_keeps_the_old_sizing_for_phones_that_dont_read_dpi() {
    // A phone without `mirror.resize.dpi` keeps its own density, so whatever
    // the PC's scaling it gets twice the logical size and no density.
    for scale in [1.0, 1.25, 1.5, 2.0, f64::NAN] {
        assert_eq!(resize_target((1200, 800), scale, 100, 1920, false, true), (1920, 1280, None));
        assert_eq!(resize_target((800, 600), scale, 150, 1920, false, true), (1600, 1200, None));
    }
    // Capped on the long side as before, kept even and within what encoders take.
    assert_eq!(resize_target((2000, 1200), 1.5, 100, 1920, false, true), (1920, 1152, None));
    assert_eq!(resize_target((601, 401), 1.0, 100, 1920, false, true), (1202, 802, None));
    assert_eq!(resize_target((120, 300), 1.0, 100, 1920, false, true), (240, 600, None));
    assert_eq!(resize_target((4000, 200), 1.0, 100, 4096, false, true), (4096, 240, None));
}

#[test]
fn app_window_resize_sends_real_pixels_only_to_phones_that_read_dpi() {
    // 800x600 logical on a PC at 100%, with no extra pixels: a phone that reads
    // dpi gets the real 800x600 at 160 dpi; any other gets 1600x1200 at its own
    // density, as before #1590, so its app draws as before.
    assert_eq!(plain(800, 600, 1.0, 100, 1920), (800, 600, Some(160)));
    assert_eq!(resize_target((800, 600), 1.0, 100, 1920, false, true), (1600, 1200, None));
    // At 200% the two agree on the pixels; only the new phone is told the density.
    assert_eq!(plain(800, 600, 2.0, 100, 1920), (1600, 1200, Some(320)));
    assert_eq!(resize_target((800, 600), 2.0, 100, 1920, false, true), (1600, 1200, None));
}

#[test]
fn app_windows_apply_smoother_and_keep_android_size_limits() {
    let smoother = app_options(Quality::Smoother, false, true);
    assert_eq!((smoother.max_size, smoother.bitrate, smoother.fps), (1280, 4_000_000, 60));
    let sharper = app_options(Quality::Sharper, false, true);
    assert_eq!((sharper.max_size, sharper.bitrate), (1920, 20_000_000));
    assert_eq!(app_options(Quality::Smoother, true, true).max_size, 1280, "over the relay too");
    // Flex mode off: the phone's own size at any quality, which only changes the bitrate.
    for (quality, relay) in
        [(Quality::Smoother, false), (Quality::Adaptive(2), false), (Quality::Balanced, true)]
    {
        let fixed = app_options(quality, relay, false);
        assert_eq!((fixed.max_size, fixed.bitrate), (PHONE_SIZE, screen_options(quality, relay).bitrate));
        assert!(fixed.is_valid());
    }
}

#[test]
fn balanced_is_exactly_what_mirroring_always_asked_for() {
    assert_eq!(OPTIONS.max_size, 1920);
    assert_eq!(OPTIONS.fps, 60);
    assert_eq!(OPTIONS.bitrate, 8_000_000);
    let balanced = screen_options(Quality::Balanced, false);
    assert_eq!((balanced.max_size, balanced.fps, balanced.bitrate), (1920, 60, 8_000_000));
}

#[test]
fn adaptive_steps_down_when_behind_and_back_up_slowly() {
    use adaptive::{Verdict, judge, next_level};
    let ms = Duration::from_millis;
    let s = Duration::from_secs;
    // #464's log: decode 14-38 ms, most frames skipped.
    assert_eq!(judge(40, 472, ms(40 * 45)), Verdict::Behind);
    assert_eq!(judge(0, 12, Duration::ZERO), Verdict::Behind);
    assert_eq!(judge(240, 2, ms(240 * 5)), Verdict::Easy);
    assert_eq!(judge(240, 30, ms(240 * 5)), Verdict::Fine);
    assert_eq!(judge(240, 0, ms(240 * 12)), Verdict::Fine);
    // A static screen sends little and drops nothing: not behind.
    assert_eq!(judge(3, 0, ms(3 * 5)), Verdict::Easy);

    assert_eq!(next_level(0, Verdict::Behind, s(0), s(0)), Some(1));
    assert_eq!(next_level(1, Verdict::Behind, s(0), s(5)), Some(2));
    assert_eq!(next_level(2, Verdict::Behind, s(0), s(5)), None, "the lowest step stays");
    assert_eq!(next_level(1, Verdict::Easy, s(30), s(200)), None, "not easy for long enough");
    assert_eq!(next_level(1, Verdict::Easy, s(120), s(30)), None, "changed too recently");
    assert_eq!(next_level(1, Verdict::Easy, s(120), s(120)), Some(0));
    assert_eq!(next_level(0, Verdict::Easy, s(500), s(500)), None);
    assert_eq!(next_level(1, Verdict::Fine, s(0), s(500)), None);

    let step = |q| screen_options(q, false);
    assert_eq!(step(Quality::Adaptive(0)).max_size, 1920);
    assert_eq!((step(Quality::Adaptive(1)).max_size, step(Quality::Adaptive(1)).bitrate), (1280, 4_000_000));
    assert_eq!((step(Quality::Adaptive(2)).max_size, step(Quality::Adaptive(2)).bitrate), (960, 2_000_000));
    // A step it's on already stays over the relay.
    assert_eq!(screen_options(Quality::Adaptive(2), true), step(Quality::Adaptive(2)));
}

#[test]
fn a_settings_file_without_a_quality_or_with_an_unknown_one_is_balanced() {
    assert_eq!(Quality::parse(""), Quality::Balanced);
    assert_eq!(Quality::parse("ultra"), Quality::Balanced);
    for quality in [Quality::Balanced, Quality::Sharper, Quality::Smoother, Quality::Adaptive(0)] {
        assert_eq!(Quality::parse(quality.name()), quality);
    }
}

#[test]
fn the_relay_never_gets_more_than_balanced_and_every_option_keeps_the_frame_rate() {
    assert_eq!(screen_options(Quality::Sharper, true), OPTIONS);
    for quality in [Quality::Smoother, Quality::Adaptive(1), Quality::Adaptive(2)] {
        assert_eq!(screen_options(quality, true), screen_options(quality, false), "as light as was chosen");
    }
    for quality in [Quality::Sharper, Quality::Smoother] {
        assert_eq!(screen_options(quality, false).fps, OPTIONS.fps);
        assert!(screen_options(quality, false).is_valid());
    }
    assert!(screen_options(Quality::Sharper, false).max_size > OPTIONS.max_size);
    assert!(screen_options(Quality::Smoother, false).bitrate < OPTIONS.bitrate);
}

#[test]
fn the_frame_rate_follows_settings_but_not_past_60_over_the_relay() {
    crate::settings::set_mirror_fps(120);
    assert_eq!(with_frame_rate(OPTIONS, false).fps, 120);
    assert_eq!(with_frame_rate(OPTIONS, true).fps, 60);
    crate::settings::set_mirror_fps(30);
    assert_eq!(with_frame_rate(OPTIONS, true).fps, 30);
    crate::settings::set_mirror_fps(45);
    assert_eq!(crate::settings::mirror_fps(), 60, "only 30, 60, 90 or 120");
    assert!(with_frame_rate(app_options(Quality::Smoother, false, true), false).is_valid());
}

#[test]
fn only_a_started_stream_with_no_picture_asks_again() {
    assert!(retry_at_balanced(true, true));
    assert!(!retry_at_balanced(false, true), "it showed a picture, or asked for Balanced");
    assert!(!retry_at_balanced(true, false), "declined on the phone, or closed here");
}
