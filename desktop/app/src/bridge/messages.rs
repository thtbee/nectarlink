// SPDX-License-Identifier: GPL-3.0-or-later
//! `Messages`: the Messages page's state and commands (the active conversations
//! and the open conversation's messages live in `MessageThreads` and
//! `MessageItems`).

use std::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

use crate::{i18n::tr, messages, state::Changes};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// The phone shown.
        #[qproperty(QString, device)]
        /// "idle", "loading", "ready", "offline", "off", "unsupported" or "failed".
        #[qproperty(QString, status)]
        /// The open conversation's ID ("" for none).
        #[qproperty(QString, thread)]
        /// Older messages can be loaded.
        #[qproperty(bool, more)]
        #[qproperty(bool, loading_older, cxx_name = "loadingOlder")]
        #[qproperty(bool, sending)]
        /// A number pre-filled in the new-message box ("" for none).
        #[qproperty(QString, compose_to, cxx_name = "composeTo")]
        #[qproperty(QString, compose_name, cxx_name = "composeName")]
        /// Text a clicked link starts the message with ("" for none), until
        /// the page takes it (`takeComposeBody`).
        #[qproperty(QString, compose_body, cxx_name = "composeBody")]
        /// Active app filter ("" = All, "sms" = SMS only, or package name).
        #[qproperty(QString, app_filter, cxx_name = "appFilter")]
        /// The phone deletes texts when asked: deleting here can delete there too.
        #[qproperty(bool, phone_can_delete, cxx_name = "phoneCanDelete")]
        /// Marking unread here marks the phone's own messages too: it offers that and the user
        /// turned on syncing the read state.
        #[qproperty(bool, unread_syncs, cxx_name = "unreadSyncs")]
        /// Archived conversations, listed apart, newest first: a JSON array, as `threads`.
        #[qproperty(QString, archived_threads, cxx_name = "archivedThreads")]
        /// Filter chips JSON array (`[{ key, label }, ...]`).
        #[qproperty(QString, available_apps, cxx_name = "availableApps")]
        /// True when at least one MessagingStyle chat thread exists for this phone.
        #[qproperty(bool, has_chat_threads, cxx_name = "hasChatThreads")]
        /// True when the open conversation is a MessagingStyle chat thread (`chat:...`).
        #[qproperty(bool, current_is_chat, cxx_name = "currentIsChat")]
        /// Display name of the open conversation's app ("SMS", "WhatsApp", etc.).
        #[qproperty(QString, current_app_name, cxx_name = "currentAppName")]
        /// True when the open conversation supports sending/replying right now.
        #[qproperty(bool, current_can_reply, cxx_name = "currentCanReply")]
        /// True when the open conversation is a group thread.
        #[qproperty(bool, current_is_group, cxx_name = "currentIsGroup")]
        /// True when an image is staged in the composer for MMS.
        #[qproperty(bool, has_attachment, cxx_name = "hasAttachment")]
        /// File URL (`file:///...`) for previewing the staged attachment.
        #[qproperty(QString, attachment_preview, cxx_name = "attachmentPreview")]
        /// File name of the staged attachment.
        #[qproperty(QString, attachment_name, cxx_name = "attachmentName")]
        /// Human-readable size of the staged attachment (e.g. "245 KB").
        #[qproperty(QString, attachment_size, cxx_name = "attachmentSize")]
        /// Non-empty when the staged attachment exceeds the 900 KB MMS limit or is invalid.
        #[qproperty(QString, attachment_error, cxx_name = "attachmentError")]
        /// The phone's SIMs to text from, when it has two or more (JSON:
        /// `[{ "id", "label" }]`).
        #[qproperty(QString, sims)]
        /// The SIM the open conversation sends on, or "".
        #[qproperty(QString, sim)]
        /// A message of the open conversation to bring into view and
        /// highlight (a clicked notification's), or "".
        #[qproperty(QString, focus_message, cxx_name = "focusMessage")]
        /// Whether the phone sends one group text to several people (#720).
        #[qproperty(bool, can_group, cxx_name = "canGroup")]
        type Messages = super::MessagesRust;
    }

    impl cxx_qt::Threading for Messages {}
    impl cxx_qt::Initialize for Messages {}

    unsafe extern "RustQt" {
        /// Shows a phone's messages (reloads when it's the one shown).
        #[qinvokable]
        fn open(self: &Messages, device: &QString);
        #[qinvokable]
        #[cxx_name = "openThread"]
        fn open_thread(self: &Messages, thread: &QString);
        /// Opens an existing conversation with `number`, or starts a new one.
        #[qinvokable]
        #[cxx_name = "startChat"]
        fn start_chat(self: &Messages, device: &QString, number: &QString, name: &QString);
        #[qinvokable]
        #[cxx_name = "closeThread"]
        fn close_thread(self: &Messages);
        /// Whether the page is on screen (shown, in a window that isn't hidden
        /// or minimized), so the open conversation is being read.
        #[qinvokable]
        #[cxx_name = "setOnScreen"]
        fn set_on_screen(self: &Messages, on: bool);
        #[qinvokable]
        #[cxx_name = "loadOlder"]
        fn load_older(self: &Messages);
        /// Sends a text or inline chat reply in the open conversation.
        #[qinvokable]
        fn send(self: &Messages, body: &QString);
        /// Sends a text (and optional staged MMS attachment) to a number, starting a conversation.
        #[qinvokable]
        #[cxx_name = "sendTo"]
        fn send_to(self: &Messages, to: &QString, body: &QString);
        /// Reads the conversations (and the open one) again.
        #[qinvokable]
        fn refresh(self: &Messages);
        /// Puts text on this PC's clipboard (it isn't sent back to the phone).
        #[qinvokable]
        fn copy(self: &Messages, text: &QString);
        /// Filters the conversation list by app (`""` = All, `"sms"` = SMS, or package name).
        #[qinvokable]
        #[cxx_name = "filterByApp"]
        fn filter_by_app(self: &Messages, app: &QString);
        /// Marks a phone's conversations unread (a JSON array of IDs) until opened, and on the
        /// phone when it offers it (`unreadSyncs`). Only while that phone is shown.
        #[qinvokable]
        #[cxx_name = "markThreadsUnread"]
        fn mark_threads_unread(self: &Messages, device: &QString, ids: &QString);
        /// Marks all conversations on `device` matching `app_filter` read (#986).
        #[qinvokable]
        #[cxx_name = "markAllRead"]
        fn mark_all_read(self: &Messages, device: &QString, app_filter: &QString);
        /// Marks a phone's conversations read (a JSON array of IDs) as `markAllRead` does: here,
        /// and on the phone for the texts it calls unread when read state is synced. Only while
        /// that phone is shown.
        #[qinvokable]
        #[cxx_name = "markThreadsRead"]
        fn mark_threads_read(self: &Messages, device: &QString, ids: &QString);
        /// Archives a phone's conversations (a JSON array of IDs) on this PC; the phone keeps
        /// them as they are. Only while that phone is shown.
        #[qinvokable]
        #[cxx_name = "archiveThreads"]
        fn archive_threads(self: &Messages, device: &QString, ids: &QString);
        /// Unarchives a phone's conversations (a JSON array of IDs) on this PC.
        #[qinvokable]
        #[cxx_name = "unarchiveThreads"]
        fn unarchive_threads(self: &Messages, device: &QString, ids: &QString);
        /// Deletes a phone's conversations (a JSON array of IDs) from this PC; the phone keeps
        /// its own unless `onPhone` (the user chose it, and the phone offers it:
        /// `phoneCanDelete`). Only while that phone is shown.
        #[qinvokable]
        #[cxx_name = "deleteThreads"]
        fn delete_threads(self: &Messages, device: &QString, ids: &QString, on_phone: bool);
        /// Deletes messages (a JSON array of IDs) of a phone's conversation from this PC, while
        /// it's the one open, and from the phone when `onPhone` (the user chose it, and the
        /// phone offers it).
        #[qinvokable]
        #[cxx_name = "deleteMessages"]
        fn delete_messages(
            self: &Messages,
            device: &QString,
            thread: &QString,
            ids: &QString,
            on_phone: bool,
        );
        /// Marks messages (a JSON array of IDs) of a phone's open conversation unread, on the
        /// phone when it offers it (`unreadSyncs`), and leaves the conversation, while it's
        /// still the one open.
        #[qinvokable]
        #[cxx_name = "markMessagesUnread"]
        fn mark_messages_unread(self: &Messages, device: &QString, thread: &QString, ids: &QString);
        /// Puts a picture of the conversation (its file URL) on the clipboard.
        #[qinvokable]
        #[cxx_name = "copyImage"]
        fn copy_image(self: &Messages, url: &QString);
        /// Saves a picture of the conversation (its file URL) to a file chosen in the Save dialog.
        #[qinvokable]
        #[cxx_name = "saveImage"]
        fn save_image(self: &Messages, url: &QString, to: &QString);
        /// A file URL for the Save dialog to start from, for that picture.
        #[qinvokable]
        #[cxx_name = "imageSaveSuggestion"]
        fn image_save_suggestion(self: &Messages, url: &QString) -> QString;
        /// Opens the system share sheet for a picture of the conversation (Windows and macOS).
        #[qinvokable]
        #[cxx_name = "shareImage"]
        fn share_image(self: &Messages, url: &QString);
        /// Stages an image file (from drag-and-drop or file picker) as an MMS attachment.
        #[qinvokable]
        #[cxx_name = "attachFile"]
        fn attach_file(self: &Messages, path_or_url: &QString) -> bool;
        /// Stages an image from the PC clipboard (`Ctrl+V`) as an MMS attachment.
        #[qinvokable]
        #[cxx_name = "pasteClipboardImage"]
        fn paste_clipboard_image(self: &Messages) -> bool;
        /// Clears any staged MMS image attachment.
        #[qinvokable]
        #[cxx_name = "clearAttachment"]
        fn clear_attachment(self: &Messages);
        /// Keeps what was typed for `key` (`"<device>|<conversation>"`) while
        /// the app runs; empty text drops it.
        #[qinvokable]
        #[cxx_name = "saveDraft"]
        fn save_draft(self: &Messages, key: &QString, text: &QString);
        /// What was kept for `key`, or "".
        #[qinvokable]
        fn draft(self: &Messages, key: &QString) -> QString;
        /// `composeBody`, handed over once: it's "" after.
        #[qinvokable]
        #[cxx_name = "takeComposeBody"]
        fn take_compose_body(self: &Messages) -> QString;
        /// Texts in the open conversation go out on `sim` (an id from `sims`).
        #[qinvokable]
        #[cxx_name = "chooseSim"]
        fn choose_sim(self: &Messages, sim: &QString);
    }
}

