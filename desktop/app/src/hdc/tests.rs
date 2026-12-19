// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

const SCREEN: Screen = Screen { width: 1316, height: 2832 };

#[test]
fn targets_come_from_each_line_and_never_from_hdcs_own_words() {
    let out = "FMR0223C13000649\n192.168.1.20:5555\tConnected\n\n[Empty]\n[Fail]Something\n-evil\nFMR0223C13000649\n";
    assert_eq!(parse_targets(out), ["FMR0223C13000649", "192.168.1.20:5555"]);
    assert!(parse_targets("[Empty]\n").is_empty());
    assert_eq!(parse_targets("[fe80::1]:5555\n"), ["[fe80::1]:5555"]);
}

#[test]
fn a_target_cant_be_an_option_or_carry_shell_characters() {
    assert!(valid_target("FMR0223C13000649"));
    assert!(valid_target("192.168.1.20:5555"));
    assert!(!valid_target(""));
    assert!(!valid_target("-s"));
    assert!(!valid_target("a b"));
    assert!(!valid_target("a;reboot"));
    assert!(!valid_target("a$(x)"));
    assert!(!valid_target(&"a".repeat(129)));
}

#[test]
fn a_wireless_address_is_an_ip_and_a_port() {
    assert_eq!(wireless_address(" 192.168.1.20:5555 ").as_deref(), Some("192.168.1.20:5555"));
    assert_eq!(wireless_address("[fe80::1]:5555").as_deref(), Some("[fe80::1]:5555"));
    assert_eq!(wireless_address("192.168.1.20"), None);
    assert_eq!(wireless_address("192.168.1.20:0"), None);
    assert_eq!(wireless_address("phone.local:5555"), None);
    assert_eq!(wireless_address("1.2.3.4:5555; reboot"), None);
}

#[test]
fn only_an_hdc_by_full_path_and_off_network_shares_is_used() {
    assert_eq!(program_problem_by_name(Path::new("hdc")), Some(ProgramProblem::NotAbsolute));
    if cfg!(windows) {
        assert_eq!(program_problem_by_name(Path::new(r"C:\tools\hdc.exe")), None);
        assert_eq!(program_problem_by_name(Path::new(r"C:\tools\HDC.EXE")), None);
        assert_eq!(program_problem_by_name(Path::new(r"C:\tools\adb.exe")), Some(ProgramProblem::NotHdc));
        assert_eq!(program_problem_by_name(Path::new(r"C:\tools\hdc.bat")), Some(ProgramProblem::NotHdc));
        assert_eq!(
            program_problem_by_name(Path::new(r"\\server\share\hdc.exe")),
            Some(ProgramProblem::NetworkShare)
        );
    } else {
        assert_eq!(program_problem_by_name(Path::new("/opt/hdc/hdc")), None);
        assert_eq!(program_problem_by_name(Path::new("/opt/hdc/hdc.exe")), Some(ProgramProblem::NotHdc));
        assert_eq!(program_problem_by_name(Path::new("/opt/hdc/sh")), Some(ProgramProblem::NotHdc));
        assert_eq!(
            program_problem_by_name(Path::new("//server/share/hdc")),
            Some(ProgramProblem::NetworkShare)
        );
    }
}

#[test]
fn a_saved_setup_loses_what_cant_be_used() {
    let binding =
        Binding { enabled: true, program: Some(PathBuf::from("hdc")), target: Some("-t".into()) }
            .sanitized();
    assert_eq!(binding, Binding { enabled: true, program: None, target: None });
    assert!(!binding.ready());
    let json = r#"{"phones":{"ab":{"enabled":true,"target":"FMR0223"}}}"#;
    let saved: Saved = serde_json::from_str(json).unwrap();
    assert_eq!(saved.phones["ab"].target.as_deref(), Some("FMR0223"));
    assert_eq!(saved.phones["ab"].program, None);
}

