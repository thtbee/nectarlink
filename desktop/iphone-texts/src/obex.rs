// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! OBEX: one question, one answer, each in packets of at most what both sides
//! take. [`Client`] asks an iPhone; [`serve`] answers one that brings news.

use std::io::{self, Read, Write};

use crate::Stream;

/// The largest packet this side takes.
const OURS: u16 = 0xFFFF;
/// The smallest a device may take, by the specification.
const LEAST: usize = 255;
/// The most one answer may bring altogether. A phone book of ten thousand is a
/// few megabytes.
pub const MOST: usize = 24 * 1024 * 1024;

const CONNECT: u8 = 0x80;
const DISCONNECT: u8 = 0x81;
const PUT: u8 = 0x02;
const GET: u8 = 0x03;
const SET_PATH: u8 = 0x85;
const ABORT: u8 = 0xFF;
/// This packet is the question's last.
const FINAL: u8 = 0x80;

pub(crate) const CONTINUE: u8 = 0x90;
pub(crate) const SUCCESS: u8 = 0xA0;
pub(crate) const BAD_REQUEST: u8 = 0xC0;
pub(crate) const NOT_FOUND: u8 = 0xC4;
pub(crate) const NOT_IMPLEMENTED: u8 = 0xD1;

#[derive(Debug)]
pub enum Error {
    /// The link broke, or nothing came for too long.
    Gone(io::ErrorKind),
    /// The iPhone said no, with this answer.
    Refused(u8),
    /// What came isn't OBEX, or is too much.
    Strange(&'static str),
}

impl Error {
    /// Whether the link can't be used any more.
    pub fn ends_it(&self) -> bool {
        !matches!(self, Error::Refused(_))
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Gone(e.kind())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Gone(kind) => write!(f, "the link ended: {kind}"),
            Error::Refused(code) => write!(f, "the iPhone answered 0x{code:02x}"),
            Error::Strange(what) => write!(f, "{what}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

// ---- Headers ----

/// The headers used here. The two high bits of its number say how each is
/// written; one that isn't known is left out by that alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Header {
    Name(String),
    Type(String),
    Target(Vec<u8>),
    Who(Vec<u8>),
    Connection(u32),
    Params(Vec<u8>),
    Body(Vec<u8>),
    EndOfBody(Vec<u8>),
}

const NAME: u8 = 0x01;
const TYPE: u8 = 0x42;
const TARGET: u8 = 0x46;
const BODY: u8 = 0x48;
const END_OF_BODY: u8 = 0x49;
const WHO: u8 = 0x4A;
const PARAMS: u8 = 0x4C;
const CONNECTION: u8 = 0xCB;

fn put_bytes(out: &mut Vec<u8>, id: u8, bytes: &[u8]) {
    out.push(id);
    out.extend(u16::try_from(bytes.len() + 3).unwrap_or(u16::MAX).to_be_bytes());
    out.extend(bytes);
}

impl Header {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            // An empty name is written with no text at all, not even an end.
            Header::Name(name) if name.is_empty() => put_bytes(out, NAME, &[]),
            Header::Name(name) => {
                let text: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_be_bytes).collect();
                put_bytes(out, NAME, &text);
            }
            Header::Type(kind) => {
                let mut text = kind.clone().into_bytes();
                text.push(0);
                put_bytes(out, TYPE, &text);
            }
            Header::Target(uuid) => put_bytes(out, TARGET, uuid),
            Header::Who(uuid) => put_bytes(out, WHO, uuid),
            Header::Connection(id) => {
                out.push(CONNECTION);
                out.extend(id.to_be_bytes());
            }
            Header::Params(bytes) => put_bytes(out, PARAMS, bytes),
            Header::Body(bytes) => put_bytes(out, BODY, bytes),
            Header::EndOfBody(bytes) => put_bytes(out, END_OF_BODY, bytes),
        }
    }

    /// Everything in `bytes` that is known here.
    pub(crate) fn read_all(mut bytes: &[u8]) -> Result<Vec<Header>> {
        const CUT: Error = Error::Strange("a header is cut short");
        let mut headers = Vec::new();
        while let Some((&id, rest)) = bytes.split_first() {
            let (value, after) = match id >> 6 {
                2 => rest.split_at_checked(1).ok_or(CUT)?,
                3 => rest.split_at_checked(4).ok_or(CUT)?,
                _ => {
                    let (length, rest) = rest.split_at_checked(2).ok_or(CUT)?;
                    let length = usize::from(u16::from_be_bytes([length[0], length[1]]));
                    rest.split_at_checked(length.checked_sub(3).ok_or(CUT)?).ok_or(CUT)?
                }
            };
            bytes = after;
            headers.push(match id {
                NAME => {
                    let units: Vec<u16> =
                        value.as_chunks().0.iter().map(|two| u16::from_be_bytes(*two)).collect();
                    Header::Name(String::from_utf16_lossy(&units).trim_end_matches('\0').to_owned())
                }
                TYPE => {
                    Header::Type(String::from_utf8_lossy(value).trim_end_matches('\0').to_ascii_lowercase())
                }
                TARGET => Header::Target(value.to_vec()),
                WHO => Header::Who(value.to_vec()),
                CONNECTION => {
                    Header::Connection(u32::from_be_bytes([value[0], value[1], value[2], value[3]]))
                }
                PARAMS => Header::Params(value.to_vec()),
                BODY => Header::Body(value.to_vec()),
                END_OF_BODY => Header::EndOfBody(value.to_vec()),
                _ => continue,
            });
        }
        Ok(headers)
    }
}