#[derive(Default)]
pub struct MessagesRust {
    device: QString,
    status: QString,
    thread: QString,
    more: bool,
    loading_older: bool,
    sending: bool,
    compose_to: QString,
    compose_name: QString,
    compose_body: QString,
    app_filter: QString,
    phone_can_delete: bool,
    unread_syncs: bool,
    archived_threads: QString,
    available_apps: QString,
    has_chat_threads: bool,
    current_is_chat: bool,
    current_app_name: QString,
    current_can_reply: bool,
    current_is_group: bool,
    has_attachment: bool,
    attachment_preview: QString,
    attachment_name: QString,
    attachment_size: QString,
    attachment_error: QString,
    sims: QString,
    sim: QString,
    focus_message: QString,
    can_group: bool,
    /// What was last shown, to skip refreshes that change nothing.
    last: Option<messages::View>,
}

impl cxx_qt::Initialize for qobject::Messages {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().set_status(QString::from("idle"));
        self.as_mut().set_available_apps(QString::from("[]"));
        self.as_mut().set_sims(QString::from("[]"));
        self.as_mut().set_archived_threads(QString::from("[]"));
        super::subscribe(self.qt_thread(), Changes::MESSAGES, Self::update_view);
        self.update_view();
    }
}

/// The IDs of a JSON array of strings the page sends.
fn ids_of(json: &QString) -> Vec<String> {
    serde_json::from_str(&String::from(json)).unwrap_or_default()
}

