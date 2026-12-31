// SPDX-License-Identifier: MPL-2.0
//! What a PC's app says of an iPhone's texts over Bluetooth
//! ([`crate::iphone_texts`]).

use std::sync::Arc;

use super::*;
use crate::iphone_texts::IphoneTexts;

impl Node {
    /// The app answers for its iPhones' texts from now on.
    pub fn set_iphone_texts(&self, app: Arc<dyn IphoneTexts>) {
        *self.shared.iphone_texts.app.write().unwrap_or_else(|e| e.into_inner()) = Some(app);
    }

    /// `phone`'s texts at hand changed; `thread` when it's one conversation.
    pub fn iphone_texts_changed(&self, phone: DeviceId, thread: Option<String>) {
        if matches!(self.shared.bridged_texts(&phone), Ok(Some(_))) {
            self.shared.emit(NodeEvent::SmsChanged { device: phone, thread });
        }
    }

    /// `phone` rang or was called: its list of calls is another one.
    pub fn iphone_calls_changed(&self, phone: DeviceId) {
        if matches!(self.shared.bridged_log(&phone), Ok(Some(_))) {
            self.shared.emit(NodeEvent::CallLogChanged { device: phone });
        }
    }
}
