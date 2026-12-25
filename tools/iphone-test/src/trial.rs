// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! "Test texts": tries once everything an iPhone may give a PC of its texts,
//! contacts and calls, and says for each whether it did. Numbers and yes or
//! no only: whom and what never leaves here.

use std::time::Instant;

use nectarlink_iphone_texts::{
    Door, Reach, ReachError,
    map::{Entry, Folder, Mailbox},
    obex,
    pbap::PhoneBook,
};

/// One thing tried: what, and how it went.
pub type Tried = (&'static str, Vec<(&'static str, String)>);

/// Texts asked for.
const TEXTS: u16 = 50;
/// What the answer to the newest text says.
const ANSWER: &str = "This is a test from my PC. No need to answer.";

/// What's left open after a trial.
#[derive(Default)]
pub struct Left {
    /// While it's open the iPhone says when a text comes, if it does at all.
    pub mailbox: Option<Mailbox>,
    /// Who sent the newest text: the name, or else the number, and the number.
    pub newest: Option<(String, String)>,
}

fn yes_no(yes: bool) -> String {
    if yes { "yes" } else { "no" }.to_owned()
}

fn reached(e: &ReachError) -> String {
    match e {
        ReachError::NotPaired => "not-paired".into(),
        ReachError::Away => "away".into(),
        ReachError::NotAllowed => "not-allowed".into(),
        ReachError::Failed(_) => "failed".into(),
    }
}

/// Without words of the system's, which can have an address in them.
fn went<T>(result: &obex::Result<T>) -> String {
    match result {
        Ok(_) => "yes".into(),
        Err(obex::Error::Refused(code)) => format!("refused-0x{code:02x}"),
        Err(obex::Error::Gone(kind)) => format!("gone-{kind:?}"),
        Err(obex::Error::Strange(_)) => "strange".into(),
    }
}

/// Tries everything; `say` hears of each as it's done.
pub fn run(reach: &mut dyn Reach, address: &str, say: &mut dyn FnMut(Tried)) -> Left {
    let left = texts(reach, address, say);
    book(reach, address, say);
    left
}

fn texts(reach: &mut dyn Reach, address: &str, say: &mut dyn FnMut(Tried)) -> Left {
    let started = Instant::now();
    let seconds = |since: Instant| since.elapsed().as_secs().to_string();
    let stream = match reach.open(address, Door::Messages) {
        Ok(stream) => stream,
        Err(e) => {
            say(("texts-link", vec![("done", reached(&e)), ("seconds", seconds(started))]));
            return Left::default();
        }
    };
    say(("texts-link", vec![("done", "yes".into()), ("seconds", seconds(started))]));
    let opened = Mailbox::open(stream);
    say(("texts-open", vec![("done", went(&opened))]));
    let Ok(mut mailbox) = opened else { return Left::default() };

    let inbox = mailbox.list(Folder::Inbox, TEXTS);
    say(("texts-inbox", listed(&inbox)));
    let sent = mailbox.list(Folder::Sent, TEXTS);
    say(("texts-sent", listed(&sent)));
    let inbox = inbox.unwrap_or_default();
    if let Some(first) = inbox.first() {
        let whole = mailbox.read(&first.handle);
        let text = whole.as_ref().map(|m| m.text.len()).unwrap_or(0);
        let starts = whole.as_ref().is_ok_and(|m| m.text.starts_with(first.subject.trim_end()));
        say((
            "texts-read",
            vec![
                ("done", went(&whole)),
                ("bytes", text.to_string()),
                ("listed-bytes", first.subject.len().to_string()),
                ("same-start", yes_no(starts)),
                ("sender", yes_no(whole.is_ok_and(|m| m.from.is_some_and(|f| !f.1.is_empty())))),
            ],
        ));
    }
    let unread = inbox.iter().find(|e| !e.read);
    if let Some(unread) = unread {
        let marked = mailbox.mark_read(&unread.handle);
        let after = mailbox.list(Folder::Inbox, TEXTS).unwrap_or_default();
        let is_read = after.iter().any(|e| e.handle == unread.handle && e.read);
        say(("texts-mark-read", vec![("done", went(&marked)), ("is-read-then", yes_no(is_read))]));
    }
    let news = mailbox.ask_for_news();
    say(("texts-ask-for-news", vec![("done", went(&news))]));
    let newest = inbox.into_iter().next().map(|e| {
        let (name, number) = e.sender;
        (if name.is_empty() { number.clone() } else { name }, number)
    });
    Left { mailbox: Some(mailbox), newest }
}

fn listed(list: &obex::Result<Vec<Entry>>) -> Vec<(&'static str, String)> {
    let entries = list.as_deref().unwrap_or_default();
    let count = |is: &dyn Fn(&Entry) -> bool| entries.iter().filter(|e| is(e)).count().to_string();
    vec![
        ("done", went(list)),
        ("count", entries.len().to_string()),
        ("with-number", count(&|e| !e.sender.1.is_empty())),
        ("with-name", count(&|e| !e.sender.0.is_empty())),
        ("with-text", count(&|e| !e.subject.is_empty())),
        ("cut", count(&|e| e.size > e.subject.len())),
        ("unread", count(&|e| !e.read)),
        ("date-length", entries.first().map_or(0, |e| e.date.len()).to_string()),
    ]
}

