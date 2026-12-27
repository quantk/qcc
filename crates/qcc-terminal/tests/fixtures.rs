//! The desktop's window draws the same terminal with xterm.js. Here is what it takes from
//! Ghostty: the widths of characters, and screens its tests compare with.

use std::fmt::Write as _;
use std::path::Path;

use qcc_terminal::{Emulator, Library, Look, Size};
use serde_json::{Value, json};

const WIDTHS: &str = "../../apps/desktop/src/modules/terminal/ghosttyWidths.json";
const SCREENS: &str = "../../apps/desktop/src/modules/terminal/ghostty.fixture.json";
const SIZE: Size = Size { cols: 20, rows: 6 };

const CLUSTERS: &[&str] = &[
    "é",
    "e\u{301}",
    "한",
    "漢字",
    "ｶﾞ",
    "👍🏽",
    "👩‍💻",
    "👨‍👩‍👧‍👦",
    "🏳️‍🌈",
    "🇺🇸",
    "🇺🇸🇯🇵",
    "🇺",
    "❤️",
    "❤",
    "☎️",
    "1️⃣",
    "⌚",
    "⌚\u{fe0e}",
    "✈️",
    "नमस्ते",
    "กำ",
    "→",
    "│",
    "█",
    "\u{e0b0}",
    "a\u{200b}b",
    "a\u{200d}b",
];

fn terminal(library: &Library, size: Size) -> Emulator {
    Emulator::new(library, size, 1000, Look::default()).unwrap()
}

fn cursor(terminal: &mut Emulator) -> [u16; 2] {
    let cell = terminal.cursor().expect("no sequence is unfinished");
    [cell.col, cell.row]
}

/// Every character that can be printed.
fn characters() -> impl Iterator<Item = char> {
    (0x20..0x323B0).filter(|code| !(0x7f..0xa0).contains(code)).filter_map(char::from_u32)
}

struct Ruler(Emulator);

impl Ruler {
    /// How far the cursor goes for each of the texts.
    fn widths(&mut self, texts: impl Iterator<Item = String>) -> Vec<u32> {
        let texts: Vec<String> = texts.collect();
        let mut widths = Vec::with_capacity(texts.len());
        for some in texts.chunks(1000) {
            let asked: String =
                some.iter().map(|text| format!("\x1b[H\x1b[2J{text}\x1b[6n")).collect();
            let replies = String::from_utf8(self.0.write(asked.as_bytes()).replies).unwrap();
            widths.extend(
                replies
                    .split_terminator('R')
                    .map(|reply| reply.rsplit(';').next().unwrap().parse::<u32>().unwrap() - 1),
            );
        }
        assert_eq!(widths.len(), texts.len());
        widths
    }

    /// The widths of what `text` makes of each character.
    fn each(&mut self, text: impl Fn(char) -> String) -> Vec<u32> {
        self.widths(characters().map(text))
    }

    /// The same as runs: `20-7e:1 300-36f:0`.
    fn sweep(&mut self, text: impl Fn(char) -> String) -> String {
        let mut runs: Vec<(u32, u32, u32)> = Vec::new();
        for (char, width) in characters().zip(self.each(text)) {
            let code = u32::from(char);
            match runs.last_mut() {
                Some((_, last, same)) if *last + 1 == code && *same == width => *last = code,
                _ => runs.push((code, code, width)),
            }
        }
        let runs = runs.iter().map(|(first, last, width)| format!("{first:x}-{last:x}:{width}"));
        runs.collect::<Vec<_>>().join(" ")
    }
}

/// `[first, last]` of each run of characters that `are`.
fn runs(are: impl Iterator<Item = bool>) -> Value {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for (char, _) in characters().zip(are).filter(|(_, is)| *is) {
        let code = u32::from(char);
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == code => *last = code,
            _ => runs.push((code, code)),
        }
    }
    json!(runs)
}

