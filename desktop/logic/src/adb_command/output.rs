// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What a command printed, as plain text: a terminal's codes are taken out, and only the
//! end of a long output is kept ([`MAX_BYTES`], [`MAX_LINES`]), whatever runs and however long.

/// The most text kept: 256 KB. A little more collects before the oldest lines go, so not
/// every new line moves all the others.
pub const MAX_BYTES: usize = 256 * 1024;
/// The most lines kept.
pub const MAX_LINES: usize = 2000;
const SPARE_BYTES: usize = 32 * 1024;
const SPARE_LINES: usize = 200;
/// A longer line goes on on the next one: laying out a line of a megabyte would hold up
/// the window.
const MAX_LINE_CHARS: usize = 4000;
/// A terminal title or the like that doesn't end by then wasn't one.
const MAX_CODE_CHARS: usize = 1024;

/// Where in a terminal's code the text is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Code {
    #[default]
    None,
    /// After ESC.
    Escape,
    /// `ESC [ 31`, until its letter.
    Control,
    /// `ESC ] 0;title`, until BEL or `ESC \`, and how much of it there was.
    Text(usize),
    /// One character left, as in `ESC ( B`.
    One,
}

/// What's new since the last [`Output::update`], for a view that has the rest already.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    /// How much of what the view has goes, from its start, in UTF-16 units as Qt counts.
    pub drop: usize,
    /// What comes after the rest.
    pub add: String,
}

impl Update {
    pub fn is_empty(&self) -> bool {
        self.drop == 0 && self.add.is_empty()
    }
}

/// Text of which only the end is kept, and what a view of it has.
#[derive(Debug, Default)]
struct Kept {
    text: String,
    /// The line breaks in `text`.
    lines: usize,
    /// The bytes at the end of `text` the view doesn't have yet.
    unseen: usize,
    /// What went since from the start of what it has, in UTF-16 units.
    dropped: usize,
    /// Older text is gone.
    cut: bool,
}

/// The lines that have a text, kept apart: they last longer than the output around them.
#[derive(Debug)]
struct Filter {
    /// In small letters.
    needle: String,
    kept: Kept,
}

impl Filter {
    fn take(&mut self, line: &str) {
        if line.to_lowercase().contains(&self.needle) {
            line.chars().for_each(|c| self.kept.push(c));
        }
    }
}

#[derive(Debug, Default)]
pub struct Output {
    kept: Kept,
    /// Only what this lets through is shown.
    filter: Option<Filter>,
    /// What came since it was last taken, for a file that gets all of it.
    record: Option<String>,
    /// Characters since the last line break.
    line_chars: usize,
    /// The start of a character whose rest hasn't come.
    partial: Vec<u8>,
    code: Code,
    /// A carriage return, which a line feed may follow.
    returned: bool,
    /// The program ended: a last line without a line break is whole.
    ended: bool,
}

impl Output {
    /// Adds what a program wrote, wherever it was cut.
    pub fn push(&mut self, bytes: &[u8]) {
        self.ended = false;
        let mut data = std::mem::take(&mut self.partial);
        data.extend_from_slice(bytes);
        let whole = data.len() - unfinished(&data);
        self.partial = data.split_off(whole);
        for c in String::from_utf8_lossy(&data).chars() {
            self.take(c);
        }
        self.kept.trim();
        if self.kept.text.is_empty() {
            self.line_chars = 0;
        }
        if let Some(filter) = &mut self.filter {
            filter.kept.trim();
        }
    }

    /// The program ended: what it left unfinished doesn't join what comes after.
    pub fn end(&mut self) {
        self.partial.clear();
        self.code = Code::None;
        self.returned = false;
        self.ended = true;
        if let Some(filter) = &mut self.filter
            && !self.kept.text.ends_with('\n')
        {
            filter.take(self.kept.last_line());
        }
    }

    /// What comes next starts on a line of its own, whatever was left unfinished before it:
    /// another program writes it.
    pub fn start_line(&mut self) {
        self.partial.clear();
        self.code = Code::None;
        self.returned = false;
        if self.line_chars > 0 {
            self.new_line();
        }
    }