fn book(reach: &mut dyn Reach, address: &str, say: &mut dyn FnMut(Tried)) {
    let stream = match reach.open(address, Door::PhoneBook) {
        Ok(stream) => stream,
        Err(e) => return say(("book-link", vec![("done", reached(&e))])),
    };
    let opened = PhoneBook::open(stream);
    say(("book-open", vec![("done", went(&opened))]));
    let Ok(mut book) = opened else { return };
    let started = Instant::now();
    let contacts = book.contacts();
    let count = contacts.as_ref().map_or(0, Vec::len);
    say((
        "book-contacts",
        vec![
            ("done", went(&contacts)),
            ("count", count.to_string()),
            ("seconds", started.elapsed().as_secs().to_string()),
        ],
    ));
    let calls = book.calls(200);
    let all = calls.as_deref().unwrap_or_default();
    say((
        "book-calls",
        vec![
            ("done", went(&calls)),
            ("count", all.len().to_string()),
            ("with-name", all.iter().filter(|c| c.name.is_some()).count().to_string()),
            ("date-length", all.first().map_or(0, |c| c.at.len()).to_string()),
        ],
    ));
    book.close();
}

/// Answers the newest text, once the user said yes to whom it goes.
pub fn answer(mailbox: &mut Mailbox, number: &str) -> Tried {
    let Some(sent) = mailbox.send(number, ANSWER) else {
        return ("texts-answer", vec![("done", "not-a-number".into())]);
    };
    let handle = sent.as_ref().ok().and_then(Clone::clone);
    let listed = mailbox.list(Folder::Sent, TEXTS).unwrap_or_default();
    let shows = handle.as_ref().is_some_and(|h| listed.iter().any(|e| e.handle == *h));
    (
        "texts-answer",
        vec![
            ("done", went(&sent)),
            ("gave-a-handle", yes_no(handle.is_some())),
            ("is-in-sent", yes_no(shows)),
        ],
    )
}

/// The one line the window shows after a trial.
pub fn words(tried: &[Tried]) -> String {
    let done = |what: &str| {
        let found = tried.iter().find(|(w, _)| *w == what)?;
        found.1.iter().find(|(name, _)| *name == "done").map(|(_, value)| value == "yes")
    };
    let part = |name: &str, what: &str| match done(what) {
        Some(true) => format!("{name}: yes"),
        _ => format!("{name}: no"),
    };
    format!(
        "{}. {}. {}. If one says no: on the iPhone, Settings › Bluetooth, the ⓘ next to this PC, turn on \
         everything there, then test again.",
        part("Texts", "texts-inbox"),
        part("Contacts", "book-contacts"),
        part("Recent calls", "book-calls"),
    )
}

#[cfg(test)]
mod tests {
    use nectarlink_iphone_texts::fake::{ADDRESS, Iphone};

    use super::*;

    fn tried(phone: &Iphone) -> (Vec<Tried>, Left) {
        let mut all = Vec::new();
        let left = run(&mut *phone.reach(), ADDRESS, &mut |t| all.push(t));
        (all, left)
    }

    #[test]
    fn everything_is_tried_and_nothing_of_it_is_said() {
        let phone = Iphone::default();
        phone.gets(
            "Secret Anna",
            "+15550101",
            "My code is 482913 and this goes on for a while",
            "20261224T080000",
        );
        phone.knows("Secret Ben", &[("CELL", "+15550102")]);
        phone.called("MISSED", "Secret Ben", "+15550102", "20261224T080000");
        let (all, left) = tried(&phone);
        let said = format!("{all:?}");
        assert!(!said.contains("Secret") && !said.contains("482913") && !said.contains("5550"), "{said}");
        let names: Vec<&str> = all.iter().map(|(what, _)| *what).collect();
        assert_eq!(
            names,
            [
                "texts-link",
                "texts-open",
                "texts-inbox",
                "texts-sent",
                "texts-read",
                "texts-mark-read",
                "texts-ask-for-news",
                "book-open",
                "book-contacts",
                "book-calls"
            ]
        );
        assert!(all.iter().all(|(what, how)| how[0] == ("done", "yes".into()) || panic!("{what}: {how:?}")));
        assert!(all[4].1.contains(&("same-start", "yes".into())));
        assert!(all[5].1.contains(&("is-read-then", "yes".into())));
        assert!(words(&all).starts_with("Texts: yes. Contacts: yes. Recent calls: yes."));

        assert_eq!(left.newest, Some(("Secret Anna".into(), "+15550101".into())));
        let mut mailbox = left.mailbox.unwrap();
        let answered = answer(&mut mailbox, "+15550101");
        assert!(answered.1.contains(&("is-in-sent", "yes".into())), "{answered:?}");
        assert_eq!(phone.texts().last().unwrap().body, ANSWER);
        assert_eq!(answer(&mut mailbox, "Bank").1[0].1, "not-a-number");
    }

    #[test]
    fn a_no_is_said_for_each() {
        let phone = Iphone::default();
        phone.how(|h| h.gives_texts = false);
        let (all, left) = tried(&phone);
        assert_eq!(all[0], ("texts-link", vec![("done", "not-allowed".into()), ("seconds", "0".into())]));
        assert!(left.mailbox.is_none());
        assert!(words(&all).starts_with("Texts: no. Contacts: yes."));
        phone.how(|h| (h.gives_texts, h.gives_book, h.shows_sent) = (true, false, false));
        let (all, _) = tried(&phone);
        assert_eq!(all[3].1[0].1, "refused-0xc4");
        assert_eq!(all.last().unwrap().1[0].1, "not-allowed");
    }
}
