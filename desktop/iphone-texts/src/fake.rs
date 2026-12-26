// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! A pretend iPhone that gives its texts and phone book like a real one is
//! said to: answers in pieces, beginnings instead of whole texts, and no old
//! ones unless told.

use std::{
    io::{self, Read, Write},
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::Duration,
};

use crate::{
    Door, Reach, ReachError, Stream,
    map::{MAP_TARGET, MNS_TARGET},
    message,
    obex::{
        BAD_REQUEST, CONTINUE, Header, NOT_FOUND, NOT_IMPLEMENTED, SUCCESS, find_param, headers, param,
        read_packet, write_packet,
    },
    pbap::PBAP_TARGET,
};

pub const ADDRESS: &str = "A4:83:E7:12:34:56";

/// One end of a link in memory.
pub struct Pipe {
    to: Sender<Vec<u8>>,
    from: Receiver<Vec<u8>>,
    left: Vec<u8>,
    /// How long a read waits.
    wait: Duration,
}

impl std::fmt::Debug for Pipe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pipe").field("left", &self.left.len()).finish_non_exhaustive()
    }
}

/// Two ends that hear each other.
pub fn pipe(wait: Duration) -> (Pipe, Pipe) {
    let ((a, from_a), (b, from_b)) = (channel(), channel());
    (
        Pipe { to: a, from: from_b, left: Vec::new(), wait },
        Pipe { to: b, from: from_a, left: Vec::new(), wait },
    )
}

impl Read for Pipe {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.left.is_empty() {
            self.left = match self.from.recv_timeout(self.wait) {
                Ok(bytes) => bytes,
                Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            };
        }
        let count = self.left.len().min(out.len());
        out[..count].copy_from_slice(&self.left[..count]);
        self.left.drain(..count);
        Ok(count)
    }
}

impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.to.send(bytes.to_vec()).map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct FakeText {
    pub handle: String,
    pub who: (String, String),
    pub body: String,
    pub date: String,
    pub outgoing: bool,
    pub read: bool,
}

/// How this iPhone is.
#[derive(Debug, Clone)]
pub struct How {
    pub in_reach: bool,
    /// Its user turned the switches on in Settings › Bluetooth.
    pub gives_texts: bool,
    pub gives_book: bool,
    /// It takes "read" and does it.
    pub marks_read: bool,
    pub shows_sent: bool,
    /// False: it's connected and says nothing any more.
    pub answers: bool,
    /// It leaves after the first piece of a longer answer.
    pub cuts_lists: bool,
    /// How long the PC waits for an answer.
    pub patience: Duration,
    /// The largest packet it takes and sends.
    pub packet: u16,
    /// How many characters of a text its list has.
    pub beginning: usize,
}

impl Default for How {
    fn default() -> How {
        How {
            in_reach: true,
            gives_texts: true,
            gives_book: true,
            marks_read: true,
            shows_sent: true,
            answers: true,
            cuts_lists: false,
            patience: Duration::from_secs(2),
            packet: 1000,
            beginning: 40,
        }
    }
}

#[derive(Default)]
struct Inside {
    how: How,
    texts: Vec<FakeText>,
    /// vCards, as they are.
    contacts: Vec<String>,
    calls: Vec<String>,
    /// Links that were opened, and whether one asked for news.
    opened: Vec<Door>,
    news: bool,
    next: u64,
    /// The links that are open: cut when it leaves.
    turn: u64,
}

#[derive(Clone, Default)]
pub struct Iphone(Arc<Mutex<Inside>>);

impl std::fmt::Debug for Iphone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Iphone")
    }
}

impl Iphone {
    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn how(&self, change: impl FnOnce(&mut How)) {
        let mut inside = self.inside();
        let was = inside.how.in_reach;
        change(&mut inside.how);
        if was && !inside.how.in_reach {
            inside.turn += 1;
        }
    }

    /// A text comes in; its handle.
    pub fn gets(&self, name: &str, number: &str, body: &str, date: &str) -> String {
        let mut inside = self.inside();
        inside.next += 1;
        let handle = format!("{:016X}", inside.next);
        inside.texts.push(FakeText {
            handle: handle.clone(),
            who: (name.into(), number.into()),
            body: body.into(),
            date: date.into(),
            outgoing: false,
            read: false,
        });
        handle
    }

    pub fn texts(&self) -> Vec<FakeText> {
        self.inside().texts.clone()
    }

    pub fn wants_news(&self) -> bool {
        self.inside().news
    }

    pub fn opened(&self) -> Vec<Door> {
        self.inside().opened.clone()
    }

