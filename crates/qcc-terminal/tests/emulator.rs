use std::sync::OnceLock;

use qcc_terminal::{Emulator, Library, Look, Mode, Scheme, Size};

const SIZE: Size = Size { cols: 40, rows: 10 };

fn library() -> &'static Library {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    LIBRARY.get_or_init(|| Library::load(None).expect("the library compiles"))
}

fn terminal() -> Emulator {
    Emulator::new(library(), SIZE, 1000, Look::default()).unwrap()
}

fn restored(from: &mut Emulator) -> Emulator {
    let snapshot = from.snapshot();
    let mut to = Emulator::new(library(), from.size(), 1000, Look::default()).unwrap();
    assert_eq!(to.write(&snapshot).replies, b"", "a snapshot asks nothing");
    to
}

/// Where the cursor stands, by the terminal's own report.
fn cursor(terminal: &mut Emulator) -> String {
    String::from_utf8(terminal.write(b"\x1b[6n").replies).unwrap()
}

#[test]
fn a_snapshot_makes_the_same_terminal() {
    let mut first = terminal();
    for line in 0..50 {
        first.write(format!("line {line} \x1b[3{}mcolor\x1b[0m\r\n", line % 8).as_bytes());
    }
    first.write("a long line ".repeat(10).as_bytes());
    first.write(b"\x1b[?2004h\x1b[?1h\x1b[3;5H\x1b[5 qhere");
    let mut second = restored(&mut first);
    assert_eq!(second.text(), first.text());
    assert_eq!(second.screen_text(), first.screen_text());
    assert_eq!(cursor(&mut second), cursor(&mut first));
    assert!(second.mode(Mode::BracketedPaste) && second.mode(Mode::CursorKeys));
    assert_eq!(second.snapshot(), first.snapshot());
}

#[test]
fn a_snapshot_keeps_the_screen_under_a_full_screen_program() {
    for (enter, leave) in [("1049", "1049"), ("1047", "1047"), ("47", "47")] {
        let mut first = terminal();
        for line in 0..30 {
            first.write(format!("shell {line}\r\n").as_bytes());
        }
        first.write(b"$ vim");
        let shell = first.text();
        first.write(format!("\x1b[?{enter}h\x1b[2J\x1b[H~ the editor\x1b[4;7H").as_bytes());
        let mut second = restored(&mut first);
        assert!(second.on_alternate_screen(), "{enter}");
        assert_eq!(second.text(), first.text(), "{enter}");
        assert_eq!(cursor(&mut second), cursor(&mut first), "{enter}");
        for terminal in [&mut first, &mut second] {
            terminal.write(format!("\x1b[?{leave}l").as_bytes());
            assert!(!terminal.on_alternate_screen());
            assert_eq!(terminal.text(), shell, "{enter}");
        }
        assert_eq!(cursor(&mut second), cursor(&mut first), "{enter}");
    }
}

#[test]
fn a_snapshot_in_the_middle_of_a_sequence_goes_on_from_there() {
    let whole = "ab\x1b[31;1mred\x1b[0m \u{1F600}é\x1b]0;title\x07 end\x1b[2;3Hx";
    for cut in 0..whole.len() {
        let mut first = terminal();
        first.write(&whole.as_bytes()[..cut]);
        let mut second = restored(&mut first);
        for terminal in [&mut first, &mut second] {
            terminal.write(&whole.as_bytes()[cut..]);
        }
        assert_eq!(second.snapshot(), first.snapshot(), "cut at {cut}");
        assert_eq!(second.text(), first.text(), "cut at {cut}");
    }
}

#[test]
fn a_snapshot_leaves_the_palette_to_the_window() {
    let mut first = terminal();
    first.write(b"\x1b]4;1;rgb:12/34/56\x07\x1b]11;#abcdef\x07text");
    let snapshot = String::from_utf8(first.snapshot()).unwrap();
    assert!(!snapshot.contains("\x1b]4;"), "{snapshot:?}");
    assert!(!snapshot.contains("\x1b]11;"), "{snapshot:?}");
}

#[test]
fn it_answers_what_programs_ask() {
    let mut terminal = terminal();
    let mut ask =
        |query: &str| String::from_utf8(terminal.write(query.as_bytes()).replies).unwrap();
    assert_eq!(ask("\x1b[c"), "\x1b[?62;22c");
    assert_eq!(ask("\x1b[6n"), "\x1b[1;1R");
    assert_eq!(ask("\x1b[?996n"), "\x1b[?997;1n");
    assert_eq!(ask("\x1b]11;?\x07"), "\x1b]11;rgb:0000/0000/0000\x07");
    assert_eq!(ask("\x1b]4;1;?\x07"), "\x1b]4;1;rgb:cdcd/0000/0000\x07");
    assert!(ask("\x1b[>q").contains("qcc"));
    assert_eq!(ask("\x1b[?u"), "", "the window does not speak the Kitty keyboard protocol");
    assert_eq!(ask("\x1b[21t"), "", "a title is not typed back");
    assert_eq!(ask("\x1b]52;c;?\x07"), "", "nor is the clipboard");
}

#[test]
fn a_program_that_follows_the_colors_hears_of_a_change() {
    let mut terminal = terminal();
    let light = Look { scheme: Scheme::Light, ..Look::default() };
    assert_eq!(terminal.set_look(light.clone()), b"");
    terminal.set_look(Look::default());
    terminal.write(b"\x1b[?2031h");
    assert_eq!(terminal.set_look(light), b"\x1b[?997;2n");
}

#[test]
fn text_is_what_the_program_wrote() {
    let mut terminal = terminal();
    terminal.write(b"10%\r20%\r100%\r\n\x1b[31mred\x1b[0m  \r\n");
    let long = "word ".repeat(20);
    terminal.write(long.as_bytes());
    assert_eq!(terminal.text(), format!("100%\nred\n{}", long.trim_end()));
    assert!(terminal.write(b"\x1b]2;hello\x07").title_changed);
    assert_eq!(terminal.title(), "hello");
}
