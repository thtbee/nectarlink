// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! One text as it travels: the profile's bMessage format.

use crate::vcard;

/// What "BEGIN:MSG", "END:MSG" and their line ends add to a text's length.
const AROUND: usize = 22;

/// A text read from the iPhone.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Message {
    pub read: bool,
    /// Where it is: `telecom/msg/inbox`.
    pub folder: String,
    /// Who sent it, name and number, where it says.
    pub from: Option<(String, String)>,
    /// Who it went to.
    pub to: Vec<(String, String)>,
    pub text: String,
}

/// Never prints whom or what.
impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Message")
            .field("folder", &self.folder)
            .field("to", &self.to.len())
            .field("text", &self.text.len())
            .finish_non_exhaustive()
    }
}

/// A new text for `to`, ready to push. A number with anything but digits, `+`,
/// `*` and `#` in it is refused: it goes into a line of its own.
pub fn compose(to: &str, text: &str) -> Option<Vec<u8>> {
    let number: String = to.chars().filter(|c| !matches!(c, ' ' | '-' | '(' | ')' | '/' | '.')).collect();
    let is_number = |c: char| c.is_ascii_digit() || matches!(c, '+' | '*' | '#');
    if number.is_empty() || number.len() > 32 || !number.chars().all(is_number) {
        return None;
    }
    // Every line ends the same way, and none can end the text.
    let lines: Vec<String> = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|l| if l.starts_with("END:MSG") { format!("/{l}") } else { l.to_owned() })
        .collect();
    let text = lines.join("\r\n");
    let length = text.len() + AROUND;
    Some(
        format!(
            "BEGIN:BMSG\r\nVERSION:1.0\r\nSTATUS:READ\r\nTYPE:SMS_GSM\r\nFOLDER:telecom/msg/outbox\r\n\
             BEGIN:BENV\r\nBEGIN:VCARD\r\nVERSION:3.0\r\nFN:\r\nN:\r\nTEL:{number}\r\nEND:VCARD\r\n\
             BEGIN:BBODY\r\nCHARSET:UTF-8\r\nLENGTH:{length}\r\nBEGIN:MSG\r\n{text}\r\nEND:MSG\r\n\
             END:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n"
        )
        .into_bytes(),
    )
}

/// Reads one. `None` when it isn't a bMessage.
pub fn read(bytes: &[u8]) -> Option<Message> {
    let whole = String::from_utf8_lossy(bytes);
    let whole = whole.trim_start_matches('\u{FEFF}');
    // The text itself is cut out first: it may look like anything.
    let start = whole.find("BEGIN:MSG").map(|at| at + "BEGIN:MSG".len())?;
    let (head, rest) = (&whole[..start], &whole[start..]);
    let body = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')).unwrap_or(rest);
    let end = body.rfind("\nEND:MSG").map_or(0, |at| at + 1);
    let text = body[..end].strip_suffix('\n').map(|t| t.strip_suffix('\r').unwrap_or(t)).unwrap_or("");
    let text: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .map(|l| if l.starts_with("/END:MSG") { &l[1..] } else { l })
        .collect();

    let lines = vcard::lines(head);
    if !lines.iter().any(|l| l.name == "BEGIN" && l.value.trim() == "BMSG") {
        return None;
    }
    let value = |name: &str| lines.iter().find(|l| l.name == name).map(|l| l.value.trim().to_owned());
    // Cards before the envelope say who sent it, those inside whom it went to.
    let envelope = head.find("BEGIN:BENV").unwrap_or(head.len());
    let people = |part: &str| -> Vec<(String, String)> {
        vcard::cards(part)
            .iter()
            .map(|card| {
                let number = vcard::numbers(card).into_iter().next().map(|(n, _)| n);
                // A text over the internet can come from a mail address.
                let mail = || card.iter().find(|l| l.name == "EMAIL").map(|l| vcard::unescape(&l.value));
                let address = number.or_else(mail).unwrap_or_default();
                (vcard::name(card).unwrap_or_default(), address)
            })
            .collect()
    };
    Some(Message {
        read: value("STATUS").is_some_and(|s| s.eq_ignore_ascii_case("READ")),
        folder: value("FOLDER").unwrap_or_default(),
        from: people(&head[..envelope]).into_iter().next(),
        to: people(&head[envelope..]),
        text: text.join("\n"),
    })
}