#[test]
fn text_is_single_quoted_so_the_shell_expands_nothing() {
    assert_eq!(quoted("hello").as_deref(), Some("'hello'"));
    assert_eq!(quoted("$(reboot)").as_deref(), Some("'$(reboot)'"));
    assert_eq!(quoted("`id` $HOME \"x\" \\n").as_deref(), Some("'`id` $HOME \"x\" \\n'"));
    assert_eq!(quoted("it's").as_deref(), Some(r"'it'\''s'"));
    assert_eq!(quoted("你好 👋").as_deref(), Some("'你好 👋'"));
    assert_eq!(quoted(""), None);
    assert_eq!(quoted("a\nb"), None);
    assert_eq!(quoted("a\u{1b}b"), None);
    assert!(quoted(&"a".repeat(MAX_TEXT_CHARS)).is_some());
    assert_eq!(quoted(&"a".repeat(MAX_TEXT_CHARS + 1)), None);
}

#[test]
fn typed_text_splits_at_new_lines_tabs_and_length() {
    assert_eq!(
        text_commands("ab\r\ncd\tx\u{7}"),
        [
            Command::Text("ab".into()),
            Command::Key(2054),
            Command::Text("cd".into()),
            Command::Key(2049),
            Command::Text("x".into()),
        ]
    );
    assert_eq!(text_commands("\n"), [Command::Key(2054)]);
    let long = "é".repeat(MAX_TEXT_CHARS + 5);
    let pieces = text_commands(&long);
    assert_eq!(pieces.len(), 2);
    assert!(pieces.iter().all(|c| matches!(c, Command::Text(t) if quoted(t).is_some())));
    assert!(text_commands("\u{1}").is_empty());
}

#[test]
fn commands_are_fixed_templates_with_numbers() {
    let at = TextWay::AtFocus;
    assert_eq!(shell_line(&Command::Tap(p(0.5, 0.5)), SCREEN, at).unwrap(), "uinput -T -c 658 1416");
    assert_eq!(shell_line(&Command::Tap(p(1.0, 1.0)), SCREEN, at).unwrap(), "uinput -T -c 1315 2831");
    assert_eq!(shell_line(&Command::Tap(p(f32::NAN, -1.0)), SCREEN, at).unwrap(), "uinput -T -c 0 0");
    assert_eq!(
        shell_line(&Command::LongPress(p(0.0, 0.0), 650), SCREEN, at).unwrap(),
        "uinput -T -d 0 0 -i 650 -u 0 0"
    );
    assert_eq!(
        shell_line(&Command::Swipe(p(0.5, 0.8), p(0.5, 0.2), 300), SCREEN, at).unwrap(),
        "uinput -T -m 658 2266 658 566 300"
    );
    assert_eq!(shell_line(&Command::Key(1), SCREEN, at).unwrap(), "uinput -K -d 1 -u 1");
    assert_eq!(shell_line(&Command::Text("hi".into()), SCREEN, at).unwrap(), "uitest uiInput text 'hi'");
    assert_eq!(
        shell_line(&Command::Text("hi".into()), SCREEN, TextWay::AtPoint(10, 20)).unwrap(),
        "uitest uiInput inputText 10 20 'hi'"
    );
    assert_eq!(shell_line(&Command::Text("a\nb".into()), SCREEN, at), None);
    assert_eq!(marked("uinput -K -d 1 -u 1"), "uinput -K -d 1 -u 1; echo nl-exit:$?");
}

#[test]
fn keys_map_to_harmonyos_codes_and_the_rest_are_skipped() {
    assert_eq!(key_command("home"), Some(Command::Key(1)));
    assert_eq!(key_command("back"), Some(Command::Key(2)));
    assert_eq!(key_command("enter"), Some(Command::Key(2054)));
    assert_eq!(key_command("send"), Some(Command::Key(2054)));
    assert_eq!(key_command("backspace"), Some(Command::Key(2055)));
    assert_eq!(key_command("lock"), Some(Command::Key(18)));
    assert!(matches!(key_command("notifications"), Some(Command::Swipe(..))));
    assert_eq!(key_command("recents"), None);
    assert_eq!(key_command("copy"), None);
    assert_eq!(key_command("whatever"), None);
}

