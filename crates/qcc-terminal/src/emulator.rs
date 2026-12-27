use crate::ghostty::{Format, Library, Mode, Vm};
use crate::{Cell, Look, Size};

/// The screen of a program: it reads what the program writes, answers its questions and
/// can be drawn on another terminal or read as text.
pub struct Emulator {
    library: Library,
    vm: Vm,
    size: Size,
    scrollback: u32,
    look: Look,
}

/// What came of the program's output.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Written {
    /// For the program: answers to what it asked the terminal.
    pub replies: Vec<u8>,
    pub title_changed: bool,
    /// The library failed on this output and the screen is empty again.
    pub lost: bool,
}

impl Emulator {
    /// # Errors
    ///
    /// When there is no memory for it.
    pub fn new(library: &Library, size: Size, scrollback: u32, look: Look) -> anyhow::Result<Self> {
        let vm = Vm::new(library, size, scrollback, &look)?;
        Ok(Self { library: library.clone(), vm, size, scrollback, look })
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn write(&mut self, bytes: &[u8]) -> Written {
        let failed = self.vm.write(bytes);
        let replies = self.vm.take_replies();
        let title_changed = self.vm.take_title_changed();
        let lost = failed.is_err();
        if let Err(error) = failed {
            self.start_over(&error);
        }
        Written { replies, title_changed, lost }
    }

    pub fn resize(&mut self, size: Size) -> Vec<u8> {
        self.size = size;
        if let Err(error) = self.vm.resize(size) {
            self.start_over(&error);
        }
        self.vm.take_replies()
    }

    /// The colors the window draws with. Returns what a program that follows the color
    /// scheme is to be told.
    pub fn set_look(&mut self, look: Look) -> Vec<u8> {
        let turned = look.scheme != self.look.scheme;
        self.look = look;
        if let Err(error) = self.vm.set_look(&self.look) {
            self.start_over(&error);
        }
        if turned && self.mode(Mode::ReportColorScheme) {
            return format!("\x1b[?997;{}n", self.look.scheme.reported()).into_bytes();
        }
        Vec::new()
    }

    pub fn mode(&mut self, mode: Mode) -> bool {
        self.vm.mode(mode).unwrap_or(false)
    }

    pub fn on_alternate_screen(&mut self) -> bool {
        self.vm.on_alternate_screen().unwrap_or(false)
    }

    /// Where the cursor stands, from 0, when a sequence that moves it there may be written
    /// to another terminal that has read the same: not inside of another sequence.
    pub fn cursor(&mut self) -> Option<Cell> {
        if self.mode(Mode::Origin) || !self.vm.continuation().ok()?.is_empty() {
            return None;
        }
        let (col, row) = self.vm.cursor().ok()?;
        Some(Cell { col, row })
    }

    /// As the program set it: any text at all.
    pub fn title(&mut self) -> String {
        self.vm.title().unwrap_or_default()
    }

    /// What makes a fresh terminal of the same size look and go on like this one.
    pub fn snapshot(&mut self) -> Vec<u8> {
        match self.draw() {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.start_over(&error);
                Vec::new()
            }
        }
    }

    fn draw(&mut self) -> anyhow::Result<Vec<u8>> {
        let mut out = Vec::new();
        // Only the active screen can be drawn: the one under a full-screen program is
        // drawn from a copy that has left the program.
        if self.vm.on_alternate_screen()? {
            let mut leave = String::new();
            for mode in [Mode::AltScreenLegacy, Mode::AltScreen, Mode::AltScreenSaveCursor] {
                if self.vm.mode(mode)? {
                    leave.push_str(&format!("\x1b[?{}l", mode as u16));
                }
            }
            let mut copy = self.vm.duplicate(&self.library)?;
            // CAN: the copy may be in the middle of a sequence.
            copy.write(b"\x18")?;
            copy.write(leave.as_bytes())?;
            out = copy.format(Format::Vt)?;
        }
        out.extend(self.vm.format(Format::Vt)?);
        if let Some(style) = self.vm.cursor_style()? {
            out.extend(format!("\x1b[{style} q").into_bytes());
        }
        out.extend(self.vm.continuation()?);
        Ok(out)
    }

    /// The scrollback and the screen as text, or the screen alone while a full-screen
    /// program has it. Lines that were wrapped are whole.
    pub fn text(&mut self) -> String {
        self.format(Format::Text)
    }

    /// The rows of the screen as they stand.
    pub fn screen_text(&mut self) -> String {
        let above = self.vm.scrollback_rows().unwrap_or(0);
        let rows = self.format(Format::Rows);
        rows.lines().skip(above).collect::<Vec<_>>().join("\n")
    }

    fn format(&mut self, format: Format) -> String {
        match self.vm.format(format) {
            Ok(text) => String::from_utf8_lossy(&text).into_owned(),
            Err(error) => {
                self.start_over(&error);
                String::new()
            }
        }
    }

    fn start_over(&mut self, error: &anyhow::Error) {
        tracing::error!(error = format!("{error:#}"), "the terminal's screen was lost");
        match Vm::new(&self.library, self.size, self.scrollback, &self.look) {
            Ok(vm) => self.vm = vm,
            Err(error) => tracing::error!(%error, "cannot make a new screen"),
        }
    }
}

impl std::fmt::Debug for Emulator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Emulator").field("size", &self.size).finish_non_exhaustive()
    }
}