    /// What's shown: all that's kept, or the lines the filter lets through.
    pub fn text(&self) -> &str {
        &self.shown().text
    }

    /// Whether older output went to make room.
    pub fn is_cut(&self) -> bool {
        self.shown().cut
    }

    /// Removes all of it.
    pub fn clear(&mut self) {
        self.kept.clear();
        if let Some(filter) = &mut self.filter {
            filter.kept.clear();
        }
        self.line_chars = 0;
        self.ended = false;
    }

    /// Shows only the lines with `needle` in them, in large or small letters; all of them
    /// again when it's empty. A line shows once it's whole. The view starts over with
    /// [`Output::whole`].
    pub fn set_filter(&mut self, needle: &str) {
        if needle.is_empty() {
            self.filter = None;
            return;
        }
        let mut filter = Filter { needle: needle.to_lowercase(), kept: Kept::default() };
        for line in self.kept.text.split_inclusive('\n') {
            if line.ends_with('\n') || self.ended {
                filter.take(line);
            }
        }
        self.filter = Some(filter);
    }

    /// From here on, all that comes is there for [`Output::take_record`] too. Returns what's
    /// kept until now, whatever the filter.
    pub fn start_record(&mut self) -> &str {
        self.record = Some(String::new());
        &self.kept.text
    }

    pub fn stop_record(&mut self) {
        self.record = None;
    }

    /// What came since this was last called. Has to be called after each [`Output::push`]
    /// while it records: nothing else bounds it.
    pub fn take_record(&mut self) -> Option<String> {
        self.record.as_mut().map(std::mem::take)
    }

    /// What's new since this or [`Output::whole`] was last called.
    pub fn update(&mut self) -> Update {
        let shown = self.shown_mut();
        let add = shown.text[shown.text.len() - shown.unseen..].to_owned();
        shown.unseen = 0;
        Update { drop: std::mem::take(&mut shown.dropped), add }
    }

    /// All of it, for a view that starts empty. The next [`Output::update`] goes on from here.
    pub fn whole(&mut self) -> String {
        let shown = self.shown_mut();
        shown.unseen = 0;
        shown.dropped = 0;
        shown.text.clone()
    }

    fn shown(&self) -> &Kept {
        self.filter.as_ref().map_or(&self.kept, |filter| &filter.kept)
    }

    fn shown_mut(&mut self) -> &mut Kept {
        self.filter.as_mut().map_or(&mut self.kept, |filter| &mut filter.kept)
    }

    fn take(&mut self, c: char) {
        match self.code {
            Code::None => self.plain(c),
            Code::Escape => {
                self.code = match c {
                    '[' => Code::Control,
                    ']' | 'P' | 'X' | '^' | '_' => Code::Text(0),
                    '(' | ')' | '*' | '+' | '#' | '%' | ' ' => Code::One,
                    '\u{1b}' => Code::Escape,
                    _ => Code::None,
                };
                if c == '\n' {
                    self.plain(c);
                }
            }
            Code::Control => match c {
                ' '..='?' => {}
                '@'..='~' => self.code = Code::None,
                _ => {
                    self.code = Code::None;
                    self.plain(c);
                }
            },
            Code::Text(_) if c == '\u{1b}' => self.code = Code::Escape,
            Code::Text(_) if matches!(c, '\u{7}' | '\u{9c}') => self.code = Code::None,
            // Not a code after all, such as a file's bytes: the rest is text again.
            Code::Text(n) if c == '\n' || n >= MAX_CODE_CHARS => {
                self.code = Code::None;
                self.plain(c);
            }
            Code::Text(n) => self.code = Code::Text(n + 1),
            Code::One => self.code = Code::None,
        }
    }

