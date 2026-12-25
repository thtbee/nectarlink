// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::Envelope;
    use crate::messages::*;

    #[test]
    fn link_rest_says_whether_the_screen_is_off() {
        for screen_off in [true, false] {
            let env = Envelope::new(types::LINK_REST, &LinkRest { screen_off }).unwrap();
            let back: LinkRest = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
            assert_eq!(back, LinkRest { screen_off });
        }
    }

    #[test]
    fn update_hints_take_known_channels_and_plain_versions_only() {
        let hint = |channel: &str, version: &str| {
            UpdateHint { channel: channel.into(), version: version.into() }.sanitized()
        };
        assert!(hint("nightly", "0.1.5-nightly.7").is_some());
        assert!(hint("stable", "0.1.5").is_some());
        assert!(hint("beta", "0.1.5").is_none());
        assert!(hint("stable", "").is_none());
        assert!(hint("stable", "0.1.5; rm -rf /").is_none());
        assert!(hint("stable", &"9".repeat(65)).is_none());
    }

    #[test]
    fn task_notify_validates_round_trips_and_formats_duration() {
        let running = TaskNotify {
            id: "task-1234".into(),
            title: "cargo build --release".into(),
            active: true,
            elapsed_ms: 38_400,
            exit_code: None,
        };
        assert!(running.is_valid());
        assert!(!format!("{running:?}").contains("cargo build"));
        let env = Envelope::new(types::TASK_NOTIFY, &running).unwrap();
        let back: TaskNotify = Envelope::from_cbor(&env.to_cbor()).unwrap().body().unwrap();
        assert_eq!(back, running);

        let done = TaskNotify {
            id: "task-1234".into(),
            title: "cargo build --release".into(),
            active: false,
            elapsed_ms: 252_000,
            exit_code: Some(0),
        };
        assert!(done.is_valid());
        assert_eq!(done.clone().sanitized(), Some(done));

        // Active tasks cannot carry an exit code.
        let dirty = TaskNotify { exit_code: Some(1), ..running.clone() };
        assert!(!dirty.is_valid());
        assert_eq!(dirty.sanitized().unwrap().exit_code, None);

        // Blank title or invalid ID is rejected.
        assert!(!TaskNotify { id: "".into(), ..running.clone() }.is_valid());
        assert!(!TaskNotify { title: "   ".into(), ..running }.is_valid());

        assert_eq!(TaskNotify::format_took(38_000), "Took 38s");
        assert_eq!(TaskNotify::format_took(252_000), "Took 4m 12s");
        assert_eq!(TaskNotify::format_took(3_840_000), "Took 1h 04m");
    }
}