#[test]
fn the_wheel_is_a_short_slow_swipe_the_other_way() {
    let (from, to, ms) = scroll_swipe(p(0.5, 0.5), 0.0, 1.0).unwrap();
    assert_eq!(from, p(0.5, 0.5));
    assert!((to.y - 0.44).abs() < 1e-6 && to.x == 0.5);
    assert_eq!(ms, SCROLL_MS);
    let (_, to, _) = scroll_swipe(p(0.5, 0.9), 0.0, -100.0).unwrap();
    assert_eq!(to.y, 1.0);
    let (_, to, _) = scroll_swipe(p(0.5, 0.5), 0.0, 100.0).unwrap();
    assert_eq!(to.y, 0.0);
    assert_eq!(scroll_swipe(p(0.5, 0.5), 0.0, 0.0), None);
    assert_eq!(scroll_swipe(p(0.5, 0.5), f32::NAN, 1.0), None);
}

#[test]
fn a_finger_becomes_one_gesture_when_its_lifted() {
    let t0 = Instant::now();
    let ms = |n: u64| t0 + Duration::from_millis(n);
    let mut f = Finger::default();
    assert_eq!(f.touch(TouchAction::Down, p(0.3, 0.3), t0), None);
    assert_eq!(f.touch(TouchAction::Up, p(0.305, 0.3), ms(80)), Some(Command::Tap(p(0.3, 0.3))));
    // The mirror window's long press: down, 650 ms, up.
    f.touch(TouchAction::Down, p(0.3, 0.3), t0);
    assert_eq!(
        f.touch(TouchAction::Up, p(0.3, 0.3), ms(650)),
        Some(Command::LongPress(p(0.3, 0.3), 650))
    );
    f.touch(TouchAction::Down, p(0.3, 0.3), t0);
    assert_eq!(
        f.touch(TouchAction::Up, p(0.3, 0.3), ms(60_000)),
        Some(Command::LongPress(p(0.3, 0.3), 3000))
    );
    // A drag: from where it went down to where it came up.
    f.touch(TouchAction::Down, p(0.5, 0.8), t0);
    assert_eq!(f.touch(TouchAction::Move, p(0.5, 0.6), ms(100)), None);
    assert_eq!(
        f.touch(TouchAction::Up, p(0.5, 0.2), ms(400)),
        Some(Command::Swipe(p(0.5, 0.8), p(0.5, 0.2), 400))
    );
    f.touch(TouchAction::Down, p(0.5, 0.8), t0);
    assert_eq!(
        f.touch(TouchAction::Up, p(0.5, 0.2), ms(20)),
        Some(Command::Swipe(p(0.5, 0.8), p(0.5, 0.2), 100))
    );
    f.touch(TouchAction::Down, p(0.5, 0.8), t0);
    assert_eq!(
        f.touch(TouchAction::Up, p(0.5, 0.2), ms(9000)),
        Some(Command::Swipe(p(0.5, 0.8), p(0.5, 0.2), 1000))
    );
    // Asking the phone for control sends a lone up: nothing happens.
    assert_eq!(f.touch(TouchAction::Up, p(0.5, 0.5), ms(10)), None);
    assert_eq!(f.touch(TouchAction::Move, p(0.5, 0.5), ms(10)), None);
}

#[test]
fn the_queue_joins_bursts_and_drops_the_oldest_past_its_limit() {
    let mut q = Queue::default();
    q.push(Command::Scroll(p(0.5, 0.5), 0.0, 1.0));
    q.push(Command::Scroll(p(0.505, 0.5), 0.0, 2.0));
    q.push(Command::Text("a".into()));
    q.push(Command::Text("b".into()));
    assert_eq!(q.pop(), Some(Command::Scroll(p(0.5, 0.5), 0.0, 3.0)));
    assert_eq!(q.pop(), Some(Command::Text("ab".into())));
    assert_eq!(q.pop(), None);

    q.push(Command::Text("a".repeat(MAX_TEXT_CHARS)));
    q.push(Command::Text("b".into()));
    assert_eq!(q.items.len(), 2);
    q.clear();

    for i in 0..MAX_QUEUED + 3 {
        q.push(Command::Key(i as u16));
    }
    assert_eq!(q.items.len(), MAX_QUEUED);
    assert_eq!(q.take_dropped(), 3);
    assert_eq!(q.take_dropped(), 0);
    assert_eq!(q.pop(), Some(Command::Key(3)));
}