/// One application parameter: a number, a length, and the value.
pub fn param(out: &mut Vec<u8>, tag: u8, value: &[u8]) {
    out.push(tag);
    out.push(u8::try_from(value.len()).unwrap_or(u8::MAX));
    out.extend(&value[..value.len().min(255)]);
}

/// The value of parameter `tag` in `params`.
pub fn find_param(mut params: &[u8], tag: u8) -> Option<&[u8]> {
    while let [id, length, rest @ ..] = params {
        let (value, after) = rest.split_at_checked(usize::from(*length))?;
        if *id == tag {
            return Some(value);
        }
        params = after;
    }
    None
}

// ---- Packets ----

/// A packet's first byte, and everything after its length.
pub(crate) struct Packet {
    pub code: u8,
    pub rest: Vec<u8>,
}

pub(crate) fn write_packet(to: &mut dyn Write, code: u8, rest: &[u8]) -> Result<()> {
    let length = u16::try_from(rest.len() + 3).map_err(|_| Error::Strange("too much for one packet"))?;
    let mut packet = Vec::with_capacity(rest.len() + 3);
    packet.push(code);
    packet.extend(length.to_be_bytes());
    packet.extend(rest);
    to.write_all(&packet)?;
    to.flush()?;
    Ok(())
}

pub(crate) fn read_packet(from: &mut dyn Read) -> Result<Packet> {
    let mut head = [0; 3];
    from.read_exact(&mut head)?;
    let length = usize::from(u16::from_be_bytes([head[1], head[2]]));
    let mut rest = vec![0; length.checked_sub(3).ok_or(Error::Strange("a packet without a length"))?];
    from.read_exact(&mut rest)?;
    Ok(Packet { code: head[0], rest })
}

pub(crate) fn headers(list: &[Header]) -> Vec<u8> {
    let mut out = Vec::new();
    list.iter().for_each(|h| h.write(&mut out));
    out
}

// ---- Asking ----

/// Where [`Client::go`] goes from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To<'a> {
    Top,
    Into(&'a str),
}

/// What came back.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// What a new object is called.
    pub name: Option<String>,
    pub params: Vec<u8>,
    pub body: Vec<u8>,
}