    pub fn knows(&self, name: &str, numbers: &[(&str, &str)]) {
        let numbers: String =
            numbers.iter().map(|(kind, n)| format!("TEL;TYPE={kind};TYPE=VOICE:{n}\r\n")).collect();
        self.inside().contacts.push(format!(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{name}\r\nN:{name};;;;\r\n{numbers}END:VCARD\r\n"
        ));
    }

    /// `kind` as the iPhone writes it: `RECEIVED`, `DIALED` or `MISSED`.
    pub fn called(&self, kind: &str, name: &str, number: &str, at: &str) {
        self.inside().calls.insert(
            0,
            format!(
                "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{name}\r\nN:{name};;;;\r\nTEL:{number}\r\n\
                 X-IRMC-CALL-DATETIME;TYPE={kind}:{at}\r\nEND:VCARD\r\n"
            ),
        );
    }

    /// This iPhone as the Bluetooth of a PC that is paired with it.
    pub fn reach(&self) -> Box<dyn Reach> {
        Box::new(FakeReach(self.clone()))
    }

    /// Connects to the PC's own service and says that a text came.
    pub fn brings_news(&self) -> Pipe {
        let (mine, theirs) = pipe(Duration::from_secs(5));
        std::thread::spawn(move || {
            let report = b"<MAP-event-report version = \"1.0\">\r\n<event type = \"NewMessage\" \
                           handle = \"0000000000000001\" folder = \"telecom/msg/inbox\" \
                           msg_type = \"SMS_GSM\" />\r\n</MAP-event-report>";
            let mut client = crate::obex::Client::connect(Box::new(mine), &MNS_TARGET).ok()?;
            client.put("x-bt/MAP-event-report", "", &[0x0F, 1, 0], report).ok()?;
            client.end();
            Some(())
        });
        theirs
    }

    fn listing(&self, folder: &str, count: usize) -> Vec<u8> {
        let inside = self.inside();
        let escape = |t: &str| {
            t.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;").replace('\n', "&#10;")
        };
        let mut texts: Vec<&FakeText> =
            inside.texts.iter().filter(|t| t.outgoing == (folder == "sent")).collect();
        texts.sort_by(|a, b| b.date.cmp(&a.date));
        let mut xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\" ?>\r\n\
                       <!DOCTYPE MAP-msg-listing SYSTEM \"MAP-msg-listing.dtd\">\r\n\
                       <MAP-msg-listing version = \"1.0\">\r\n"
            .to_owned();
        for t in texts.into_iter().take(count) {
            let subject: String = t.body.chars().take(inside.how.beginning).collect();
            let me = ("", "+15550100");
            let who = (t.who.0.as_str(), t.who.1.as_str());
            let (from, to) = if t.outgoing { (me, who) } else { (who, me) };
            xml.push_str(&format!(
                "<msg handle = \"{}\" subject = \"{}\" datetime = \"{}\" sender_name = \"{}\" \
                 sender_addressing = \"{}\" recipient_name = \"{}\" recipient_addressing = \"{}\" \
                 type = \"SMS_GSM\" size = \"{}\" text = \"yes\" read = \"{}\" sent = \"{}\" />\r\n",
                t.handle,
                escape(&subject),
                t.date,
                escape(from.0),
                escape(from.1),
                escape(to.0),
                escape(to.1),
                t.body.len(),
                if t.read { "yes" } else { "no" },
                if t.outgoing { "yes" } else { "no" },
            ));
        }
        xml.push_str("</MAP-msg-listing>\r\n");
        xml.into_bytes()
    }

    fn message(&self, handle: &str) -> Option<Vec<u8>> {
        let inside = self.inside();
        let t = inside.texts.iter().find(|t| t.handle == handle)?;
        let card = |(name, number): &(String, String)| {
            format!("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:{name}\r\nN:{name}\r\nTEL:{number}\r\nEND:VCARD\r\n")
        };
        let me = (String::new(), "+15550100".to_owned());
        let (from, to) = if t.outgoing { (&me, &t.who) } else { (&t.who, &me) };
        let body = t.body.replace('\n', "\r\n").replace("\r\nEND:MSG", "\r\n/END:MSG");
        Some(
            format!(
                "BEGIN:BMSG\r\nVERSION:1.0\r\nSTATUS:{}\r\nTYPE:SMS_GSM\r\nFOLDER:telecom/msg/{}\r\n{}\
                 BEGIN:BENV\r\n{}BEGIN:BBODY\r\nCHARSET:UTF-8\r\nLENGTH:{}\r\nBEGIN:MSG\r\n{}\r\nEND:MSG\r\n\
                 END:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n",
                if t.read { "READ" } else { "UNREAD" },
                if t.outgoing { "sent" } else { "inbox" },
                card(from),
                card(to),
                body.len() + 22,
                body,
            )
            .into_bytes(),
        )
    }

