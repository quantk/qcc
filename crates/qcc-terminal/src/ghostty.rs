//! libghostty-vt as a WebAssembly module: its C API, one instance to a terminal.
//!
//! A trap (a panic of the library, or memory over the limit) spoils the instance and nothing
//! else: every call here may fail, and [`crate::Emulator`] then starts over with a new one.

use std::path::Path;

use anyhow::{Context, ensure};
use wasmtime::{
    Cache, CacheConfig, Caller, Config, Extern, Func, Instance, Memory, Module, Ref, Store,
    StoreLimits, StoreLimitsBuilder, WasmParams, WasmResults,
};

use crate::{Look, Rgb, Scheme, Size};

const LIBRARY: &[u8] = include_bytes!("../vendor/ghostty-vt-1.1.0.wasm");

const MEMORY_LIMIT: usize = 256 << 20;
const SCROLLBACK_MAX_BYTES: u32 = 16 << 20;
/// Of an escape sequence the program has not finished. What is longer (a picture, a
/// clipboard) is cut short on the screens of those who come in the middle of it.
const CONTINUATION_MAX_BYTES: u32 = 256 << 10;
const WRITE_CHUNK: usize = 64 << 10;
const PALETTE: usize = 256;

// Values of the C API's enums (`vendor/README.md` says where they come from).
const SUCCESS: i32 = 0;
const NO_VALUE: i32 = -4;

#[derive(Clone, Copy)]
enum Opt {
    WritePty = 2,
    XtVersion = 5,
    TitleChanged = 6,
    ColorScheme = 8,
    ColorForeground = 12,
    ColorBackground = 13,
    ColorCursor = 14,
    ColorPalette = 15,
    ScrollbackMaxBytes = 28,
    ScrollbackMaxLines = 29,
    ContinuationMaxBytes = 32,
    ModeDefault = 34,
}

#[derive(Clone, Copy)]
enum Data {
    CursorX = 3,
    CursorY = 4,
    ActiveScreen = 6,
    Title = 12,
    ScrollbackRows = 15,
    Mode = 37,
}

const FORMAT_EMIT: i32 = 1;
const FORMAT_UNWRAP: i32 = 2;
const FORMAT_TRIM: i32 = 3;
const FORMAT_EXTRAS: i32 = 5;
const RENDER_CURSOR_STYLE: i32 = 10;
const RENDER_CURSOR_BLINKING: i32 = 12;

/// Every extra but the palette, which stays the window's, the working directory, which no
/// one asks for, and the Kitty keyboard, which xterm.js does not speak.
const EXTRAS: u32 = 0xFFF & !(1 << 0) & !(1 << 4) & !(1 << 10);

/// A DEC private mode by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    CursorKeys = 1,
    Origin = 6,
    Wraparound = 7,
    AltScreenLegacy = 47,
    AltScreen = 1047,
    AltScreenSaveCursor = 1049,
    BracketedPaste = 2004,
    GraphemeCluster = 2027,
    ReportColorScheme = 2031,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    /// Lines as the program wrote them, without the spaces at their ends.
    Text,
    /// Rows as they stand on the screen.
    Rows,
    /// Escape sequences that draw the same on another terminal.
    Vt,
}

/// The compiled library, shared by all terminals.
#[derive(Clone)]
pub struct Library(Module);

impl Library {
    /// Compiling takes about 0.1 s; with a cache only the first time.
    ///
    /// # Errors
    ///
    /// When this machine cannot run WebAssembly.
    pub fn load(cache_dir: Option<&Path>) -> anyhow::Result<Self> {
        let mut config = Config::new();
        if let Some(dir) = cache_dir {
            let mut cache = CacheConfig::new();
            cache.with_directory(dir);
            match Cache::new(cache) {
                Ok(cache) => {
                    config.cache(Some(cache));
                }
                Err(error) => tracing::warn!(%error, "compiling the terminal without a cache"),
            }
        }
        let engine = wasmtime::Engine::new(&config)?;
        let module = Module::new(&engine, LIBRARY)?;
        Ok(Self(module))
    }
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Library")
    }
}