impl Answer {
    fn take(&mut self, headers: Vec<Header>) -> Result<()> {
        for header in headers {
            match header {
                Header::Name(name) => self.name = Some(name),
                Header::Params(params) => self.params = params,
                Header::Body(part) | Header::EndOfBody(part) => {
                    if self.body.len() + part.len() > MOST {
                        return Err(Error::Strange("far more than anyone has"));
                    }
                    self.body.extend(part);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// A connection to one of the iPhone's services.
pub struct Client {
    stream: Box<dyn Stream>,
    connection: Option<u32>,
    /// The largest packet it takes.
    theirs: usize,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("theirs", &self.theirs).finish_non_exhaustive()
    }
}

impl Client {
    /// Connects to the service `target` stands for.
    pub fn connect(mut stream: Box<dyn Stream>, target: &[u8; 16]) -> Result<Client> {
        // Version 1.0, no flags, what this side takes.
        let mut rest = vec![0x10, 0];
        rest.extend(OURS.to_be_bytes());
        rest.extend(headers(&[Header::Target(target.to_vec())]));
        write_packet(&mut stream, CONNECT, &rest)?;
        let answer = read_packet(&mut stream)?;
        if answer.code != SUCCESS {
            return Err(Error::Refused(answer.code));
        }
        let (start, more) = answer.rest.split_at_checked(4).ok_or(Error::Strange("a short welcome"))?;
        let theirs = usize::from(u16::from_be_bytes([start[2], start[3]])).max(LEAST);
        let connection = Header::read_all(more)?.into_iter().find_map(|h| match h {
            Header::Connection(id) => Some(id),
            _ => None,
        });
        Ok(Client { stream, connection, theirs })
    }

    fn start(&self) -> Vec<Header> {
        self.connection.map(Header::Connection).into_iter().collect()
    }

    /// Moves between folders, one step at a time.
    pub fn go(&mut self, to: To<'_>) -> Result<()> {
        let name = match to {
            To::Top => "",
            To::Into(name) => name,
        };
        // Bit 1: don't make the folder if it isn't there.
        let mut rest = vec![0x02, 0];
        rest.extend(headers(&[self.start(), vec![Header::Name(name.to_owned())]].concat()));
        write_packet(&mut self.stream, SET_PATH, &rest)?;
        match read_packet(&mut self.stream)?.code {
            SUCCESS => Ok(()),
            code => Err(Error::Refused(code)),
        }
    }

    /// Fetches the object `name` of `kind`.
    pub fn get(&mut self, kind: &str, name: &str, params: &[u8]) -> Result<Answer> {
        let mut ask = self.start();
        ask.push(Header::Type(kind.to_owned()));
        ask.push(Header::Name(name.to_owned()));
        if !params.is_empty() {
            ask.push(Header::Params(params.to_vec()));
        }
        write_packet(&mut self.stream, GET | FINAL, &headers(&ask))?;
        let mut answer = Answer::default();
        loop {
            let packet = read_packet(&mut self.stream)?;
            if packet.code != CONTINUE && packet.code != SUCCESS {
                return Err(Error::Refused(packet.code));
            }
            answer.take(Header::read_all(&packet.rest)?)?;
            if packet.code == SUCCESS {
                return Ok(answer);
            }
            write_packet(&mut self.stream, GET | FINAL, &[])?;
        }
    }

    /// Hands over `body` as the object `name` of `kind`.
    pub fn put(&mut self, kind: &str, name: &str, params: &[u8], body: &[u8]) -> Result<Answer> {
        let mut ask = self.start();
        ask.push(Header::Type(kind.to_owned()));
        ask.push(Header::Name(name.to_owned()));
        if !params.is_empty() {
            ask.push(Header::Params(params.to_vec()));
        }
        let mut rest = headers(&ask);
        let mut left = body;
        let mut answer = Answer::default();
        loop {
            // The packet's head and the body's own three bytes.
            let room = self.theirs.saturating_sub(rest.len() + 6);
            let (part, after) = left.split_at(left.len().min(room));
            let last = after.is_empty();
            let part = part.to_vec();
            rest.extend(headers(&[if last { Header::EndOfBody(part) } else { Header::Body(part) }]));
            write_packet(&mut self.stream, if last { PUT | FINAL } else { PUT }, &rest)?;
            let packet = read_packet(&mut self.stream)?;
            match packet.code {
                CONTINUE if !last => {}
                SUCCESS => {
                    answer.take(Header::read_all(&packet.rest)?)?;
                    return Ok(answer);
                }
                CONTINUE => return Err(Error::Strange("it wants more than there is")),
                code => return Err(Error::Refused(code)),
            }
            rest.clear();
            left = after;
        }
    }

    /// Says goodbye. What the iPhone answers doesn't matter.
    pub fn end(mut self) {
        let goodbye = headers(&self.start());
        let _ = write_packet(&mut self.stream, DISCONNECT, &goodbye);
        let _ = read_packet(&mut self.stream);
    }
}

// ---- Answering ----

/// Answers one device on `stream` until it leaves: it connects to `target`
/// and puts objects, each handed to `news`. Everything else is refused.
pub fn serve(stream: &mut dyn Stream, target: &[u8; 16], mut news: impl FnMut(Answer)) -> Result<()> {
    let mut connected = false;
    let mut coming = Answer::default();
    loop {
        let packet = read_packet(stream)?;
        match packet.code {
            CONNECT => {
                let asked = packet.rest.get(4..).ok_or(Error::Strange("a short greeting"))?;
                let known = Header::read_all(asked)?.contains(&Header::Target(target.to_vec()));
                let mut rest = vec![0x10, 0];
                rest.extend(OURS.to_be_bytes());
                if known {
                    rest.extend(headers(&[Header::Connection(1), Header::Who(target.to_vec())]));
                }
                connected = known;
                write_packet(stream, if known { SUCCESS } else { NOT_FOUND }, &rest)?;
            }
            code if code & !FINAL == PUT && connected => {
                coming.take(Header::read_all(&packet.rest)?)?;
                if code & FINAL == 0 {
                    write_packet(stream, CONTINUE, &[])?;
                    continue;
                }
                write_packet(stream, SUCCESS, &[])?;
                news(std::mem::take(&mut coming));
            }
            DISCONNECT => {
                write_packet(stream, SUCCESS, &[])?;
                return Ok(());
            }
            ABORT => {
                coming = Answer::default();
                write_packet(stream, SUCCESS, &[])?;
            }
            code if code & !FINAL == PUT => write_packet(stream, BAD_REQUEST, &[])?,
            _ => write_packet(stream, NOT_IMPLEMENTED, &[])?,
        }
    }
}