    fn sends(&self, bytes: &[u8]) -> Option<String> {
        let new = message::read(bytes)?;
        let mut inside = self.inside();
        inside.next += 1;
        let handle = format!("{:016X}", inside.next);
        inside.texts.push(FakeText {
            handle: handle.clone(),
            who: new.to.into_iter().next()?,
            body: new.text,
            date: "20261224T120000".into(),
            outgoing: true,
            read: true,
        });
        Some(handle)
    }
}

struct FakeReach(Iphone);

impl Reach for FakeReach {
    fn open(&mut self, address: &str, door: Door) -> Result<Box<dyn Stream>, ReachError> {
        let mut inside = self.0.inside();
        let gives = if door == Door::Messages { inside.how.gives_texts } else { inside.how.gives_book };
        if address != ADDRESS {
            return Err(ReachError::NotPaired);
        }
        if !inside.how.in_reach {
            return Err(ReachError::Away);
        }
        if !gives {
            return Err(ReachError::NotAllowed);
        }
        inside.opened.push(door);
        let (ours, mut theirs) = pipe(inside.how.patience);
        // The iPhone itself waits for as long as the PC wants.
        theirs.wait = Duration::from_secs(3600);
        let (phone, turn) = (self.0.clone(), inside.turn);
        std::thread::spawn(move || Server { phone, turn, link: theirs, door, at: Vec::new() }.run());
        Ok(Box::new(ours))
    }
}

/// The iPhone's side of one link.
struct Server {
    phone: Iphone,
    turn: u64,
    link: Pipe,
    door: Door,
    at: Vec<String>,
}

impl Server {
    /// Until the PC leaves, or the iPhone does.
    fn run(mut self) {
        let mut coming: Vec<Header> = Vec::new();
        while let Ok(packet) = read_packet(&mut self.link) {
            while !self.phone.inside().how.answers {
                std::thread::sleep(Duration::from_millis(5));
            }
            if self.phone.inside().turn != self.turn {
                return;
            }
            let packet_size = usize::from(self.phone.inside().how.packet);
            assert!(packet.code == 0x80 || packet.rest.len() + 3 <= packet_size, "a packet too large");
            let went = match packet.code {
                0x80 => {
                    let target = if self.door == Door::Messages { MAP_TARGET } else { PBAP_TARGET };
                    let asked = Header::read_all(&packet.rest[4..]).unwrap();
                    assert_eq!(asked, [Header::Target(target.to_vec())]);
                    let mut rest = vec![0x10, 0];
                    rest.extend(u16::try_from(packet_size).unwrap().to_be_bytes());
                    rest.extend(headers(&[Header::Connection(7), Header::Who(target.to_vec())]));
                    write_packet(&mut self.link, SUCCESS, &rest)
                }
                0x85 => {
                    let code = self.go(&Header::read_all(&packet.rest[2..]).unwrap());
                    write_packet(&mut self.link, code, &[])
                }
                0x83 => {
                    let asked = Header::read_all(&packet.rest).unwrap();
                    match self.get(&asked) {
                        Ok((params, body)) => self.answer(&params, &body),
                        Err(code) => write_packet(&mut self.link, code, &[]),
                    }
                }
                0x02 => {
                    coming.extend(Header::read_all(&packet.rest).unwrap());
                    write_packet(&mut self.link, CONTINUE, &[])
                }
                0x82 => {
                    coming.extend(Header::read_all(&packet.rest).unwrap());
                    match self.put(&std::mem::take(&mut coming)) {
                        Ok(name) => {
                            let name: Vec<Header> = name.map(Header::Name).into_iter().collect();
                            write_packet(&mut self.link, SUCCESS, &headers(&name))
                        }
                        Err(code) => write_packet(&mut self.link, code, &[]),
                    }
                }
                0x81 => {
                    let _ = write_packet(&mut self.link, SUCCESS, &[]);
                    return;
                }
                _ => write_packet(&mut self.link, NOT_IMPLEMENTED, &[]),
            };
            if went.is_err() {
                return;
            }
        }
    }