fn screens(library: &Library) -> Vec<Value> {
    let wide = "漢字🙂é👩‍💻 ".repeat(6);
    let mut colored = String::new();
    for line in 0..12 {
        let _ = write!(colored, "\x1b[3{}mline {line}\x1b[0m\r\n", line % 8);
    }
    let cases: &[(&str, String, Option<Size>)] = &[
        ("wide characters at the edge", wide.clone(), None),
        ("a history", format!("{colored}$ ls"), None),
        (
            "a full-screen program",
            format!(
                "{colored}$ vim\x1b[?1049h\x1b[2J\x1b[H~ editor\r\n~\x1b[?1h\x1b[?2004h\x1b[4;3H"
            ),
            None,
        ),
        (
            "a margin and tabs",
            "\x1b[2;4r\x1b[1;1Ha\tb\tc\r\n1\r\n2\r\n3\r\n4\r\n5".to_owned(),
            None,
        ),
        ("narrower", format!("{}\r\n$ ls", "word ".repeat(12)), Some(Size { cols: 13, rows: 6 })),
        ("wider", format!("{}\r\n$ ls", "word ".repeat(12)), Some(Size { cols: 31, rows: 6 })),
        ("wider with wide characters", format!("{wide}\r\n$ "), Some(Size { cols: 33, rows: 6 })),
        (
            "wider at a long line",
            "$ echo word word word word".to_owned(),
            Some(Size { cols: 33, rows: 6 }),
        ),
        (
            "narrower at a long line",
            "$ echo word word word word".to_owned(),
            Some(Size { cols: 11, rows: 6 }),
        ),
        ("lower", format!("{colored}$ ls"), Some(Size { cols: 20, rows: 3 })),
        ("higher", format!("{colored}$ ls"), Some(Size { cols: 20, rows: 9 })),
        (
            "higher without a history",
            "$ ls\r\na\r\n$ ".to_owned(),
            Some(Size { cols: 20, rows: 9 }),
        ),
    ];
    cases
        .iter()
        .map(|(name, input, resized)| {
            let mut terminal = terminal(library, SIZE);
            terminal.write(input.as_bytes());
            if let Some(size) = resized {
                terminal.resize(*size);
            }
            let size = terminal.size();
            let screen = terminal.screen_text();
            let snapshot = String::from_utf8(terminal.snapshot()).unwrap();
            json!({
                "name": name,
                "input": input,
                "resized": resized.map(|size| [size.cols, size.rows]),
                "size": [size.cols, size.rows],
                "snapshot": snapshot,
                "text": terminal.text(),
                "screen": screen.lines().map(str::trim_end).collect::<Vec<_>>(),
                "cursor": cursor(&mut terminal),
            })
        })
        .collect()
}

fn save_or_compare(file: &str, fixture: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    if std::env::var_os("QCC_UPDATE_FIXTURES").is_some() {
        std::fs::write(&path, fixture).unwrap();
        return;
    }
    let saved = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        saved == fixture,
        "{file} is out of date: QCC_UPDATE_FIXTURES=1 cargo test -p qcc-terminal --test fixtures"
    );
}

/// An object with each member on a line of its own.
fn object(members: &[(&str, Value)]) -> String {
    let lines: Vec<String> =
        members.iter().map(|(name, value)| format!("  \"{name}\": {value}")).collect();
    format!("{{\n{}\n}}\n", lines.join(",\n"))
}

#[test]
fn the_window_has_the_widths_of_ghostty() {
    let library = Library::load(None).expect("the library compiles");
    let mut ruler = Ruler(terminal(&library, SIZE));
    let alone = ruler.each(|char| char.to_string());
    let with = |ruler: &mut Ruler, mark: char| {
        alone.iter().copied().zip(ruler.each(|char| format!("{char}{mark}"))).collect::<Vec<_>>()
    };
    let emoji = with(&mut ruler, '\u{fe0f}');
    let toned = with(&mut ruler, '🏽');
    let fixture = object(&[
        ("zero", runs(alone.iter().map(|width| *width == 0))),
        ("two", runs(alone.iter().map(|width| *width == 2))),
        // What a variation selector makes an emoji.
        ("emoji", runs(emoji.iter().map(|widths| *widths == (1, 2)))),
        // What takes a skin tone.
        ("toned", runs(toned.iter().map(|(alone, both)| *alone > 0 && *both == 2))),
    ]);
    save_or_compare(WIDTHS, &fixture);
}

#[test]
fn the_window_draws_what_ghostty_does() {
    let library = Library::load(None).expect("the library compiles");
    let mut ruler = Ruler(terminal(&library, SIZE));
    let widths = ruler.widths(CLUSTERS.iter().map(ToString::to_string));
    let clusters: Vec<Value> =
        CLUSTERS.iter().zip(widths).map(|(text, width)| json!([text, width])).collect();
    let fixture = object(&[
        ("size", json!([SIZE.cols, SIZE.rows])),
        ("afterLetter", json!(ruler.sweep(|char| format!("a{char}")))),
        ("afterEmoji", json!(ruler.sweep(|char| format!("👩{char}")))),
        ("afterJoiner", json!(ruler.sweep(|char| format!("👩\u{200d}{char}")))),
        ("beforeLetter", json!(ruler.sweep(|char| format!("a{char}a")))),
        ("clusters", json!(clusters)),
        ("screens", json!(screens(&library))),
    ]);
    save_or_compare(SCREENS, &fixture);
}
