// SPDX-License-Identifier: MPL-2.0
//! Checks a call's arguments before anything else happens with it. A call that
//! can't work is refused here and not after the user approved it: being asked
//! twice for one text teaches people to click Allow.

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{
    error::ActionError,
    handlers, more,
    untrusted::{self, outgoing},
};

/// `args` as `T`.
pub(crate) fn parse<T: DeserializeOwned>(args: Value) -> Result<T, ActionError> {
    serde_json::from_value(args).map_err(|e| {
        // It may quote an argument back, which came from who knows where.
        ActionError::invalid(format!("Invalid arguments: {}", untrusted::clean(&e.to_string(), 300)))
    })
}

/// Whether `args` are what action `id` takes: the right fields of the right
/// kinds, and what [`handlers::check`] and [`more::check`] say about them.
pub(crate) fn input<T: DeserializeOwned>(id: &str, args: &Value) -> Result<(), ActionError> {
    parse::<T>(args.clone())?;
    handlers::check(id, args)?;
    more::check(id, args)
}

/// The limits `schema` gives each argument: text and list lengths, and the
/// range of numbers.
pub(crate) fn limits(schema: &Value, args: &Value) -> Result<(), ActionError> {
    let (Some(properties), Some(args)) =
        (schema.get("properties").and_then(Value::as_object), args.as_object())
    else {
        return Ok(());
    };
    for (name, value) in args {
        let Some(rule) = properties.get(name) else { continue };
        let limit = |key: &str| rule.get(key).and_then(Value::as_f64);
        let (size, least, most, what) = match value {
            Value::String(s) => (s.chars().count() as f64, "minLength", "maxLength", " characters"),
            Value::Array(items) => (items.len() as f64, "minItems", "maxItems", " items"),
            Value::Number(n) => (n.as_f64().unwrap_or(0.0), "minimum", "maximum", ""),
            _ => continue,
        };
        if let Some(least) = limit(least).filter(|least| size < *least) {
            return Err(ActionError::invalid(format!("`{name}` must be at least {least}{what}.")));
        }
        if let Some(most) = limit(most).filter(|most| size > *most) {
            return Err(ActionError::invalid(format!("`{name}` can be at most {most}{what}.")));
        }
    }
    Ok(())
}

/// The arguments that are sent on as text, by action: what the user is shown
/// in the confirmation window is this text, and nothing else goes out.
const SENT: [(&str, &str); 4] =
    [("sms.send", "body"), ("chat.reply", "text"), ("notification.reply", "text"), ("phone.notify", "title")];

/// `args` with the text action `id` sends on cleaned ([`outgoing`]).
pub(crate) fn as_sent(id: &str, mut args: Value) -> Value {
    for (action, field) in SENT {
        if action == id
            && let Some(Value::String(text)) = args.get_mut(field)
        {
            *text = outgoing(text);
        }
    }
    args
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn schema_limits_hold_for_text_lists_and_numbers() {
        let schema = json!({ "properties": {
            "text": { "type": "string", "minLength": 1, "maxLength": 3 },
            "ids": { "type": "array", "maxItems": 2 },
            "level": { "type": ["integer", "null"], "minimum": 0, "maximum": 100 },
        } });
        // Counted in characters.
        limits(&schema, &json!({ "text": "üüü", "ids": ["a", "b"], "level": 100, "other": 1 })).unwrap();
        limits(&schema, &json!({ "level": null })).unwrap();
        for bad in [
            json!({ "text": "" }),
            json!({ "text": "abcd" }),
            json!({ "ids": ["a", "b", "c"] }),
            json!({ "level": 101 }),
            json!({ "level": -1 }),
        ] {
            assert!(limits(&schema, &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_text_that_is_sent_on_is_changed() {
        let sent = as_sent("sms.send", json!({ "body": "ok\u{E0041}", "to": ["+1\u{200B}"] }));
        assert_eq!(sent, json!({ "body": "ok", "to": ["+1\u{200B}"] }));
        let other = json!({ "text": "ok\u{E0041}" });
        assert_eq!(as_sent("clipboard.set", other.clone()), other);
    }
}
