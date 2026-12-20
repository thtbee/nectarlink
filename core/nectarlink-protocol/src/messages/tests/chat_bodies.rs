// SPDX-License-Identifier: MPL-2.0

#[cfg(test)]
mod tests {
    use crate::messages::*;

    #[test]
    fn chat_notes_have_a_plain_id_and_some_text() {
        assert!(ChatMessage { id: "3f9a-01".into(), text: "on my way".into() }.is_valid());
        for id in ["", "../x", "a b", "émoji", &"x".repeat(65)] {
            assert!(!ChatMessage { id: id.into(), text: "hi".into() }.is_valid(), "{id:?}");
        }
        assert!(!ChatMessage { id: "a".into(), text: "   ".into() }.is_valid());
        assert!(!ChatEdit { id: "a".into(), text: "x".repeat(chat::TEXT_CHARS + 1) }.is_valid());
        assert!(ChatEdit { id: "a".into(), text: "é".repeat(chat::TEXT_CHARS) }.is_valid());
        assert!(ChatDelete { id: "a".into() }.is_valid() && !ChatDelete { id: String::new() }.is_valid());
    }

    #[test]
    fn a_hidden_app_list_keeps_names_a_notification_can_have() {
        let hide = NotifyHide {
            apps: vec![
                "com.whatsapp".into(),
                "com.whatsapp".into(),
                String::new(),
                "bad
name"
                    .into(),
                "x".repeat(257),
                "org.telegram.messenger".into(),
            ],
        };
        assert_eq!(
            hide.sanitized().into_iter().collect::<Vec<_>>(),
            ["com.whatsapp", "org.telegram.messenger"]
        );
        let many = NotifyHide { apps: (0..2000).map(|i| format!("app.{i}")).collect() };
        assert_eq!(many.sanitized().len(), notify_limits::HIDDEN_APPS);
    }
}