impl qobject::Messages {
    fn update_view(mut self: Pin<&mut Self>) {
        let view = messages::view();
        if self.rust().last.as_ref() == Some(&view) {
            return;
        }
        let last = self.rust().last.clone();
        // Compared as typed rows / values: printing both lists to compare them cost more than the update.
        let differs =
            |f: fn(&messages::View) -> &serde_json::Value| last.as_ref().is_none_or(|l| f(l) != f(&view));
        self.as_mut().set_device(QString::from(&view.device.map(|d| d.to_string()).unwrap_or_default()));
        self.as_mut().set_status(QString::from(view.status.as_str()));
        if last.as_ref().is_none_or(|l| l.threads != view.threads) {
            super::message_threads::apply_now(view.threads.clone());
        }
        // The messages before the conversation they belong to: the page resets its list
        // when the conversation changes, and must find the new conversation's messages.
        if last.as_ref().is_none_or(|l| l.messages != view.messages) {
            super::message_items::apply_now(view.messages.clone());
        }
        self.as_mut().set_thread(QString::from(view.thread.as_deref().unwrap_or_default()));
        self.as_mut().set_more(view.more);
        self.as_mut().set_loading_older(view.loading_older);
        self.as_mut().set_sending(view.sending);
        self.as_mut().set_compose_to(QString::from(view.compose_to.as_deref().unwrap_or_default()));
        self.as_mut().set_compose_name(QString::from(view.compose_name.as_deref().unwrap_or_default()));
        self.as_mut().set_compose_body(QString::from(&view.compose_body));
        self.as_mut().set_app_filter(QString::from(&view.app_filter));
        self.as_mut().set_phone_can_delete(view.phone_can_delete);
        self.as_mut().set_unread_syncs(view.unread_syncs);
        if last.as_ref().is_none_or(|l| l.archived_threads != view.archived_threads) {
            let json = serde_json::Value::Array(
                view.archived_threads.iter().map(messages::ThreadRow::to_json).collect(),
            );
            self.as_mut().set_archived_threads(QString::from(&json.to_string()));
        }
        if differs(|v| &v.available_apps) {
            self.as_mut().set_available_apps(QString::from(&view.available_apps.to_string()));
        }
        self.as_mut().set_has_chat_threads(view.has_chat_threads);
        self.as_mut().set_current_is_chat(view.current_is_chat);
        self.as_mut().set_current_app_name(QString::from(&view.current_app_name));
        self.as_mut().set_current_can_reply(view.current_can_reply);
        self.as_mut().set_current_is_group(view.current_is_group);
        self.as_mut().set_has_attachment(view.has_attachment);
        self.as_mut().set_attachment_preview(QString::from(&view.attachment_preview));
        self.as_mut().set_attachment_name(QString::from(&view.attachment_name));
        self.as_mut().set_attachment_size(QString::from(&view.attachment_size));
        self.as_mut().set_attachment_error(QString::from(&view.attachment_error));
        if differs(|v| &v.sims) {
            self.as_mut().set_sims(QString::from(&view.sims.to_string()));
        }
        self.as_mut().set_sim(QString::from(&view.sim));
        self.as_mut().set_focus_message(QString::from(&view.focus_message));
        self.as_mut().set_can_group(view.can_group);
        self.as_mut().rust_mut().last = Some(view);
    }