    fn plain(&mut self, c: char) {
        // A code, or a character that doesn't show, leaves the line where it was.
        self.code = match c {
            '\u{1b}' => Code::Escape,
            '\u{9b}' => Code::Control,
            '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => Code::Text(0),
            _ => Code::None,
        };
        if self.code != Code::None || turns_text(c) || (c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
            return;
        }
        let returned = std::mem::replace(&mut self.returned, c == '\r');
        match c {
            '\r' => return,
            '\n' => {
                self.new_line();
                return;
            }
            _ => {}
        }
        // A line written over, such as a progress: the new one goes under it.
        if (returned && self.line_chars > 0) || self.line_chars >= MAX_LINE_CHARS {
            self.new_line();
        }
        // Qt's text documents use these for themselves.
        self.add(if ('\u{fdd0}'..='\u{fdef}').contains(&c) { '\u{fffd}' } else { c });
        self.line_chars += 1;
    }

    fn new_line(&mut self) {
        self.add('\n');
        self.line_chars = 0;
        if let Some(filter) = &mut self.filter {
            filter.take(self.kept.last_line());
        }
    }

    fn add(&mut self, c: char) {
        self.kept.push(c);
        if let Some(record) = &mut self.record {
            record.push(c);
        }
    }
}

impl Kept {
    fn push(&mut self, c: char) {
        self.text.push(c);
        self.unseen += c.len_utf8();
        self.lines += usize::from(c == '\n');
    }

    /// The last line, with its line break if it has one.
    fn last_line(&self) -> &str {
        let body = self.text.strip_suffix('\n').unwrap_or(&self.text);
        &self.text[body.rfind('\n').map_or(0, |i| i + 1)..]
    }

    fn clear(&mut self) {
        self.remove(self.text.len());
        self.cut = false;
    }

    /// Drops the oldest lines once there are too many.
    fn trim(&mut self) {
        if self.text.len() <= MAX_BYTES + SPARE_BYTES && self.lines <= MAX_LINES + SPARE_LINES {
            return;
        }
        let bytes = self.text.as_bytes();
        let over = self.lines.saturating_sub(MAX_LINES);
        let by_lines = match over {
            0 => 0,
            n => bytes.iter().enumerate().filter(|(_, b)| **b == b'\n').nth(n - 1).map_or(0, |(i, _)| i + 1),
        };
        let from = by_lines.max(self.text.len().saturating_sub(MAX_BYTES));
        // At the start of a line; no line is longer than what's kept.
        let cut = if from == by_lines {
            from
        } else {
            bytes[from..].iter().position(|b| *b == b'\n').map_or(self.text.len(), |i| from + i + 1)
        };
        self.remove(cut);
        self.cut = true;
    }

    /// Removes the first `cut` bytes.
    fn remove(&mut self, cut: usize) {
        let seen = self.text.len() - self.unseen;
        let gone = cut.min(seen);
        self.dropped += self.text[..gone].encode_utf16().count();
        self.lines -= self.text.as_bytes()[..cut].iter().filter(|b| **b == b'\n').count();
        self.text.drain(..cut);
        self.unseen = self.unseen.min(self.text.len());
    }
}

/// How many bytes at the end of `data` begin a character that isn't all there.
fn unfinished(data: &[u8]) -> usize {
    for back in 1..=data.len().min(3) {
        let needs = match data[data.len() - back] {
            0x80..=0xbf => continue,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 1,
        };
        return if needs > back { back } else { 0 };
    }
    0
}

