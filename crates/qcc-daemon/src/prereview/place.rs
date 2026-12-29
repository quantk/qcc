//! Finds the lines a pre-review names, in the diff of the change or in a file the change
//! leaves alone, and keeps them as a [`CodePlace`], which is found again by its text once
//! the code moved.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use qcc_domain::{CodePlace, QuotedLine};

/// A finding stands under its lines, so of a whole function named only the beginning is
/// marked.
pub(crate) const LINES_MAX: usize = 60;
/// Lines kept from each side, as the desktop app keeps them for a question.
const AROUND: usize = 3;
const FILE_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// The lines of each file of a diff that has whole files in it.
pub(crate) fn lines_of_files(diff: &str) -> HashMap<String, Vec<QuotedLine>> {
    let mut files: HashMap<String, Vec<QuotedLine>> = HashMap::new();
    let (mut old_name, mut path) = (None, None::<String>);
    let (mut old, mut new) = (0, 0);
    // Lines the hunk still owes: once it is paid up, `--- a/file` is a header again.
    let (mut old_left, mut new_left) = (0, 0);
    for line in diff.split_terminator('\n') {
        if old_left == 0 && new_left == 0 {
            if let Some(name) = line.strip_prefix("--- ") {
                old_name = file_name(name);
            } else if let Some(name) = line.strip_prefix("+++ ") {
                path = file_name(name).or(old_name.take());
            } else if let Some(hunk) = hunk(line) {
                ((old, old_left), (new, new_left)) = hunk;
            }
            continue;
        }
        let Some(path) = &path else { continue };
        let numbers = match line.as_bytes().first() {
            Some(b'+') => (None, Some(new)),
            Some(b'-') => (Some(old), None),
            Some(b'\\') => continue,
            _ => (Some(old), Some(new)),
        };
        if numbers.0.is_some() {
            old += 1;
            old_left = old_left.saturating_sub(1);
        }
        if numbers.1.is_some() {
            new += 1;
            new_left = new_left.saturating_sub(1);
        }
        let text = line.get(1..).unwrap_or("").to_owned();
        let line = QuotedLine { old: numbers.0, new: numbers.1, text };
        files.entry(path.clone()).or_default().push(line);
    }
    files
}

/// As `thread.changes` names it. `None` for `/dev/null`.
fn file_name(name: &str) -> Option<String> {
    let name = name.split('\t').next().unwrap_or(name);
    if name == "/dev/null" {
        return None;
    }
    let name = unquoted(name);
    Some(name.strip_prefix("a/").or(name.strip_prefix("b/")).unwrap_or(&name).to_owned())
}

/// Git writes a name with anything but plain ASCII in it as a C string.
fn unquoted(name: &str) -> String {
    let Some(inner) = name.strip_prefix('"').and_then(|name| name.strip_suffix('"')) else {
        return name.to_owned();
    };
    let mut bytes = Vec::with_capacity(inner.len());
    let mut rest = inner.bytes().peekable();
    while let Some(byte) = rest.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        let Some(escaped) = rest.next() else { break };
        bytes.push(match escaped {
            b'a' => 7,
            b'b' => 8,
            b't' => b'\t',
            b'n' => b'\n',
            b'v' => 11,
            b'f' => 12,
            b'r' => b'\r',
            b'0'..=b'7' => {
                let mut value = escaped - b'0';
                for _ in 0..2 {
                    let Some(digit) = rest.next_if(|byte| (b'0'..=b'7').contains(byte)) else {
                        break;
                    };
                    value = value.wrapping_mul(8).wrapping_add(digit - b'0');
                }
                value
            }
            other => other,
        });
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `@@ -38,14 +38,14 @@`: where each side starts and how many lines of it follow.
fn hunk(line: &str) -> Option<((u32, u32), (u32, u32))> {
    let (sides, _) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = sides.split_once(" +")?;
    let side = |side: &str| match side.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((side.parse().ok()?, 1)),
    };
    Some((side(old)?, side(new)?))
}

/// The lines `from` to `to` of a file, counted before the change or after it. `None` when
/// it has none of them.
pub(crate) fn place(
    path: &str,
    lines: &[QuotedLine],
    (from, to): (u32, u32),
    before: bool,
) -> Option<CodePlace> {
    let within = |line: &QuotedLine| {
        let number = if before { line.old } else { line.new };
        number.is_some_and(|number| (from..=to).contains(&number))
    };
    quote(path, lines, lines.iter().position(within)?, lines.iter().rposition(within)?)
}

/// The lines from `first` to `last` of those of a file, by where they are among them.
pub(crate) fn quote(
    path: &str,
    lines: &[QuotedLine],
    first: usize,
    last: usize,
) -> Option<CodePlace> {
    let last = last.min(first + LINES_MAX - 1);
    let texts = |lines: &[QuotedLine]| lines.iter().map(|line| line.text.clone()).collect();
    let place = CodePlace {
        path: path.to_owned(),
        old_path: None,
        lines: lines[first..=last].to_vec(),
        before: texts(&lines[first.saturating_sub(AROUND)..first]),
        after: texts(&lines[last + 1..lines.len().min(last + 1 + AROUND)]),
        selected: None,
    };
    place.problem().is_none().then_some(place)
}

