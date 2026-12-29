//! The comment to the author in what an agent wrote, and where in the change it can stand.

use qcc_domain::{CodePlace, EnvironmentChanges};

/// The agent puts the comment between these, so that its thoughts and courtesies stay out.
pub(crate) const OPEN: &str = "<comment>";
pub(crate) const CLOSE: &str = "</comment>";

/// Said about the finding or the question the comment comes from.
pub(crate) struct Said {
    pub by_user: bool,
    pub text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Home {
    /// The lines it is about.
    Lines,
    /// The change moves the file and has no lines of it.
    File { path: String },
    /// `path`: of the file it is about, which the change does not have.
    Change { path: Option<String> },
    /// A discussion people have on the code host.
    Discussion,
}

impl Home {
    /// `outside`: `place` is in a file the change does not edit.
    pub fn of(place: Option<&CodePlace>, outside: bool, changes: &EnvironmentChanges) -> Self {
        let Some(place) = place else { return Self::Change { path: None } };
        let names = [Some(&place.path), place.old_path.as_ref()];
        let is_it = |path: Option<&String>| path.is_some() && names.contains(&path);
        let file = changes
            .files
            .iter()
            .find(|file| is_it(Some(&file.path)) || is_it(file.old_path.as_ref()));
        match file {
            Some(file) if file.only_moved() => Self::File { path: file.path.clone() },
            Some(_) if !outside => Self::Lines,
            _ => Self::Change { path: Some(place.path.clone()) },
        }
    }
}

/// The comment in the messages of an agent, the latest first.
pub(crate) fn read(said: &[String]) -> Option<String> {
    said.iter().find_map(|message| {
        let (before, _) = message.rsplit_once(CLOSE)?;
        let (_, comment) = before.rsplit_once(OPEN)?;
        let comment = unwrapped(comment.trim());
        (!comment.is_empty()).then(|| comment.to_owned())
    })
}

/// Without a block of code around all of it, which some agents put any text they hand
/// over in.
fn unwrapped(text: &str) -> &str {
    let inside = || {
        let (info, rest) = text.strip_prefix("```")?.split_once('\n')?;
        let inside = rest.strip_suffix("```")?;
        let is_wrapping = matches!(info.trim(), "" | "markdown" | "md" | "text" | "txt")
            && inside.ends_with('\n')
            && !inside.contains("```");
        is_wrapping.then(|| inside.trim())
    };
    inside().unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use qcc_domain::{ChangeKind, ChangedFile, QuotedLine};

    use super::*;

    fn read_one(message: &str) -> Option<String> {
        read(&[message.to_owned()])
    }

    #[test]
    fn only_the_comment_is_taken_from_what_the_agent_said() {
        let said =
            "I looked at it.\n\n<comment>\nThis `lock` is gone.\n\nKeep it?\n</comment>\n\nDone!";
        assert_eq!(read_one(said).as_deref(), Some("This `lock` is gone.\n\nKeep it?"));
        let twice = "<comment>a</comment> is too long: <comment>b</comment>";
        assert_eq!(read_one(twice).as_deref(), Some("b"));
        let late = ["All done.".to_owned(), "<comment>a</comment>".to_owned()];
        assert_eq!(read(&late).as_deref(), Some("a"));
    }

    #[test]
    fn an_answer_without_a_comment_is_no_comment() {
        for said in ["The finding is wrong.", "<comment>cut short", "<comment> \n </comment>"] {
            assert_eq!(read_one(said), None, "{said}");
        }
    }

    #[test]
    fn a_block_of_code_goes_only_when_all_of_it_is_a_wrapping() {
        let wrapped = "<comment>\n```markdown\nKeep `it`.\n```\n</comment>";
        assert_eq!(read_one(wrapped).as_deref(), Some("Keep `it`."));
        for kept in ["```suggestion\na();\n```", "```\na();\n```\nor\n```\nb();\n```"] {
            assert_eq!(read_one(&format!("<comment>{kept}</comment>")).as_deref(), Some(kept));
        }
    }

    #[test]
    fn a_comment_stands_where_the_change_has_lines() {
        let file = |path: &str, old: Option<&str>, lines: Option<u32>| ChangedFile {
            path: path.into(),
            old_path: old.map(Into::into),
            kind: ChangeKind::Modified,
            additions: lines,
            deletions: lines,
        };
        let changes = EnvironmentChanges {
            branch: None,
            base: None,
            files: vec![
                file("a.rs", None, Some(1)),
                file("moved.rs", Some("old.rs"), Some(0)),
                file("both.rs", Some("was.rs"), Some(2)),
            ],
            revisions: Vec::new(),
            mixed: Vec::new(),
        };
        let at = |path: &str, outside| {
            let place = CodePlace {
                path: path.into(),
                old_path: None,
                lines: vec![QuotedLine { old: Some(1), new: Some(1), text: String::new() }],
                before: Vec::new(),
                after: Vec::new(),
                selected: None,
            };
            Home::of(Some(&place), outside, &changes)
        };
        assert_eq!((at("a.rs", false), at("was.rs", false)), (Home::Lines, Home::Lines));
        assert_eq!(at("moved.rs", true), Home::File { path: "moved.rs".into() });
        assert_eq!(at("c.rs", true), Home::Change { path: Some("c.rs".into()) });
        assert_eq!(Home::of(None, false, &changes), Home::Change { path: None });
    }
}
