//! The marks a shell puts into its output around a command, and the output itself.

use std::collections::VecDeque;

/// `ESC ] 7727 ; <secret> ; <what> BEL`. The number is of no known protocol, so terminals
/// ignore it; the secret keeps a file with such bytes in it from passing for the shell.
const INTRODUCER: &[u8] = b"\x1b]7727;";
const LONGEST: usize = 128;

/// Whether the shell reads its lines through an editor (zle, readline), which takes a pasted text
/// as such. Without one the terminal itself does the editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineEditor {
    On,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    /// A command starts; its output follows.
    Started,
    Ended(i32),
    /// The shell is about to show its prompt.
    Prompt(LineEditor),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) mark: Mark,
    /// Offsets of its first byte and of the one after the last.
    pub(crate) start: u64,
    pub(crate) end: u64,
}

#[derive(Debug)]
pub(crate) struct Scanner {
    secret: Vec<u8>,
    /// The end of what has been read, when it may be the beginning of a mark.
    carry: Vec<u8>,
    offset: u64,
}

impl Scanner {
    pub(crate) fn new(secret: &str) -> Self {
        Self { secret: secret.as_bytes().to_vec(), carry: Vec::new(), offset: 0 }
    }

    pub(crate) fn read(&mut self, bytes: &[u8]) -> Vec<Found> {
        let mut found = Vec::new();
        let base = self.offset - self.carry.len() as u64;
        self.offset += bytes.len() as u64;
        let joined;
        let bytes = if self.carry.is_empty() {
            bytes
        } else {
            self.carry.extend_from_slice(bytes);
            joined = std::mem::take(&mut self.carry);
            &joined
        };
        let mut from = 0;
        while let Some(at) = memchr::memchr(0x1b, &bytes[from..]).map(|at| from + at) {
            let rest = &bytes[at..];
            let known = rest.len().min(INTRODUCER.len());
            if rest[..known] != INTRODUCER[..known] {
                from = at + 1;
                continue;
            }
            let body = &rest[known..];
            match memchr::memchr2(0x07, 0x1b, body) {
                Some(end) => {
                    if body[end] == 0x07
                        && let Some(mark) = self.parse(&body[..end])
                    {
                        let start = base + at as u64;
                        let length = (known + end + 1) as u64;
                        found.push(Found { mark, start, end: start + length });
                    }
                    from = at + known + end;
                }
                None if rest.len() < LONGEST => {
                    self.carry = rest.to_vec();
                    break;
                }
                None => from = at + 1,
            }
        }
        found
    }

    fn parse(&self, body: &[u8]) -> Option<Mark> {
        let what = body.strip_prefix(&self.secret[..])?.strip_prefix(b";")?;
        match what {
            b"C" => Some(Mark::Started),
            b"P;edits" => Some(Mark::Prompt(LineEditor::On)),
            b"P;plain" => Some(Mark::Prompt(LineEditor::Off)),
            _ => {
                let status = std::str::from_utf8(what.strip_prefix(b"D;")?).ok()?;
                status.parse().ok().map(Mark::Ended)
            }
        }
    }
}

/// The last of what programs wrote, byte for byte.
#[derive(Debug, Default)]
pub(crate) struct Recording {
    bytes: VecDeque<u8>,
    end: u64,
}

const RECORDED: usize = 2 << 20;

impl Recording {
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        self.end += bytes.len() as u64;
        let kept = &bytes[bytes.len().saturating_sub(RECORDED)..];
        let surplus = (self.bytes.len() + kept.len()).saturating_sub(RECORDED);
        self.bytes.drain(..surplus);
        self.bytes.extend(kept);
    }

    pub(crate) fn end(&self) -> u64 {
        self.end
    }

    /// The bytes between two offsets, and whether the first of them are gone.
    pub(crate) fn between(&self, from: u64, to: u64) -> (Vec<u8>, bool) {
        let start = self.end - self.bytes.len() as u64;
        let index = |offset: u64| (offset.clamp(start, self.end) - start) as usize;
        let bytes = self.bytes.range(index(from)..index(to.max(from))).copied().collect();
        (bytes, from < start)
    }
}

/// zsh ends output that has no newline at its end with a mark of its own (`PROMPT_SP`):
/// a highlighted `%`, a line's worth of spaces and a carriage return.
pub(crate) fn without_prompt_sp(output: &[u8]) -> &[u8] {
    const MARKED: &[u8] = b"\x1b[1m\x1b[7m";
    let Some(rest) = output.strip_suffix(b"\r \r") else { return output };
    let padded = rest.len() - rest.iter().rev().take_while(|byte| **byte == b' ').count();
    let near = padded.saturating_sub(64);
    match memchr::memmem::rfind(&rest[near..padded], MARKED) {
        Some(at) => &output[..near + at],
        None => output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: &[u8] =
        b"a\x1b[31mb\x1b]7727;key;C\x07out\x1b]7727;bad;D;1\x07put\x1b]7727;key;D;42\x07\x1b]7727;key;P;edits\x07$ ";

    #[test]
    fn finds_marks_however_the_output_is_cut() {
        let whole = Scanner::new("key").read(OUTPUT);
        let marks: Vec<Mark> = whole.iter().map(|found| found.mark).collect();
        assert_eq!(marks, [Mark::Started, Mark::Ended(42), Mark::Prompt(LineEditor::On)]);
        let between = &OUTPUT[whole[0].end as usize..whole[1].start as usize];
        assert_eq!(between, b"out\x1b]7727;bad;D;1\x07put");
        for size in 1..OUTPUT.len() {
            let mut scanner = Scanner::new("key");
            let found: Vec<Found> =
                OUTPUT.chunks(size).flat_map(|chunk| scanner.read(chunk)).collect();
            assert_eq!(found, whole, "in pieces of {size}");
        }
    }

    #[test]
    fn a_mark_without_an_end_is_not_kept_for_ever() {
        let mut scanner = Scanner::new("key");
        scanner.read(b"\x1b]7727;");
        for _ in 0..100 {
            assert_eq!(scanner.read(&[b'x'; 100]), []);
            assert!(scanner.carry.len() < LONGEST);
        }
        assert_eq!(scanner.read(b"\x1b]7727;key;P;plain\x07").len(), 1);
    }

    #[test]
    fn the_recording_forgets_the_oldest() {
        let mut recording = Recording::default();
        recording.push(b"start");
        assert_eq!(recording.between(1, 3), (b"ta".to_vec(), false));
        recording.push(&vec![b'x'; RECORDED]);
        assert_eq!(recording.bytes.len(), RECORDED);
        let (bytes, lost) = recording.between(0, 8);
        assert_eq!((&bytes[..], lost), (&b"xxx"[..], true));
        recording.push(&vec![b'y'; RECORDED + 7]);
        assert_eq!(recording.bytes.len(), RECORDED);
        assert_eq!(recording.between(recording.end() - 1, u64::MAX).0, b"y");
    }

    #[test]
    fn zsh_marks_a_missing_newline() {
        let mut output = b"no newline\x1b[1m\x1b[7m%\x1b[27m\x1b[1m\x1b[0m".to_vec();
        output.extend([b' '; 79]);
        output.extend(b"\r \r");
        assert_eq!(without_prompt_sp(&output), b"no newline");
        assert_eq!(without_prompt_sp(b"100%\r\n"), b"100%\r\n");
    }
}