    fn go(&mut self, asked: &[Header]) -> u8 {
        assert_eq!(asked[0], Header::Connection(7), "the connection's number comes first");
        let Some(Header::Name(name)) = asked.get(1) else { return BAD_REQUEST };
        if name.is_empty() {
            self.at.clear();
            return SUCCESS;
        }
        let next: Vec<&str> = self.at.iter().map(String::as_str).chain([name.as_str()]).collect();
        if !matches!(next.as_slice(), ["telecom"] | ["telecom", "msg"]) {
            return NOT_FOUND;
        }
        self.at.push(name.clone());
        SUCCESS
    }

    /// Hands over `body` in pieces, each asked for.
    fn answer(&mut self, params: &[u8], body: &[u8]) -> crate::obex::Result<()> {
        let room = usize::from(self.phone.inside().how.packet) - 40;
        let mut pieces = body.chunks(room).peekable();
        let mut first = true;
        loop {
            let piece = pieces.next().unwrap_or_default().to_vec();
            let last = pieces.peek().is_none();
            let mut list = Vec::new();
            if std::mem::take(&mut first) && !params.is_empty() {
                list.push(Header::Params(params.to_vec()));
            }
            list.push(if last { Header::EndOfBody(piece) } else { Header::Body(piece) });
            write_packet(&mut self.link, if last { SUCCESS } else { CONTINUE }, &headers(&list))?;
            if last {
                return Ok(());
            }
            assert_eq!(read_packet(&mut self.link)?.code, 0x83, "it asks for the next piece");
            if self.phone.inside().how.cuts_lists {
                return Err(crate::obex::Error::Gone(io::ErrorKind::ConnectionReset));
            }
        }
    }

    fn get(&self, asked: &[Header]) -> Result<(Vec<u8>, Vec<u8>), u8> {
        let (kind, name, params) = parts(asked);
        let count =
            |tag| find_param(&params, tag).map_or(1024, |v| usize::from(u16::from_be_bytes([v[0], v[1]])));
        match kind.as_str() {
            "x-bt/map-msg-listing" => {
                if name == "sent" && !self.phone.inside().how.shows_sent {
                    return Err(NOT_FOUND);
                }
                assert_eq!(self.at, ["telecom", "msg"]);
                Ok((Vec::new(), self.phone.listing(&name, count(0x01))))
            }
            "x-bt/message" => self.phone.message(&name).map(|m| (Vec::new(), m)).ok_or(NOT_FOUND),
            "x-bt/phonebook" => {
                let inside = self.phone.inside();
                let book = if name == "telecom/pb.vcf" { &inside.contacts } else { &inside.calls };
                if count(0x04) == 0 {
                    let mut size = Vec::new();
                    param(&mut size, 0x08, &u16::try_from(book.len()).unwrap().to_be_bytes());
                    return Ok((size, Vec::new()));
                }
                let offset = find_param(&params, 0x05).map_or(0, |v| u16::from_be_bytes([v[0], v[1]]));
                let page: String = book.iter().skip(offset.into()).take(count(0x04)).cloned().collect();
                Ok((Vec::new(), page.into_bytes()))
            }
            _ => Err(NOT_IMPLEMENTED),
        }
    }

    fn put(&self, asked: &[Header]) -> Result<Option<String>, u8> {
        let (kind, name, params) = parts(asked);
        let body: Vec<u8> = asked
            .iter()
            .flat_map(|h| match h {
                Header::Body(b) | Header::EndOfBody(b) => b.clone(),
                _ => Vec::new(),
            })
            .collect();
        match kind.as_str() {
            "x-bt/message" if name == "outbox" => self.phone.sends(&body).map(Some).ok_or(BAD_REQUEST),
            "x-bt/messagestatus" => {
                let mut inside = self.phone.inside();
                let does = inside.how.marks_read;
                let text = inside.texts.iter_mut().find(|t| t.handle == name).ok_or(NOT_FOUND)?;
                assert_eq!(find_param(&params, 0x17), Some(&[0][..]));
                text.read |= does;
                Ok(None)
            }
            "x-bt/map-notificationregistration" => {
                self.phone.inside().news = find_param(&params, 0x0E) == Some(&[1]);
                Ok(None)
            }
            _ => Err(NOT_IMPLEMENTED),
        }
    }
}

fn parts(asked: &[Header]) -> (String, String, Vec<u8>) {
    let (mut kind, mut name, mut params) = Default::default();
    for header in asked {
        match header {
            Header::Type(k) => kind = k.clone(),
            Header::Name(n) => name = n.clone(),
            Header::Params(p) => params = p.clone(),
            _ => {}
        }
    }
    (kind, name, params)
}