    pub fn choose_sim(&self, sim: &QString) {
        messages::choose_sim(String::from(sim));
    }

    pub fn open(&self, device: &QString) {
        if let Some(device) = super::parse_device(device) {
            messages::open_device(device);
        }
    }

    pub fn open_thread(&self, thread: &QString) {
        messages::open_thread(String::from(thread));
    }

    pub fn set_on_screen(&self, on: bool) {
        messages::set_on_screen(on);
    }

    pub fn start_chat(&self, device: &QString, number: &QString, name: &QString) {
        if let Some(device) = super::parse_device(device) {
            messages::start_chat(device, String::from(number), String::from(name));
        }
    }

    pub fn close_thread(&self) {
        messages::close_thread();
    }

    pub fn load_older(&self) {
        messages::load_older();
    }

    pub fn send(&self, body: &QString) {
        messages::send(String::from(body));
    }

    pub fn refresh(&self) {
        messages::reload();
    }

    pub fn save_draft(&self, key: &QString, text: &QString) {
        messages::save_draft(String::from(key), String::from(text));
    }

    pub fn draft(&self, key: &QString) -> QString {
        QString::from(&messages::draft(&String::from(key)))
    }

    pub fn take_compose_body(&self) -> QString {
        QString::from(&messages::take_compose_body())
    }

    pub fn copy(&self, text: &QString) {
        match crate::platform::clipboard::write(&String::from(text)) {
            Ok(()) => crate::bridge::app::show_message(tr!("App", "Copied to clipboard.")),
            Err(reason) => {
                tracing::warn!(reason, "can't copy");
                crate::bridge::app::show_message(tr!("App", "Could not copy to the clipboard."));
            }
        }
    }

    pub fn send_to(&self, to: &QString, body: &QString) {
        let (to, body) = (String::from(to), String::from(body));
        let to: Vec<String> =
            to.split([',', ';']).map(str::trim).filter(|t| !t.is_empty()).map(Into::into).collect();
        if !to.is_empty() {
            messages::send_to(to, body);
        }
    }

    pub fn filter_by_app(&self, app: &QString) {
        messages::set_app_filter(String::from(app));
    }

    pub fn mark_threads_unread(&self, device: &QString, ids: &QString) {
        if let Some(device) = super::parse_device(device) {
            messages::mark_threads_unread(device, ids_of(ids));
        }
    }

