// SPDX-License-Identifier: MPL-2.0
//! An iPhone's texts, recent calls and contacts over classic Bluetooth, as it
//! gives them to a car (docs/protocol/bluetooth.md, "An iPhone's texts"). The
//! PC's app has them ([`IphoneTexts`]); here they answer the same questions
//! another phone's do ([`Node::sms_threads`](crate::Node::sms_threads) and the
//! rest), so the pages that show them know no difference.

use std::sync::{Arc, RwLock};

use nectarlink_protocol::{
    DeviceId,
    messages::{BridgePart, SmsSend, contacts, sms},
};
use tokio::sync::oneshot;

use crate::{CallLogEntry, Contact, Error, Result, SmsMessage, SmsThread, node::Shared};

/// The PC's app, which has the Bluetooth. Nothing here waits: what takes time
/// comes through the receiver.
pub trait IphoneTexts: Send + Sync {
    /// The conversations at hand, newest first.
    fn threads(&self, phone: DeviceId, limit: usize) -> Vec<SmsThread>;

    /// A conversation's texts before `before`, newest first.
    fn messages(&self, phone: DeviceId, thread: &str, before: Option<i64>, limit: usize) -> Vec<SmsMessage>;

    /// Sends one text to one number.
    fn send(&self, phone: DeviceId, to: String, body: String) -> oneshot::Receiver<Result<()>>;

    /// The user read a conversation. The iPhone is asked to count it as read too.
    fn mark_read(&self, phone: DeviceId, thread: String);

    /// Everyone in its phone book, in the order the iPhone has.
    fn contacts(&self, phone: DeviceId) -> oneshot::Receiver<Result<Vec<Contact>>>;

    /// Its recent calls, newest first.
    fn calls(&self, phone: DeviceId) -> oneshot::Receiver<Result<Vec<CallLogEntry>>>;
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) app: RwLock<Option<Arc<dyn IphoneTexts>>>,
}

/// Who answers for an iPhone's texts, when they come over Bluetooth.
pub(crate) type Source = Arc<dyn IphoneTexts>;

impl Shared {
    fn iphone_texts(&self) -> Option<Source> {
        self.iphone_texts.app.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Whoever has `phone`'s texts over Bluetooth, or `None` when they come
    /// from its app like any phone's.
    pub(crate) fn bridged_texts(&self, phone: &DeviceId) -> Result<Option<Source>> {
        if self.bridges.state(phone).map != BridgePart::On {
            return Ok(None);
        }
        if !self.toggle_on(phone, crate::sms::TOGGLE) {
            return Err(Error::Denied);
        }
        Ok(self.iphone_texts())
    }

    pub(crate) fn bridged_log(&self, phone: &DeviceId) -> Result<Option<Source>> {
        if self.bridges.state(phone).pbap != BridgePart::On {
            return Ok(None);
        }
        if !self.toggle_on(phone, crate::calls::TOGGLE) {
            return Err(Error::Denied);
        }
        Ok(self.iphone_texts())
    }

    /// Contacts come from the iPhone's app while it's there: it has pictures
    /// and favorites.
    pub(crate) fn bridged_contacts(&self, phone: &DeviceId) -> Result<Option<Source>> {
        if self.bridges.state(phone).pbap != BridgePart::On || self.session(phone).is_some() {
            return Ok(None);
        }
        if !self.toggle_on(phone, crate::contacts::TOGGLE) {
            return Err(Error::Denied);
        }
        Ok(self.iphone_texts())
    }
}

/// Sends `body` to everyone in `to`, one text each: a group isn't something
/// Bluetooth knows.
pub(crate) async fn send(texts: &Source, phone: DeviceId, to: Vec<String>, body: String) -> Result<()> {
    let text = SmsSend { to, body, attachments: Vec::new(), sim: None, group: false };
    if text.body.len() > sms::MAX_SEND_BYTES {
        return Err(Error::TooLarge);
    }
    if !text.is_valid() {
        return Err(Error::Internal("nothing to send, or nobody to send it to".into()));
    }
    for number in text.to {
        texts.send(phone, number, text.body.clone()).await.unwrap_or(Err(Error::Offline))?;
    }
    Ok(())
}

/// Those that `query` is in the name or a number of, by name.
pub(crate) fn found(mut all: Vec<Contact>, query: Option<&str>, offset: u32, limit: u32) -> Vec<Contact> {
    let query = query.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty());
    if let Some(query) = query {
        let digits: String = query.chars().filter(char::is_ascii_digit).collect();
        all.retain(|c| {
            let number = |n: &str| n.chars().filter(char::is_ascii_digit).collect::<String>();
            c.name.to_lowercase().contains(&query)
                || (!digits.is_empty() && c.numbers.iter().any(|n| number(&n.number).contains(&digits)))
        });
    }
    all.sort_by_cached_key(|c| c.name.to_lowercase());
    let limit = limit.clamp(1, contacts::MAX_PAGE) as usize;
    all.into_iter().skip(offset as usize).take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ContactNumber;

    #[test]
    fn contacts_are_found_by_name_and_number() {
        let contact = |name: &str, number: &str| Contact {
            id: name.into(),
            name: name.into(),
            numbers: vec![ContactNumber { number: number.into(), label: None }],
            starred: false,
            photo: None,
        };
        let all = vec![contact("Zoë", "+49 170 1"), contact("anna", "030-55 5"), contact("Ben", "1")];
        let names = |query: Option<&str>, offset, limit| -> Vec<String> {
            found(all.clone(), query, offset, limit).into_iter().map(|c| c.name).collect()
        };
        assert_eq!(names(None, 0, 10), ["anna", "Ben", "Zoë"]);
        assert_eq!(names(Some(" "), 1, 1), ["Ben"]);
        assert_eq!(names(Some("ZO"), 0, 10), ["Zoë"]);
        assert_eq!(names(Some("555"), 0, 10), ["anna"]);
        assert_eq!(names(Some("x"), 0, 10), [""; 0]);
    }
}