/// What the library asks of us while it reads the program's output.
struct Host {
    limits: StoreLimits,
    replies: Vec<u8>,
    title_changed: bool,
    scheme: Scheme,
    /// A `GhosttyString` in the instance's memory: what we call ourselves.
    version: (u32, u32),
}

/// One terminal of the library in an instance of its own.
pub(crate) struct Vm {
    store: Store<Host>,
    instance: Instance,
    memory: Memory,
    terminal: i32,
    /// Room for out-parameters and small options.
    scratch: i32,
    input: i32,
}

const SCRATCH: i32 = 1024;

impl Vm {
    pub(crate) fn new(
        library: &Library,
        size: Size,
        scrollback: u32,
        look: &Look,
    ) -> anyhow::Result<Self> {
        let mut vm = Self::instantiate(library)?;
        let created: i32 = vm.call(
            "ghostty_terminal_new",
            (0, vm.scratch, i32::from(size.cols), i32::from(size.rows)),
        )?;
        ensure!(created == SUCCESS, "ghostty_terminal_new: {created}");
        vm.terminal = vm.read_i32(vm.scratch)?;
        vm.set_u32(Opt::ScrollbackMaxBytes, SCROLLBACK_MAX_BYTES)?;
        vm.set_u32(Opt::ScrollbackMaxLines, scrollback)?;
        vm.prepare(look)?;
        Ok(vm)
    }

    fn instantiate(library: &Library) -> anyhow::Result<Self> {
        let host = Host {
            limits: StoreLimitsBuilder::new().memory_size(MEMORY_LIMIT).build(),
            replies: Vec::new(),
            title_changed: false,
            scheme: Scheme::Dark,
            version: (0, 0),
        };
        let mut store = Store::new(library.0.engine(), host);
        store.limiter(|host| &mut host.limits);
        let instance = Instance::new(&mut store, &library.0, &[])?;
        let memory = instance.get_memory(&mut store, "memory").context("no memory")?;
        let mut vm = Self { store, instance, memory, terminal: 0, scratch: 0, input: 0 };
        vm.scratch = vm.alloc(SCRATCH)?;
        vm.input = vm.alloc(WRITE_CHUNK as i32)?;
        Ok(vm)
    }

    /// What a terminal needs however it was made.
    fn prepare(&mut self, look: &Look) -> anyhow::Result<()> {
        self.set_u32(Opt::ContinuationMaxBytes, CONTINUATION_MAX_BYTES)?;
        // The window counts a cluster of characters as one, too; a reset keeps it.
        let mode = u32::from(Mode::GraphemeCluster as u16) | 1 << 16;
        self.set_u32(Opt::ModeDefault, mode)?;
        self.set_callbacks()?;
        self.set_look(look)
    }