    pub fn mark_all_read(&self, device: &QString, app_filter: &QString) {
        if let Some(device) = super::parse_device(device) {
            messages::mark_all_read(device, &String::from(app_filter));
        }
    }

    pub fn mark_threads_read(&self, device: &QString, ids: &QString) {
        if let Some(device) = super::parse_device(device) {
            messages::mark_threads_read(device, ids_of(ids));
        }
    }

    pub fn archive_threads(&self, device: &QString, ids: &QString) {
        if let Some(device) = super::parse_device(device) {
            messages::archive_threads(device, ids_of(ids));
        }
    }

    pub fn unarchive_threads(&self, device: &QString, ids: &QString) {
        if let Some(device) = super::parse_device(device) {
            messages::unarchive_threads(device, ids_of(ids));
        }
    }

    pub fn delete_threads(&self, device: &QString, ids: &QString, on_phone: bool) {
        if let Some(device) = super::parse_device(device) {
            messages::delete_threads(device, ids_of(ids), on_phone);
        }
    }

    pub fn delete_messages(&self, device: &QString, thread: &QString, ids: &QString, on_phone: bool) {
        if let Some(device) = super::parse_device(device) {
            messages::delete_messages(device, String::from(thread), ids_of(ids), on_phone);
        }
    }

    pub fn mark_messages_unread(&self, device: &QString, thread: &QString, ids: &QString) {
        if let Some(device) = super::parse_device(device) {
            messages::mark_messages_unread(device, String::from(thread), ids_of(ids));
        }
    }

    pub fn copy_image(&self, url: &QString) {
        match messages::copy_picture(&String::from(url)) {
            Ok(()) => crate::bridge::app::show_message(tr!("App", "Copied to clipboard.")),
            Err(reason) => {
                tracing::warn!(reason, "can't copy a picture");
                crate::bridge::app::show_message(tr!("App", "Could not copy to the clipboard."));
            }
        }
    }

    pub fn save_image(&self, url: &QString, to: &QString) {
        match messages::save_picture(&String::from(url), &String::from(to)) {
            Ok(()) => crate::bridge::app::show_message(tr!("Messages", "Picture saved.")),
            Err(reason) => {
                tracing::warn!(reason, "can't save a picture");
                crate::bridge::app::show_message(tr!("Messages", "The picture couldn't be saved."));
            }
        }
    }

    pub fn image_save_suggestion(&self, url: &QString) -> QString {
        QString::from(&messages::picture_save_suggestion(&String::from(url)))
    }

    pub fn share_image(&self, url: &QString) {
        if let Err(reason) = messages::share_picture(&String::from(url)) {
            tracing::warn!(reason, "can't open the share sheet");
            crate::bridge::app::show_message(tr!("Messages", "The share sheet couldn't be opened."));
        }
    }

    pub fn attach_file(&self, path_or_url: &QString) -> bool {
        messages::attach_file(String::from(path_or_url))
    }

    pub fn paste_clipboard_image(&self) -> bool {
        messages::paste_clipboard_image()
    }

    pub fn clear_attachment(&self) {
        messages::clear_attachment();
    }
}

#[cfg(test)]
mod tests {
    use crate::bridge::pins::{bridge_members, owned, sorted, sources};

    // W2-BRIDGE-PIN: `threads` and `messages` left `Messages` for the
    // `MessageThreads` and `MessageItems` list models; every other property
    // QML reads stays intact.
    #[test]
    fn messages_keeps_every_property_qml_reads() {
        let members = bridge_members(&sources(&["src/bridge/messages.rs"]));
        assert_eq!(
            sorted(members.properties),
            sorted(owned(&[
                "device: QString",
                "status: QString",
                "thread: QString",
                "more: bool",
                "loadingOlder: bool",
                "sending: bool",
                "composeTo: QString",
                "composeName: QString",
                "composeBody: QString",
                "appFilter: QString",
                "phoneCanDelete: bool",
                "unreadSyncs: bool",
                "archivedThreads: QString",
                "availableApps: QString",
                "hasChatThreads: bool",
                "currentIsChat: bool",
                "currentAppName: QString",
                "currentCanReply: bool",
                "currentIsGroup: bool",
                "hasAttachment: bool",
                "attachmentPreview: QString",
                "attachmentName: QString",
                "attachmentSize: QString",
                "attachmentError: QString",
                "sims: QString",
                "sim: QString",
                "focusMessage: QString",
                "canGroup: bool",
            ]))
        );
    }
}