/// The characters that turn the text after them around, and can make a line read as
/// something it isn't.
fn turns_text(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{61c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(bytes: &[u8]) -> String {
        let mut out = Output::default();
        out.push(bytes);
        out.text().to_owned()
    }

    #[test]
    fn terminal_codes_go_and_text_stays() {
        for (printed, expected) in [
            ("\u{1b}[31mred\u{1b}[0m plain\n", "red plain\n"),
            ("\u{1b}]0;title\u{7}after", "after"),
            ("\u{1b}]8;;http://x\u{1b}\\link", "link"),
            ("\u{1b}(Bx\u{1b}=y", "xy"),
            ("a\u{9b}2Kb", "ab"),
            ("a\u{8}b\u{7}c\0d\u{7f}e", "abcde"),
            ("one\r\ntwo\r\r\nthree", "one\ntwo\nthree"),
            ("10%\r20%\r\n", "10%\n20%\n"),
            ("10%\r\u{1b}[K20%", "10%\n20%"),
            ("tab\there", "tab\there"),
            // Broken off in the middle: only the code goes.
            ("\u{1b}[31\nnext", "\nnext"),
            ("\u{1b}]never ends\nnext", "\nnext"),
            ("safe\u{202e}txt.exe", "safetxt.exe"),
            ("مرحبا 日本語 🙂", "مرحبا 日本語 🙂"),
        ] {
            assert_eq!(shown(printed.as_bytes()), expected, "{printed:?}");
        }
        assert_eq!(shown(b"bad \xff byte"), "bad \u{fffd} byte");
        // A code without an end takes only so much with it.
        let endless = format!("\u{1b}]{}", "x".repeat(5000));
        assert!(shown(endless.as_bytes()).len() > 3000);
    }

    #[test]
    fn another_program_starts_on_a_line_of_its_own() {
        let mut out = Output::default();
        out.start_line();
        assert_eq!(out.text(), "");
        out.set_filter("n");
        out.start_record();
        out.push(b"one\xe6\x97");
        out.start_line();
        out.start_line();
        out.push(b"next\n\x1b]0;never ends");
        out.start_line();
        out.push(b"then\n");
        assert_eq!(out.take_record().unwrap(), "one\nnext\nthen\n");
        assert_eq!(out.text(), "one\nnext\nthen\n");
    }

    #[test]
    fn it_reads_the_same_wherever_its_cut() {
        let printed = "a\u{1b}[1;31mб\u{1b}]0;t\u{7}日本🙂\r\nend\rover".as_bytes();
        let whole = shown(printed);
        assert_eq!(whole, "aб日本🙂\nend\nover");
        for at in 0..=printed.len() {
            let mut out = Output::default();
            out.push(&printed[..at]);
            out.push(&printed[at..]);
            assert_eq!(out.text(), whole, "cut at {at}");
        }
        let mut out = Output::default();
        printed.iter().for_each(|b| out.push(&[*b]));
        assert_eq!(out.text(), whole);
    }

    /// A view that applies each update to what it has, counting as Qt does.
    #[derive(Default)]
    struct View(Vec<u16>);

    impl View {
        fn apply(&mut self, update: &Update) {
            self.0.drain(..update.drop);
            self.0.extend(update.add.encode_utf16());
        }
        fn text(&self) -> String {
            String::from_utf16(&self.0).unwrap()
        }
    }

    #[test]
    fn hours_of_output_keep_only_its_end_and_the_view_follows() {
        let mut out = Output::default();
        let mut view = View::default();
        let mut n = 0u32;
        for round in 0..400 {
            let mut chunk = String::new();
            for _ in 0..(round % 90) {
                n += 1;
                chunk.push_str(&format!("line {n} 🙂 {}\n", "ü".repeat((n % 300) as usize)));
            }
            out.push(chunk.as_bytes());
            assert!(out.text().len() <= MAX_BYTES + SPARE_BYTES, "{}", out.text().len());
            assert!(out.kept.lines <= MAX_LINES + SPARE_LINES);
            // The view looks now and then, and may have missed whole rounds.
            if round % 7 == 0 {
                view.apply(&out.update());
                assert_eq!(view.text(), out.text(), "round {round}");
            }
        }
        view.apply(&out.update());
        assert_eq!(view.text(), out.text());
        assert!(out.is_cut());
        assert!(out.text().starts_with("line "), "from the start of a line");
        assert!(out.text().trim_end().contains(&format!("line {n} ")), "to the last one");
        assert!(out.update().is_empty());
    }

    #[test]
    fn a_line_without_an_end_is_broken_and_bounded_too() {
        let mut out = Output::default();
        for _ in 0..100 {
            out.push(&[b'x'; 32 * 1024]);
        }
        assert!(out.text().len() <= MAX_BYTES + SPARE_BYTES);
        assert!(out.text().lines().all(|line| line.len() <= MAX_LINE_CHARS));
    }

    #[test]
    fn clearing_empties_the_view_and_goes_on() {
        let mut out = Output::default();
        let mut view = View::default();
        out.push("häß\n".as_bytes());
        view.apply(&out.update());
        out.push(b"unseen\n");
        out.clear();
        out.push(b"after");
        view.apply(&out.update());
        assert_eq!((view.text().as_str(), out.text()), ("after", "after"));
        assert!(!out.is_cut());

        // A new view starts from all of it.
        let mut fresh = View::default();
        fresh.apply(&Update { drop: 0, add: out.whole() });
        out.push(b"wards");
        fresh.apply(&out.update());
        assert_eq!(fresh.text(), "afterwards");
    }

    #[test]
    fn the_next_command_doesnt_go_on_a_broken_one() {
        let mut out = Output::default();
        out.push(b"\xe6\x97");
        out.push(b"");
        out.push(b"\x1b[3");
        out.end();
        out.push(b"1m\n");
        assert_eq!(out.text(), "\u{fffd}1m\n");
    }

    #[test]
    fn a_filter_shows_the_lines_that_have_it_and_the_view_follows() {
        let mut out = Output::default();
        let mut view = View::default();
        out.push("W Wifi: ÄRGER\nD Audio: ok\nW wi".as_bytes());
        out.set_filter("ärger");
        assert_eq!(out.whole(), "W Wifi: ÄRGER\n");
        out.set_filter("WIFI");
        view.apply(&Update { drop: 0, add: out.whole() });
        assert_eq!(view.text(), "W Wifi: ÄRGER\n", "the last line isn't whole yet");
        out.push(b"fi: slow\nD Audio: ok\nI Wifi");
        view.apply(&out.update());
        assert_eq!(view.text(), "W Wifi: ÄRGER\nW wifi: slow\n");
        out.end();
        view.apply(&out.update());
        assert!(out.update().is_empty());
        assert_eq!(view.text(), "W Wifi: ÄRGER\nW wifi: slow\nI Wifi");
        // The same, asked for once it has ended.
        out.set_filter("i wifi");
        assert_eq!(out.whole(), "I Wifi");
        out.set_filter("");
        assert!(out.whole().contains("Audio") && out.text().ends_with("I Wifi"));

        out.set_filter("wifi");
        out.clear();
        assert_eq!(out.text(), "");
        out.push(b"wifi again\nno\n");
        assert_eq!(out.text(), "wifi again\n", "it stays for the next command");
    }

    #[test]
    fn lines_a_filter_found_outlast_the_output_around_them() {
        let mut out = Output::default();
        out.set_filter("rare");
        out.push(b"rare one\n");
        for _ in 0..50 {
            out.push("something else\n".repeat(200).as_bytes());
        }
        assert_eq!(out.text(), "rare one\n");
        assert!(!out.is_cut());
        for _ in 0..50 {
            out.push("rare\n".repeat(200).as_bytes());
            assert!(out.text().lines().count() <= MAX_LINES + SPARE_LINES);
        }
        assert!(out.is_cut());
        out.set_filter("");
        assert!(!out.text().contains("one"));
    }

    /// A file gets every line, though the page keeps only the last ones.
    #[test]
    fn a_record_has_all_of_it() {
        let mut out = Output::default();
        out.push(b"\x1b[31mbefore\x1b[0m\n");
        assert_eq!(out.take_record(), None);
        out.set_filter("nothing like it");
        let mut file = out.start_record().to_owned();
        let mut expected = String::from("before\n");
        for i in 0..200 {
            let chunk = format!("\x1b[32m{i}\x1b[0m\n").repeat(100);
            out.push(chunk.as_bytes());
            file.push_str(&out.take_record().unwrap());
            expected.push_str(&format!("{i}\n").repeat(100));
        }
        assert_eq!(file, expected);
        out.stop_record();
        out.push(b"after");
        assert_eq!(out.take_record(), None);
    }
}