/// The lines of a file the change leaves alone: the same before it and after.
pub(crate) fn lines_of_file(root: &Path, path: &str) -> Option<Vec<QuotedLine>> {
    let file = inside(root, path)?;
    let size = file.metadata().ok().filter(|meta| meta.is_file())?.len();
    if size > FILE_MAX_BYTES {
        return None;
    }
    let text = String::from_utf8(std::fs::read(file).ok()?).ok()?;
    let line = |(index, text): (usize, &str)| {
        let number = u32::try_from(index + 1).ok();
        QuotedLine { old: number, new: number, text: text.to_owned() }
    };
    Some(text.lines().enumerate().map(line).collect())
}

/// The file `path` names under `root`. The change may bring a link that leads out of the
/// directory: what is there is no code under review.
fn inside(root: &Path, path: &str) -> Option<PathBuf> {
    let (root, file) = (root.canonicalize().ok()?, root.join(path).canonicalize().ok()?);
    file.starts_with(root).then_some(file)
}

pub(crate) fn is_file(root: &Path, path: &str) -> bool {
    inside(root, path).is_some_and(|file| file.is_file())
}

/// The path from the directory of the review, however the agent wrote it: whole, or from
/// `./`. `None` when it leads elsewhere.
pub(crate) fn relative(root: &Path, path: &str) -> Option<String> {
    let path = Path::new(path.trim());
    let path = path.strip_prefix(root).unwrap_or(path);
    let mut parts = Vec::new();
    for part in path.components() {
        match part {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "\
diff --git a/src/a.rs b/src/a.rs
index 1..2 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,5 +1,5 @@
 one
-two
--- a/not a header
+TWO
+three
 four
 five
\\ No newline at end of file
diff --git a/gone.rs b/gone.rs
deleted file mode 100644
--- a/gone.rs
+++ /dev/null
@@ -1 +0,0 @@
-gone
diff --git a/new.rs b/new.rs
new file mode 100644
--- /dev/null
+++ b/new.rs
@@ -0,0 +1,2 @@
+a
+b
";

    fn texts(place: &CodePlace) -> Vec<&str> {
        place.lines.iter().map(|line| line.text.as_str()).collect()
    }

    #[test]
    fn lines_are_found_on_their_side_of_the_diff() {
        let files = lines_of_files(DIFF);
        let a = &files["src/a.rs"];
        assert_eq!(a.len(), 7);
        let after = place("src/a.rs", a, (2, 3), false).unwrap();
        assert_eq!(texts(&after), ["TWO", "three"]);
        assert_eq!((after.lines[0].old, after.lines[0].new), (None, Some(2)));
        assert_eq!(after.before, ["one", "two", "-- a/not a header"]);
        assert_eq!(after.after, ["four", "five"]);
        let before = place("src/a.rs", a, (2, 3), true).unwrap();
        assert_eq!(texts(&before), ["two", "-- a/not a header"]);
        // Removed lines between two that stayed are a part of the place.
        assert_eq!(place("src/a.rs", a, (1, 2), false).unwrap().lines.len(), 4);
        assert_eq!(texts(&place("gone.rs", &files["gone.rs"], (1, 1), true).unwrap()), ["gone"]);
        assert_eq!(texts(&place("new.rs", &files["new.rs"], (1, 9), false).unwrap()), ["a", "b"]);
    }

    #[test]
    fn a_name_is_read_as_git_writes_it() {
        let name = |name: &str| file_name(name).unwrap();
        assert_eq!(name("b/src/a b.rs\t"), "src/a b.rs");
        assert_eq!(name(r#""b/d/b \303\274.txt""#), "d/b ü.txt");
        assert_eq!(name(r#""a/tab\there \"and\\ there""#), "tab\there \"and\\ there");
        assert_eq!(name("b/not \"quoted\""), "not \"quoted\"");
    }

    #[test]
    fn lines_that_are_not_there_have_no_place() {
        let files = lines_of_files(DIFF);
        assert_eq!(place("src/a.rs", &files["src/a.rs"], (6, 9), false), None);
        assert_eq!(place("gone.rs", &files["gone.rs"], (1, 1), false), None);
        assert!(!files.contains_key("other.rs"));
    }

    #[test]
    fn a_long_place_is_marked_from_its_beginning() {
        let line = |n| QuotedLine { old: Some(n), new: Some(n), text: n.to_string() };
        let lines: Vec<_> = (1..=200).map(line).collect();
        let place = place("a", &lines, (10, 150), false).unwrap();
        assert_eq!((place.lines.len(), place.lines[0].new), (LINES_MAX, Some(10)));
    }

    #[test]
    fn a_file_the_change_leaves_alone_is_read_only_inside_the_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("review");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/b.rs"), "x\ny\n").unwrap();
        std::fs::write(tmp.path().join("secret"), "s\n").unwrap();
        std::os::unix::fs::symlink(tmp.path().join("secret"), root.join("link")).unwrap();
        let lines = lines_of_file(&root, "src/b.rs").unwrap();
        assert_eq!((lines.len(), lines[1].old, lines[1].new), (2, Some(2), Some(2)));
        assert_eq!(lines_of_file(&root, "link"), None);
        assert!(is_file(&root, "src/b.rs") && !is_file(&root, "src") && !is_file(&root, "link"));

        let named = |path: &str| relative(&root, path);
        assert_eq!(named("./src/b.rs").as_deref(), Some("src/b.rs"));
        assert_eq!(
            named(&root.join("src/b.rs").display().to_string()).as_deref(),
            Some("src/b.rs")
        );
        assert_eq!(named("../secret"), None);
        assert_eq!(named("/etc/passwd"), None);
    }
}