    fn set_callbacks(&mut self) -> anyhow::Result<()> {
        let name = concat!("qcc ", env!("CARGO_PKG_VERSION")).as_bytes();
        let at = self.alloc(name.len() as i32)?;
        self.write_at(at, name)?;
        self.store.data_mut().version = (at as u32, name.len() as u32);

        let write_pty = Func::wrap(
            &mut self.store,
            |mut caller: Caller<'_, Host>, _: i32, _: i32, at: i32, len: i32| {
                let reply = bytes_of(&mut caller, at, len);
                if may_reply(&reply) {
                    caller.data_mut().replies.extend_from_slice(&reply);
                }
            },
        );
        let title_changed =
            Func::wrap(&mut self.store, |mut caller: Caller<'_, Host>, _: i32, _: i32| {
                caller.data_mut().title_changed = true;
            });
        let color_scheme = Func::wrap(
            &mut self.store,
            |mut caller: Caller<'_, Host>, _: i32, _: i32, out: i32| -> i32 {
                let scheme = i32::from(caller.data().scheme == Scheme::Dark);
                i32::from(put(&mut caller, out, &scheme.to_le_bytes()))
            },
        );
        // A struct is returned through a pointer that comes first.
        let version = Func::wrap(
            &mut self.store,
            |mut caller: Caller<'_, Host>, out: i32, _: i32, _: i32| {
                let (at, len) = caller.data().version;
                let string = [at.to_le_bytes(), len.to_le_bytes()].concat();
                put(&mut caller, out, &string);
            },
        );
        for (option, callback) in [
            (Opt::WritePty, write_pty),
            (Opt::TitleChanged, title_changed),
            (Opt::ColorScheme, color_scheme),
            (Opt::XtVersion, version),
        ] {
            let table = self
                .instance
                .get_table(&mut self.store, "__indirect_function_table")
                .context("no function table")?;
            let index = table.grow(&mut self.store, 1, Ref::Func(Some(callback)))?;
            self.set(option, index as i32)?;
        }
        Ok(())
    }

    pub(crate) fn set_look(&mut self, look: &Look) -> anyhow::Result<()> {
        self.store.data_mut().scheme = look.scheme;
        for (option, color) in [
            (Opt::ColorForeground, look.foreground),
            (Opt::ColorBackground, look.background),
            (Opt::ColorCursor, look.cursor),
        ] {
            let Rgb(rgb) = color;
            self.write_at(self.scratch, &rgb)?;
            self.set(option, self.scratch)?;
        }
        let _: () = self.call("ghostty_color_palette_default", self.scratch)?;
        let ansi: Vec<u8> = look.ansi.iter().flat_map(|Rgb(rgb)| *rgb).collect();
        debug_assert!(ansi.len() <= PALETTE * 3 && PALETTE * 3 <= SCRATCH as usize);
        self.write_at(self.scratch, &ansi)?;
        self.set(Opt::ColorPalette, self.scratch)
    }

    /// Replies are left for [`Vm::take_replies`].
    pub(crate) fn write(&mut self, bytes: &[u8]) -> anyhow::Result<()> {
        for chunk in bytes.chunks(WRITE_CHUNK) {
            self.write_at(self.input, chunk)?;
            let _: () = self.call(
                "ghostty_terminal_vt_write",
                (self.terminal, self.input, chunk.len() as i32),
            )?;
        }
        Ok(())
    }

    pub(crate) fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.store.data_mut().replies)
    }

    pub(crate) fn take_title_changed(&mut self) -> bool {
        std::mem::take(&mut self.store.data_mut().title_changed)
    }

    pub(crate) fn resize(&mut self, size: Size) -> anyhow::Result<()> {
        let (cols, rows) = (i32::from(size.cols), i32::from(size.rows));
        let result: i32 =
            self.call("ghostty_terminal_resize", (self.terminal, cols, rows, 0, 0))?;
        ensure!(result == SUCCESS, "ghostty_terminal_resize: {result}");
        Ok(())
    }

    pub(crate) fn mode(&mut self, mode: Mode) -> anyhow::Result<bool> {
        self.write_at(self.scratch, &u32::from(mode as u16).to_le_bytes())?;
        self.get(Data::Mode)?;
        Ok(self.read(self.scratch + 2, 1)?[0] != 0)
    }

    pub(crate) fn on_alternate_screen(&mut self) -> anyhow::Result<bool> {
        self.get(Data::ActiveScreen)?;
        Ok(self.read_i32(self.scratch)? != 0)
    }

    /// Column and row on the screen, from 0.
    pub(crate) fn cursor(&mut self) -> anyhow::Result<(u16, u16)> {
        let mut at = [0u16; 2];
        for (to, data) in at.iter_mut().zip([Data::CursorX, Data::CursorY]) {
            self.get(data)?;
            *to = (self.read_i32(self.scratch)? & 0xffff) as u16;
        }
        Ok((at[0], at[1]))
    }

    pub(crate) fn scrollback_rows(&mut self) -> anyhow::Result<usize> {
        self.get(Data::ScrollbackRows)?;
        Ok(self.read_i32(self.scratch)? as usize)
    }

    pub(crate) fn title(&mut self) -> anyhow::Result<String> {
        self.get(Data::Title)?;
        let (at, len) = (self.read_i32(self.scratch)?, self.read_i32(self.scratch + 4)?);
        Ok(String::from_utf8_lossy(&self.read(at, len)?).into_owned())
    }

    /// The parameter of DECSCUSR for the cursor as it is, None for the one a terminal
    /// starts with.
    pub(crate) fn cursor_style(&mut self) -> anyhow::Result<Option<u8>> {
        let made: i32 = self.call("ghostty_render_state_new", (0, self.scratch))?;
        ensure!(made == SUCCESS, "ghostty_render_state_new: {made}");
        let state = self.read_i32(self.scratch)?;
        let _: i32 = self.call("ghostty_render_state_update", (state, self.terminal))?;
        let get = (state, RENDER_CURSOR_STYLE, self.scratch);
        let _: i32 = self.call("ghostty_render_state_get", get)?;
        let style = self.read_i32(self.scratch)?;
        let get = (state, RENDER_CURSOR_BLINKING, self.scratch);
        let _: i32 = self.call("ghostty_render_state_get", get)?;
        let blinking = self.read(self.scratch, 1)?[0];
        let _: () = self.call("ghostty_render_state_free", state)?;
        // Bar, block, underline.
        let steady = match style {
            0 => 6,
            1 if blinking == 0 => return Ok(None),
            1 => 2,
            2 => 4,
            _ => return Ok(None),
        };
        Ok(Some(steady - blinking.min(1)))
    }

    pub(crate) fn format(&mut self, format: Format) -> anyhow::Result<Vec<u8>> {
        let made: i32 =
            self.call("ghostty_formatter_terminal_new", (0, self.scratch, self.terminal))?;
        ensure!(made == SUCCESS, "ghostty_formatter_terminal_new: {made}");
        let formatter = self.read_i32(self.scratch)?;
        let vt = format == Format::Vt;
        let unwrap = match format {
            Format::Text => true,
            Format::Rows => false,
            // A long line drawn whole is wrapped again only by a terminal that wraps.
            Format::Vt => self.mode(Mode::Wraparound)?,
        };
        for (option, value) in [
            (FORMAT_EMIT, u32::from(vt)),
            (FORMAT_UNWRAP, u32::from(unwrap)),
            (FORMAT_TRIM, u32::from(!vt)),
            (FORMAT_EXTRAS, EXTRAS),
        ] {
            self.write_at(self.scratch, &value.to_le_bytes())?;
            let set: i32 = self.call("ghostty_formatter_set", (formatter, option, self.scratch))?;
            ensure!(set == SUCCESS, "ghostty_formatter_set {option}: {set}");
        }
        let written: i32 = self.call(
            "ghostty_formatter_format_alloc",
            (formatter, 0, self.scratch, self.scratch + 4),
        )?;
        ensure!(written == SUCCESS, "ghostty_formatter_format_alloc: {written}");
        let output = self.take_allocated()?;
        let _: () = self.call("ghostty_formatter_free", formatter)?;
        Ok(output)
    }

    /// The start of a sequence or a character whose end has not come yet.
    pub(crate) fn continuation(&mut self) -> anyhow::Result<Vec<u8>> {
        let result: i32 = self.call(
            "ghostty_terminal_continuation_alloc",
            (self.terminal, 0, self.scratch, self.scratch + 4),
        )?;
        if result != SUCCESS {
            return Ok(Vec::new());
        }
        self.take_allocated()
    }

    /// A copy of the terminal in an instance of its own, so that what the copy takes is
    /// given back: the memory of an instance only grows.
    pub(crate) fn duplicate(&mut self, library: &Library) -> anyhow::Result<Self> {
        let encoded: i32 = self.call(
            "ghostty_snapshot_encode_alloc",
            (self.terminal, 0, self.scratch, self.scratch + 4),
        )?;
        ensure!(encoded == SUCCESS, "ghostty_snapshot_encode_alloc: {encoded}");
        let snapshot = self.take_allocated()?;
        let mut copy = Self::instantiate(library)?;
        let at = copy.alloc(snapshot.len() as i32)?;
        copy.write_at(at, &snapshot)?;
        let made: i32 = copy.call(
            "ghostty_snapshot_decoder_new_buf",
            (0, copy.scratch, at, snapshot.len() as i32),
        )?;
        ensure!(made == SUCCESS, "ghostty_snapshot_decoder_new_buf: {made}");
        let decoder = copy.read_i32(copy.scratch)?;
        copy.write_at(copy.scratch, &0i32.to_le_bytes())?;
        let decoded: i32 = copy.call("ghostty_snapshot_decoder_decode", (decoder, copy.scratch))?;
        ensure!(decoded == SUCCESS, "ghostty_snapshot_decoder_decode: {decoded}");
        copy.terminal = copy.read_i32(copy.scratch)?;
        Ok(copy)
    }

    /// The bytes an allocating call left behind the pointer and length in `scratch`.
    fn take_allocated(&mut self) -> anyhow::Result<Vec<u8>> {
        let (at, len) = (self.read_i32(self.scratch)?, self.read_i32(self.scratch + 4)?);
        let bytes = self.read(at, len)?;
        let _: () = self.call("ghostty_free", (0, at, len))?;
        Ok(bytes)
    }

    fn set_u32(&mut self, option: Opt, value: u32) -> anyhow::Result<()> {
        self.write_at(self.scratch, &value.to_le_bytes())?;
        self.set(option, self.scratch)
    }

    fn set(&mut self, option: Opt, value: i32) -> anyhow::Result<()> {
        let result: i32 =
            self.call("ghostty_terminal_set", (self.terminal, option as i32, value))?;
        ensure!(result == SUCCESS, "ghostty_terminal_set {}: {result}", option as i32);
        Ok(())
    }

    /// Into `scratch`.
    fn get(&mut self, data: Data) -> anyhow::Result<()> {
        let result: i32 =
            self.call("ghostty_terminal_get", (self.terminal, data as i32, self.scratch))?;
        ensure!(
            result == SUCCESS || result == NO_VALUE,
            "ghostty_terminal_get {}: {result}",
            data as i32
        );
        Ok(())
    }

    fn alloc(&mut self, len: i32) -> anyhow::Result<i32> {
        let at: i32 = self.call("ghostty_wasm_alloc", len)?;
        ensure!(at != 0, "no memory for {len} bytes");
        Ok(at)
    }

    fn call<P: WasmParams, R: WasmResults>(&mut self, name: &str, params: P) -> anyhow::Result<R> {
        let function = self.instance.get_typed_func::<P, R>(&mut self.store, name)?;
        function.call(&mut self.store, params).map_err(anyhow::Error::from).context(name.to_owned())
    }

    fn write_at(&mut self, at: i32, bytes: &[u8]) -> anyhow::Result<()> {
        self.memory.write(&mut self.store, at as u32 as usize, bytes)?;
        Ok(())
    }

    fn read(&self, at: i32, len: i32) -> anyhow::Result<Vec<u8>> {
        let (at, len) = (at as u32 as usize, len as u32 as usize);
        let bytes = self.memory.data(&self.store).get(at..at + len);
        Ok(bytes.context("a pointer out of memory")?.to_vec())
    }

    fn read_i32(&self, at: i32) -> anyhow::Result<i32> {
        let bytes = self.read(at, 4)?;
        Ok(i32::from_le_bytes(bytes.try_into().expect("four bytes were read")))
    }
}

fn bytes_of(caller: &mut Caller<'_, Host>, at: i32, len: i32) -> Vec<u8> {
    let Some(memory) = caller.get_export("memory").and_then(Extern::into_memory) else {
        return Vec::new();
    };
    let (at, len) = (at as u32 as usize, len as u32 as usize);
    memory.data(&caller).get(at..at + len).map(<[u8]>::to_vec).unwrap_or_default()
}

fn put(caller: &mut Caller<'_, Host>, at: i32, bytes: &[u8]) -> bool {
    let memory = caller.get_export("memory").and_then(Extern::into_memory);
    memory.is_some_and(|memory| memory.write(caller, at as u32 as usize, bytes).is_ok())
}

/// The answer to `CSI ? u` would promise the Kitty keyboard protocol, and the window's
/// xterm.js sends keys the old way.
fn may_reply(reply: &[u8]) -> bool {
    !(reply.starts_with(b"\x1b[?") && reply.ends_with(b"u"))
}