#[test]
fn a_long_paste_reaches_the_phone_whole() {
    let mut q = Queue::default();
    // Something already waiting, then a paste far over the limit in pieces.
    q.push(Command::Key(1));
    let text: String = (0..4_000).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    for piece in text_commands(&text) {
        q.push(piece);
    }
    let mut typed = String::new();
    while let Some(c) = q.pop() {
        if let Command::Text(t) = c {
            typed.push_str(&t);
        }
    }
    assert_eq!(typed, text);
    // Only the key made room.
    assert_eq!(q.take_dropped(), 1);
}

#[test]
fn a_long_paste_keeps_its_line_breaks_and_tabs() {
    let mut q = Queue::default();
    q.push(Command::Tap(Point { x: 1.0, y: 1.0 }));
    // Forty short lines with a tab in each: far more than the queue holds.
    let text: String = (0..40).map(|i| format!("row{i}\tvalue{i}\n")).collect();
    for piece in text_commands(&text) {
        q.push(piece);
    }
    let mut typed = String::new();
    while let Some(c) = q.pop() {
        match c {
            Command::Text(t) => typed.push_str(&t),
            Command::Key(KEY_ENTER) => typed.push('\n'),
            Command::Key(KEY_TAB) => typed.push('\t'),
            _ => {}
        }
    }
    assert_eq!(typed, text);
    // Only the tap made room.
    assert_eq!(q.take_dropped(), 1);
}

#[test]
fn the_screen_size_comes_from_hidumpers_report() {
    let out = "-- ScreenInfo\nscreen[0]: id=0, powerstatus=POWER_STATUS_ON, backlight=128, screenType=EXTERNAL_TYPE, \
                   render size: 1316x2832, physical screen resolution: 1316x2832, isvirtual=false\n";
    assert_eq!(parse_screen_size(out), Some(Screen { width: 1316, height: 2832 }));
    let lowered = "physical screen resolution: 1260x2720\nrender size: 945x2040";
    assert_eq!(parse_screen_size(lowered), Some(Screen { width: 945, height: 2040 }));
    assert_eq!(
        parse_screen_size("activeMode: 1084x2412, refreshrate=120"),
        Some(Screen { width: 1084, height: 2412 })
    );
    assert_eq!(parse_screen_size("render size: 0x0"), None);
    assert_eq!(parse_screen_size("nothing here 1x2"), None);
    assert_eq!(parse_screen_size(""), None);
}

#[test]
fn a_sideways_picture_turns_the_screen() {
    let portrait = Screen { width: 1316, height: 2832 };
    assert_eq!(portrait.oriented(None), portrait);
    assert_eq!(portrait.oriented(Some((720, 1548))), portrait);
    assert_eq!(portrait.oriented(Some((1548, 720))), Screen { width: 2832, height: 1316 });
    assert_eq!(portrait.oriented(Some((800, 800))), portrait);
}

#[test]
fn outcomes_read_the_exit_code_hdc_doesnt_pass_back() {
    assert_eq!(outcome("nl-exit:0\n"), Outcome::Done);
    assert_eq!(outcome("\nsome output\nnl-exit:0\n\n"), Outcome::Done);
    assert_eq!(
        outcome("uinput: bad option\nnl-exit:1\n"),
        Outcome::Failed(1, "uinput: bad option".into())
    );
    assert_eq!(
        outcome("[Fail]Device not founded or connected\n"),
        Outcome::Unreachable("[Fail]Device not founded or connected".into())
    );
    assert_eq!(outcome(""), Outcome::Unreachable(String::new()));
    assert!(uitest_refused("Usage: uitest uiInput ..."));
    assert!(!uitest_refused("No Error"));
}
