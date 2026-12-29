//! The code of a change as threads about it know it: which lines a place is, with their
//! text, and whether they are still there.

use std::collections::HashMap;
use std::path::Path;

use qcc_domain::{ChangedFile, CodePlace, DiffLine, QuotedLine};

use super::place::{lines_of_file, lines_of_files, quote};

pub(crate) use super::place::LINES_MAX;

/// A line with less says too little to be told from others that read the same.
const TELLING_CHARS: usize = 4;

/// The files of a change and those it leaves alone.
pub(crate) struct Files<'a> {
    root: &'a Path,
    changed: &'a [ChangedFile],
    edited: HashMap<String, Vec<QuotedLine>>,
}

impl<'a> Files<'a> {
    /// `diff`: whole files, of those that are asked about.
    pub fn new(root: &'a Path, changed: &'a [ChangedFile], diff: &str) -> Self {
        Self { root, changed, edited: lines_of_files(diff) }
    }

    /// The file by the name it has or had before the change.
    fn named(&self, path: &str) -> Option<&ChangedFile> {
        let now = self.changed.iter().find(|file| file.path == path);
        now.or_else(|| self.changed.iter().find(|file| file.old_path.as_deref() == Some(path)))
    }

    fn lines(&self, path: &str) -> Option<Vec<QuotedLine>> {
        match self.named(path) {
            Some(file) if !file.only_moved() => self.edited.get(&file.path).cloned(),
            Some(file) => lines_of_file(self.root, &file.path),
            None => lines_of_file(self.root, path),
        }
    }

    pub fn quote(&self, path: &str, first: &DiffLine, last: &DiffLine) -> Option<CodePlace> {
        let file = self.named(path);
        let lines = self.lines(path)?;
        let at = |line: &DiffLine| {
            let is = |known: &&QuotedLine| match (line.old, line.new) {
                (old, Some(new)) => known.new == Some(new) && (old.is_none() || known.old == old),
                (old, None) => known.old == old && known.new.is_none(),
            };
            // A code host may name one side of a line both have.
            let side = |known: &&QuotedLine| line.new.is_none() && known.old == line.old;
            let found = lines.iter().position(|known| is(&known));
            found.or_else(|| lines.iter().position(|known| side(&known)))
        };
        let (first, last) = (at(first)?, at(last)?);
        let name = file.map_or(path, |file| &file.path);
        let place = quote(name, &lines, first.min(last), first.max(last))?;
        Some(CodePlace { old_path: file.and_then(|file| file.old_path.clone()), ..place })
    }

    /// The lines of `place` are in the change as they were, wherever they moved to in their
    /// file. Lines the change removed are there as long as it does.
    pub fn has(&self, place: &CodePlace) -> bool {
        let names = [Some(&place.path), place.old_path.as_ref()];
        let mut names = names.into_iter().flatten();
        names.any(|path| self.lines(path).is_some_and(|lines| stands(place, &lines)))
    }
}

fn stands(place: &CodePlace, lines: &[QuotedLine]) -> bool {
    let removed = place.lines.iter().all(|line| line.new.is_none());
    let of_side = |line: &QuotedLine| line.new.is_none() == removed;
    let wanted: Vec<&str> =
        place.lines.iter().filter(|line| of_side(line)).map(|line| line.text.trim_end()).collect();
    if wanted.is_empty() {
        return false;
    }
    let there: Vec<(usize, &str)> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| of_side(line))
        .map(|(at, line)| (at, line.text.trim_end()))
        .collect();
    let telling = wanted.iter().any(|text| text.trim().chars().count() >= TELLING_CHARS);
    let is_next = |text: Option<&String>, at: Option<usize>| {
        let there = at.and_then(|at| lines.get(at));
        text.zip(there).is_some_and(|(text, line)| text.trim_end() == line.text.trim_end())
    };
    there.windows(wanted.len()).any(|found| {
        let (first, last) = (found[0].0, found[found.len() - 1].0);
        found.iter().map(|(_, text)| text).eq(&wanted)
            && (telling
                || is_next(place.before.last(), first.checked_sub(1))
                || is_next(place.after.first(), Some(last + 1)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(old: u32, new: u32, text: &str) -> QuotedLine {
        let number = |number| (number > 0).then_some(number);
        QuotedLine { old: number(old), new: number(new), text: text.into() }
    }

    fn place(lines: Vec<QuotedLine>, before: &str, after: &str) -> CodePlace {
        CodePlace {
            path: "a.rs".into(),
            old_path: None,
            lines,
            before: vec![before.into()],
            after: vec![after.into()],
            selected: None,
        }
    }

    #[test]
    fn code_that_moved_is_still_there_and_code_that_changed_is_not() {
        let at = place(vec![line(0, 7, "    retry(send);"), line(0, 8, "    wait();")], "{", "}");
        let moved = [line(1, 1, "x"), line(2, 2, "    retry(send);"), line(0, 3, "    wait();")];
        assert!(stands(&at, &moved));
        let parted = [line(2, 2, "    retry(send);"), line(0, 3, "y"), line(0, 4, "    wait();")];
        assert!(!stands(&at, &parted));
        // Only the change removes them now: the file does not have them.
        let gone = [line(2, 0, "    retry(send);"), line(3, 0, "    wait();")];
        assert!(!stands(&at, &gone));
    }

    #[test]
    fn a_removed_line_put_back_is_a_change() {
        let at = place(vec![line(4, 0, "    lock();")], "{", "}");
        assert!(stands(&at, &[line(9, 0, "    lock();")]));
        assert!(!stands(&at, &[line(9, 9, "    lock();")]));
    }

    #[test]
    fn a_brace_is_known_by_what_is_next_to_it() {
        let at = place(vec![line(4, 4, "}")], "    stop();", "");
        assert!(stands(&at, &[line(1, 1, "    stop();"), line(2, 2, "}")]));
        assert!(!stands(&at, &[line(1, 1, "    go();"), line(2, 2, "}")]));
    }

    #[test]
    fn lines_are_quoted_by_the_numbers_a_code_host_gives() {
        let dir = tempfile::tempdir().unwrap();
        let diff = "--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n";
        let changed = [ChangedFile {
            path: "a.rs".into(),
            old_path: None,
            kind: qcc_domain::ChangeKind::Modified,
            additions: Some(1),
            deletions: Some(1),
        }];
        let files = Files::new(dir.path(), &changed, diff);
        let at = |old, new| DiffLine { old, new };
        let texts = |first, last| -> Vec<String> {
            let place = files.quote("a.rs", &first, &last).unwrap();
            assert!(files.has(&place));
            place.lines.into_iter().map(|line| line.text).collect()
        };
        assert_eq!(texts(at(None, Some(2)), at(None, Some(2))), ["TWO"]);
        assert_eq!(texts(at(Some(2), None), at(Some(2), None)), ["two"]);
        assert_eq!(texts(at(Some(1), Some(1)), at(Some(3), Some(3))).len(), 4);
        // Only the old side of a line both have.
        assert_eq!(texts(at(Some(3), None), at(Some(3), None)), ["three"]);
        assert_eq!(files.quote("a.rs", &at(None, Some(9)), &at(None, Some(9))), None);
    }
}
