//! Ties the window, GPU state, terminal sessions (one per tab), the
//! renderers and the egui sidebar together behind winit's
//! `ApplicationHandler`.
//!
//! Screen layout, left to right: the sidebar (`ui::sidebar`, optional),
//! then the console column -- tab bar on top (`render::tab_bar`), the
//! active tab's panes below it, each a terminal grid of its own laid out by
//! `panes` (or, in the settings tab, egui's settings page).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event as TermEvent, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::Term;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{NamedColor, Processor, Rgb};
use arboard::Clipboard;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey};
#[cfg(unix)]
use winit::platform::startup_notify::{EventLoopExtStartupNotify, WindowAttributesExtStartupNotify, reset_activation_token_env};
#[cfg(unix)]
use winit::platform::wayland::WindowAttributesExtWayland;
#[cfg(unix)]
use winit::platform::x11::WindowAttributesExtX11;
use winit::window::{CursorIcon, Icon, ResizeDirection, UserAttentionType, Window, WindowId};

/// Wayland app_id and X11 WM_CLASS; a desktop entry named
/// `terminaal.desktop` gets matched to the window through it.
#[cfg(unix)]
const APP_ID: &str = "terminaal";

/// Window icon for X11 (`_NET_WM_ICON`), RGBA. Wayland has no window-icon
/// request in winit; there the compositor takes the icon from
/// `terminaal.desktop` (installed by `install.sh`).
const ICON_PNG: &[u8] = include_bytes!("../assets/terminaal_icon_128.png");

fn window_icon() -> Option<Icon> {
    let decode = || -> Result<Icon, Box<dyn std::error::Error>> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(ICON_PNG));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info()?;
        let mut rgba = vec![0; reader.output_buffer_size().ok_or("icon too large")?];
        let info = reader.next_frame(&mut rgba)?;
        rgba.truncate(info.buffer_size());
        Ok(Icon::from_rgba(rgba, info.width, info.height)?)
    };
    decode().inspect_err(|e| log::warn!("window icon: {e}")).ok()
}

/// The drop-down window without a layer shell: the monitor's width,
/// `percent` of its height.
fn dropdown_size(monitor: &winit::monitor::MonitorHandle, percent: f32) -> PhysicalSize<u32> {
    let size = monitor.size();
    let height = (f64::from(size.height) * f64::from(percent) / 100.0).round() as u32;
    PhysicalSize::new(size.width, height.max(1))
}

use crate::Cli;
use crate::commands::{System, Target};
use crate::config::{self, ClipboardRead, Config, FontSlot, Setting};
use crate::i18n::{self, t};
use crate::gpu::GpuState;
use crate::quake::layer::{Layer, LayerEvent};
use crate::window::{AppWindow, LayerWindow};
use crate::input::{self, KeyInput};
use crate::panes::{self, Axis, Direction, Divider};
use crate::render::grid::{self, CursorStyle, GridText, PaneText};
use crate::render::palette::{to_linear, Palette};
use crate::render::quad::{QuadInstance, QuadRenderer};
use crate::render::scrollbar::{self, Scrollbar};
use crate::render::search_bar::{SearchBar, SearchBarView};
use crate::render::tab_bar::{self, Activity, TabBar, TabBarHit, TabBarLayout, TabLook};
use crate::render::text::{CellMetrics, FontFamilies, TextRendererState};
use crate::render::window_buttons::{self, ButtonsLayout, ButtonsState, WindowButton, WindowButtons};
use crate::theme::wallpaper::Backdrop;
use crate::theme::{Source, TerminalColors, Theme, Themes};
use crate::ui::theme::FontFace;
use crate::blur::Blur;
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use crate::shells::{self, launch, InstalledShell, ShellKind};
use crate::shortcuts::{Action, KeyCombo, Keymap};
use crate::session::{self, SavedPane, SavedTab, Session};
use crate::ssh::install_key::KeyToInstall;
use crate::ssh::{Catalog, SshTarget};
use crate::tn5250::Tn5250Target;
use crate::render::label::{Labels, Rect as LabelRect};
use crate::terminal::integration::{self, ShellEvent};
use crate::render::image::{ImageDraw, ImageRenderer};
use crate::terminal::graphics::{self, SharedGraphics};
use crate::terminal::{hints, links, prompts, vi};
use crate::terminal::search::Search;
use crate::terminal::session::TermOptions;
use crate::terminal::{EventProxyListener, GridSize, TerminalSession};
use crate::sftp::edit::EditAction;
use crate::sftp::session::{Command as SftpCommand, Remote};
use crate::sftp::sync::SyncPair;
use crate::ssh::connection::Opener;
use crate::ui::command_palette::{self, CommandPalette};
use crate::ui::context_menu::{ContextMenu, MenuAction};
use crate::ui::paste_warning::{self, PasteWarning};
use crate::ui::clipboard_request::{self, ClipboardPrompt};
use crate::ui::update_dialog::{self, UpdateDialog};
use crate::update;
use crate::ui::files_panel::{FilesAction, FilesPanel, FilesView};
use crate::ui::settings_panel::{SettingsPanel, SettingsView, Transparency};
use crate::ui::sidebar::{Sidebar, SidebarAction, TabForwards};
use crate::ui::ssh_panel::{InstallRequest, LoginRef};
use crate::ui::splash::{self, Splash, SplashFrames};
use crate::ui::UiLayer;

/// A splash decoded later than this after startup is skipped: by then the
/// shell is up and the user may already be reading or typing.
const SPLASH_MAX_WAIT: Duration = Duration::from_millis(750);

/// Startup commands (`snippets::Autorun`) go in once the shell has been
/// quiet this long after its first output -- for shells that don't mark
/// their prompt.
const STARTUP_QUIET: Duration = Duration::from_millis(500);
/// ... or after this long without any output, or without the prompt mark
/// a shell with integration was expected to send.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(8);

/// The session is written this long after the first change since the last
/// write -- a divider being dragged or tabs flicked through shouldn't mean
/// a write each.
const SESSION_SAVE_DELAY: Duration = Duration::from_secs(2);

/// Events routed through winit's event loop from other threads -- one
/// PTY-reader thread per pane, all feeding the same `EventLoopProxy`. The
/// `usize` is the originating pane's id (see `terminal::listener`).
#[derive(Debug)]
pub enum UserEvent {
    Terminal(usize, TermEvent),
    /// The splash animation finished decoding (`ui::splash`).
    SplashReady(Result<SplashFrames, String>),
    /// The desktop's theme changed: COSMIC's (`theme::cosmic::watch`) or
    /// Windows' mode or accent colour (`theme::windows::watch`).
    DesktopThemeChanged,
    /// COSMIC shows another wallpaper (`theme::wallpaper::watch`).
    WallpaperChanged,
    /// How bright the wallpaper is, as looked at when asked for the
    /// `asked`th time (`AppState::measure_wallpaper`).
    Wallpaper { asked: u64, backdrop: Option<Backdrop> },
    /// A pane's shell said something about itself (`terminal::integration`).
    Shell(usize, ShellEvent),
    /// A files tab's SFTP session has something new to show.
    Files,
    /// A background sync session (`SyncJob`) has something new to show.
    Sync,
    /// `terminaal --quake` ran again: show or hide the drop-down window.
    QuakeToggle,
    /// What GitHub said about releases (`crate::update::check`); `manual`
    /// when asked for in the settings rather than at start.
    UpdateChecked { result: Result<Option<update::Release>, String>, manual: bool },
    /// Downloading and putting a new binary in place is done.
    UpdateInstalled(Result<update::Installed, update::InstallError>),
}

pub struct App {
    proxy: EventLoopProxy<UserEvent>,
    config: Config,
    /// What the command line asked the first tab to be (`main.rs`).
    cli: Cli,
    /// This is the drop-down Terminaal (`--quake`), toggled over this.
    quake: Option<crate::quake::Toggle>,
    state: Option<AppState>,
}

impl App {
    pub fn new(
        proxy: EventLoopProxy<UserEvent>,
        config: Config,
        cli: Cli,
        quake: Option<crate::quake::Toggle>,
    ) -> Self {
        Self { proxy, config, cli, quake, state: None }
    }
}

/// One tab: terminals in split panes, or the settings page. Rendering
/// resources (window, GPU, font/text state, quad renderer) live once on
/// `AppState` and are shared -- only the active tab's panes are ever built
/// into `AppState::quads`/`grid_text` on a given redraw.
struct Tab {
    content: TabContent,
}

enum TabContent {
    Terminals(Panes),
    /// The settings page (`ui::settings_panel`), drawn by egui where the
    /// grid would be. At most one tab has it.
    Settings { title: String },
    /// The files of an SSH connection (`ui::files_panel`), drawn by egui
    /// like the settings.
    Files(Box<FilesTab>),
}

/// A host's live synced folders (`sftp::sync`): an SFTP session of their
/// own, without a tab, while a terminal is logged in to the host. One per
/// login; a new terminal of that login takes over when its own is gone.
struct SyncJob {
    login: (String, u16, String),
    /// The host's name in the sidebar: its pairs come from there.
    host_name: String,
    /// `user@host`, for the records.
    label: String,
    /// The pane whose connection it uses.
    pane: usize,
    /// The live pairs it was given.
    pairs: Vec<SyncPair>,
    remote: Remote,
}

/// A files tab: an SFTP session over the connection of one SSH pane.
struct FilesTab {
    /// The pane whose connection it uses; sudo commands run in its terminal.
    pane: usize,
    /// The host's name in the sidebar, for the session.
    host_name: String,
    /// Host, port and user: another terminal connected with these can take
    /// over once the pane is gone.
    login: (String, u16, String),
    /// `user@host`.
    label: String,
    /// The pairs it syncs on opening (the host's not live ones).
    syncs: Vec<SyncPair>,
    remote: Remote,
    panel: FilesPanel,
    /// As shown: marked while an edit needs the user.
    title: String,
    /// It needed the user last time the title was made.
    attention: bool,
}

impl FilesTab {
    /// Make the title from the session's state; `true` when an edit just
    /// started to need the user.
    fn refresh_title(&mut self) -> bool {
        let attention = FilesPanel::needs_attention(&self.remote.state());
        let title = if attention { t!("files-tab-attention", host = &self.label) } else { t!("files-tab", host = &self.label) };
        self.title = title;
        let started = attention && !self.attention;
        self.attention = attention;
        started
    }
}

impl Tab {
    fn panes(&self) -> Option<&Panes> {
        match &self.content {
            TabContent::Terminals(panes) => Some(panes),
            TabContent::Settings { .. } | TabContent::Files(_) => None,
        }
    }

    fn panes_mut(&mut self) -> Option<&mut Panes> {
        match &mut self.content {
            TabContent::Terminals(panes) => Some(panes),
            TabContent::Settings { .. } | TabContent::Files(_) => None,
        }
    }

    /// The pane with the keyboard; `None` for the settings tab.
    fn focused(&self) -> Option<&Pane> {
        self.panes().map(Panes::focused)
    }

    fn is_settings(&self) -> bool {
        matches!(self.content, TabContent::Settings { .. })
    }

    /// Only puts a key on a server: nothing to keep in the session or to
    /// open again -- that would be a login to the host.
    fn installs_key(&self) -> bool {
        self.panes().is_some_and(|panes| panes.panes.iter().all(|pane| pane.key_install.is_some()))
    }

    /// egui draws the whole page below the tab bar: settings or files.
    fn is_page(&self) -> bool {
        !matches!(self.content, TabContent::Terminals(_))
    }

    fn files(&self) -> Option<&FilesTab> {
        match &self.content {
            TabContent::Files(files) => Some(files),
            _ => None,
        }
    }

    /// As shown in the tab bar: the focused pane's title.
    fn title(&self) -> &str {
        match &self.content {
            TabContent::Terminals(panes) => &panes.focused().title,
            TabContent::Settings { title } => title,
            TabContent::Files(files) => &files.title,
        }
    }

    /// One of its terminals takes part in the broadcast.
    fn broadcast(&self) -> bool {
        self.panes().is_some_and(|panes| panes.panes.iter().any(|pane| pane.broadcast))
    }

    /// How the tab bar draws it.
    fn look(&self) -> TabLook<'_> {
        let panes = self.panes();
        TabLook {
            title: self.title(),
            broadcast: self.broadcast(),
            // The focused terminal's color, else any other's: a split with
            // a marked host in it is marked too.
            accent: panes.and_then(|panes| {
                std::iter::once(panes.focused()).chain(&panes.panes).find_map(|pane| pane.look.accent)
            }),
            background: panes
                .and_then(|panes| panes.focused().look.palette.as_ref())
                .map(|palette| palette.named(NamedColor::Background)),
            activity: panes.and_then(|panes| panes.panes.iter().filter_map(|pane| pane.activity.mark()).min()),
        }
    }
}

/// A tab's terminals and how they share its area.
struct Panes {
    layout: panes::Node,
    panes: Vec<Pane>,
    /// Id of the pane with the keyboard.
    focus: usize,
    /// Only the focused pane is shown, over the whole tab.
    zoomed: bool,
}

impl Panes {
    fn new(pane: Pane) -> Self {
        Self { layout: panes::Node::Leaf(pane.id), focus: pane.id, panes: vec![pane], zoomed: false }
    }

    fn focused(&self) -> &Pane {
        self.panes.iter().find(|pane| pane.id == self.focus).unwrap_or(&self.panes[0])
    }

    fn focused_mut(&mut self) -> &mut Pane {
        let idx = self.panes.iter().position(|pane| pane.id == self.focus).unwrap_or(0);
        &mut self.panes[idx]
    }

    /// On screen while the tab is: all panes, or the zoomed one.
    fn is_visible(&self, id: usize) -> bool {
        !self.zoomed || id == self.focus
    }

    fn visible(&self) -> impl Iterator<Item = &Pane> {
        self.panes.iter().filter(|pane| self.is_visible(pane.id))
    }
}

/// One terminal: a shell session and what it said about itself.
struct Pane {
    id: usize,
    terminal: TerminalSession,
    /// What it runs; a pane split off from it starts the same.
    origin: PaneOrigin,
    /// As shown: the program's title, else the working directory, else
    /// `default_title` ([`Pane::refresh_title`]).
    title: String,
    /// The shell's name, or `user@host` for SSH.
    default_title: String,
    /// Set by the program (OSC 0/2) until it resets it.
    program_title: Option<String>,
    /// The foreground program of a local shell, looked up from the PTY
    /// (`TerminalSession::foreground_program`) -- shells that set no
    /// title of their own still name what they run.
    program: Option<String>,
    /// When to look that up again; set by output, cleared by the look.
    program_check: Option<Instant>,
    /// The last title the shell itself set (OSC 0/2 while no program was
    /// running): anything else while a program runs is that program's
    /// own title and says more than its name.
    shell_title: Option<String>,
    /// Working directory the shell reported (OSC 7): host and path.
    cwd: Option<(String, PathBuf)>,
    /// The directory it started in, for the session while the shell
    /// hasn't reported one.
    start_cwd: Option<PathBuf>,
    /// When the running command started (OSC 133;C).
    command_started: Option<Instant>,
    /// Startup commands wait for this shell to be ready.
    startup: Option<Startup>,
    /// The SSH connection whose shell got its startup commands (see
    /// `Opener::connection`); a new one gets them again.
    startup_connection: u64,
    /// The scrollback position its scrollbar was last drawn for, and
    /// until when it stays after that changed.
    scroll_seen: usize,
    scrollbar_until: Option<Instant>,
    /// A command line to go in once, after the startup commands: a command
    /// button middle-clicked into a new tab. Whether it's run with Enter
    /// (`commands_run` at the time).
    queued: Option<(String, bool)>,
    /// It puts a key on the server instead of running a shell.
    key_install: Option<KeyInstall>,
    /// `--hold`: stay once what the pane runs has ended, showing how it
    /// ended, instead of closing with it.
    hold: bool,
    /// The status its program exited with, for that notice.
    exit_code: Option<i32>,
    /// When its program started: one that fails within [`QUICK_FAILURE`]
    /// keeps the pane as `--hold` does (`kept_after_exit`).
    started: Instant,
    /// Takes part in the broadcast: input typed into one such terminal
    /// goes to all of them.
    broadcast: bool,
    /// Its programs may read the clipboard without asking ("Always for
    /// this terminal").
    clipboard_allowed: bool,
    /// Its host's color and theme.
    look: PaneLook,
    /// What happened in it while it wasn't in view.
    activity: PaneActivity,
    /// Where it sits in the window, in physical pixels, and its grid there
    /// ([`AppState::layout_panes`]).
    rect: LabelRect,
    size: GridSize,
}

/// A terminal's startup commands, waiting for its shell.
struct Startup {
    since: Instant,
    /// Last output since.
    output_at: Option<Instant>,
    /// The shell marks its prompt (Terminaal's integration): wait for that
    /// rather than for quiet.
    expects_prompt: bool,
}

impl Startup {
    fn new(expects_prompt: bool) -> Self {
        Self { since: Instant::now(), output_at: None, expects_prompt }
    }

    /// When they go in unless a prompt comes first.
    fn due(&self) -> Instant {
        match self.output_at {
            Some(at) if !self.expects_prompt => at + STARTUP_QUIET,
            _ => self.since + STARTUP_TIMEOUT,
        }
    }
}

/// A pane that puts a key on a server ([`crate::ssh::install_key`]).
struct KeyInstall {
    /// The key's name in the store.
    key: String,
    /// `user@host`.
    target: String,
    /// The login that logs in with the key once it's there.
    use_key: Option<LoginRef>,
    /// The worker said it's there; handled.
    done: bool,
}

/// Output, bell and silence of a terminal whose tab isn't the active one.
#[derive(Default)]
struct PaneActivity {
    /// The screen's fingerprint when its tab went to the background; new
    /// output changes it. `None` while its tab is the active one.
    baseline: Option<u64>,
    output: bool,
    bell: bool,
    /// Watched for silence: when output was last seen.
    watch: Option<Instant>,
    /// The watched terminal went quiet.
    silent: bool,
    /// Output before this doesn't count: a shell starting, or redrawing
    /// its prompt for a new size.
    ignore_until: Option<Instant>,
}

impl PaneActivity {
    fn mark(&self) -> Option<Activity> {
        if self.bell {
            Some(Activity::Bell)
        } else if self.silent {
            Some(Activity::Silent)
        } else if self.output {
            Some(Activity::Output)
        } else {
            self.watch.map(|_| Activity::Watching)
        }
    }

    /// Its tab is the one in front now.
    fn seen(&mut self) {
        self.baseline = None;
        self.output = false;
        self.bell = false;
        self.silent = false;
    }
}

/// How long output after a start or resize is ignored for activity.
const ACTIVITY_GRACE: Duration = Duration::from_millis(1500);

/// A program that fails this soon after its start keeps its pane open, so
/// the reason it printed can be read (a shell that can't start, `wsl.exe`
/// without a distribution, a host's failing `RemoteCommand`).
const QUICK_FAILURE: Duration = Duration::from_secs(5);

/// Whether a pane stays once its program ended: always with `--hold`,
/// else when it ended with an error within [`QUICK_FAILURE`] of starting.
/// A clean exit (`exit`, Ctrl+D) closes it however soon.
fn kept_after_exit(hold: bool, ran_for: Duration, code: Option<i32>) -> bool {
    hold || (ran_for < QUICK_FAILURE && code.is_some_and(|code| code != 0))
}

/// How long output has to hold still before a local pane looks up which
/// program owns its PTY ([`AppState::check_programs`]).
const PROGRAM_POLL: Duration = Duration::from_millis(250);

/// How often a selection dragged past the edge of its pane scrolls on.
const DRAG_SCROLL_INTERVAL: Duration = Duration::from_millis(40);

/// How long a pane's scrollbar stays after it was scrolled, once back at
/// the bottom (scrolled back, it stays anyway).
const SCROLLBAR_LINGER: Duration = Duration::from_millis(1200);

/// How soon a press on the same cell counts as the next of a double or
/// triple click (GTK's default).
const MULTI_CLICK_INTERVAL: Duration = Duration::from_millis(400);
/// How long the question whether a program may read the clipboard stays.
/// Unanswered it goes without a reply: the program has given up by then,
/// and a late one would land in whatever reads the terminal next (the
/// shell's command line).
const CLIPBOARD_REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// What a terminal is called in the tab bar, out of everything it says
/// about itself: the title a running program set for itself, else the
/// program's name, else the shell's own title, else the working
/// directory, else the shell or `user@host` it started as.
///
/// `shell_title` is the last title the shell set while nothing ran --
/// anything else during a program is that program's doing.
fn pane_title(
    program: Option<&str>,
    program_title: Option<&str>,
    shell_title: Option<&str>,
    cwd: Option<&(String, PathBuf)>,
    default: &str,
    local_host: &str,
) -> String {
    match (program, program_title, cwd) {
        (Some(program), title, _) => match title {
            Some(title) if shell_title != Some(title) => title.to_string(),
            _ => program.to_string(),
        },
        (None, Some(title), _) => title.to_string(),
        (None, None, Some((host, path))) => {
            let home = crate::platform::home_dir();
            integration::short_path(host, path, home.as_deref(), local_host)
        }
        (None, None, None) => default.to_string(),
    }
}

/// The part of a title a local shell's terminal got that a tab can
/// show; `None` if it says nothing. Empty is xterm's way of clearing
/// it. A Windows console's default title is the path of the shell it
/// runs (`Administrator: ` maybe in front), which programs such as winget
/// set back when they're done -- PowerShell sets no title at its prompt,
/// so the path stood in for the folder until the next program. cmd puts
/// that path before a running command (`…\cmd.exe - winget upgrade`):
/// the command is what's left.
fn console_title(title: &str, shell_path: &str) -> Option<String> {
    let trimmed = title.trim();
    let find = trimmed.to_ascii_lowercase().find(&shell_path.to_ascii_lowercase());
    let after_path = find
        .filter(|&at| at == 0 || trimmed.get(..at).is_some_and(|before| before.ends_with(": ")))
        .and_then(|at| trimmed.get(at + shell_path.len()..));
    let shown = match after_path {
        Some(rest) => rest.strip_prefix(" - ").unwrap_or(rest).trim(),
        None => trimmed,
    };
    (!shown.is_empty()).then(|| shown.to_string())
}

/// A fingerprint of what `term` shows at the bottom of its scrollback,
/// cheap enough to take on every output of a background terminal.
fn screen_fingerprint<T>(term: &Term<T>) -> u64 {
    use alacritty_terminal::grid::Dimensions;
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let grid = term.grid();
    grid.history_size().hash(&mut hasher);
    for line in 0..term.screen_lines() as i32 {
        let row = &grid[Line(line)];
        for col in 0..term.columns() {
            row[Column(col)].c.hash(&mut hasher);
        }
    }
    let cursor = grid.cursor.point;
    (cursor.line.0, cursor.column.0).hash(&mut hasher);
    hasher.finish()
}

/// What a terminal's host asks of its looks (`color`, `theme`).
#[derive(Clone, Default)]
struct PaneLook {
    /// Warning color for its frame and tab.
    accent: Option<Rgb>,
    /// Console colors of its own instead of the window's theme.
    palette: Option<Box<Palette>>,
}

#[derive(Clone)]
enum PaneOrigin {
    Shell(InstalledShell),
    Ssh(Box<SshTarget>),
    Tn5250(Box<Tn5250Target>),
}

/// A closed tab, waiting to be opened again.
struct ClosedTab {
    /// Where it sat, so it comes back in its place.
    at: usize,
    tab: SavedTab,
}

/// What the command line asked a pane to run beyond its origin
/// ([`AppState::add_cli_tab`]); every other pane takes the default.
#[derive(Clone, Copy, Default)]
struct Run<'a> {
    /// `-c`: one line for the shell to evaluate instead of starting
    /// interactively. Only for [`PaneOrigin::Shell`] -- over SSH the line
    /// travels as the host's `RemoteCommand`.
    command: Option<&'a str>,
    /// `--hold`: keep the pane once that ended.
    hold: bool,
    /// SSH only: put this key on the server instead of starting a shell.
    install: Option<&'a KeyToInstall>,
}

impl Pane {
    /// `--hold`: whatever the pane ran has ended, but the pane stays --
    /// print how it ended where its output stopped, so a command that
    /// failed in a launcher-started window can still be read.
    /// A pane kept because its program failed right away says so instead.
    fn hold_notice(&mut self) {
        let text = match self.exit_code {
            Some(code) if !self.hold => t!("pane-failed-at-start", code = prompts::exit_code_label(code)),
            Some(code) => t!("cli-hold-exit-code", code = prompts::exit_code_label(code)),
            None => t!("cli-hold-exit"),
        };
        let mut parser: Processor = Processor::new();
        parser.advance(&mut *self.terminal.term.lock(), format!("\r\n{text}\r\n").as_bytes());
    }

    fn refresh_title(&mut self, local_host: &str) {
        self.title = pane_title(
            self.program.as_deref(),
            self.program_title.as_deref(),
            self.shell_title.as_deref(),
            self.cwd.as_ref(),
            &self.default_title,
            local_host,
        );
    }

    /// The working directory, if it's a folder on this machine: where a
    /// new tab or pane opened from this one starts.
    fn local_cwd(&self, local_host: &str) -> Option<PathBuf> {
        let (host, path) = self.cwd.as_ref()?;
        let here = host.is_empty() || host == local_host || host == "localhost";
        (here && self.terminal.is_local() && path.is_dir()).then(|| path.clone())
    }
}

/// What the left mouse button is dragging.
#[derive(Clone, Copy, Debug)]
enum Drag {
    /// A selection in the pane with this id.
    Select(usize),
    /// The line between two panes.
    Divider(Divider),
    /// The tab at this index, on its way to another place in the bar,
    /// held `grab` pixels in from its left edge.
    Tab { index: usize, grab: f32 },
    /// The scrollbar thumb of the pane with this id, held `grab` pixels
    /// below its top edge.
    Scrollbar { pane: usize, grab: f32 },
    /// A window button, held down: it acts when let go over it.
    WindowButton(WindowButton),
    /// Pressed on the empty part of the tab bar, here: moving on hands
    /// the window to the compositor to move it.
    Window { x: f64, y: f64 },
}

/// How far the pointer moves on the empty tab bar before that's moving
/// the window rather than clicking (double-clicking) it, logical pixels.
const WINDOW_DRAG_SLOP: f64 = 4.0;

/// Where the item at `index` ends up once the one at `from` is taken
/// out of the list and put back in at `to`.
fn moved_index(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

/// A split leaves each pane at least this many columns and rows.
/// How far one press of `Action::ResizePane` moves a divider: a column
/// or two, so it takes a few presses to cross a pane but every press is
/// visible.
const RESIZE_STEP_COLUMNS: f32 = 2.0;
const RESIZE_STEP_ROWS: f32 = 1.0;

/// How many closed tabs `Action::ReopenTab` can bring back.
const MAX_CLOSED_TABS: usize = 10;

const MIN_PANE_COLS: usize = 8;
const MIN_PANE_ROWS: usize = 2;

/// This Terminaal owns the session (`crate::session`): it restored it and
/// keeps the file up to date.
struct SessionStore {
    _lock: session::Lock,
    path: PathBuf,
    /// As last written or read: an unchanged session isn't written again.
    saved: Session,
    /// When to write what changed.
    save_at: Option<Instant>,
}

/// Where a [`SidebarAction`] came from; its outcome is reported there.
#[derive(Clone, Copy)]
enum Origin {
    Sidebar,
    Settings,
}

struct AppState {
    /// Blur behind the window where the compositor has ext-background-effect.
    /// Declared first, so it goes before the window whose surface it borrows.
    blur: Option<Blur>,
    window: AppWindow,
    gpu: GpuState,
    quad_renderer: QuadRenderer,
    image_renderer: ImageRenderer,
    /// This frame's images, and per pane on screen where its quads end
    /// and its images do: images go between a pane's cells and what's
    /// drawn over them (search bar, scrollbar, borders, tab bar).
    image_draws: Vec<ImageDraw>,
    layers: Vec<(usize, usize)>,
    text: TextRendererState,
    /// The grid's shaped rows; shared by all tabs like `text`.
    grid_text: GridText,
    tab_bar: TabBar,
    /// Physical-pixel height of the tab bar; 0 when it's disabled in
    /// config. The terminal grid starts below it.
    tab_bar_height: f32,
    /// Tab-bar element under the mouse, for hover highlighting.
    hovered: Option<TabBarHit>,
    /// Minimize, maximize and close at the end of the tab bar, without
    /// the desktop's title bar (`integrated_title_bar`).
    window_buttons: WindowButtons,
    /// The window is maximized right now; `window_maximized` is what was
    /// noted in config.toml (Windows only).
    maximized: bool,
    /// The window's edge under the pointer, where a press resizes it --
    /// without the desktop's title bar, its frame is gone too.
    resize_hovered: Option<ResizeDirection>,
    /// When and where the empty part of the tab bar was last pressed, to
    /// see a double-click.
    bar_press: Option<(Instant, f64, f64)>,
    /// The line between two panes is under the mouse: it can be dragged.
    divider_hovered: Option<Axis>,
    palette: Palette,
    /// How bright COSMIC's wallpaper gets behind the window, for keeping
    /// text readable over it (`adapts_to_wallpaper`); `None` until looked
    /// at, and again once it changed while nobody needed it.
    backdrop: Option<Backdrop>,
    /// How often the wallpaper was asked to be looked at; an answer to an
    /// earlier ask is out of date.
    backdrop_asked: u64,
    /// Every theme to pick from, and the one in use (`config.theme`).
    themes: Themes,
    theme: Theme,
    /// Installed font families, for the settings.
    fonts: FontFamilies,
    /// The window is blurred behind right now (`blur`, or winit's KWin blur).
    blurred: bool,
    /// Running on X11, where a window can't become see-through later on.
    x11: bool,
    proxy: EventLoopProxy<UserEvent>,
    config: Config,

    ui: UiLayer,
    sidebar: Sidebar,
    /// The settings tab's page; kept while the tab is closed.
    settings: SettingsPanel,
    sidebar_visible: bool,
    /// The user last clicked into the sidebar or the settings page, so
    /// the keyboard may go to egui there. Otherwise it belongs to the terminal alone: egui never
    /// sees key presses then and any focus it holds is dropped -- else a
    /// Tab typed for the shell would move egui's focus into the sidebar
    /// (egui's keyboard navigation), swallowing all further input and
    /// turning Enter into a click on the focused sidebar element.
    keyboard_to_ui: bool,
    /// Physical-pixel width the sidebar takes up (0 while hidden); the
    /// console starts right of it. Corrected from egui's actual layout
    /// after every UI pass.
    sidebar_width: f32,
    /// When egui next wants to run without new input (animations, a
    /// blinking text cursor); folded into the event loop's `WaitUntil`.
    ui_repaint_at: Option<Instant>,
    /// Startup splash, until it's over or dismissed.
    splash: Option<Splash>,
    /// When the splash's picture changes next (GIF frame, fade step).
    splash_redraw_at: Option<Instant>,
    /// Right-click menu over the grid, while it's open.
    context_menu: Option<ContextMenu>,
    /// The command output the open context menu would copy.
    context_output: Option<String>,
    /// A left press on a prompt that hasn't turned into a drag: letting go
    /// selects that command's block. Pane id and the pressed cell.
    prompt_press: Option<(usize, Point)>,
    /// The last left press into a grid, to count double and triple clicks.
    last_click: Option<Click>,
    /// A paste waiting for the go-ahead; the dialog has the keyboard.
    paste_warning: Option<PasteWarning>,
    /// A newer release on offer, or being installed.
    update: Option<UpdateDialog>,
    /// A program asking to read the clipboard (`clipboard_read = "ask"`).
    clipboard_request: Option<ClipboardRequest>,
    /// The running binary, as it was at start: an update replaces the
    /// file, after which `/proc/self/exe` names it "(deleted)".
    exe: Option<PathBuf>,
    /// How `exe` got here: what an update downloads and how it goes in.
    installation: update::Installation,
    /// An update that waits for Terminaal to end (Windows: the setup).
    installed_update: Option<update::Installed>,
    /// The open command palette; it has the keyboard while open.
    command_palette: Option<CommandPalette>,
    /// Background sessions of hosts with live synced folders.
    sync_jobs: Vec<SyncJob>,
    /// The saved hosts' generation the folder pairs were taken from.
    hosts_seen: u64,
    /// This machine's name, to tell its working directories from others'.
    hostname: String,
    /// The window has the keyboard focus.
    focused: bool,
    /// This is the drop-down Terminaal (`--quake`).
    dropdown: bool,
    /// The window was maximized when last looked at (`note_maximized`).
    window_maximized: bool,
    /// Keys held down whose press went to terminals: the key and where it
    /// is, and the panes that got it (see `release_key`).
    pressed_keys: Vec<((Key, KeyLocation), Vec<usize>)>,
    /// Exit codes next to the prompts of failed commands.
    prompt_labels: Labels,
    links: links::Finder,
    /// Keyboard hints over the focused pane, while they're up; the keys
    /// are theirs meanwhile.
    hints: Option<hints::Hints>,
    hint_finder: hints::Finder,
    /// The link under the mouse while Ctrl is held, and the pane it's in.
    link: Option<(usize, links::Link)>,
    /// Search in the focused pane's scrollback, while its bar is open.
    search: Option<Search>,
    search_bar: SearchBar,
    /// Which key combination does what (`[shortcuts]` in the config).
    keymap: Keymap,
    /// Font size change by shortcut, in points on top of the configured
    /// size; not saved (see `zoom`).
    font_zoom: f32,
    /// Scrolled distance not yet worth a whole line; see `wheel_lines`.
    scroll_remainder: f32,

    tabs: Vec<Tab>,
    active_tab: usize,
    next_pane_id: usize,
    /// `None` when another Terminaal owns the session, or with `--connect`.
    session: Option<SessionStore>,
    /// The last tab closed: the event loop ends before anything else.
    exiting: bool,
    /// Terminal tabs that were closed, oldest first, as the session
    /// describes them ([`Action::ReopenTab`]). Not saved anywhere: what
    /// was open at the end comes back through the session itself.
    closed: Vec<ClosedTab>,

    quads: Vec<QuadInstance>,
    modifiers: ModifiersState,

    drag: Option<Drag>,
    /// While a selection is dragged past the top or bottom of its pane:
    /// when to scroll it along next.
    drag_scroll_at: Option<Instant>,
    /// The pane whose scrollbar the pointer is on: drawn wide.
    scrollbar_hover: Option<usize>,
    /// When a scrollbar shown after scrolling goes again: redraw then.
    scrollbar_hide_at: Option<Instant>,
    last_cursor_pos: (f64, f64),

    cursor_visible: bool,
    next_blink: Instant,

    clipboard: Option<Clipboard>,
}

impl AppState {
    fn new(
        window: AppWindow,
        event_loop: &ActiveEventLoop,
        proxy: EventLoopProxy<UserEvent>,
        config: Config,
        cli: Cli,
        quake: bool,
    ) -> Self {
        let size = window.inner_size();
        let target = window.gpu_target().expect("the window is up at start");
        let gpu = pollster::block_on(GpuState::new(target, (size.width, size.height), event_loop));
        let themes = Themes::load();
        let theme = themes.get(config.theme.as_deref()).clone();

        // Everything downstream (surface size, buffer bounds, cell math)
        // is kept in *physical* pixels, so the font size we hand to
        // cosmic-text needs to be scaled up from the logical size in
        // `config` too, or text would come out too small on HiDPI panels.
        let scale_factor = window.scale_factor() as f32;
        let physical_font_size = config.font_size * scale_factor;
        let mut text = TextRendererState::new(
            &gpu.device,
            &gpu.queue,
            gpu.format,
            physical_font_size,
            config.line_height_factor,
            config.font(FontSlot::Terminal),
        );
        let fonts = text.families();
        let quad_renderer = QuadRenderer::new(&gpu.device, gpu.format);
        let mut image_renderer = ImageRenderer::new(&gpu.device, gpu.format);
        image_renderer.resize(&gpu.queue, size.width as f32, size.height as f32);
        let ui = UiLayer::new(window.winit().map(|window| &**window), &gpu.device, gpu.format, &theme.ui);

        let tab_bar_height = tab_bar_height(&config, text.cell, scale_factor, None);
        let window_buttons = WindowButtons::new(&mut text);
        let maximized = window.winit().is_some_and(|window| window.is_maximized());
        // A first guess; the first UI pass measures the real width.
        let sidebar_width = if config.sidebar { config.sidebar_width * scale_factor } else { 0.0 };

        quad_renderer.resize(&gpu.queue, size.width as f32, size.height as f32);

        let clipboard = Clipboard::new()
            .inspect_err(|err| log::warn!("system clipboard unavailable: {err}"))
            .ok();

        let next_blink = Instant::now() + Duration::from_millis(config.cursor_blink_interval_ms);
        let blur = layer_blur(&window).or_else(|| window.winit().and_then(|window| Blur::new(window)));
        // Without graphics acceleration DWM draws Acrylic as a solid
        // colour: blur on would make the window opaque.
        #[cfg(windows)]
        let blur = blur.filter(|_| !gpu.software);
        let x11 = window.winit().is_some_and(|window| {
            matches!(
                window.display_handle().map(|handle| handle.as_raw()),
                Ok(RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_))
            )
        });
        let palette = Palette::new(&theme.terminal);
        let default_shell = shells::default_shell(config.shell.as_deref());
        let splash = if config.splash && !quake { spawn_splash_decoder(proxy.clone(), scale_factor) } else { None };
        // Not from a development build -- its version means nothing --
        // unless a test server stands in for GitHub, and not twice: the
        // drop-down window leaves it to the main one.
        let testing = std::env::var_os(update::URL_OVERRIDE).is_some();
        let exe = std::env::current_exe().ok();
        let installation = update::Installation::of(exe.as_deref());
        if config.update_check && (!cfg!(debug_assertions) || testing) && !quake {
            spawn_update_check(proxy.clone(), false, installation);
        }

        let ui_colors = theme.ui;
        let mut state = Self {
            window,
            gpu,
            quad_renderer,
            image_renderer,
            image_draws: Vec::new(),
            layers: Vec::new(),
            text,
            grid_text: GridText::default(),
            // Opaque until `apply_transparency` below.
            tab_bar: TabBar::new(palette.named(NamedColor::Background), theme.ui, 1.0, 1.0),
            tab_bar_height,
            hovered: None,
            window_buttons,
            maximized,
            resize_hovered: None,
            bar_press: None,
            divider_hovered: None,
            palette,
            backdrop: None,
            backdrop_asked: 0,
            themes,
            theme,
            fonts,
            blur,
            blurred: false,
            x11,
            proxy,
            ui,
            sidebar: Sidebar::new(&default_shell),
            settings: SettingsPanel::default(),
            sidebar_visible: config.sidebar,
            keyboard_to_ui: false,
            sidebar_width,
            ui_repaint_at: None,
            splash,
            splash_redraw_at: None,
            context_menu: None,
            context_output: None,
            prompt_press: None,
            last_click: None,
            command_palette: None,
            sync_jobs: Vec::new(),
            hosts_seen: 0,
            paste_warning: None,
            update: None,
            clipboard_request: None,
            exe,
            installation,
            installed_update: None,
            hostname: hostname(),
            focused: true,
            dropdown: quake,
            window_maximized: config.maximized,
            pressed_keys: Vec::new(),
            prompt_labels: Labels::default(),
            links: links::Finder::default(),
            hints: None,
            hint_finder: hints::Finder::default(),
            link: None,
            search: None,
            search_bar: SearchBar::new(ui_colors),
            keymap: Keymap::new(&config.shortcuts),
            font_zoom: 0.0,
            scroll_remainder: 0.0,
            config,
            tabs: Vec::new(),
            active_tab: 0,
            next_pane_id: 0,
            session: None,
            exiting: false,
            closed: Vec::new(),
            quads: Vec::new(),
            modifiers: ModifiersState::empty(),
            drag: None,
            drag_scroll_at: None,
            scrollbar_hover: None,
            scrollbar_hide_at: None,
            last_cursor_pos: (0.0, 0.0),
            cursor_visible: true,
            next_blink,
            clipboard,
        };
        state.apply_ui_fonts();
        state.refresh_window_buttons();
        state.tab_bar_height = state.current_tab_bar_height();
        state.apply_transparency();
        // The program an update replaced, kept while it was running.
        #[cfg(windows)]
        if let Some(exe) = &state.exe {
            update::clean_up(exe);
        }
        let proxy = state.proxy.clone();
        crate::theme::cosmic::watch(&crate::theme::cosmic::Roots::system(), move || {
            let _ = proxy.send_event(UserEvent::DesktopThemeChanged);
        });
        let proxy = state.proxy.clone();
        crate::theme::wallpaper::watch(move || drop(proxy.send_event(UserEvent::WallpaperChanged)));
        state.follow_wallpaper(false);
        let proxy = state.proxy.clone();
        crate::theme::windows::watch(move || drop(proxy.send_event(UserEvent::DesktopThemeChanged)));
        // The very first tab failing to spawn means we can't do anything
        // useful at all -- that's the same "just crash" behaviour the
        // single-session version had. Later tabs (Ctrl+Shift+T) are
        // handled leniently instead; see `add_tab`.
        match cli.one_off() {
            // Started for that one job (`--connect`, `-s`, `-c`): the
            // saved session stays as it is for a Terminaal started plainly.
            true => state.add_cli_tab(&cli, &default_shell).expect("failed to open the tab asked for"),
            false => {
                // The drop-down Terminaal keeps tabs of its own.
                let name = if quake { "quake-session" } else { "session" };
                state.session = session::dir().and_then(|dir| {
                    let _lock = session::Lock::acquire(&dir, name)?;
                    let path = dir.join(format!("{name}.toml"));
                    Some(SessionStore { _lock, path, saved: Session::default(), save_at: None })
                });
                let saved = match &mut state.session {
                    Some(store) if state.config.restore_session => {
                        store.saved = Session::load(&store.path).unwrap_or_default();
                        Some(store.saved.clone())
                    }
                    _ => None,
                };
                if let Some(saved) = saved {
                    state.restore_session(saved);
                }
                if state.tabs.is_empty() {
                    state.add_tab(&default_shell).expect("failed to spawn initial shell");
                }
            }
        }
        state
    }

    /// The shell new tabs get unless one is picked explicitly.
    fn default_shell(&self) -> InstalledShell {
        shells::default_shell(self.config.shell.as_deref())
    }

    /// Spawn a new tab running `shell` and switch to it. It starts in the
    /// focused pane's directory, if that's on this machine.
    fn add_tab(&mut self, shell: &InstalledShell) -> std::io::Result<()> {
        let cwd = self.tabs.get(self.active_tab).and_then(Tab::focused).and_then(|pane| pane.local_cwd(&self.hostname));
        let pane = self.spawn_pane(PaneOrigin::Shell(shell.clone()), cwd, self.console_rect(), Run::default())?;
        self.push_tab(TabContent::Terminals(Panes::new(pane)));
        Ok(())
    }

    /// The color and theme `origin`'s host asks for.
    fn pane_look(&self, origin: &PaneOrigin) -> PaneLook {
        let (name, color, theme) = match origin {
            PaneOrigin::Shell(_) => return PaneLook::default(),
            PaneOrigin::Ssh(target) => (&target.name, target.settings.color, &target.settings.theme),
            PaneOrigin::Tn5250(target) => (&target.name, target.color, &target.theme),
        };
        let palette = theme.as_deref().and_then(|theme_name| {
            let theme = self.themes.find(theme_name);
            if theme.is_none() {
                log::warn!("host {name:?}: unknown theme {theme_name:?}, using the window's");
            }
            theme.map(|theme| Box::new(self.palette_for(&theme.terminal)))
        });
        PaneLook { accent: color, palette }
    }

    /// The console palette for `colors`: over the wallpaper, as long as
    /// text follows it.
    fn palette_for(&self, colors: &TerminalColors) -> Palette {
        let mut palette = Palette::new(colors);
        if let Some(backdrop) = self.backdrop.filter(|_| self.adapts_to_wallpaper()) {
            palette.over_wallpaper(&backdrop, self.opacity());
        }
        palette
    }

    /// Whether text keeps readable over the wallpaper right now: asked
    /// for, and the window see-through.
    fn adapts_to_wallpaper(&self) -> bool {
        cfg!(not(windows)) && self.config.adapt_to_wallpaper && self.opacity() < 1.0
    }

    /// The wallpaper `changed`, or whether text follows it may have: look
    /// at it if that's needed, forget what it looked like if it's out of
    /// date.
    fn follow_wallpaper(&mut self, changed: bool) {
        if !self.adapts_to_wallpaper() {
            if changed {
                self.backdrop = None;
            }
            return;
        }
        if changed || self.backdrop.is_none() {
            self.measure_wallpaper();
        }
    }

    /// Look at the wallpaper in a thread -- a big picture takes a moment to
    /// decode -- for `UserEvent::Wallpaper`.
    fn measure_wallpaper(&mut self) {
        self.backdrop_asked += 1;
        let (asked, proxy) = (self.backdrop_asked, self.proxy.clone());
        let spawned = std::thread::Builder::new().name("wallpaper".into()).spawn(move || {
            let started = Instant::now();
            let backdrop = crate::theme::wallpaper::measure(&crate::theme::wallpaper::current());
            log::debug!("wallpaper {backdrop:?}, looked at in {:?}", started.elapsed());
            let _ = proxy.send_event(UserEvent::Wallpaper { asked, backdrop });
        });
        if let Err(err) = spawned {
            log::warn!("can't look at the wallpaper: {err}");
        }
    }

    /// Open a tab that connects to `target` over SSH and switch to it.
    /// Connecting plays out in the tab itself (progress, prompts,
    /// errors), so this only fails if the worker thread can't start.
    fn add_ssh_tab(&mut self, target: &SshTarget) -> std::io::Result<()> {
        let pane = self.spawn_pane(PaneOrigin::Ssh(Box::new(target.clone())), None, self.console_rect(), Run::default())?;
        self.push_tab(TabContent::Terminals(Panes::new(pane)));
        Ok(())
    }

    /// Open a tab that logs in to the request's host and puts its key on
    /// the server, and switch to it.
    fn add_key_install_tab(&mut self, request: InstallRequest) -> std::io::Result<()> {
        let InstallRequest { target, key, use_key } = request;
        let run = Run { install: Some(&key), ..Run::default() };
        let mut pane = self.spawn_pane(PaneOrigin::Ssh(Box::new(target.clone())), None, self.console_rect(), run)?;
        pane.default_title = t!("install-key-tab", target = &target.label);
        pane.title = pane.default_title.clone();
        pane.key_install = Some(KeyInstall { key: key.name, target: target.label, use_key, done: false });
        self.push_tab(TabContent::Terminals(Panes::new(pane)));
        Ok(())
    }

    /// The key a pane installs is on the server: the login that's to use
    /// it does from now on, and the SSH section says so.
    fn key_installed(&mut self, at: (usize, usize)) {
        let Some(pane) = self.pane_mut(at) else { return };
        let Some(install) = pane.key_install.as_mut().filter(|install| !install.done) else { return };
        if !pane.terminal.key_installed() {
            return;
        }
        install.done = true;
        let (key, target, login) = (install.key.clone(), install.target.clone(), install.use_key.clone());
        self.sidebar.key_installed(&key, &target, login.as_ref());
    }

    /// Open a tab with an IBM i 5250 screen and switch to it.
    fn add_tn5250_tab(&mut self, target: &Tn5250Target) -> std::io::Result<()> {
        let pane = self.spawn_pane(PaneOrigin::Tn5250(Box::new(target.clone())), None, self.console_rect(), Run::default())?;
        self.push_tab(TabContent::Terminals(Panes::new(pane)));
        Ok(())
    }

    /// The single tab of a Terminaal started for one job (`main.rs`):
    /// an SSH connection (`--connect`), a shell of its own (`-s`), a
    /// command line for it (`-c`), and whether it stays once that ends
    /// (`--hold`). Over SSH the command is the host's `RemoteCommand`,
    /// set while the target was resolved, so only `hold` is left here.
    fn add_cli_tab(&mut self, cli: &Cli, default_shell: &InstalledShell) -> std::io::Result<()> {
        let origin = match (&cli.connect, &cli.ibm_i) {
            (Some(target), _) => PaneOrigin::Ssh(target.clone()),
            (None, Some(target)) => PaneOrigin::Tn5250(target.clone()),
            (None, None) => PaneOrigin::Shell(cli.shell.clone().unwrap_or_else(|| default_shell.clone())),
        };
        let run = Run { command: cli.command.as_deref(), hold: cli.hold, install: None };
        let pane = self.spawn_pane(origin, None, self.console_rect(), run)?;
        self.push_tab(TabContent::Terminals(Panes::new(pane)));
        Ok(())
    }

    /// Start a terminal for a pane at `rect`; it gets the next pane id.
    fn spawn_pane(&mut self, origin: PaneOrigin, cwd: Option<PathBuf>, rect: LabelRect, run: Run) -> std::io::Result<Pane> {
        let id = self.next_pane_id;
        self.next_pane_id += 1;
        let listener = EventProxyListener::new(self.proxy.clone(), id);
        let size = self.grid_size_in(rect);
        let (cell, options) = (self.text.cell, self.term_options());
        let (terminal, title) = match &origin {
            PaneOrigin::Shell(shell) => {
                // `-c`: the shell evaluates that one line instead of
                // starting interactively (`launch::launch_command`).
                let launch = match run.command {
                    Some(line) => launch::launch_command(shell, line),
                    None => launch::launch(shell),
                };
                let terminal = TerminalSession::spawn_local_shell(
                    listener,
                    &launch,
                    cwd.clone(),
                    size,
                    cell.width,
                    cell.height,
                    options,
                )?;
                let title = match run.command {
                    Some(line) => launch::command_title(line),
                    None => shell.name.clone(),
                };
                (terminal, title)
            }
            PaneOrigin::Ssh(target) => {
                let install = run.install.cloned();
                let installing = install.is_some();
                let terminal = TerminalSession::connect_ssh(
                    listener,
                    (**target).clone(),
                    size,
                    cell.width,
                    cell.height,
                    options,
                    install,
                )?;
                // It never gets a shell: nothing to attach to.
                if let Some(opener) = terminal.opener().filter(|_| !installing) {
                    self.adopt_files_tabs(id, &login_of(target), &opener);
                    self.sync_in_background(id, target, &opener);
                }
                (terminal, target.label.clone())
            }
            PaneOrigin::Tn5250(target) => {
                let terminal =
                    TerminalSession::connect_tn5250(listener, (**target).clone(), size, cell.width, cell.height, options)?;
                (terminal, target.label.clone())
            }
        };
        let start_cwd = cwd.filter(|_| matches!(origin, PaneOrigin::Shell(_)));
        let look = self.pane_look(&origin);
        // SSH terminals wait for their login instead (`pane_output`).
        let startup = match &origin {
            // A `-c` command line isn't a shell to type into.
            PaneOrigin::Shell(shell) if run.command.is_none() => Some(Startup::new(shell.kind != ShellKind::Other)),
            PaneOrigin::Shell(_) | PaneOrigin::Ssh(_) | PaneOrigin::Tn5250(_) => None,
        };
        Ok(Pane {
            id,
            terminal,
            origin,
            title: title.clone(),
            default_title: title,
            program_title: None,
            program: None,
            program_check: None,
            shell_title: None,
            cwd: None,
            start_cwd,
            command_started: None,
            startup,
            startup_connection: 0,
            queued: None,
            key_install: None,
            scroll_seen: 0,
            scrollbar_until: None,
            hold: run.hold,
            exit_code: None,
            started: Instant::now(),
            broadcast: false,
            clipboard_allowed: false,
            look,
            activity: PaneActivity { ignore_until: Some(Instant::now() + ACTIVITY_GRACE), ..PaneActivity::default() },
            rect,
            size,
        })
    }

    fn push_tab(&mut self, content: TabContent) {
        self.tabs.push(Tab { content });
        self.active_tab = self.tabs.len() - 1;
        self.switched_tab();
    }

    /// Switch to the settings tab, opening it if there's none yet.
    fn open_settings(&mut self) {
        match self.tabs.iter().position(Tab::is_settings) {
            Some(idx) => self.select_tab(idx),
            None => self.push_tab(TabContent::Settings { title: t!("sidebar-settings") }),
        }
    }

    /// Another tab is on screen now. The keyboard comes back from egui: a
    /// widget focused in the settings tab mustn't keep it once a shell
    /// is showing -- and a new shell tab is there to type into. Recording
    /// a shortcut ends with leaving the settings tab.
    fn switched_tab(&mut self) {
        self.update_activity_baselines();
        self.session_changed();
        self.settings.stop_recording();
        self.give_keyboard_to_terminal();
        self.switched_pane();
    }

    /// The active tab's terminals are seen; the others start watching for
    /// new output from what they show now.
    fn update_activity_baselines(&mut self) {
        let active = self.active_tab;
        for (idx, tab) in self.tabs.iter_mut().enumerate() {
            let Some(panes) = tab.panes_mut() else { continue };
            for pane in &mut panes.panes {
                if idx == active {
                    pane.activity.seen();
                } else if pane.activity.baseline.is_none() {
                    pane.activity.baseline = Some(screen_fingerprint(&pane.terminal.term.lock()));
                }
            }
        }
        self.window.request_redraw();
    }

    /// A terminal printed something: a watched one isn't quiet, one in a
    /// background tab gets marked once what it shows has changed.
    fn note_activity(&mut self, at: (usize, usize)) {
        let active = at.0 == self.active_tab;
        let Some(pane) = self.pane_mut(at) else { return };
        let now = Instant::now();
        if let Some(watch) = &mut pane.activity.watch {
            *watch = now;
        }
        if active || pane.activity.output {
            return;
        }
        let fingerprint = screen_fingerprint(&pane.terminal.term.lock());
        let activity = &mut pane.activity;
        let starting = activity.ignore_until.is_some_and(|until| now < until) || pane.startup.is_some();
        match activity.baseline {
            Some(baseline) if baseline != fingerprint && !starting => {
                activity.output = true;
                self.window.request_redraw();
            }
            // Still starting up, or never seen: this is how it looks.
            _ => activity.baseline = Some(fingerprint),
        }
    }

    /// A terminal rang the bell: marked unless it's in view, and the window
    /// asks for attention if it doesn't have the focus.
    fn ring_bell(&mut self, at: (usize, usize)) {
        let in_view = at.0 == self.active_tab;
        if !self.focused {
            self.window.request_user_attention(Some(UserAttentionType::Informational));
        }
        if in_view {
            return;
        }
        if let Some(pane) = self.pane_mut(at) {
            pane.activity.bell = true;
        }
        self.window.request_redraw();
    }

    /// Watch the focused terminal for silence, or stop.
    fn toggle_silence_watch(&mut self) {
        let Some(pane) = self.tabs.get_mut(self.active_tab).and_then(Tab::panes_mut).map(Panes::focused_mut) else { return };
        let activity = &mut pane.activity;
        activity.watch = if activity.watch.is_some() { None } else { Some(Instant::now()) };
        activity.silent = false;
        self.window.request_redraw();
    }

    /// When the next watched terminal goes quiet.
    fn silence_due(&self) -> Option<Instant> {
        let after = Duration::from_secs(self.config.silence_secs.max(1));
        self.tabs.iter().filter_map(Tab::panes).flat_map(|panes| &panes.panes).filter_map(|pane| Some(pane.activity.watch? + after)).min()
    }

    /// Watched terminals that have been quiet long enough: marked, and
    /// announced unless in view. Watching ends with that.
    fn check_silence(&mut self) {
        let after = Duration::from_secs(self.config.silence_secs.max(1));
        let now = Instant::now();
        let window_focused = self.focused;
        let active_tab = self.active_tab;
        let notifications = self.config.notifications;
        let mut announced = false;
        for (tab_idx, tab) in self.tabs.iter_mut().enumerate() {
            let Some(panes) = tab.panes_mut() else { continue };
            let visible: Vec<bool> = panes.panes.iter().map(|pane| panes.is_visible(pane.id)).collect();
            for (pane, visible) in panes.panes.iter_mut().zip(visible) {
                if pane.activity.watch.is_none_or(|last| now < last + after) {
                    continue;
                }
                pane.activity.watch = None;
                let in_view = window_focused && tab_idx == active_tab && visible;
                pane.activity.silent = tab_idx != active_tab;
                // The dot in the tab bar comes either way.
                if !in_view && notifications {
                    notify_silence(&pane.title, after);
                    announced = true;
                }
            }
        }
        if announced {
            self.window.request_user_attention(Some(UserAttentionType::Informational));
        }
        self.window.request_redraw();
    }

    /// The keyboard went to another terminal: the search was in the old
    /// one's scrollback.
    fn switched_pane(&mut self) {
        self.search = None;
        self.hints = None;
        self.link = None;
        self.reset_cursor_blink();
        self.update_window_title();
        self.window.request_redraw();
    }

    fn add_default_tab(&mut self) {
        let shell = self.default_shell();
        if let Err(err) = self.add_tab(&shell) {
            log::error!("failed to open new tab: {err}");
        }
    }

    /// Close the tab at `idx`, with all its panes. Quits the app once the
    /// last tab is closed.
    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.remember_closed(idx);
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            // Closed on purpose: nothing to open again next time.
            self.save_session();
            self.exiting = true;
            return;
        }
        self.session_changed();
        let was_active = idx == self.active_tab;
        if self.active_tab > idx {
            self.active_tab -= 1;
        }
        self.active_tab = self.active_tab.min(self.tabs.len() - 1);
        if was_active {
            self.switched_tab();
        } else {
            self.update_window_title();
            self.window.request_redraw();
        }
    }

    /// Keep what the tab at `idx` ran, so `Action::ReopenTab` can start
    /// it again. Only terminals: the settings and files tabs open again
    /// from the sidebar, and a files tab needs a terminal that may well
    /// be gone with it.
    fn remember_closed(&mut self, idx: usize) {
        let Some(tab) = self.tabs.get(idx).filter(|tab| !tab.installs_key()) else { return };
        let saved = self.saved_tab(tab);
        if !matches!(saved, SavedTab::Terminals { .. }) {
            return;
        }
        self.closed.push(ClosedTab { at: idx, tab: saved });
        if self.closed.len() > MAX_CLOSED_TABS {
            self.closed.remove(0);
        }
    }

    /// Start the tab that was closed last again, in its old place: the
    /// same shells in the same split, each in the directory it had, the
    /// same SSH hosts (logging in anew). Nothing of its scrollback.
    fn reopen_tab(&mut self) {
        let Some(closed) = self.closed.pop() else {
            log::debug!("nothing to reopen");
            return;
        };
        let SavedTab::Terminals { layout, focus, zoomed, panes } = closed.tab else { return };
        let Some(panes) = self.restore_panes(&layout, focus, zoomed, panes, &mut None) else {
            log::info!("the closed tab can't be opened again");
            return;
        };
        let at = closed.at.min(self.tabs.len());
        self.tabs.insert(at, Tab { content: TabContent::Terminals(panes) });
        self.active_tab = at;
        self.relayout();
        self.switched_tab();
    }

    /// Close pane `id` of the tab at `tab_idx`; its neighbour takes the
    /// room. The tab goes with its last pane.
    fn close_pane(&mut self, tab_idx: usize, id: usize) {
        let Some(panes) = self.tabs.get_mut(tab_idx).and_then(Tab::panes_mut) else { return };
        if panes.panes.len() <= 1 {
            return self.close_tab(tab_idx);
        }
        let order = panes.layout.ids();
        if !panes.layout.remove(id) {
            return;
        }
        panes.panes.retain(|pane| pane.id != id);
        let was_focus = panes.focus == id;
        if was_focus {
            // The one before it, else the one after.
            let at = order.iter().position(|&other| other == id).unwrap_or(0);
            panes.focus = if at > 0 { order[at - 1] } else { order[1] };
            panes.zoomed = false;
        }
        self.relayout();
        if was_focus && tab_idx == self.active_tab {
            self.switched_pane();
        } else {
            self.update_window_title();
        }
    }

    fn close_focused_pane(&mut self) {
        match self.tabs.get(self.active_tab).and_then(Tab::panes) {
            Some(panes) => self.close_pane(self.active_tab, panes.focus),
            None => self.close_tab(self.active_tab),
        }
    }

    /// Split the focused pane: a new terminal beside it (`Horizontal`) or
    /// below it, running the same shell in the same directory, or
    /// connecting to the same host. Not if either half would get too small.
    fn split_pane(&mut self, axis: Axis) {
        let (area, gap) = (self.console_rect(), self.divider_gap());
        let Some(panes) = self.tabs.get(self.active_tab).and_then(Tab::panes) else { return };
        let focused = panes.focused();
        let (origin, cwd) = (focused.origin.clone(), focused.local_cwd(&self.hostname));
        // Where the new pane will be, to start its terminal at that size.
        let id = self.next_pane_id;
        let mut layout = panes.layout.clone();
        layout.split(panes.focus, id, axis);
        let rects = layout.layout(area, gap);
        let too_small = rects.iter().filter(|(other, _)| *other == id || *other == panes.focus).any(|&(_, rect)| {
            let size = self.grid_size_in(rect);
            size.columns < MIN_PANE_COLS || size.screen_lines < MIN_PANE_ROWS
        });
        let Some(&(_, rect)) = rects.iter().find(|(other, _)| *other == id).filter(|_| !too_small) else {
            log::info!("pane too small to split");
            return;
        };
        let pane = match self.spawn_pane(origin, cwd, rect, Run::default()) {
            Ok(pane) => pane,
            Err(err) => return log::error!("failed to open pane: {err}"),
        };
        let Some(panes) = self.tabs.get_mut(self.active_tab).and_then(Tab::panes_mut) else { return };
        panes.layout = layout;
        panes.focus = pane.id;
        panes.zoomed = false;
        panes.panes.push(pane);
        self.relayout();
        self.switched_pane();
    }

    /// The files tab of the focused SSH pane: switched to if it's open,
    /// opened otherwise. Not for a local shell or the settings.
    fn open_files(&mut self) -> bool {
        let Some(pane) = self.current_pane() else { return false };
        if !matches!(pane.origin, PaneOrigin::Ssh(_)) || pane.terminal.opener().is_none() {
            return false;
        }
        let id = pane.id;
        if let Some(idx) = self.tabs.iter().position(|tab| tab.files().is_some_and(|files| files.pane == id)) {
            self.select_tab(idx);
            return true;
        }
        if let Some(files) = self.files_tab(pane) {
            self.push_tab(TabContent::Files(Box::new(files)));
        }
        true
    }

    /// A new files tab over `pane`'s connection; `None` for a local shell,
    /// or if its session didn't start.
    fn files_tab(&self, pane: &Pane) -> Option<FilesTab> {
        let (Some(opener), PaneOrigin::Ssh(target)) = (pane.terminal.opener(), &pane.origin) else { return None };
        let label = pane.default_title.clone();
        let proxy = self.proxy.clone();
        let wake = Arc::new(move || drop(proxy.send_event(UserEvent::Files)));
        let remote = Remote::spawn(Arc::new(opener), &label, wake)
            .inspect_err(|err| log::error!("failed to start SFTP for {label}: {err}"))
            .ok()?;
        // As saved now, not as when the terminal opened. Live pairs sync in
        // the background session instead.
        let all = self.sidebar.host_syncs(&target.name).unwrap_or_else(|| target.syncs.clone());
        let syncs: Vec<_> = all.into_iter().filter(|pair| !pair.live).collect();
        if !syncs.is_empty() {
            remote.send(SftpCommand::SetSyncs { login: target.label.clone(), pairs: syncs.clone() });
        }
        let mut files = FilesTab {
            pane: pane.id,
            host_name: target.name.clone(),
            login: login_of(target),
            label,
            syncs,
            remote,
            panel: FilesPanel::new(),
            title: String::new(),
            attention: false,
        };
        files.refresh_title();
        Some(files)
    }

    /// A terminal logged in to `login` is there: files tabs of that login
    /// whose own terminal is gone use it from now on.
    fn adopt_files_tabs(&mut self, pane: usize, login: &(String, u16, String), opener: &Opener) {
        let orphaned: Vec<usize> = (0..self.tabs.len())
            .filter(|&idx| self.tabs[idx].files().is_some_and(|files| &files.login == login && self.locate(files.pane).is_none()))
            .collect();
        for idx in orphaned {
            if let TabContent::Files(files) = &mut self.tabs[idx].content {
                files.pane = pane;
                files.remote.send(SftpCommand::Rebind(Arc::new(opener.clone())));
            }
        }
    }

    /// A terminal logged in to `target` started: its live synced folders get
    /// a background session -- or the one there is takes this terminal's
    /// connection if its own terminal is gone, and the pairs as they're
    /// configured now.
    fn sync_in_background(&mut self, pane: usize, target: &SshTarget, opener: &Opener) {
        let login = login_of(target);
        let all = self.sidebar.host_syncs(&target.name).unwrap_or_else(|| target.syncs.clone());
        let pairs: Vec<_> = all.into_iter().filter(|pair| pair.live).collect();
        let at = self.sync_jobs.iter().position(|job| job.login == login);
        if let Some(at) = at {
            let orphaned = self.locate(self.sync_jobs[at].pane).is_none();
            let job = &mut self.sync_jobs[at];
            if orphaned {
                job.pane = pane;
                job.remote.send(SftpCommand::Rebind(Arc::new(opener.clone())));
            }
            // The host form changed meanwhile (else it'd start over).
            if job.pairs != pairs {
                job.pairs = pairs.clone();
                job.remote.send(SftpCommand::SetSyncs { login: target.label.clone(), pairs });
            }
            return;
        }
        if pairs.is_empty() {
            return;
        }
        let proxy = self.proxy.clone();
        let wake = Arc::new(move || drop(proxy.send_event(UserEvent::Sync)));
        let label = format!("sync {}", target.label);
        match Remote::spawn(Arc::new(opener.clone()), &label, wake) {
            Ok(remote) => {
                remote.send(SftpCommand::SetSyncs { login: target.label.clone(), pairs: pairs.clone() });
                let (host_name, label) = (target.name.clone(), target.label.clone());
                self.sync_jobs.push(SyncJob { login, host_name, label, pane, pairs, remote });
            }
            Err(err) => log::error!("failed to start the folder sync for {}: {err}", target.label),
        }
    }

    /// The saved hosts changed (a host form was saved): files tabs and
    /// background syncs take their folder pairs as they are now, and
    /// terminals of a host that just got live pairs start syncing them.
    fn refresh_syncs(&mut self) {
        let generation = self.sidebar.hosts_generation();
        if generation == self.hosts_seen {
            return;
        }
        self.hosts_seen = generation;
        for tab in &mut self.tabs {
            let TabContent::Files(files) = &mut tab.content else { continue };
            let Some(all) = self.sidebar.host_syncs(&files.host_name) else { continue };
            let syncs: Vec<_> = all.into_iter().filter(|pair| !pair.live).collect();
            if syncs != files.syncs {
                files.syncs = syncs.clone();
                files.remote.send(SftpCommand::SetSyncs { login: files.label.clone(), pairs: syncs });
            }
        }
        for job in &mut self.sync_jobs {
            let Some(all) = self.sidebar.host_syncs(&job.host_name) else { continue };
            let pairs: Vec<_> = all.into_iter().filter(|pair| pair.live).collect();
            if pairs != job.pairs {
                job.pairs = pairs.clone();
                job.remote.send(SftpCommand::SetSyncs { login: job.label.clone(), pairs });
            }
        }
        let terminals: Vec<(usize, SshTarget, Opener)> = self
            .tabs
            .iter()
            .filter_map(Tab::panes)
            .flat_map(|panes| &panes.panes)
            .filter_map(|pane| match (&pane.origin, pane.terminal.opener()) {
                (PaneOrigin::Ssh(target), Some(opener)) => Some((pane.id, (**target).clone(), opener)),
                _ => None,
            })
            .collect();
        for (pane, target, opener) in terminals {
            self.sync_in_background(pane, &target, &opener);
        }
    }

    /// A background sync changed: shown only in a files tab of its login.
    fn sync_changed(&mut self) {
        if self.tabs.get(self.active_tab).and_then(Tab::files).is_some() {
            self.window.request_redraw();
        }
    }

    /// A file dropped onto the window: uploaded into the folder a files tab
    /// shows, if that's the tab in view.
    fn dropped_file(&mut self, path: PathBuf) {
        let Some(files) = self.tabs.get(self.active_tab).and_then(Tab::files) else { return };
        let remote_dir = files.remote.state().dir.clone();
        if !remote_dir.is_empty() {
            files.remote.send(SftpCommand::Upload { local: path, remote_dir });
        }
    }

    /// A files tab's session changed: new titles, and a nudge when an edit
    /// needs the user while its tab isn't in view.
    fn files_changed(&mut self) {
        let mut nudge = false;
        for (idx, tab) in self.tabs.iter_mut().enumerate() {
            if let TabContent::Files(files) = &mut tab.content
                && files.refresh_title()
                && (idx != self.active_tab || !self.focused)
            {
                nudge = true;
            }
        }
        if nudge {
            self.window.request_user_attention(Some(UserAttentionType::Informational));
        }
        // It may show another folder.
        self.session_changed();
        self.update_window_title();
        self.window.request_redraw();
    }

    /// What the files tab at `tab_idx` asked for.
    fn apply_files_action(&mut self, tab_idx: usize, action: FilesAction) {
        let Some(TabContent::Files(files)) = self.tabs.get(tab_idx).map(|tab| &tab.content) else { return };
        let (pane, label) = (files.pane, files.label.clone());
        match action {
            FilesAction::Remote(command) => files.remote.send(command),
            FilesAction::Background(command) => {
                if let Some(job) = self.sync_jobs.iter().find(|job| job.login == files.login) {
                    job.remote.send(command);
                }
            }
            // Try again on its terminal -- or on any other with that login.
            FilesAction::Reconnect => {
                let login = files.login.clone();
                let own = self.locate(pane).map(|(tab, idx)| (pane, tab, idx));
                let any = self.tabs.iter().enumerate().find_map(|(tab, t)| {
                    let panes = t.panes()?;
                    panes.panes.iter().enumerate().find_map(|(idx, p)| match &p.origin {
                        PaneOrigin::Ssh(target) if login_of(target) == login => Some((p.id, tab, idx)),
                        _ => None,
                    })
                });
                match own.or(any) {
                    Some((id, tab, idx)) => {
                        let opener = self.tabs[tab].panes().expect("found").panes[idx].terminal.opener();
                        if let (Some(opener), Some(TabContent::Files(files))) =
                            (opener, self.tabs.get_mut(tab_idx).map(|tab| &mut tab.content))
                        {
                            files.pane = id;
                            files.remote.send(SftpCommand::Rebind(Arc::new(opener)));
                        }
                    }
                    None => log::info!("no terminal logged in to {label} to reconnect files over"),
                }
            }
            // Into the terminal like a paste, run; then over to that terminal,
            // where sudo asks for the password.
            FilesAction::RunSudo { edit, command } => {
                let Some((pane_tab, idx)) = self.locate(pane) else { return };
                let terminal = &self.tabs[pane_tab].panes().expect("located").panes[idx].terminal;
                let bytes = {
                    let mut term = terminal.term.lock();
                    if term.renderable_content().display_offset != 0 {
                        term.scroll_display(Scroll::Bottom);
                    }
                    input::paste_to_bytes(&command, *term.mode(), true)
                };
                if let Some(bytes) = bytes {
                    terminal.send_input(bytes);
                }
                files.remote.send(SftpCommand::EditAction { id: edit, action: EditAction::SudoStarted });
                self.select_tab(pane_tab);
                self.focus_pane(pane);
            }
        }
        self.window.request_redraw();
    }

    /// `terminaal --quake` again: hide the drop-down window, or bring it
    /// back. Up but without the keyboard (another window was clicked while
    /// it stays up), it comes back with the keyboard instead: a layer
    /// surface can't ask for the focus, a new one gets it.
    fn toggle_quake(&mut self) {
        match &self.window {
            AppWindow::Layer(window) => {
                let (shown, focused) = (window.layer.borrow().is_shown(), self.focused);
                if shown {
                    self.hide_quake();
                }
                if !shown || !focused {
                    self.show_quake();
                }
            }
            // No layer shell: a plain window that shows and hides --
            // shown but behind another, it comes to the front instead.
            AppWindow::Winit(window) => {
                let visible = window.is_visible().unwrap_or(false);
                if visible && self.focused {
                    window.set_visible(false);
                } else {
                    window.set_visible(true);
                    window.focus_window();
                }
            }
        }
    }

    /// Take the drop-down window away. Its terminals run on.
    fn hide_quake(&mut self) {
        let AppWindow::Layer(window) = &self.window else { return };
        // Everything on the surface goes before it.
        if let Some(mut blur) = self.blur.take() {
            blur.set(false, (0, 0));
        }
        self.gpu.surface = None;
        window.layer.borrow_mut().hide();
        window.redraw.set(false);
        self.focused = false;
        self.close_context_menu();
        self.close_palette();
        self.paste_warning = None;
        self.hints = None;
        self.answer_clipboard_request(clipboard_request::Choice::Deny);
        self.drag = None;
        self.drag_scroll_at = None;
    }

    fn show_quake(&mut self) {
        let AppWindow::Layer(window) = &self.window else { return };
        let Some((_, (width, height), scale)) = window.layer.borrow_mut().show(self.config.quake_height()) else { return };
        let rescaled = scale != window.scale.get();
        window.size.set(PhysicalSize::new(width, height));
        window.scale.set(scale);
        let Some(target) = self.window.gpu_target() else { return };
        self.gpu.set_target(target, (width, height));
        self.quad_renderer.resize(&self.gpu.queue, width as f32, height as f32);
        self.image_renderer.resize(&self.gpu.queue, width as f32, height as f32);
        self.blur = layer_blur(&self.window);
        // Blur and translucency go on the new surface.
        self.blurred = false;
        self.apply_transparency();
        if rescaled {
            self.update_font();
        }
        self.relayout();
        self.window.request_redraw();
    }

    /// Wayland events of the drop-down window, and a frame if one is due.
    fn pump_layer(&mut self) {
        let AppWindow::Layer(window) = &self.window else { return };
        let events = window.layer.borrow_mut().dispatch();
        for event in events {
            self.layer_event(event);
            if self.exiting {
                return;
            }
        }
        if let AppWindow::Layer(window) = &self.window
            && window.redraw.replace(false)
        {
            self.redraw();
        }
    }

    /// What `window_event` does for winit's events, for the layer surface's.
    fn layer_event(&mut self, event: LayerEvent) {
        match &event {
            LayerEvent::Button(_, ElementState::Pressed) if self.dismiss_splash() => return,
            LayerEvent::Key(key) if key.state == ElementState::Pressed => drop(self.dismiss_splash()),
            _ => {}
        }
        let for_ui = match &event {
            LayerEvent::Key(key) => key.state == ElementState::Released || self.ui_has_keyboard(),
            _ => true,
        };
        let clipboard = &mut self.clipboard;
        if for_ui && self.ui.on_layer_event(&event, || clipboard.as_mut().and_then(|c| c.get_text().ok())) {
            let relevant = match &event {
                LayerEvent::PointerMoved(position) => {
                    self.over_ui((position.x, position.y)) || self.over_ui(self.last_cursor_pos)
                }
                _ => true,
            };
            if relevant {
                self.window.request_redraw();
            }
        }
        match event {
            LayerEvent::Resized { width, height, scale } => {
                let AppWindow::Layer(window) = &self.window else { return };
                let rescaled = scale != window.scale.get();
                window.size.set(PhysicalSize::new(width, height));
                window.scale.set(scale);
                if rescaled {
                    self.update_font();
                }
                self.resize(width, height);
            }
            LayerEvent::Closed => self.hide_quake(),
            LayerEvent::Focused(focused) => {
                self.focused = focused;
                if !focused && self.config.quake_hide_on_unfocus {
                    self.hide_quake();
                }
            }
            LayerEvent::Modifiers(modifiers) => {
                self.modifiers = modifiers;
                self.update_link();
            }
            LayerEvent::Key(key) => self.handle_keyboard_input(key),
            LayerEvent::PointerMoved(position) => self.on_cursor_moved(position),
            LayerEvent::PointerLeft => {
                self.set_hovered(None);
                if self.drag.is_none() {
                    self.set_divider_hovered(None);
                }
            }
            LayerEvent::Button(button, state) => self.on_mouse_input(button, state),
            LayerEvent::Wheel(delta) => self.on_mouse_wheel(delta),
        }
    }

    /// Something the session keeps changed: write it soon.
    fn session_changed(&mut self) {
        if let Some(store) = &mut self.session
            && store.save_at.is_none()
        {
            store.save_at = Some(Instant::now() + SESSION_SAVE_DELAY);
        }
    }

    /// Write the session now if it differs from the file -- unless
    /// restoring is switched off.
    fn save_session(&mut self) {
        if !self.config.restore_session {
            return;
        }
        let current = self.session_snapshot();
        let Some(store) = &mut self.session else { return };
        store.save_at = None;
        if current == store.saved {
            return;
        }
        match current.save(&store.path) {
            Ok(()) => store.saved = current,
            Err(err) => log::warn!("failed to save session to {}: {err}", store.path.display()),
        }
    }

    /// The tabs as the session file keeps them.
    fn session_snapshot(&self) -> Session {
        let kept: Vec<usize> = (0..self.tabs.len()).filter(|&idx| !self.tabs[idx].installs_key()).collect();
        let tabs = kept.iter().map(|&idx| self.saved_tab(&self.tabs[idx])).collect();
        // The active tab, or the kept one before it.
        let active = kept.iter().rposition(|&idx| idx <= self.active_tab).unwrap_or(0);
        Session { active, tabs }
    }

    /// One tab in that form -- for the session, and for reopening it
    /// after it was closed ([`AppState::remember_closed`]).
    fn saved_tab(&self, tab: &Tab) -> SavedTab {
        match &tab.content {
            TabContent::Terminals(panes) => {
                let order = panes.layout.ids();
                let index = |id: usize| order.iter().position(|&other| other == id).unwrap_or(0);
                let saved = order
                    .iter()
                    .filter_map(|&id| panes.panes.iter().find(|pane| pane.id == id))
                    .map(|pane| match &pane.origin {
                        PaneOrigin::Shell(shell) => SavedPane::Shell {
                            shell: shell.path.clone(),
                            cwd: pane.local_cwd(&self.hostname).or_else(|| pane.start_cwd.clone()),
                        },
                        PaneOrigin::Ssh(target) => SavedPane::ssh(target),
                        PaneOrigin::Tn5250(target) => SavedPane::Tn5250 { host: target.name.clone() },
                    })
                    .collect();
                let mut layout = panes.layout.clone();
                layout.map_ids(&index);
                SavedTab::Terminals { layout, focus: index(panes.focus), zoomed: panes.zoomed, panes: saved }
            }
            TabContent::Settings { .. } => SavedTab::Settings,
            TabContent::Files(files) => SavedTab::Files {
                host: files.host_name.clone(),
                user: files.login.2.clone(),
                dir: files.remote.state().dir.clone(),
            },
        }
    }

    /// Open the tabs of a saved session. What can't be opened any more --
    /// a host that's gone, a files tab without its terminal -- is left out.
    fn restore_session(&mut self, saved: Session) {
        let mut catalog = None;
        let mut tabs: Vec<Tab> = Vec::new();
        let mut active = 0;
        let mut files = Vec::new();
        for (idx, tab) in saved.tabs.into_iter().enumerate() {
            if idx == saved.active {
                active = tabs.len();
            }
            let content = match tab {
                SavedTab::Terminals { layout, focus, zoomed, panes } => {
                    match self.restore_panes(&layout, focus, zoomed, panes, &mut catalog) {
                        Some(panes) => TabContent::Terminals(panes),
                        None => continue,
                    }
                }
                SavedTab::Settings if !tabs.iter().any(Tab::is_settings) => {
                    TabContent::Settings { title: t!("sidebar-settings") }
                }
                SavedTab::Settings => continue,
                // Once all terminals are there: the one it goes over may
                // come later.
                SavedTab::Files { host, user, dir } => {
                    files.push((tabs.len(), idx == saved.active, host, user, dir));
                    continue;
                }
            };
            tabs.push(Tab { content });
        }
        // From the back, so the positions in front stay right.
        for (at, was_active, host, user, dir) in files.into_iter().rev() {
            let pane = tabs.iter().filter_map(Tab::panes).flat_map(|panes| &panes.panes).find(|pane| {
                matches!(&pane.origin, PaneOrigin::Ssh(target) if target.name == host && target.user == user)
            });
            let Some(files) = pane.and_then(|pane| self.files_tab(pane)) else {
                log::info!("session: no terminal for the files tab of {user}@{host}");
                continue;
            };
            if !dir.is_empty() {
                files.remote.send(SftpCommand::List(Some(dir)));
            }
            if was_active {
                active = at;
            } else if at <= active {
                active += 1;
            }
            tabs.insert(at, Tab { content: TabContent::Files(Box::new(files)) });
        }
        if tabs.is_empty() {
            return;
        }
        self.tabs = tabs;
        self.active_tab = active.min(self.tabs.len() - 1);
        self.relayout();
        self.switched_tab();
    }

    /// A saved tab's terminals, started at their places in its layout.
    /// Those that can't start drop out of it; `None` if none is left.
    fn restore_panes(
        &mut self,
        layout: &panes::Node,
        focus: usize,
        zoomed: bool,
        saved: Vec<SavedPane>,
        catalog: &mut Option<Result<Catalog, String>>,
    ) -> Option<Panes> {
        let Some(mut layout) = SavedTab::checked_layout(layout, saved.len()) else {
            log::warn!("session: tab with a broken layout left out");
            return None;
        };
        let default_shell = self.default_shell();
        let mut origins = Vec::with_capacity(saved.len());
        for (idx, pane) in saved.into_iter().enumerate() {
            let origin = match pane {
                SavedPane::Shell { shell, cwd } => {
                    let shell = if shell.is_file() { InstalledShell::new(shell) } else { default_shell.clone() };
                    Some((PaneOrigin::Shell(shell), cwd.filter(|cwd| cwd.is_dir())))
                }
                SavedPane::Ssh { host, user } => {
                    let catalog = catalog.get_or_insert_with(Catalog::load);
                    let target = catalog.as_ref().map_err(Clone::clone).and_then(|catalog| session::ssh_target(catalog, &host, &user));
                    target
                        .inspect_err(|err| log::warn!("session: can't connect to {user}@{host} again: {err}"))
                        .ok()
                        .map(|target| (PaneOrigin::Ssh(Box::new(target)), None))
                }
                SavedPane::Tn5250 { host } => {
                    let catalog = catalog.get_or_insert_with(Catalog::load);
                    let target = catalog.as_ref().map_err(Clone::clone).and_then(|catalog| {
                        let found = catalog.find(&host).filter(|found| found.is_tn5250());
                        found.ok_or_else(|| format!("no IBM i host named {host:?}"))?.tn5250_target()
                    });
                    target
                        .inspect_err(|err| log::warn!("session: can't connect to {host} again: {err}"))
                        .ok()
                        .map(|target| (PaneOrigin::Tn5250(Box::new(target)), None))
                }
            };
            if origin.is_none() && !layout.remove(idx) {
                return None;
            }
            origins.push(origin);
        }
        let mut panes: Vec<Pane> = Vec::new();
        let mut ids = vec![usize::MAX; origins.len()];
        for (idx, rect) in layout.clone().layout(self.console_rect(), self.divider_gap()) {
            let Some((origin, cwd)) = origins[idx].take() else { continue };
            match self.spawn_pane(origin, cwd, rect, Run::default()) {
                Ok(pane) => {
                    ids[idx] = pane.id;
                    panes.push(pane);
                }
                Err(err) => {
                    log::error!("session: failed to open a pane: {err}");
                    if !layout.remove(idx) && panes.is_empty() {
                        return None;
                    }
                }
            }
        }
        if panes.is_empty() {
            return None;
        }
        layout.map_ids(&|idx| ids[idx]);
        let focus = ids.get(focus).copied().filter(|&id| id != usize::MAX).unwrap_or(panes[0].id);
        Some(Panes { layout, panes, focus, zoomed })
    }

    /// Give the keyboard to the pane with this id in the active tab.
    fn focus_pane(&mut self, id: usize) {
        let Some(panes) = self.tabs.get_mut(self.active_tab).and_then(Tab::panes_mut) else { return };
        if panes.focus == id || !panes.panes.iter().any(|pane| pane.id == id) {
            return;
        }
        panes.focus = id;
        if panes.zoomed {
            self.relayout();
        }
        self.switched_pane();
    }

    /// Move the keyboard to the neighbouring pane. A zoomed tab stays
    /// zoomed and shows that one instead.
    fn focus_pane_towards(&mut self, direction: Direction) -> bool {
        let (area, gap) = (self.console_rect(), self.divider_gap());
        let Some(panes) = self.tabs.get(self.active_tab).and_then(Tab::panes) else { return false };
        if let Some(to) = panes::neighbour(&panes.layout.layout(area, gap), panes.focus, direction) {
            self.focus_pane(to);
        }
        true
    }

    /// Move the divider along the focused pane's `direction` edge that
    /// way, by a cell or two -- the keyboard's version of dragging it.
    /// At the window's edge the opposite divider moves instead, so the
    /// key always moves a line in its own direction.
    fn resize_pane(&mut self, direction: Direction) -> bool {
        let (area, gap, padding, cell) = (self.console_rect(), self.divider_gap(), self.padding(), self.text.cell);
        let Some(panes) = self.tabs.get(self.active_tab).and_then(Tab::panes) else { return false };
        if panes.zoomed {
            return true;
        }
        let rects = panes.layout.layout(area, gap);
        let dividers = panes.layout.dividers(area, gap);
        let Some(divider) = panes::divider_towards(&dividers, &rects, panes.focus, direction) else { return true };
        let (pos, min, step) = match divider.axis {
            Axis::Horizontal => (
                divider.rect.x + gap / 2.0,
                2.0 * padding + MIN_PANE_COLS as f32 * cell.width,
                RESIZE_STEP_COLUMNS * cell.width,
            ),
            Axis::Vertical => (
                divider.rect.y + gap / 2.0,
                2.0 * padding + MIN_PANE_ROWS as f32 * cell.height,
                RESIZE_STEP_ROWS * cell.height,
            ),
        };
        let pos = match direction {
            Direction::Left | Direction::Up => pos - step,
            Direction::Right | Direction::Down => pos + step,
        };
        let ratio = panes::ratio_at(&divider, pos, gap, min);
        if let Some(panes) = self.tabs.get_mut(self.active_tab).and_then(Tab::panes_mut) {
            panes.layout.set_ratio(divider.split, ratio);
        }
        self.relayout();
        self.session_changed();
        true
    }

    /// Let the focused pane and the one in that direction trade places.
    /// The keyboard stays with it, in its new spot.
    fn swap_pane(&mut self, direction: Direction) -> bool {
        let (area, gap) = (self.console_rect(), self.divider_gap());
        let Some(panes) = self.tabs.get(self.active_tab).and_then(Tab::panes) else { return false };
        let Some(other) = panes::neighbour(&panes.layout.layout(area, gap), panes.focus, direction) else {
            return true;
        };
        if let Some(panes) = self.tabs.get_mut(self.active_tab).and_then(Tab::panes_mut) {
            panes.layout.swap(panes.focus, other);
        }
        self.relayout();
        self.session_changed();
        self.window.request_redraw();
        true
    }

    /// Show the focused pane alone, or all panes again.
    fn toggle_zoom(&mut self) -> bool {
        let Some(panes) = self.tabs.get_mut(self.active_tab).and_then(Tab::panes_mut) else { return false };
        if panes.panes.len() > 1 {
            panes.zoomed = !panes.zoomed;
            self.relayout();
        }
        true
    }

    fn next_tab(&mut self) {
        if self.tabs.len() < 2 {
            return;
        }
        self.active_tab = (self.active_tab + 1) % self.tabs.len();
        self.switched_tab();
    }

    fn prev_tab(&mut self) {
        if self.tabs.len() < 2 {
            return;
        }
        self.active_tab = (self.active_tab + self.tabs.len() - 1) % self.tabs.len();
        self.switched_tab();
    }

    fn select_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() || idx == self.active_tab {
            return;
        }
        self.active_tab = idx;
        self.switched_tab();
    }

    fn current_tab(&self) -> &Tab {
        &self.tabs[self.active_tab]
    }

    /// The focused pane of the active tab; `None` on the settings tab.
    fn current_pane(&self) -> Option<&Pane> {
        self.tabs.get(self.active_tab).and_then(Tab::focused)
    }

    /// The focused pane's shell session; `None` on the settings tab.
    fn current_terminal(&self) -> Option<&TerminalSession> {
        self.current_pane().map(|pane| &pane.terminal)
    }

    /// Tab index and index among its panes of the pane with this id.
    fn locate(&self, id: usize) -> Option<(usize, usize)> {
        self.tabs.iter().enumerate().find_map(|(tab_idx, tab)| {
            let idx = tab.panes()?.panes.iter().position(|pane| pane.id == id)?;
            Some((tab_idx, idx))
        })
    }

    fn pane_mut(&mut self, (tab_idx, idx): (usize, usize)) -> Option<&mut Pane> {
        self.tabs.get_mut(tab_idx)?.panes_mut()?.panes.get_mut(idx)
    }

    /// The pane with this id is on screen: in the active tab and not
    /// hidden by another one's zoom.
    fn pane_visible(&self, id: usize) -> bool {
        self.tabs.get(self.active_tab).and_then(Tab::panes).is_some_and(|panes| {
            panes.panes.iter().any(|pane| pane.id == id) && panes.is_visible(id)
        })
    }

    /// The pane of the active tab under the physical pixel `x`/`y`.
    fn pane_at(&self, x: f64, y: f64) -> Option<&Pane> {
        let panes = self.tabs.get(self.active_tab)?.panes()?;
        panes.visible().find(|pane| pane.rect.contains(x as f32, y as f32))
    }

    /// The line between two panes under `x`/`y`, give or take a few
    /// pixels -- it's only one wide.
    fn divider_at(&self, x: f64, y: f64) -> Option<Divider> {
        let panes = self.tabs.get(self.active_tab)?.panes()?;
        if panes.zoomed || self.over_ui((x, y)) {
            return None;
        }
        let slop = 3.0 * self.window.scale_factor() as f32;
        let (x, y) = (x as f32, y as f32);
        panes.layout.dividers(self.console_rect(), self.divider_gap()).into_iter().find(|divider| {
            let r = divider.rect;
            let grown = match divider.axis {
                Axis::Horizontal => LabelRect { x: r.x - slop, w: r.w + 2.0 * slop, ..r },
                Axis::Vertical => LabelRect { y: r.y - slop, h: r.h + 2.0 * slop, ..r },
            };
            grown.contains(x, y)
        })
    }

    /// What the sidebar's command buttons should build for: the active
    /// tab's system, with the configured one winning for a local shell.
    /// `None` while the settings tab is showing -- no shell to send to.
    fn command_target(&self) -> Option<Target> {
        // An IBM i screen has no shell to type commands into.
        let pane = self.current_pane().filter(|pane| !pane.terminal.is_tn5250())?;
        let mut target = self.target_of(pane);
        target.terminals = self.input_panes().len();
        Some(target)
    }

    /// The system and host of `pane`, with the configured system winning
    /// for a local shell. On Windows a local shell's commands depend on
    /// the shell: PowerShell's or cmd's.
    fn target_of(&self, pane: &Pane) -> Target {
        let mut target = pane.terminal.command_target();
        #[cfg(windows)]
        if let (PaneOrigin::Shell(shell), Some(system)) = (&pane.origin, &mut target.system) {
            system.family = match shell.kind {
                ShellKind::PowerShell => crate::commands::Family::Windows,
                _ if shell.name.eq_ignore_ascii_case("cmd") => crate::commands::Family::WindowsCmd,
                _ => crate::commands::Family::Unknown,
            };
        }
        if target.host.is_none() && let Some(family) = self.config.system() {
            target.system = Some(System { family, ..target.system.unwrap_or_default() });
            target.configured = true;
        }
        target
    }

    /// A pane printed something: SSH terminals that just logged in start
    /// waiting for their startup commands, and waiting ones note the time.
    fn pane_output(&mut self, at: (usize, usize)) {
        let Some(pane) = self.pane_mut(at) else { return };
        if matches!(pane.origin, PaneOrigin::Ssh(_)) {
            let connection = pane.terminal.opener().map_or(0, |opener| opener.connection());
            if connection != 0 && connection != pane.startup_connection {
                pane.startup_connection = connection;
                pane.startup = Some(Startup::new(false));
            }
        }
        if let Some(startup) = &mut pane.startup {
            startup.output_at = Some(Instant::now());
        }
        // Coalesce a burst: the look happens once output has held still
        // for `PROGRAM_POLL`, so starting and ending a program both show
        // up (its own output, then the prompt after it).
        if pane.terminal.is_local() && pane.program_check.is_none() {
            pane.program_check = Some(Instant::now() + PROGRAM_POLL);
        }
    }

    /// When a pane wants its foreground program looked up again.
    fn program_due(&self) -> Option<Instant> {
        self.tabs.iter().filter_map(Tab::panes).flat_map(|panes| &panes.panes).filter_map(|pane| pane.program_check).min()
    }

    /// Look up the foreground program of every pane whose look is due and
    /// retitle it where that changed.
    fn check_programs(&mut self) {
        let now = Instant::now();
        let hostname = self.hostname.clone();
        let mut changed = false;
        for tab in self.tabs.iter_mut() {
            let Some(panes) = tab.panes_mut() else { continue };
            for pane in panes.panes.iter_mut() {
                if pane.program_check.is_none_or(|at| now < at) {
                    continue;
                }
                pane.program_check = None;
                let program = pane.terminal.foreground_program();
                // At the prompt, whatever title stands is the shell's.
                if program.is_none() && pane.shell_title != pane.program_title {
                    pane.shell_title = pane.program_title.clone();
                }
                if program != pane.program {
                    pane.program = program;
                    pane.refresh_title(&hostname);
                    changed = true;
                }
            }
        }
        if changed {
            self.update_window_title();
            self.window.request_redraw();
        }
    }

    /// When the next waiting startup commands are due.
    fn startup_due(&self) -> Option<Instant> {
        self.tabs.iter().filter_map(Tab::panes).flat_map(|panes| &panes.panes).filter_map(|pane| Some(pane.startup.as_ref()?.due())).min()
    }

    /// Run the startup commands that are due.
    fn run_due_startups(&mut self) {
        let now = Instant::now();
        let due: Vec<(usize, usize)> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(tab, t)| Some((tab, t.panes()?)))
            .flat_map(|(tab, panes)| {
                panes.panes.iter().enumerate().filter(|(_, pane)| pane.startup.as_ref().is_some_and(|s| s.due() <= now)).map(move |(idx, _)| (tab, idx))
            })
            .collect();
        for at in due {
            self.run_startup(at);
        }
    }

    /// The shell at `at` is ready: in go the snippets that run by
    /// themselves there.
    fn run_startup(&mut self, (tab, idx): (usize, usize)) {
        let Some(pane) = self.tabs.get_mut(tab).and_then(Tab::panes_mut).and_then(|panes| panes.panes.get_mut(idx)) else { return };
        if pane.startup.take().is_none() {
            return;
        }
        let queued = pane.queued.take();
        let pane = &self.tabs[tab].panes().expect("found above").panes[idx];
        let ssh = matches!(pane.origin, PaneOrigin::Ssh(_));
        let target = self.target_of(pane);
        let mut lines: Vec<(&str, bool)> = self
            .sidebar
            .snippets()
            .iter()
            .filter(|snippet| snippet.runs_at_start(ssh, &target))
            .map(|s| (s.command.as_str(), true))
            .collect();
        if lines.is_empty() && queued.is_none() {
            return;
        }
        log::info!("running {} startup command(s) in {}", lines.len(), pane.default_title);
        lines.extend(queued.as_ref().map(|(line, run)| (line.as_str(), *run)));
        let mode = *pane.terminal.term.lock().mode();
        for (line, run) in lines {
            if let Some(bytes) = input::paste_to_bytes(line, mode, run) {
                pane.terminal.send_input(bytes);
            }
        }
    }

    /// A built-in command or a snippet, sent like a paste (several lines
    /// arrive as one) and run with `commands_run`.
    fn run_command(&mut self, line: String) {
        let run = self.config.commands_run;
        self.send_to_input_panes(|mode| input::paste_to_bytes(&line, mode, run));
    }

    /// A command button middle-clicked: the same in a new tab like the
    /// focused terminal -- its shell in its directory, or its SSH host
    /// logged into anew -- once that tab's shell is ready, after its own
    /// startup commands. Without a terminal in view, the default shell.
    fn run_command_in_new_tab(&mut self, line: String) {
        let (origin, cwd) = match self.tabs.get(self.active_tab).and_then(Tab::focused) {
            Some(pane) => (pane.origin.clone(), pane.local_cwd(&self.hostname)),
            None => (PaneOrigin::Shell(self.default_shell()), None),
        };
        let mut pane = match self.spawn_pane(origin, cwd, self.console_rect(), Run::default()) {
            Ok(pane) => pane,
            Err(err) => return log::error!("failed to open new tab: {err}"),
        };
        pane.queued = Some((line, self.config.commands_run));
        self.push_tab(TabContent::Terminals(Panes::new(pane)));
    }

    fn settings_active(&self) -> bool {
        self.tabs.get(self.active_tab).is_some_and(Tab::is_settings)
    }

    /// The active tab is a page egui draws: settings or files.
    fn page_active(&self) -> bool {
        self.tabs.get(self.active_tab).is_some_and(Tab::is_page)
    }

    fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
        let scale_factor = self.window.scale_factor() as f32;
        self.sidebar_width = if self.sidebar_visible { self.config.sidebar_width * scale_factor } else { 0.0 };
        if !self.sidebar_visible {
            self.give_keyboard_to_terminal();
        }
        self.set_hovered(None);
        self.relayout();
    }

    fn over_sidebar(&self, x: f64) -> bool {
        self.sidebar_visible && x < self.sidebar_width as f64
    }

    /// A physical-pixel position in egui points.
    fn to_points(&self, (x, y): (f64, f64)) -> egui::Pos2 {
        let ppp = self.ui.ctx.pixels_per_point();
        egui::pos2(x as f32 / ppp, y as f32 / ppp)
    }

    fn over_context_menu(&self, pos: (f64, f64)) -> bool {
        self.context_menu.as_ref().is_some_and(|menu| menu.contains(self.to_points(pos)))
    }

    /// The command palette or the paste dialog is at `pos`.
    fn over_popup(&self, pos: (f64, f64)) -> bool {
        self.command_palette.as_ref().is_some_and(|palette| palette.contains(self.to_points(pos)))
            || self.paste_warning.as_ref().is_some_and(|warning| warning.contains(self.to_points(pos)))
            || self.update.as_ref().is_some_and(|dialog| dialog.contains(self.to_points(pos)))
            || self.clipboard_request.as_ref().is_some_and(|request| request.prompt.contains(self.to_points(pos)))
    }

    /// The settings page is at `pos`: everything below the tab bar right
    /// of the sidebar, while the settings tab is showing.
    fn over_settings(&self, (x, y): (f64, f64)) -> bool {
        self.page_active() && !self.over_sidebar(x) && y >= self.tab_bar_height as f64
    }

    /// egui owns the mouse at `pos`: the sidebar, the settings page or the
    /// open context menu.
    fn over_ui(&self, pos: (f64, f64)) -> bool {
        self.over_sidebar(pos.0) || self.over_settings(pos) || self.over_context_menu(pos) || self.over_popup(pos)
    }

    /// Key presses go to egui rather than the terminal: the user clicked
    /// into the sidebar or the settings page and a widget there has focus.
    fn ui_has_keyboard(&self) -> bool {
        self.keyboard_to_ui && self.ui.wants_keyboard()
    }

    fn give_keyboard_to_terminal(&mut self) {
        if self.keyboard_to_ui {
            self.keyboard_to_ui = false;
            self.ui.release_keyboard();
            self.window.request_redraw();
        }
    }

    /// Where the panes go, in physical pixels: right of the sidebar and
    /// below the tab bar.
    fn console_rect(&self) -> LabelRect {
        let (width, height) = (self.gpu.surface_config.width as f32, self.gpu.surface_config.height as f32);
        LabelRect {
            x: self.sidebar_width,
            y: self.tab_bar_height,
            w: (width - self.sidebar_width).max(0.0),
            h: (height - self.tab_bar_height).max(0.0),
        }
    }

    /// Width of the line between two panes: one logical pixel.
    fn divider_gap(&self) -> f32 {
        self.window.scale_factor().round().max(1.0) as f32
    }

    fn padding(&self) -> f32 {
        self.config.padding * self.window.scale_factor() as f32
    }

    /// From the top of a pane's grid to the bottom of its last row.
    fn grid_span(&self, rect: LabelRect, size: GridSize) -> (f32, f32) {
        let top = self.pane_geometry(rect).origin_y;
        (top, top + size.screen_lines as f32 * self.text.cell.height)
    }

    /// `pane`'s scrollbar as it stands, `None` where it has none: turned
    /// off, nothing scrolled out yet, or a full-screen program.
    fn scrollbar_of(&self, pane: &Pane, active: bool) -> Option<Scrollbar> {
        if !self.config.scrollbar {
            return None;
        }
        let (history, offset) = {
            let term = pane.terminal.term.lock();
            if term.mode().contains(TermMode::ALT_SCREEN) {
                return None;
            }
            (term.grid().history_size(), term.grid().display_offset())
        };
        let scale = self.window.scale_factor() as f32;
        let span = self.grid_span(pane.rect, pane.size);
        Scrollbar::new(pane.rect, span, (history, pane.size.screen_lines, offset), scale, active)
    }

    /// The pane whose scrollbar can be taken hold of at `x`/`y`.
    fn scrollbar_at(&self, x: f64, y: f64) -> Option<usize> {
        let pane = self.pane_at(x, y)?;
        let scale = self.window.scale_factor() as f32;
        let span = self.grid_span(pane.rect, pane.size);
        if !scrollbar::hit(pane.rect, span, scale, x as f32, y as f32) {
            return None;
        }
        self.scrollbar_of(pane, true).map(|_| pane.id)
    }

    fn set_scrollbar_hover(&mut self, pane: Option<usize>) {
        if pane != self.scrollbar_hover {
            self.scrollbar_hover = pane;
            self.window.request_redraw();
        }
    }

    /// A press on pane `id`'s scrollbar at `y`: on the thumb it's held
    /// where it was grabbed, beside it the thumb jumps there (centred).
    fn start_scrollbar_drag(&mut self, id: usize, y: f32) {
        let Some(bar) = self.pane_at(self.last_cursor_pos.0, self.last_cursor_pos.1).and_then(|pane| self.scrollbar_of(pane, true))
        else {
            return;
        };
        let thumb = bar.thumb;
        let grab = if y >= thumb.y && y < thumb.y + thumb.h { y - thumb.y } else { thumb.h / 2.0 };
        self.drag = Some(Drag::Scrollbar { pane: id, grab });
        self.set_hovered(None);
        self.drag_scrollbar(id, grab);
    }

    /// Scroll pane `id` to where its thumb, held `grab` below its top, is
    /// under the pointer.
    fn drag_scrollbar(&mut self, id: usize, grab: f32) {
        let Some(pane) = self.tabs.get(self.active_tab).and_then(Tab::panes).and_then(|panes| panes.panes.iter().find(|pane| pane.id == id))
        else {
            return;
        };
        let Some(bar) = self.scrollbar_of(pane, true) else { return };
        let target = bar.offset_at(self.last_cursor_pos.1 as f32 - grab);
        let mut term = pane.terminal.term.lock();
        let current = term.grid().display_offset();
        if target != current {
            term.scroll_display(Scroll::Delta(target as i32 - current as i32));
            drop(term);
            self.window.request_redraw();
        }
    }

    /// The scrollbars of the panes on screen: while scrolled back, for a
    /// moment after scrolling, and while the pointer is on one.
    fn build_scrollbars(&mut self, views: &[PaneView]) {
        let now = Instant::now();
        let dragged = match self.drag {
            Some(Drag::Scrollbar { pane, .. }) => Some(pane),
            _ => None,
        };
        let color = self.theme.ui.see_through(self.ui_opacity()).text_weak;
        let mut hide_at: Option<Instant> = None;
        for view in views {
            let Some(at) = self.locate(view.id) else { continue };
            let active = dragged == Some(view.id) || self.scrollbar_hover == Some(view.id);
            let pane = &self.tabs[at.0].panes().expect("located").panes[at.1];
            let bar = self.scrollbar_of(pane, active);
            let offset = pane.terminal.term.lock().grid().display_offset();
            let Some(pane) = self.pane_mut(at) else { continue };
            // Scrolled since the last frame: show it for a moment.
            if offset != pane.scroll_seen {
                pane.scroll_seen = offset;
                pane.scrollbar_until = Some(now + SCROLLBAR_LINGER);
            }
            let lingering = pane.scrollbar_until.filter(|&until| until > now);
            let Some(bar) = bar.filter(|_| active || offset > 0 || lingering.is_some()) else { continue };
            if let Some(until) = lingering {
                hide_at = Some(hide_at.map_or(until, |at| at.min(until)));
            }
            let quad = |rect: LabelRect, alpha: f32| QuadInstance {
                offset: [rect.x, rect.y],
                size: [rect.w, rect.h],
                color: to_linear(color, alpha),
                radius: 0.0,
            };
            if active {
                self.quads.push(quad(bar.track, 0.15));
            }
            self.quads.push(quad(bar.thumb, if active { 0.85 } else { 0.55 }));
        }
        self.scrollbar_hide_at = hide_at;
    }

    /// Where the grid of a pane at `rect` starts: the configured padding
    /// in from its corner.
    fn pane_geometry(&self, rect: LabelRect) -> grid::GridGeometry {
        let padding = self.padding();
        grid::GridGeometry { origin_x: rect.x + padding, origin_y: rect.y + padding, cell: self.text.cell }
    }

    fn grid_size_in(&self, rect: LabelRect) -> GridSize {
        grid_size(rect, self.padding(), self.text.cell)
    }

    /// `None` when the tab bar is disabled in config.
    fn tab_bar_layout(&self) -> Option<TabBarLayout> {
        (self.tab_bar_height > 0.0).then(|| {
            let (width, scale) = (self.gpu.surface_config.width as f32, self.window.scale_factor() as f32);
            if self.integrated_title_bar() {
                let header = self.window_buttons.header();
                let buttons = ButtonsLayout::compute(header, self.maximized, self.tab_bar_height, width, scale);
                TabBarLayout::with_buttons(self.tabs.len(), self.sidebar_width, width, self.tab_bar_height, buttons, self.text.cell, scale)
            } else {
                TabBarLayout::compute(self.tabs.len(), self.sidebar_width, width, self.text.cell, scale)
            }
        })
    }

    /// No title bar from the desktop: minimize, maximize and close sit at
    /// the end of the tab bar. Not without the tab bar, not for the
    /// drop-down window, not on Windows (its title bar stays, with snap
    /// layouts on the maximize button).
    fn integrated_title_bar(&self) -> bool {
        cfg!(not(windows))
            && !self.dropdown
            && self.config.tab_bar
            && self.config.integrated_title_bar
            && self.window.winit().is_some()
    }

    /// The desktop's title bar and frame, unless the tab bar has the
    /// window buttons.
    fn apply_decorations(&self) {
        if self.dropdown {
            return;
        }
        if let Some(window) = self.window.winit() {
            window.set_decorations(!self.integrated_title_bar());
        }
    }

    /// Read what COSMIC says about its header bars (which buttons,
    /// density, icon theme, spacing, corners, colors) and load the icons
    /// -- at the start and whenever the desktop's theme changes. Nothing
    /// while the tab bar has no window buttons.
    fn refresh_window_buttons(&mut self) {
        if !self.integrated_title_bar() {
            return;
        }
        let header = crate::theme::cosmic::header(&crate::theme::cosmic::Roots::system());
        self.window_buttons.set_header(header, &crate::icon_theme::IconThemes::system());
        self.window_buttons.set_colors(self.theme.source == Source::Cosmic, &self.theme.ui, self.ui_opacity());
    }

    /// How tall the tab bar is now: as its text needs, at least as tall
    /// as COSMIC's header bars with the window buttons in it.
    fn current_tab_bar_height(&self) -> f32 {
        let scale = self.window.scale_factor() as f32;
        let header = self
            .integrated_title_bar()
            .then(|| window_buttons::header_height(self.window_buttons.header(), self.maximized, scale));
        tab_bar_height(&self.config, self.text.cell, scale, header)
    }

    /// The window's edge at `x`/`y`, where a press resizes it: only
    /// without the desktop's frame, and not while maximized.
    fn resize_edge(&self, x: f64, y: f64) -> Option<ResizeDirection> {
        if !self.integrated_title_bar() || self.maximized {
            return None;
        }
        let border = f64::from(window_buttons::RESIZE_BORDER) * self.window.scale_factor();
        let (width, height) = (f64::from(self.gpu.surface_config.width), f64::from(self.gpu.surface_config.height));
        let (left, right) = (x < border, x >= width - border);
        let (top, bottom) = (y < border, y >= height - border);
        match (top, bottom, left, right) {
            (true, _, true, _) => Some(ResizeDirection::NorthWest),
            (true, _, _, true) => Some(ResizeDirection::NorthEast),
            (_, true, true, _) => Some(ResizeDirection::SouthWest),
            (_, true, _, true) => Some(ResizeDirection::SouthEast),
            (true, ..) => Some(ResizeDirection::North),
            (_, true, ..) => Some(ResizeDirection::South),
            (_, _, true, _) => Some(ResizeDirection::West),
            (_, _, _, true) => Some(ResizeDirection::East),
            _ => None,
        }
    }

    fn set_resize_hovered(&mut self, edge: Option<ResizeDirection>) {
        if edge != self.resize_hovered {
            self.resize_hovered = edge;
            self.update_cursor_icon();
        }
    }

    /// A press on the tab bar where there's nothing: a second one in
    /// quick succession maximizes the window (or restores it), otherwise
    /// moving on moves the window.
    fn press_empty_bar(&mut self, x: f64, y: f64) {
        let now = Instant::now();
        let slop = WINDOW_DRAG_SLOP * self.window.scale_factor();
        let double = self.bar_press.take().is_some_and(|(at, px, py)| {
            now.saturating_duration_since(at) <= MULTI_CLICK_INTERVAL && (x - px).abs() <= slop && (y - py).abs() <= slop
        });
        if double {
            if let Some(window) = self.window.winit() {
                window.set_maximized(!window.is_maximized());
            }
            return;
        }
        self.bar_press = Some((now, x, y));
        self.drag = Some(Drag::Window { x, y });
    }

    /// A window button was clicked.
    fn window_button(&mut self, button: WindowButton) {
        match button {
            WindowButton::Close => {
                self.save_session();
                self.exiting = true;
            }
            WindowButton::Minimize => {
                if let Some(window) = self.window.winit() {
                    window.set_minimized(true);
                }
                // The pointer isn't over it any more once the window is back.
                self.set_hovered(None);
            }
            WindowButton::Maximize => {
                if let Some(window) = self.window.winit() {
                    window.set_maximized(!window.is_maximized());
                }
            }
        }
    }

    fn tab_bar_hit(&self, x: f64, y: f64) -> Option<TabBarHit> {
        self.tab_bar_layout()?.hit_test(x as f32, y as f32)
    }

    fn set_hovered(&mut self, hovered: Option<TabBarHit>) {
        if hovered == self.hovered {
            return;
        }
        self.hovered = hovered;
        self.update_cursor_icon();
        self.window.request_redraw();
    }

    fn update_cursor_icon(&self) {
        if let (Some(edge), None) = (self.resize_hovered, self.drag) {
            self.window.set_cursor(resize_cursor(edge));
            return;
        }
        let icon = match (self.divider_hovered, self.drag) {
            (_, Some(Drag::Divider(Divider { axis: Axis::Horizontal, .. }))) | (Some(Axis::Horizontal), None) => {
                CursorIcon::ColResize
            }
            (_, Some(Drag::Divider(_))) | (Some(Axis::Vertical), None) => CursorIcon::RowResize,
            _ if self.hovered.is_some() || self.link.is_some() => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        };
        self.window.set_cursor(icon);
    }

    fn set_divider_hovered(&mut self, axis: Option<Axis>) {
        if axis != self.divider_hovered {
            self.divider_hovered = axis;
            self.update_cursor_icon();
        }
    }

    /// Find the link under the mouse while Ctrl is held; underlined and
    /// opened by a click.
    fn update_link(&mut self) {
        let (x, y) = self.last_cursor_pos;
        let over_grid = self.modifiers.control_key()
            && self.drag.is_none()
            && self.context_menu.is_none()
            && !self.over_ui((x, y))
            && y >= self.tab_bar_height as f64
            && !self.search_bar.contains(x as f32, y as f32);
        let link = over_grid.then(|| self.link_at(x, y)).flatten();
        if link != self.link {
            self.link = link;
            self.update_cursor_icon();
            self.window.request_redraw();
        }
    }

    fn link_at(&mut self, x: f64, y: f64) -> Option<(usize, links::Link)> {
        let pane = self.pane_at(x, y)?;
        let (files, cwd) = (pane.terminal.is_local(), pane.local_cwd(&self.hostname));
        let (id, size, geometry) = (pane.id, pane.size, self.pane_geometry(pane.rect));
        let term = pane.terminal.term.clone();
        let term = term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) && term.mode().intersects(TermMode::MOUSE_MODE) {
            return None;
        }
        let (col, row, _) = pixel_to_cell(x, y, geometry, size);
        let offset = term.grid().display_offset() as i32;
        let point = Point::new(Line(row as i32 - offset), Column(col));
        self.links.at(&term, point, files, cwd.as_deref()).map(|link| (id, link))
    }

    fn update_window_title(&self) {
        let n = self.tabs.len();
        let title = self.current_tab().title();
        if n > 1 {
            self.window.set_title(&format!("[{}/{}] {title}", self.active_tab + 1, n));
        } else {
            self.window.set_title(title);
        }
    }

    fn reset_cursor_blink(&mut self) {
        self.cursor_visible = true;
        if self.config.cursor_blink {
            self.next_blink = Instant::now() + Duration::from_millis(self.config.cursor_blink_interval_ms);
        }
    }

    /// The splash's frames arrived. Dropped if the user already typed or
    /// clicked, or if they took so long that the shell is up anyway.
    fn start_splash(&mut self, frames: Result<SplashFrames, String>) {
        let Some(Splash::Loading { since }) = &self.splash else { return };
        let late = since.elapsed() > SPLASH_MAX_WAIT;
        self.splash = match frames {
            Ok(_) if late => {
                log::debug!("splash decoded too late, skipped");
                None
            }
            Ok(frames) => Some(Splash::play(&self.ui.ctx, frames)),
            Err(err) => {
                log::warn!("splash animation: {err}");
                None
            }
        };
        self.window.request_redraw();
    }

    /// End the splash early. Returns whether it was on screen.
    fn dismiss_splash(&mut self) -> bool {
        let Some(splash) = self.splash.take() else { return false };
        self.splash_redraw_at = None;
        self.window.request_redraw();
        splash.is_playing()
    }

    /// Earliest moment something needs a redraw without new input.
    fn next_wakeup(&self) -> Option<Instant> {
        let save_session = self.session.as_ref().and_then(|store| store.save_at);
        let key_repeat = match &self.window {
            AppWindow::Layer(window) => window.layer.borrow().next_repeat(),
            AppWindow::Winit(_) => None,
        };
        [
            self.config.cursor_blink.then_some(self.next_blink),
            self.ui_repaint_at,
            self.splash_redraw_at,
            save_session,
            key_repeat,
            self.startup_due(),
            self.silence_due(),
            self.program_due(),
            self.drag_scroll_at,
            self.scrollbar_hide_at,
            self.clipboard_request.as_ref().map(|request| request.expires),
        ]
            .into_iter()
            .flatten()
            .min()
    }

    fn copy_selection(&mut self) {
        if let Some(text) = self.current_terminal().and_then(|terminal| terminal.term.lock().selection_to_string()) {
            self.set_clipboard(text);
        }
    }

    /// The clipboard question answered (or dropped, as `Deny`): the
    /// program gets the clipboard or an empty one.
    fn answer_clipboard_request(&mut self, choice: clipboard_request::Choice) {
        let Some(request) = self.clipboard_request.take() else { return };
        let text = match choice {
            clipboard_request::Choice::Deny => String::new(),
            clipboard_request::Choice::Allow | clipboard_request::Choice::AllowTerminal => clipboard_text(&mut self.clipboard),
        };
        if let Some(at) = self.locate(request.pane)
            && let Some(pane) = self.pane_mut(at)
        {
            pane.clipboard_allowed |= choice == clipboard_request::Choice::AllowTerminal;
            pane.terminal.send_input((request.format)(&text).into_bytes());
        }
        self.window.request_redraw();
    }

    fn set_clipboard(&mut self, text: String) {
        let Some(clipboard) = self.clipboard.as_mut() else { return };
        if let Err(err) = clipboard.set_text(text) {
            log::warn!("failed to set clipboard: {err}");
        }
    }

    /// What the focused terminal's last command printed, into the
    /// clipboard -- if it printed anything. Not in a full-screen program,
    /// whose screen has no prompts.
    fn copy_last_output(&mut self) {
        let Some(terminal) = self.current_terminal() else { return };
        let text = {
            let term = terminal.term.lock();
            if term.mode().contains(TermMode::ALT_SCREEN) {
                return;
            }
            prompts::last_command(&term).map(|command| prompts::output_text(&term, &command))
        };
        match text {
            Some(text) if !text.is_empty() => self.set_clipboard(text),
            _ => log::debug!("no command output to copy"),
        }
    }

    /// A click on a prompt: select its command's block, prompt to output.
    fn select_command(&mut self, id: usize, point: Point) {
        let Some(pane) = self.tabs.get(self.active_tab).and_then(Tab::panes).and_then(|panes| {
            panes.panes.iter().find(|pane| pane.id == id)
        }) else {
            return;
        };
        let mut term = pane.terminal.term.lock();
        if let Some(command) = prompts::command_at(&term, point.line) {
            prompts::select(&mut term, &command);
        }
    }

    /// The grid point under the mouse in the focused pane.
    fn point_under_mouse(&self) -> Option<Point> {
        let pane = self.current_pane()?;
        let (x, y) = self.last_cursor_pos;
        let (col, row, _) = pixel_to_cell(x, y, self.pane_geometry(pane.rect), pane.size);
        let offset = pane.terminal.term.lock().grid().display_offset() as i32;
        Some(Point::new(Line(row as i32 - offset), Column(col)))
    }

    /// The output of the command under the mouse, or of the last one.
    fn output_under_mouse(&self) -> Option<String> {
        let point = self.point_under_mouse()?;
        let term = self.current_terminal()?.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let command = prompts::command_at(&term, point.line).or_else(|| prompts::last_command(&term))?;
        Some(prompts::output_text(&term, &command))
    }

    /// Type the clipboard's text into the terminal. With `run`, followed
    /// by exactly one Enter, whether or not the text already ended in a
    /// line break.
    fn paste_clipboard(&mut self, run: bool) {
        let Some(clipboard) = self.clipboard.as_mut() else { return };
        let text = match clipboard.get_text() {
            Ok(text) => text,
            Err(err) => return log::warn!("failed to read clipboard: {err}"),
        };
        let Some(term) = self.current_terminal().map(|terminal| terminal.term.clone()) else { return };
        // Into the query while it's being typed.
        if let Some(search) = self.search.as_mut().filter(|search| search.editing()) {
            search.push_str(&mut term.lock(), &text);
            self.window.request_redraw();
            return;
        }
        if self.config.paste_warning {
            let modes = self.input_modes();
            // Full-screen programs (editors) take lines as text.
            if !modes.iter().all(|mode| mode.contains(TermMode::ALT_SCREEN)) {
                let bracketed = modes.iter().all(|mode| mode.contains(TermMode::BRACKETED_PASTE));
                let reasons = paste_warning::check(&text, bracketed, run, modes.len());
                if !reasons.is_empty() {
                    self.close_context_menu();
                    self.paste_warning = Some(PasteWarning::new(text, run, reasons, modes.len()));
                    self.window.request_redraw();
                    return;
                }
            }
        }
        self.paste_text(&text, run);
    }

    fn paste_text(&mut self, text: &str, run: bool) {
        self.send_to_input_panes(|mode| input::paste_to_bytes(text, mode, run));
    }

    /// The modes of the terminals input goes to right now.
    fn input_modes(&self) -> Vec<TermMode> {
        self.input_panes()
            .into_iter()
            .filter_map(|(tab, idx)| Some(*self.tabs[tab].panes()?.panes[idx].terminal.term.lock().mode()))
            .collect()
    }

    /// The paste dialog was answered.
    /// GitHub answered: offer a newer release -- unless it was skipped and
    /// nobody asked -- and tell the settings page how a check it asked
    /// for went.
    fn update_checked(&mut self, result: Result<Option<update::Release>, String>, manual: bool) {
        let current = update::current();
        match result {
            Ok(Some(release)) => {
                let skipped = self.config.update_skipped.as_deref() == Some(release.version.to_string().as_str());
                if skipped && !manual {
                    log::info!("update {} skipped", release.version);
                    return;
                }
                if manual {
                    self.settings.report(Ok(t!("update-title", version = release.version.to_string())));
                }
                log::info!("update {} available", release.version);
                self.update = Some(UpdateDialog::new(release, current));
            }
            Ok(None) if manual => self.settings.report(Ok(t!("update-up-to-date", version = current.to_string()))),
            Ok(None) => log::info!("Terminaal {current} is up to date"),
            Err(err) if manual => self.settings.report(Err(t!("update-check-failed", err = &err))),
            Err(err) => log::info!("update check failed: {err}"),
        }
        self.window.request_redraw();
    }

    fn update_installed(&mut self, result: Result<update::Installed, update::InstallError>) {
        let Some(dialog) = &mut self.update else { return };
        dialog.stage = match result {
            Ok(update::Installed::Replaced) => {
                log::info!("updated to {}", dialog.release.version);
                update_dialog::Stage::Installed
            }
            #[cfg(windows)]
            Ok(installed @ update::Installed::Setup { .. }) => {
                log::info!("setup for {} ready", dialog.release.version);
                self.installed_update = Some(installed);
                update_dialog::Stage::Ready
            }
            Err(update::InstallError::NotWritable(dir)) => update_dialog::Stage::NotWritable(dir),
            Err(update::InstallError::Failed(err)) => {
                log::warn!("update failed: {err}");
                update_dialog::Stage::Failed(err)
            }
        };
        self.window.request_redraw();
    }

    fn answer_update(&mut self, choice: update_dialog::Choice) {
        let Some(dialog) = &mut self.update else { return };
        match choice {
            update_dialog::Choice::Install => {
                let (Some(binary), Some(exe)) = (dialog.release.binary.clone(), self.exe.clone()) else { return };
                dialog.stage = update_dialog::Stage::Installing;
                let proxy = self.proxy.clone();
                let installation = self.installation;
                let spawned = std::thread::Builder::new().name("update".into()).spawn(move || {
                    let result = update::install(&update::Http::new(), &binary, &exe, installation);
                    let _ = proxy.send_event(UserEvent::UpdateInstalled(result));
                });
                if let Err(err) = spawned {
                    dialog.stage = update_dialog::Stage::Failed(err.to_string());
                }
            }
            update_dialog::Choice::Later => self.update = None,
            update_dialog::Choice::Skip => {
                let version = dialog.release.version.to_string();
                self.update = None;
                if let Err(err) = self.config.skip_version(&version) {
                    log::warn!("failed to remember skipping {version}: {err}");
                }
            }
            update_dialog::Choice::OpenPage => open_link(&links::Target::Uri(dialog.release.page.clone())),
            // The new binary takes over once this one is gone, session
            // and all; a waiting setup runs before it starts.
            update_dialog::Choice::Restart => {
                let Some(exe) = self.exe.clone() else { return };
                let installed = self.installed_update.clone().unwrap_or(update::Installed::Replaced);
                match update::restart(&exe, &installed) {
                    Ok(()) => {
                        self.installed_update = None;
                        self.save_session();
                        self.exiting = true;
                    }
                    Err(err) => dialog.stage = update_dialog::Stage::Failed(t!("update-restart-failed", err = err.to_string())),
                }
            }
        }
        self.window.request_redraw();
    }

    fn answer_paste_warning(&mut self, choice: paste_warning::Choice) {
        let Some(warning) = self.paste_warning.take() else { return };
        if choice == paste_warning::Choice::Paste {
            self.paste_text(&warning.text, warning.run);
        }
        self.window.request_redraw();
    }

    /// The terminals typed input goes to, as tab and pane index: the
    /// focused one, or while it takes part in the broadcast, every terminal
    /// that does, in any tab.
    fn input_panes(&self) -> Vec<(usize, usize)> {
        let Some(focused) = self.current_pane() else { return Vec::new() };
        if !focused.broadcast {
            return self.locate(focused.id).into_iter().collect();
        }
        let tabs = self.tabs.iter().enumerate().filter_map(|(tab_idx, tab)| Some((tab_idx, tab.panes()?)));
        tabs.flat_map(|(tab_idx, panes)| {
            panes.panes.iter().enumerate().filter(|(_, pane)| pane.broadcast).map(move |(idx, _)| (tab_idx, idx))
        })
        .collect()
    }

    /// Send input to [`AppState::input_panes`], encoded for each terminal's
    /// mode (a paste is bracketed only where the program asked for that).
    fn send_to_input_panes(&mut self, encode: impl Fn(TermMode) -> Option<Vec<u8>>) {
        self.reset_cursor_blink();
        for (tab_idx, idx) in self.input_panes() {
            let Some(panes) = self.tabs[tab_idx].panes() else { continue };
            let terminal = &panes.panes[idx].terminal;
            let bytes = {
                let mut term = terminal.term.lock();
                if term.renderable_content().display_offset != 0 {
                    term.scroll_display(Scroll::Bottom);
                }
                encode(*term.mode())
            };
            if let Some(bytes) = bytes {
                terminal.send_input(bytes);
            }
        }
    }

    /// Put the focused terminal into the broadcast, or take it out.
    fn toggle_broadcast(&mut self) {
        if let Some(panes) = self.tabs.get_mut(self.active_tab).and_then(Tab::panes_mut) {
            let pane = panes.focused_mut();
            pane.broadcast = !pane.broadcast;
            self.window.request_redraw();
        }
    }

    /// Open the context menu at the mouse. Whether copying and pasting
    /// are possible is decided now, not while it's open.
    fn open_context_menu(&mut self) {
        let Some(terminal) = self.current_terminal() else { return };
        let can_copy = terminal.term.lock().selection_to_string().is_some_and(|s| !s.is_empty());
        self.context_output = self.output_under_mouse();
        let can_copy_output = self.context_output.as_ref().is_some_and(|text| !text.is_empty());
        let Some(terminal) = self.current_terminal() else { return };
        let ssh = !terminal.is_local();
        let can_paste = self.clipboard.as_mut().is_some_and(|c| c.get_text().is_ok_and(|text| !text.is_empty()));
        let shortcuts = [
            Action::Copy,
            Action::CopyLastOutput,
            Action::Paste,
            Action::PasteAndRun,
            Action::ToggleBroadcast,
            Action::WatchSilence,
            Action::SplitRight,
            Action::SplitDown,
            Action::ClosePane,
            Action::OpenFiles,
        ]
        .map(|action| self.keymap.label(action));
        let broadcast = self.current_pane().is_some_and(|pane| pane.broadcast);
        let watching = self.current_pane().is_some_and(|pane| pane.activity.watch.is_some());
        let pos = self.to_points(self.last_cursor_pos);
        self.context_menu = Some(ContextMenu::new(pos, [can_copy, can_copy_output, can_paste], [broadcast, watching], ssh, shortcuts));
        self.set_hovered(None);
        self.window.request_redraw();
    }

    fn close_context_menu(&mut self) {
        if self.context_menu.take().is_some() {
            self.window.request_redraw();
        }
    }

    fn apply_menu_action(&mut self, action: MenuAction) {
        match action {
            MenuAction::Copy => self.copy_selection(),
            MenuAction::CopyOutput => {
                if let Some(text) = self.context_output.take() {
                    self.set_clipboard(text);
                }
            }
            MenuAction::Paste => self.paste_clipboard(false),
            MenuAction::PasteAndRun => self.paste_clipboard(true),
            MenuAction::ToggleBroadcast => self.toggle_broadcast(),
            MenuAction::WatchSilence => self.toggle_silence_watch(),
            MenuAction::SplitRight => self.split_pane(Axis::Horizontal),
            MenuAction::SplitDown => self.split_pane(Axis::Vertical),
            MenuAction::ClosePane => self.close_focused_pane(),
            MenuAction::OpenFiles => drop(self.open_files()),
        }
    }

    /// Open the command palette over the console, with what can be picked
    /// right now; a second press closes it.
    fn open_palette(&mut self) {
        if self.command_palette.is_some() {
            self.close_palette();
            return;
        }
        use command_palette::{Entry, Item};
        let mut entries = Vec::new();
        for (i, tab) in self.tabs.iter().enumerate() {
            entries.push(Entry {
                kind: t!("palette-kind-tab"),
                title: tab.title().to_string(),
                detail: t!("palette-tab-number", number = i + 1),
                item: Item::Tab(i),
            });
        }
        let catalog = self.sidebar.catalog();
        let saved = catalog.saved.iter().enumerate().map(|(i, host)| (true, i, host));
        let config = catalog.config.iter().enumerate().map(|(i, host)| (false, i, host));
        let mut names: Vec<&str> = Vec::new();
        for (saved, index, host) in saved.chain(config) {
            // A saved host hides the `~/.ssh/config` one of its name.
            if names.contains(&host.name.as_str()) {
                continue;
            }
            names.push(&host.name);
            for (login, entry) in host.all_logins().iter().enumerate() {
                let user = if entry.user.is_empty() { String::new() } else { format!("{}@", entry.user) };
                entries.push(Entry {
                    kind: t!("palette-kind-host"),
                    title: host.name.clone(),
                    detail: format!("{user}{}", host.host),
                    item: Item::Connect { saved, index, login },
                });
            }
        }
        if let Some(target) = self.command_target() {
            for snippet in self.sidebar.snippets().iter().filter(|snippet| snippet.applies(&target)) {
                entries.push(Entry {
                    kind: t!("palette-kind-snippet"),
                    title: snippet.name.clone(),
                    detail: snippet.command.clone(),
                    item: Item::Snippet(snippet.command.clone()),
                });
            }
        }
        for action in Action::ALL.into_iter().filter(|action| !matches!(action, Action::SelectTab(_) | Action::CommandPalette)) {
            entries.push(Entry {
                kind: action.group().label(),
                title: action.label(),
                detail: self.keymap.label(action).unwrap_or_default(),
                item: Item::Action(action),
            });
        }
        for theme in self.themes.all() {
            let current = theme.name == self.theme.name;
            entries.push(Entry {
                kind: t!("palette-kind-theme"),
                title: theme.name.clone(),
                detail: if current { t!("palette-theme-current") } else { String::new() },
                item: Item::Theme(theme.name.clone()),
            });
        }
        for (i, shell) in self.sidebar.shells().iter().enumerate() {
            entries.push(Entry {
                kind: t!("palette-kind-shell"),
                title: t!("palette-new-tab", shell = &shell.name),
                detail: shell.path.display().to_string(),
                item: Item::Shell(i),
            });
        }
        self.close_context_menu();
        self.search = None;
        // It keeps the keyboard itself; egui gets none meanwhile.
        self.give_keyboard_to_terminal();
        log::debug!(target: "terminaal::palette", "open with {} entries", entries.len());
        self.command_palette = Some(CommandPalette::new(entries));
        self.window.request_redraw();
    }

    fn close_palette(&mut self) {
        if self.command_palette.take().is_some() {
            self.window.request_redraw();
        }
    }

    /// A key while the palette is open: all of them are its.
    fn palette_key(&mut self, event: &KeyInput) {
        let combo = KeyCombo::from_event(event, self.modifiers);
        let action = combo.as_ref().and_then(|combo| self.keymap.action(combo));
        let mods = self.modifiers;
        let plain = !(mods.control_key() || mods.alt_key() || mods.super_key());
        let Some(palette) = self.command_palette.as_mut() else { return };
        match &event.logical_key {
            Key::Named(NamedKey::Control | NamedKey::Shift | NamedKey::Alt | NamedKey::Super) => return,
            _ if action == Some(Action::CommandPalette) => return self.close_palette(),
            Key::Named(NamedKey::Escape) => return self.close_palette(),
            Key::Named(NamedKey::Enter) => {
                let item = palette.selected().cloned();
                self.close_palette();
                if let Some(item) = item {
                    self.run_palette_item(item);
                }
                return;
            }
            Key::Named(NamedKey::ArrowUp) => palette.move_selection(-1),
            Key::Named(NamedKey::ArrowDown) => palette.move_selection(1),
            Key::Named(NamedKey::Tab) => palette.move_selection(if mods.shift_key() { -1 } else { 1 }),
            Key::Named(NamedKey::PageUp) => palette.page(false),
            Key::Named(NamedKey::PageDown) => palette.page(true),
            Key::Named(NamedKey::Backspace) => palette.pop(),
            _ if matches!(action, Some(Action::Paste)) || (mods.control_key() && event.key_without_modifiers == Key::Character("v".into())) => {
                if let Some(text) = self.clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()) {
                    palette.push_str(&text);
                }
            }
            _ => match &event.text {
                Some(text) if plain => palette.push_str(text),
                _ => return,
            },
        }
        self.window.request_redraw();
    }

    /// Carry out what was picked in the palette.
    fn run_palette_item(&mut self, item: command_palette::Item) {
        use command_palette::Item;
        match item {
            Item::Action(action) => {
                self.run_shortcut(action);
            }
            Item::Tab(index) => self.select_tab(index),
            Item::Connect { saved, index, login } => {
                let catalog = self.sidebar.catalog();
                let hosts = if saved { &catalog.saved } else { &catalog.config };
                let Some(host) = hosts.get(index).and_then(|host| host.with_login(login)) else { return };
                let action = match host.is_tn5250() {
                    true => host.tn5250_target().map(|target| SidebarAction::Connect5250(Box::new(target))),
                    false => catalog.target(&host).map(|target| SidebarAction::Connect(Box::new(target))),
                };
                match action {
                    Ok(action) => self.apply_action(action, Origin::Sidebar),
                    Err(err) => self.report_elsewhere(err),
                }
            }
            Item::Snippet(line) => {
                let actions = self.sidebar.activate_command(&line, &self.config);
                // The warning before the first command waits in the sidebar.
                if actions.is_empty() && !self.sidebar_visible {
                    self.toggle_sidebar();
                }
                for action in actions {
                    self.apply_action(action, Origin::Sidebar);
                }
            }
            Item::Theme(name) => self.apply_action(SidebarAction::SetTheme(name), Origin::Sidebar),
            Item::Shell(index) => {
                if let Some(shell) = self.sidebar.shells().get(index).cloned() {
                    self.apply_action(SidebarAction::OpenTab(shell), Origin::Sidebar);
                }
            }
        }
        self.window.request_redraw();
    }

    /// A message about something done outside the sidebar: shown there,
    /// which comes up for it.
    fn report_elsewhere(&mut self, err: String) {
        if !self.sidebar_visible {
            self.toggle_sidebar();
        }
        self.sidebar.report(Err(err));
    }

    fn handle_keyboard_input(&mut self, event: KeyInput) {
        if event.state != ElementState::Pressed {
            self.release_key(&event);
            return;
        }
        // The settings page waits for a new shortcut: this key is it.
        if self.settings.recording().is_some() {
            self.record_shortcut(&event);
            return;
        }
        if self.paste_warning.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Enter) => self.answer_paste_warning(paste_warning::Choice::Paste),
                Key::Named(NamedKey::Escape) => self.answer_paste_warning(paste_warning::Choice::Cancel),
                _ => {}
            }
            return;
        }
        if self.command_palette.is_some() {
            self.palette_key(&event);
            return;
        }
        if self.hints.is_some() && self.hint_key(&event) {
            return;
        }
        // A key closes the context menu -- modifiers aside, they may be
        // the start of Ctrl+Shift+C. Escape is used up by that.
        if self.context_menu.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Control | NamedKey::Shift | NamedKey::Alt | NamedKey::Super) => {}
                Key::Named(NamedKey::Escape) => {
                    self.close_context_menu();
                    return;
                }
                _ => self.close_context_menu(),
            }
        }
        // Shortcuts. Those acting on the terminal (copy, paste, scrolling)
        // leave the key to egui while a widget in the sidebar or the
        // settings tab has focus; the others work wherever the focus is.
        if let Some(action) = KeyCombo::from_event(&event, self.modifiers).and_then(|combo| self.keymap.action(&combo))
            && (action.is_global() || !self.ui_has_keyboard())
            && self.run_shortcut(action)
        {
            return;
        }

        // Everything below is typing. While a widget in the sidebar or the
        // settings tab has focus it belongs to egui, which already got the
        // event.
        if self.ui_has_keyboard() {
            return;
        }
        if self.search.is_some() && self.search_key(&event) {
            return;
        }
        if self.vi_key(&event) {
            return;
        }

        self.send_key(&event);
    }

    /// A key press (or repeat) to [`AppState::input_panes`], encoded for
    /// each one's mode -- the kitty keyboard protocol is per program.
    /// Remembers who got it, for the release.
    fn send_key(&mut self, event: &KeyInput) {
        // A modifier alone (only sent when the kitty protocol asks for
        // every key) neither scrolls down nor counts as typing.
        let modifier = input::is_modifier(&event.logical_key);
        if !modifier {
            self.reset_cursor_blink();
        }
        let mut got = Vec::new();
        for (tab_idx, idx) in self.input_panes() {
            let Some(pane) = self.tabs[tab_idx].panes().map(|panes| &panes.panes[idx]) else { continue };
            let bytes = {
                let mut term = pane.terminal.term.lock();
                let bytes = input::key_bytes(event, self.modifiers, *term.mode());
                if bytes.is_some() && !modifier && term.renderable_content().display_offset != 0 {
                    term.scroll_display(Scroll::Bottom);
                }
                bytes
            };
            if let Some(bytes) = bytes {
                pane.terminal.send_input(bytes);
                got.push(pane.id);
            }
        }
        let key = (event.key_without_modifiers.clone(), event.location);
        self.pressed_keys.retain(|(held, _)| *held != key);
        if !got.is_empty() {
            self.pressed_keys.push((key, got));
        }
    }

    /// A key let go: the terminals that got its press hear of it, if
    /// their program asked for releases (kitty protocol). One whose press
    /// went to a shortcut or the interface stays unheard of.
    fn release_key(&mut self, event: &KeyInput) {
        let key = (event.key_without_modifiers.clone(), event.location);
        let Some(at) = self.pressed_keys.iter().position(|(held, _)| *held == key) else { return };
        let (_, panes) = self.pressed_keys.remove(at);
        for id in panes {
            let Some(pane) = self.locate(id).and_then(|(tab_idx, idx)| self.tabs[tab_idx].panes().map(|panes| &panes.panes[idx])) else {
                continue;
            };
            let mode = *pane.terminal.term.lock().mode();
            if let Some(bytes) = input::key_bytes(event, self.modifiers, mode) {
                pane.terminal.send_input(bytes);
            }
        }
    }

    /// Carry out a shortcut. `false` if it doesn't apply right now and the
    /// key goes on to the terminal instead: keyboard scrolling while a
    /// full-screen program (less, vim) has the screen.
    fn run_shortcut(&mut self, action: Action) -> bool {
        match action {
            Action::NewTab => self.add_default_tab(),
            Action::CloseTab => self.close_tab(self.active_tab),
            Action::ReopenTab => self.reopen_tab(),
            Action::NextTab => self.next_tab(),
            Action::PreviousTab => self.prev_tab(),
            Action::SelectTab(number) => self.select_tab(usize::from(number).saturating_sub(1)),
            Action::MoveTabLeft => self.move_tab(-1),
            Action::MoveTabRight => self.move_tab(1),
            Action::SplitRight => self.split_pane(Axis::Horizontal),
            Action::SplitDown => self.split_pane(Axis::Vertical),
            Action::ClosePane => self.close_focused_pane(),
            Action::FocusPane(direction) => return self.focus_pane_towards(direction),
            Action::ResizePane(direction) => return self.resize_pane(direction),
            Action::SwapPane(direction) => return self.swap_pane(direction),
            Action::ZoomPane => return self.toggle_zoom(),
            Action::OpenFiles => return self.open_files(),
            Action::ToggleBroadcast => self.toggle_broadcast(),
            Action::WatchSilence => self.toggle_silence_watch(),
            Action::ToggleSidebar => self.toggle_sidebar(),
            Action::OpenSettings => self.open_settings(),
            Action::CommandPalette => self.open_palette(),
            Action::Copy => self.copy_selection(),
            Action::CopyLastOutput => self.copy_last_output(),
            Action::Paste => self.paste_clipboard(false),
            Action::PasteAndRun => self.paste_clipboard(true),
            Action::ScrollPageUp => return self.scroll_by_key(Scroll::PageUp),
            Action::ScrollPageDown => return self.scroll_by_key(Scroll::PageDown),
            Action::ScrollToTop => return self.scroll_by_key(Scroll::Top),
            Action::ScrollToBottom => return self.scroll_by_key(Scroll::Bottom),
            Action::Search => return self.open_search(),
            Action::ViMode => return self.toggle_vi_mode(),
            Action::Hints => return self.toggle_hints(),
            Action::PreviousPrompt => return self.jump_prompt(true),
            Action::NextPrompt => return self.jump_prompt(false),
            Action::FontBigger => self.zoom(1.0),
            Action::FontSmaller => self.zoom(-1.0),
            Action::FontReset => {
                self.font_zoom = 0.0;
                self.update_font();
            }
        }
        true
    }

    /// Scroll the scrollback from the keyboard. Not on the settings tab,
    /// and not in the alternate screen: a full-screen program has no
    /// scrollback and wants such keys itself.
    fn scroll_by_key(&self, scroll: Scroll) -> bool {
        let Some(terminal) = self.current_terminal() else { return false };
        {
            let mut term = terminal.term.lock();
            if term.mode().contains(TermMode::ALT_SCREEN) {
                return false;
            }
            term.scroll_display(scroll);
        }
        self.window.request_redraw();
        true
    }

    /// Scroll to the prompt above (`older`) or below. Not in the alternate
    /// screen, which has no prompts: the key goes to the program there.
    fn jump_prompt(&self, older: bool) -> bool {
        let Some(terminal) = self.current_terminal() else { return false };
        let mut term = terminal.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return false;
        }
        if prompts::jump(&mut term, older) {
            self.window.request_redraw();
        }
        true
    }

    /// What a pane's shell said about itself.
    fn shell_event(&mut self, pane_id: usize, event: ShellEvent) {
        let Some(at) = self.locate(pane_id) else { return };
        let (visible, focused) = (self.pane_visible(pane_id), self.current_pane().is_some_and(|pane| pane.id == pane_id));
        let (hostname, in_view) = (self.hostname.clone(), self.focused && visible);
        let threshold = if self.config.notifications { self.config.notify_after_secs } else { 0 };
        let Some(pane) = self.pane_mut(at) else { return };
        match event {
            ShellEvent::Cwd { host, path } => {
                pane.cwd = Some((host, path));
                pane.refresh_title(&hostname);
                if focused {
                    self.update_window_title();
                }
                self.session_changed();
                self.window.request_redraw();
            }
            ShellEvent::Prompt => {
                if pane.startup.is_some() {
                    self.run_startup(at);
                }
            }
            ShellEvent::CommandStarted => pane.command_started = Some(Instant::now()),
            ShellEvent::CommandFinished { exit } => {
                let Some(started) = pane.command_started.take() else { return };
                let elapsed = started.elapsed();
                if threshold > 0 && elapsed.as_secs() >= threshold && !in_view {
                    notify(&pane.title, exit, elapsed);
                    self.window.request_user_attention(Some(UserAttentionType::Informational));
                }
            }
            // Same path as the terminal's own answers (`TermEvent::PtyWrite`).
            ShellEvent::Reply(bytes) => pane.terminal.send_input(bytes),
        }
    }

    /// Open the search bar over the focused pane, or go back to typing the
    /// query if it's open. Not on the settings tab.
    fn open_search(&mut self) -> bool {
        let Some(term) = self.current_terminal().map(|terminal| terminal.term.clone()) else { return false };
        self.hints = None;
        match &mut self.search {
            Some(search) => search.set_editing(true),
            None => self.search = Some(Search::new(&term.lock())),
        }
        self.window.request_redraw();
        true
    }

    /// Label what's worth picking on the focused pane's screen, or take
    /// the labels away again. Not on the settings or files tab.
    fn toggle_hints(&mut self) -> bool {
        if self.hints.take().is_some() {
            self.window.request_redraw();
            return true;
        }
        let Some(pane) = self.current_pane() else { return false };
        let hints = hints::Hints::new(pane.id, pane.terminal.is_local(), pane.local_cwd(&self.hostname));
        self.search = None;
        self.close_context_menu();
        self.hints = Some(hints);
        self.window.request_redraw();
        true
    }

    /// A key while the hints are up. A label's letters pick its hint --
    /// to copy, with Shift to open, with Alt to type into the terminal;
    /// Backspace takes a letter back, Escape ends. `false` for any other
    /// key: it ends the hints and goes on as usual (Ctrl+Shift+H too).
    fn hint_key(&mut self, event: &KeyInput) -> bool {
        let mods = self.modifiers;
        // Its own shortcut ends it rather than opening it anew.
        if KeyCombo::from_event(event, mods).and_then(|combo| self.keymap.action(&combo)) == Some(Action::Hints) {
            self.hints = None;
            self.window.request_redraw();
            return true;
        }
        let Some(hints) = self.hints.as_mut() else { return false };
        let letter = match &event.key_without_modifiers {
            Key::Character(key) if !mods.control_key() && !mods.super_key() => {
                key.chars().next().map(|c| c.to_ascii_lowercase()).filter(|&c| hints::ALPHABET.contains(c))
            }
            _ => None,
        };
        match (&event.logical_key, letter) {
            (Key::Named(NamedKey::Control | NamedKey::Shift | NamedKey::Alt | NamedKey::Super), _) => return true,
            (Key::Named(NamedKey::Escape), _) => self.hints = None,
            (Key::Named(NamedKey::Backspace), _) => hints.pop(),
            (_, Some(letter)) => {
                if let Some(hint) = hints.push(letter).cloned() {
                    let pick = if mods.alt_key() {
                        hints::Pick::Insert
                    } else if mods.shift_key() {
                        hints::Pick::Open
                    } else {
                        hints::Pick::Copy
                    };
                    self.hints = None;
                    self.pick_hint(hint, pick);
                }
            }
            _ => {
                self.hints = None;
                self.window.request_redraw();
                return false;
            }
        }
        self.window.request_redraw();
        true
    }

    fn pick_hint(&mut self, hint: hints::Hint, pick: hints::Pick) {
        log::debug!("hint {:?} picked: {pick:?}", hint.text);
        match (pick, &hint.target) {
            (hints::Pick::Open, Some(target)) => open_link(target),
            (hints::Pick::Insert, _) => self.send_to_input_panes(|mode| input::paste_to_bytes(&hint.text, mode, false)),
            _ => self.set_clipboard(hint.text),
        }
    }

    /// Vi mode on or off in the focused terminal. Not on the settings or
    /// files tab.
    fn toggle_vi_mode(&mut self) -> bool {
        let Some(terminal) = self.current_terminal() else { return false };
        vi::toggle(&mut terminal.term.lock());
        self.reset_cursor_blink();
        self.window.request_redraw();
        true
    }

    /// A key while the focused terminal is in vi mode: all keys are vi
    /// mode's (`terminal::vi`), none goes to the program. `false` when it
    /// isn't in vi mode.
    fn vi_key(&mut self, event: &KeyInput) -> bool {
        let Some(pane) = self.current_pane() else { return false };
        let (files, cwd) = (pane.terminal.is_local(), pane.local_cwd(&self.hostname));
        let term = pane.terminal.term.clone();
        let mut term = term.lock();
        if !term.mode().contains(TermMode::VI) {
            return false;
        }
        let Some(action) = vi::action(event, self.modifiers) else { return true };
        if !vi::apply(&mut term, action) {
            match action {
                vi::Action::Copy => {
                    let text = term.selection_to_string();
                    vi::toggle(&mut term);
                    drop(term);
                    if let Some(text) = text {
                        self.set_clipboard(text);
                    }
                }
                vi::Action::Escape | vi::Action::Exit => vi::toggle(&mut term),
                vi::Action::Search => {
                    drop(term);
                    self.open_search();
                }
                vi::Action::Open => {
                    let point = term.vi_mode_cursor.point;
                    let link = self.links.at(&term, point, files, cwd.as_deref());
                    drop(term);
                    if let Some(link) = link {
                        open_link(&link.target);
                    }
                }
                _ => {}
            }
        }
        self.window.request_redraw();
        true
    }

    /// A key while the search bar is open. Typing the query: text,
    /// Backspace, Enter/Shift+Enter jump up/down and stop typing. After
    /// that n/N jump, / or Backspace types again. Escape closes the bar
    /// either way. `false` for any other key after typing: it closes the
    /// bar and goes on to the terminal.
    fn search_key(&mut self, event: &KeyInput) -> bool {
        let Some(term) = self.current_terminal().map(|terminal| terminal.term.clone()) else { return false };
        let Some(search) = self.search.as_mut() else { return false };
        let mut term = term.lock();
        let mods = self.modifiers;
        let plain = !(mods.control_key() || mods.alt_key() || mods.super_key());
        let char_key = |c: &str| matches!(&event.logical_key, Key::Character(key) if plain && key == c);
        match &event.logical_key {
            Key::Named(NamedKey::Control | NamedKey::Shift | NamedKey::Alt | NamedKey::Super) => return true,
            Key::Named(NamedKey::Escape) => self.search = None,
            Key::Named(NamedKey::Enter) => {
                search.jump(&mut term, !mods.shift_key());
                search.set_editing(false);
            }
            // Alt+R: read the query as a regular expression, or as plain
            // text again. Through the unmodified key, so it's R wherever
            // R sits on the layout.
            _ if mods.alt_key()
                && !mods.control_key()
                && matches!(&event.key_without_modifiers, Key::Character(key) if key.eq_ignore_ascii_case("r")) =>
            {
                search.toggle_regex(&mut term);
            }
            _ if search.editing() => match (&event.logical_key, &event.text) {
                (Key::Named(NamedKey::Backspace), _) => search.pop(&mut term),
                (_, Some(text)) if plain => search.push_str(&mut term, text),
                _ => {}
            },
            _ if char_key("n") => search.jump(&mut term, true),
            _ if char_key("N") => search.jump(&mut term, false),
            Key::Named(NamedKey::Backspace) => search.set_editing(true),
            _ if char_key("/") => search.set_editing(true),
            _ => {
                self.search = None;
                self.window.request_redraw();
                return false;
            }
        }
        // In vi mode the cursor goes to the match, to select from there.
        if let Some(focus) = self.search.as_ref().and_then(Search::focus)
            && term.mode().contains(TermMode::VI)
        {
            let start = *focus.start();
            term.vi_goto_point(start);
        }
        self.window.request_redraw();
        true
    }

    /// Move the active tab one place left (`-1`) or right (`1`).
    fn move_tab(&mut self, by: isize) {
        let Some(to) = self.active_tab.checked_add_signed(by).filter(|&to| to < self.tabs.len()) else { return };
        self.move_tab_to(self.active_tab, to);
    }

    /// Take the tab at `from` out and put it back in at `to`; whichever
    /// tab was active stays active.
    fn move_tab_to(&mut self, from: usize, to: usize) {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active_tab = moved_index(self.active_tab, from, to);
        self.session_changed();
        self.update_window_title();
        self.window.request_redraw();
    }

    /// Font size by shortcut, `by` points at a time on top of the
    /// configured size -- not saved, like zooming in a browser.
    fn zoom(&mut self, by: f32) {
        let size = (self.font_size() + by).clamp(*config::FONT_SIZES.start(), *config::FONT_SIZES.end());
        self.font_zoom = size - self.config.font_size;
        self.update_font();
    }

    /// A key pressed while the settings page records a shortcut: bound to
    /// the action, unless it's taken, would swallow typing, or is Escape
    /// (cancels).
    fn record_shortcut(&mut self, event: &KeyInput) {
        // A modifier on its own is only the start of the combination.
        let Some(combo) = KeyCombo::from_event(event, self.modifiers) else { return };
        let Some(action) = self.settings.stop_recording() else { return };
        self.window.request_redraw();
        if combo == KeyCombo::ESCAPE {
            return;
        }
        let label = combo.label();
        if !combo.leaves_typing_alone() {
            self.settings.report(Err(t!("shortcuts-swallows-typing", combo = &label)));
            return;
        }
        match self.keymap.action(&combo) {
            Some(owner) if owner == action => {}
            Some(owner) => self.settings.report(Err(t!("shortcuts-taken", combo = &label, action = owner.label()))),
            None => {
                let mut combos = self.keymap.combos(action).to_vec();
                combos.push(combo);
                self.set_shortcut(action, combos, Origin::Settings);
            }
        }
    }

    fn set_shortcut(&mut self, action: Action, combos: Vec<KeyCombo>, origin: Origin) {
        match self.config.save_shortcut(action, &combos) {
            Ok(()) => self.keymap = Keymap::new(&self.config.shortcuts),
            Err(err) => self.report(origin, Err(err)),
        }
        self.window.request_redraw();
    }

    /// Pull the dragged selection in pane `id` out to where the pointer
    /// is (clamped to the grid).
    fn extend_selection(&mut self, id: usize) {
        let (x, y) = self.last_cursor_pos;
        let Some(pane) =
            self.tabs.get(self.active_tab).and_then(Tab::panes).and_then(|panes| panes.panes.iter().find(|pane| pane.id == id))
        else {
            return;
        };
        let (col, row, side) = pixel_to_cell(x, y, self.pane_geometry(pane.rect), pane.size);
        let mut term = pane.terminal.term.lock();
        let display_offset = term.renderable_content().display_offset as i32;
        let point = Point::new(Line(row as i32 - display_offset), Column(col));
        if let Some(sel) = term.selection.as_mut() {
            sel.update(point, side);
        }
        // Scrolling would pull the selection to the vi cursor otherwise.
        if term.mode().contains(TermMode::VI) {
            term.vi_mode_cursor.point = point;
        }
        // Dragging off the pressed cell is a selection after all.
        if self.prompt_press.is_some_and(|(_, pressed)| pressed != point) {
            self.prompt_press = None;
        }
        drop(term);
        self.window.request_redraw();
    }

    /// How far the pointer is past the top or bottom of pane `id`'s grid,
    /// in lines ([`drag_scroll_lines`]).
    fn drag_scroll_lines(&self, id: usize) -> i32 {
        let Some(pane) =
            self.tabs.get(self.active_tab).and_then(Tab::panes).and_then(|panes| panes.panes.iter().find(|pane| pane.id == id))
        else {
            return 0;
        };
        let geometry = self.pane_geometry(pane.rect);
        let bottom = geometry.origin_y + pane.size.screen_lines as f32 * geometry.cell.height;
        drag_scroll_lines(self.last_cursor_pos.1 as f32, geometry.origin_y, bottom, geometry.cell.height)
    }

    /// Scroll a selection that's being dragged past the edge of its pane
    /// and take the selection along.
    fn tick_drag_scroll(&mut self) {
        let Some(Drag::Select(id)) = self.drag else {
            self.drag_scroll_at = None;
            return;
        };
        let lines = self.drag_scroll_lines(id);
        if lines == 0 {
            self.drag_scroll_at = None;
            return;
        }
        if let Some(pane) =
            self.tabs.get(self.active_tab).and_then(Tab::panes).and_then(|panes| panes.panes.iter().find(|pane| pane.id == id))
        {
            pane.terminal.term.lock().scroll_display(Scroll::Delta(lines));
        }
        self.extend_selection(id);
        self.drag_scroll_at = Some(Instant::now() + DRAG_SCROLL_INTERVAL);
    }

    fn on_cursor_moved(&mut self, position: PhysicalPosition<f64>) {
        self.last_cursor_pos = (position.x, position.y);
        let (x, y) = self.last_cursor_pos;
        match self.drag {
            None => {
                // The window's edge, without the desktop's frame, goes first.
                let edge = self.resize_edge(x, y);
                self.set_resize_hovered(edge);
                // Over the sidebar or the context menu, egui does the hovering.
                let hit = if edge.is_some() || self.over_ui(self.last_cursor_pos) { None } else { self.tab_bar_hit(x, y) };
                self.set_hovered(hit);
                let divider = if self.context_menu.is_none() { self.divider_at(x, y) } else { None };
                self.set_divider_hovered(divider.map(|divider| divider.axis));
                let bar = if self.over_ui(self.last_cursor_pos) || divider.is_some() { None } else { self.scrollbar_at(x, y) };
                self.set_scrollbar_hover(bar);
                if self.modifiers.control_key() || self.link.is_some() {
                    self.update_link();
                }
            }
            Some(Drag::Select(id)) => {
                self.extend_selection(id);
                // Past the pane's edge the selection keeps going: scroll
                // from now on, starting with the next turn of the loop.
                self.drag_scroll_at = (self.drag_scroll_lines(id) != 0).then(Instant::now);
            }
            Some(Drag::Tab { index: from, grab }) => {
                let Some(to) = self.tab_bar_layout().map(|layout| layout.drop_index(x as f32)) else { return };
                if to != from {
                    self.move_tab_to(from, to);
                    self.drag = Some(Drag::Tab { index: to, grab });
                    // The tab under the pointer is another one now.
                    self.set_hovered(Some(TabBarHit::Tab(to)));
                }
                // It follows the pointer even where nothing is re-sorted.
                self.window.request_redraw();
            }
            Some(Drag::Scrollbar { pane, grab }) => self.drag_scrollbar(pane, grab),
            // Drawn pressed only while the pointer is still on it.
            Some(Drag::WindowButton(_)) => self.set_hovered(self.tab_bar_hit(x, y)),
            Some(Drag::Window { x: from_x, y: from_y }) => {
                let slop = WINDOW_DRAG_SLOP * self.window.scale_factor();
                if (x - from_x).abs() > slop || (y - from_y).abs() > slop {
                    // The compositor moves it from here; the release goes
                    // to it, not to us.
                    self.drag = None;
                    self.bar_press = None;
                    if let Some(window) = self.window.winit()
                        && let Err(err) = window.drag_window()
                    {
                        log::warn!("can't move the window: {err}");
                    }
                }
            }
            Some(Drag::Divider(divider)) => {
                let (gap, padding, cell) = (self.divider_gap(), self.padding(), self.text.cell);
                let (pos, min) = match divider.axis {
                    Axis::Horizontal => (x as f32, 2.0 * padding + MIN_PANE_COLS as f32 * cell.width),
                    Axis::Vertical => (y as f32, 2.0 * padding + MIN_PANE_ROWS as f32 * cell.height),
                };
                let ratio = panes::ratio_at(&divider, pos, gap, min);
                if let Some(panes) = self.tabs.get_mut(self.active_tab).and_then(Tab::panes_mut) {
                    panes.layout.set_ratio(divider.split, ratio);
                    self.relayout();
                }
            }
        }
    }

    /// Clicks on the tab bar: left-click toggles the sidebar, selects a
    /// tab, hits its close button or opens a new tab; middle-click closes
    /// the tab under the mouse. Returns whether the click landed on the
    /// bar at all, so it doesn't also start a text selection.
    fn on_tab_bar_click(&mut self, button: MouseButton) -> bool {
        let (x, y) = self.last_cursor_pos;
        if y >= self.tab_bar_height as f64 {
            return false;
        }
        match (button, self.tab_bar_hit(x, y)) {
            (MouseButton::Left, Some(TabBarHit::ToggleSidebar)) => self.toggle_sidebar(),
            (MouseButton::Left, Some(TabBarHit::Tab(idx))) => {
                self.select_tab(idx);
                // Dragging it sideways sorts it into another place; it
                // follows the pointer from where it was taken hold of.
                let grab = self.tab_bar_layout().and_then(|layout| Some(x as f32 - layout.tabs.get(idx)?.rect.x)).unwrap_or(0.0);
                self.drag = Some(Drag::Tab { index: idx, grab });
            }
            (MouseButton::Left, Some(TabBarHit::Close(idx))) => self.close_tab(idx),
            (MouseButton::Middle, Some(TabBarHit::Tab(idx) | TabBarHit::Close(idx))) => self.close_tab(idx),
            (MouseButton::Left, Some(TabBarHit::NewTab)) => self.add_default_tab(),
            (MouseButton::Left, Some(TabBarHit::Window(button))) => {
                self.drag = Some(Drag::WindowButton(button));
                self.window.request_redraw();
            }
            // The empty part of the bar is the title bar: moved by,
            // double-clicked to maximize, right-clicked for the window menu.
            (MouseButton::Left, None) if self.integrated_title_bar() => self.press_empty_bar(x, y),
            (MouseButton::Right, None) if self.integrated_title_bar() => {
                if let Some(window) = self.window.winit() {
                    window.show_window_menu(PhysicalPosition::new(x, y));
                }
            }
            _ => {}
        }
        // Closing/adding/toggling shifts things around under a stationary
        // mouse, so re-resolve what it's hovering over now.
        if !self.tabs.is_empty() {
            self.set_hovered(self.tab_bar_hit(x, y));
        }
        true
    }

    fn on_mouse_input(&mut self, button: MouseButton, button_state: ElementState) {
        if button_state == ElementState::Released {
            if button == MouseButton::Left
                && let Some(drag) = self.drag.take()
            {
                if let Drag::WindowButton(button) = drag
                    && self.hovered == Some(TabBarHit::Window(button))
                {
                    self.window_button(button);
                }
                self.drag_scroll_at = None;
                if let Some((id, point)) = self.prompt_press.take() {
                    self.select_command(id, point);
                }
                self.update_cursor_icon();
                self.window.request_redraw();
            }
            return;
        }
        // A click ends the hints, and goes on as usual.
        if self.hints.take().is_some() {
            self.window.request_redraw();
        }
        // The window's edge, without the desktop's frame: the compositor
        // resizes it from here.
        if button == MouseButton::Left
            && self.drag.is_none()
            && let Some(edge) = self.resize_hovered
        {
            if let Some(window) = self.window.winit()
                && let Err(err) = window.drag_resize_window(edge)
            {
                log::warn!("can't resize the window: {err}");
            }
            return;
        }
        // Presses on the paste dialog are egui's; one anywhere else cancels.
        if self.paste_warning.is_some() {
            if !self.over_popup(self.last_cursor_pos) {
                self.answer_paste_warning(paste_warning::Choice::Cancel);
            }
            return;
        }
        // Presses on the update dialog or the clipboard question are
        // egui's; they stay open otherwise.
        let at = self.to_points(self.last_cursor_pos);
        if self.update.as_ref().is_some_and(|dialog| dialog.contains(at))
            || self.clipboard_request.as_ref().is_some_and(|request| request.prompt.contains(at))
        {
            return;
        }
        // Presses on the palette are egui's; one anywhere else closes it.
        if self.command_palette.is_some() {
            if !self.over_popup(self.last_cursor_pos) {
                self.close_palette();
            }
            return;
        }
        // Presses on the open context menu are egui's; one anywhere
        // else just closes it -- unless it's a right-click, which
        // goes on to open the menu anew there.
        if self.context_menu.is_some() {
            if self.over_context_menu(self.last_cursor_pos) {
                return;
            }
            self.close_context_menu();
            if button != MouseButton::Right {
                return;
            }
        }
        // Presses on the sidebar or the settings page are egui's
        // alone; with them the keyboard moves over too, and back with
        // a press anywhere else.
        if self.over_sidebar(self.last_cursor_pos.0) || self.over_settings(self.last_cursor_pos) {
            self.keyboard_to_ui = true;
            return;
        }
        self.give_keyboard_to_terminal();
        if self.on_tab_bar_click(button) {
            return;
        }
        let (x, y) = self.last_cursor_pos;
        // Ctrl+click on a link opens it.
        if button == MouseButton::Left
            && self.modifiers.control_key()
            && let Some((_, link)) = self.link.take()
        {
            open_link(&link.target);
            self.update_cursor_icon();
            self.window.request_redraw();
            return;
        }
        // A click on the search bar types the query again.
        if self.search_bar.contains(x as f32, y as f32) {
            if let Some(search) = self.search.as_mut() {
                search.set_editing(true);
            }
            self.window.request_redraw();
            return;
        }
        if button == MouseButton::Left
            && let Some(divider) = self.divider_at(x, y)
        {
            self.drag = Some(Drag::Divider(divider));
            self.set_hovered(None);
            return;
        }
        // The scrollbar: the thumb is taken where it was grabbed, a press
        // beside it jumps there first. Focus stays where it was.
        if button == MouseButton::Left
            && let Some(id) = self.scrollbar_at(x, y)
        {
            self.start_scrollbar_drag(id, y as f32);
            return;
        }
        // Any click into a pane gives it the keyboard.
        let Some(id) = self.pane_at(x, y).map(|pane| pane.id) else { return };
        self.focus_pane(id);
        match button {
            MouseButton::Right => self.open_context_menu(),
            MouseButton::Left => {
                self.drag = Some(Drag::Select(id));
                self.set_hovered(None);
                let Some(pane) = self.current_pane() else { return };
                let (col, row, side) = pixel_to_cell(x, y, self.pane_geometry(pane.rect), pane.size);
                let mut term = pane.terminal.term.lock();
                let display_offset = term.renderable_content().display_offset as i32;
                let point = Point::new(Line(row as i32 - display_offset), Column(col));
                let click = Click::next(self.last_click, Instant::now(), id, point);
                // Once a word, twice a line; dragging on extends by words
                // or lines.
                let kind = match click.count {
                    1 => SelectionType::Simple,
                    2 => SelectionType::Semantic,
                    _ => SelectionType::Lines,
                };
                term.selection = Some(Selection::new(kind, point, side));
                if term.mode().contains(TermMode::VI) {
                    term.vi_mode_cursor.point = point;
                }
                let on_prompt = !term.mode().contains(TermMode::ALT_SCREEN) && prompts::is_prompt_cell(&term, point);
                drop(term);
                self.last_click = Some(click);
                // Only a single click on a prompt selects its command;
                // the second would replace the word just marked.
                self.prompt_press = (on_prompt && click.count == 1).then_some((id, point));
                self.window.request_redraw();
            }
            _ => {}
        }
    }

    /// The wheel scrolls the pane under the mouse, focused or not.
    fn on_mouse_wheel(&mut self, delta: MouseScrollDelta) {
        if self.over_ui(self.last_cursor_pos) {
            return;
        }
        let lines = wheel_lines(delta, self.config.scroll_lines(), self.text.cell.height, &mut self.scroll_remainder);
        if lines == 0 {
            return;
        }
        // With a selection under the hand the wheel belongs to it -- it
        // scrolls the pane the selection started in, faster than usual,
        // and takes the selection along. Even a full-screen program
        // doesn't get it: it isn't the one being marked up.
        if let Some(Drag::Select(id)) = self.drag {
            let lines = (lines as f32 * self.config.scroll_select_factor()).round() as i32;
            if let Some(pane) =
                self.tabs.get(self.active_tab).and_then(Tab::panes).and_then(|panes| panes.panes.iter().find(|pane| pane.id == id))
            {
                pane.terminal.term.lock().scroll_display(Scroll::Delta(lines));
            }
            self.extend_selection(id);
            return;
        }
        // Full-screen programs (less, htop, ...) may want the wheel
        // themselves, as arrow keys or mouse reports.
        let (x, y) = self.last_cursor_pos;
        let Some(pane) = self.pane_at(x, y) else { return };
        let (col, row, _) = pixel_to_cell(x, y, self.pane_geometry(pane.rect), pane.size);
        let terminal = &pane.terminal;
        let mode = *terminal.term.lock().mode();
        if let Some(bytes) = input::wheel_to_bytes(lines, mode, (col, row), self.modifiers) {
            if !bytes.is_empty() {
                terminal.send_input(bytes);
            }
            return;
        }
        // Sign convention (positive = further into scrollback) matches
        // `Scroll::Delta`'s own doc; flip this if it turns out inverted
        // on your setup.
        terminal.term.lock().scroll_display(Scroll::Delta(lines));
        self.window.request_redraw();
    }

    /// Windows: note in `config.toml` (`maximized`) when the window got
    /// maximized or restored, right away -- so the next start opens it
    /// that way even if Terminaal doesn't end cleanly. Not for the
    /// drop-down window. On Linux the desktop places the window.
    fn note_maximized(&mut self) {
        let Some(maximized) = self.window.winit().map(|window| window.is_maximized()) else { return };
        // The window buttons' padding and icon go with it; laid out by the
        // resize this comes with.
        if maximized != self.maximized {
            self.maximized = maximized;
            self.tab_bar_height = self.current_tab_bar_height();
            self.set_resize_hovered(None);
        }
        if !cfg!(windows) || self.dropdown {
            return;
        }
        // Only a change counts: a tick in the settings stays until the
        // window itself is maximized or restored.
        if maximized == self.window_maximized {
            return;
        }
        self.window_maximized = maximized;
        if maximized != self.config.maximized
            && let Err(err) = self.config.save(Setting::Maximized(maximized))
        {
            log::warn!("failed to note the maximized window in config.toml: {err}");
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.gpu.resize(width, height);
        self.quad_renderer.resize(&self.gpu.queue, width as f32, height as f32);
        self.image_renderer.resize(&self.gpu.queue, width as f32, height as f32);
        self.relayout();
        if self.blurred {
            self.update_blur();
        }
    }

    /// Lay the panes of every tab out anew for the window size, sidebar,
    /// tab bar and splits, and tell the shells whose grid size changed.
    fn relayout(&mut self) {
        self.layout_panes(false);
    }

    /// [`AppState::relayout`]; with `force`, every shell hears about its
    /// size -- the cell size changed even where columns and rows didn't.
    fn layout_panes(&mut self, force: bool) {
        // Splits, closed panes, zoom, a dragged divider.
        self.session_changed();
        let (area, gap, padding, cell) = (self.console_rect(), self.divider_gap(), self.padding(), self.text.cell);
        // All tabs share the one window, so all of them -- not just the
        // active one -- need to know about the new size, or a background
        // tab would present a stale grid size to its shell the moment it
        // becomes active.
        for panes in self.tabs.iter_mut().filter_map(Tab::panes_mut) {
            // A zoomed tab's hidden panes keep their size until shown again.
            let rects = if panes.zoomed { vec![(panes.focus, area)] } else { panes.layout.layout(area, gap) };
            for (id, rect) in rects {
                let Some(pane) = panes.panes.iter_mut().find(|pane| pane.id == id) else { continue };
                pane.rect = rect;
                let size = grid_size(rect, padding, cell);
                if force || size != pane.size {
                    pane.size = size;
                    pane.terminal.resize(size, cell.width, cell.height);
                    // The shell redraws its prompt for the new size.
                    pane.activity.ignore_until = Some(Instant::now() + ACTIVITY_GRACE);
                }
            }
        }
        self.window.request_redraw();
    }

    /// One egui pass. Runs every frame -- with the sidebar hidden too, so
    /// egui's own state (focus, textures) stays consistent.
    fn run_ui(&mut self) {
        let scale_factor = self.window.scale_factor() as f32;
        let default_shell = self.default_shell();
        let visible = self.sidebar_visible;
        let header_height = if self.tab_bar_height > 0.0 { self.tab_bar_height / scale_factor } else { 36.0 };
        let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        let window_size = [size.width, size.height];
        let settings_active = self.settings_active();
        let files_terminal = self.tabs.get(self.active_tab).and_then(Tab::files).map(|files| self.locate(files.pane).is_some());
        let editor = self.config.editor().map(str::to_string);
        let mut files_actions = Vec::new();
        let active_tab = self.active_tab;
        // The settings page starts below the tab bar.
        let page_top = self.tab_bar_height / scale_factor;

        // Focus egui picked up without the user clicking into the sidebar
        // or the settings page doesn't count; see `keyboard_to_ui`.
        if !self.keyboard_to_ui {
            self.ui.release_keyboard();
        }
        let mut right_edge = 0.0;
        let mut actions = Vec::new();
        let mut settings_actions = Vec::new();
        let splash = self.splash.as_ref();
        let command_target = self.command_target();
        let tab_forwards = self.current_pane().and_then(|pane| {
            let forwards = pane.terminal.forwards();
            (!forwards.is_empty()).then(|| TabForwards { label: pane.default_title.clone(), forwards })
        });
        let mut splash_next = None;
        let ppp = self.ui.ctx.pixels_per_point();
        let console = self.console_rect();
        let console = egui::Rect::from_min_size(
            egui::pos2(console.x / ppp, console.y / ppp),
            egui::vec2(console.w / ppp, console.h / ppp),
        );
        // The asking terminal may have closed meanwhile.
        if self.clipboard_request.as_ref().is_some_and(|request| self.locate(request.pane).is_none()) {
            self.clipboard_request = None;
        }
        let context_menu = &mut self.context_menu;
        let mut menu_action = None;
        let palette = &mut self.command_palette;
        let mut palette_pick = None;
        let paste = &mut self.paste_warning;
        let mut paste_choice = None;
        let update_dialog = &mut self.update;
        let mut update_choice = None;
        let clipboard_request = &mut self.clipboard_request;
        let mut clipboard_choice = None;
        let mut files_tab = match self.tabs.get_mut(active_tab).map(|tab| &mut tab.content) {
            Some(TabContent::Files(files)) => Some(files),
            _ => None,
        };
        let sync_job = files_tab.as_ref().and_then(|files| self.sync_jobs.iter().find(|job| job.login == files.login));
        let repaint = self.ui.run(&self.window, &self.gpu.device, &self.gpu.queue, |ui| {
            // egui may run this more than once per frame; only the last
            // pass counts.
            (right_edge, actions) = if visible {
                self.sidebar.show(ui, &default_shell, &self.config, command_target.as_ref(), tab_forwards.as_ref(), header_height)
            } else {
                (0.0, Vec::new())
            };
            if settings_active {
                settings_actions.clear();
                let page = egui::Rect::from_min_max(egui::pos2(right_edge, page_top), ui.max_rect().max);
                ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
                    let view = SettingsView {
                        config: &self.config,
                        shells: self.sidebar.shells(),
                        default: &default_shell,
                        window_size,
                        keymap: &self.keymap,
                        themes: &self.themes,
                        theme: &self.theme,
                        fonts: &self.fonts,
                        default_font: self.text.default_family(),
                        transparency: Transparency {
                            supported: self.gpu.supports_translucency(),
                            blur: self.blur.is_some(),
                            x11: self.x11,
                            effects_off: self.blur.as_ref().is_some_and(|blur| blur.effects_off()),
                            software: self.gpu.software,
                        },
                    };
                    self.settings.show_tab(ui, &view, &mut settings_actions);
                });
            }
            if let Some(files) = files_tab.as_deref_mut() {
                files_actions.clear();
                let page = egui::Rect::from_min_max(egui::pos2(right_edge, page_top), ui.max_rect().max);
                ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
                    let state = files.remote.state();
                    let background = sync_job.map(|job| job.remote.state());
                    let view = FilesView {
                        state: &state,
                        label: &files.label,
                        terminal: files_terminal.unwrap_or(false),
                        editor: editor.as_deref(),
                        background: background.as_deref(),
                    };
                    files.panel.show_tab(ui, &view, &mut files_actions);
                });
            }
            // A click only registers in the pass that saw it, so keep it
            // over a later one.
            if let Some(menu) = context_menu.as_mut() {
                menu_action = menu.show(ui.ctx()).or(menu_action);
            }
            if let Some(palette) = palette.as_mut() {
                palette_pick = palette.show(ui.ctx(), console).or(palette_pick.take());
            }
            if let Some(warning) = paste.as_mut() {
                paste_choice = warning.show(ui.ctx(), console).or(paste_choice);
            }
            if let Some(dialog) = update_dialog.as_mut() {
                update_choice = dialog.show(ui.ctx(), console).or(update_choice);
            }
            if let Some(request) = clipboard_request.as_mut() {
                clipboard_choice = request.prompt.show(ui.ctx(), console).or(clipboard_choice);
            }
            // Painted last, on egui's foreground layer: over the sidebar
            // as well as the grid and tab bar drawn before egui.
            if let Some(splash) = splash {
                splash_next = splash.show(ui.ctx());
            }
        });
        self.splash_redraw_at = splash_next.map(|next| Instant::now() + next);
        // A playing splash with no next change is over.
        if splash_next.is_none() && self.splash.as_ref().is_some_and(Splash::is_playing) {
            self.splash = None;
        }

        self.ui_repaint_at = None;
        match repaint {
            Some(delay) if delay.is_zero() => self.window.request_redraw(),
            Some(delay) => self.ui_repaint_at = Some(Instant::now() + delay),
            None => {}
        }

        let sidebar_width = right_edge * self.ui.ctx.pixels_per_point();
        if (sidebar_width - self.sidebar_width).abs() >= 1.0 {
            self.sidebar_width = sidebar_width;
            self.relayout();
        }

        for action in actions {
            self.apply_action(action, Origin::Sidebar);
        }
        for action in settings_actions {
            self.apply_action(action, Origin::Settings);
        }
        for action in files_actions {
            self.apply_files_action(active_tab, action);
        }
        // A host form saved in the sidebar may have changed folder pairs.
        self.refresh_syncs();
        // The menu is in this frame already; the redraw takes it away.
        if let Some(action) = menu_action {
            self.close_context_menu();
            self.apply_menu_action(action);
        }
        if let Some(item) = palette_pick {
            self.close_palette();
            self.run_palette_item(item);
        }
        if let Some(choice) = paste_choice {
            self.answer_paste_warning(choice);
        }
        if let Some(choice) = clipboard_choice {
            self.answer_clipboard_request(choice);
        }
        if let Some(choice) = update_choice {
            self.answer_update(choice);
        }

        // egui just set the cursor for its own widgets; the tab bar isn't
        // one of them.
        if self.hovered.is_some() {
            self.window.set_cursor(CursorIcon::Pointer);
        }
    }

    fn apply_action(&mut self, action: SidebarAction, origin: Origin) {
        match action {
            SidebarAction::OpenTab(shell) => {
                if let Err(err) = self.add_tab(&shell) {
                    log::error!("failed to open {} tab: {err}", shell.name);
                    self.report(origin, Err(t!("app-shell-start-failed", shell = &shell.name, err = err.to_string())));
                }
            }
            SidebarAction::Connect(target) => {
                if let Err(err) = self.add_ssh_tab(&target) {
                    log::error!("failed to open SSH tab for {}: {err}", target.label);
                    self.report(origin, Err(t!("app-ssh-tab-failed", target = &target.label, err = err.to_string())));
                }
            }
            SidebarAction::InstallKey(request) => {
                let label = request.target.label.clone();
                if let Err(err) = self.add_key_install_tab(*request) {
                    log::error!("failed to open SSH tab for {label}: {err}");
                    self.report(origin, Err(t!("app-ssh-tab-failed", target = &label, err = err.to_string())));
                }
            }
            SidebarAction::Connect5250(target) => {
                if let Err(err) = self.add_tn5250_tab(&target) {
                    log::error!("failed to open 5250 tab for {}: {err}", target.label);
                    self.report(origin, Err(t!("app-ssh-tab-failed", target = &target.label, err = err.to_string())));
                }
            }
            SidebarAction::SetDefaultShell(shell) => {
                let result = self
                    .config
                    .save_shell(&shell.path)
                    .map(|()| t!("app-default-shell-set", shell = &shell.name));
                self.report(origin, result);
                self.window.request_redraw();
            }
            SidebarAction::SetLanguage(language) => {
                let result = self.config.save_language(language).map(|()| {
                    i18n::set(self.config.language());
                    t!("app-language-changed")
                });
                // Its title would stay in the old language otherwise.
                for tab in &mut self.tabs {
                    if let TabContent::Settings { title } = &mut tab.content {
                        *title = t!("sidebar-settings");
                    }
                }
                self.update_window_title();
                self.report(origin, result);
                self.window.request_redraw();
            }
            SidebarAction::ChangeSetting { setting, save } => self.change_setting(setting, save),
            SidebarAction::CollapseGroup { key, collapsed } => {
                if let Err(err) = self.config.collapse_group(&key, collapsed) {
                    self.report(origin, Err(err));
                }
                self.window.request_redraw();
            }
            SidebarAction::OpenSettings => self.open_settings(),
            SidebarAction::CheckForUpdates => {
                self.settings.report(Ok(t!("update-checking")));
                spawn_update_check(self.proxy.clone(), true, self.installation);
            }
            SidebarAction::SetShortcut(action, combos) => self.set_shortcut(action, combos, origin),
            SidebarAction::SetTheme(name) => {
                if let Err(err) = self.config.save_theme(&name) {
                    self.report(origin, Err(err));
                }
                self.apply_theme();
            }
            SidebarAction::ReloadThemes => {
                self.themes = Themes::load();
                self.apply_theme();
                self.report(origin, Ok(t!("settings-themes-reloaded", count = self.themes.all().len())));
            }
            SidebarAction::RunCommand { line, new_tab: false } => self.run_command(line),
            SidebarAction::RunCommand { line, new_tab: true } => self.run_command_in_new_tab(line),
            SidebarAction::SetForward(index, enabled) => {
                if let Some(terminal) = self.current_terminal() {
                    terminal.set_forward(index, enabled);
                }
            }
            SidebarAction::SetSystem(family) => {
                let result = self.config.save_system(family).map(|()| match family {
                    Some(family) => t!("cmd-system", system = family.label()),
                    None => t!("cmd-system-detect"),
                });
                self.report(origin, result);
            }
            SidebarAction::SetEditor(editor) => {
                if let Err(err) = self.config.save_editor(&editor) {
                    self.report(origin, Err(err));
                }
            }
            SidebarAction::SetQuakeHotkey(text) => {
                if let Err(err) = self.config.save_quake_hotkey(&text) {
                    self.report(origin, Err(err));
                }
            }
            SidebarAction::SetFont(slot, family) => {
                if let Err(err) = self.config.save_font(slot, family.as_deref()) {
                    self.report(origin, Err(err));
                }
                if slot == FontSlot::Terminal {
                    self.text.set_family(self.config.font(FontSlot::Terminal));
                    self.update_font();
                }
                self.apply_ui_fonts();
                self.window.request_redraw();
            }
        }
    }

    /// Switch to the configured theme: the console's palette, the tab bar
    /// and the egui chrome. Rows shaped in the old colors just drop out of
    /// the grid's cache, since their colors are part of its key.
    fn apply_theme(&mut self) {
        self.theme = self.themes.get(self.config.theme.as_deref()).clone();
        self.palette = self.palette_for(&self.theme.terminal);
        self.tab_bar = self.new_tab_bar();
        self.window_buttons.set_colors(self.theme.source == Source::Cosmic, &self.theme.ui, self.ui_opacity());
        self.search_bar = SearchBar::new(self.theme.ui);
        crate::ui::theme::apply(&self.ui.ctx, &self.theme.ui, self.ui_opacity());
        self.sidebar.set_theme_names(self.themes.all().iter().map(|theme| theme.name.clone()).collect());
        // The title bar goes with the theme, not with Windows' mode.
        #[cfg(windows)]
        if let Some(window) = self.window.winit() {
            crate::blur::set_dark_title_bar(window, self.theme.ui.is_dark());
        }
        // A host's theme may have changed with the others.
        let looks: Vec<Vec<PaneLook>> = self
            .tabs
            .iter()
            .map(|tab| tab.panes().map(|panes| panes.panes.iter().map(|pane| self.pane_look(&pane.origin)).collect()).unwrap_or_default())
            .collect();
        for (tab, looks) in self.tabs.iter_mut().zip(looks) {
            if let Some(panes) = tab.panes_mut() {
                for (pane, look) in panes.panes.iter_mut().zip(looks) {
                    pane.look = look;
                }
            }
        }
        self.window.request_redraw();
    }

    /// Read the themes again -- the desktop's (COSMIC's, Windows') changed
    /// -- and apply the configured one, in case that's it.
    fn reload_themes(&mut self) {
        self.themes = Themes::load();
        self.apply_theme();
        // COSMIC's header bar settings may have changed with it.
        self.refresh_window_buttons();
        let height = self.current_tab_bar_height();
        if height != self.tab_bar_height {
            self.tab_bar_height = height;
            self.relayout();
        }
    }

    /// How opaque the window's backgrounds are drawn: the configured
    /// opacity, as long as the surface can be see-through at all.
    fn opacity(&self) -> f32 {
        if self.gpu.translucent() { self.config.opacity() } else { 1.0 }
    }

    /// How opaque the panels are drawn: tab bar, sidebar, settings page.
    /// The configured value or the theme's, never more see-through than
    /// the console.
    fn ui_opacity(&self) -> f32 {
        let wanted = self.config.ui_opacity().or(self.theme.ui.opacity).unwrap_or(crate::config::DEFAULT_UI_OPACITY);
        wanted.max(self.opacity())
    }

    fn new_tab_bar(&self) -> TabBar {
        TabBar::new(self.palette.named(NamedColor::Background), self.theme.ui, self.opacity(), self.ui_opacity())
    }

    /// Make the window as see-through as `opacity` says, blurred behind
    /// with `blur` -- as far as driver and compositor allow.
    fn apply_transparency(&mut self) {
        let was = self.gpu.translucent();
        self.gpu.set_translucent(self.config.opacity() < 1.0);
        let translucent = self.gpu.translucent();
        if translucent != was {
            // On Wayland this drops the opaque region, so the compositor
            // blends the window at all. X11 only takes it at creation.
            self.window.set_transparent(translucent);
        }
        let blur = translucent && self.config.blur;
        if blur != self.blurred {
            self.blurred = blur;
            // KWin's blur; `self.blur` is everyone else's.
            self.window.set_blur(blur);
            self.update_blur();
        }
        self.apply_theme();
    }

    /// Tell the compositor what to blur: the whole window, or nothing.
    fn update_blur(&mut self) {
        let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        let size = (size.width.ceil() as i32, size.height.ceil() as i32);
        if let Some(blur) = &mut self.blur {
            blur.set(self.blurred, size);
        }
    }

    /// Hand egui the chosen menu font, and the chosen console font for its
    /// monospace bits; one left at the default keeps egui's own.
    fn apply_ui_fonts(&self) {
        let face = |family: Option<&str>| {
            let family = family?;
            let face = self.text.face_data(family);
            if face.is_none() {
                log::warn!("font {family:?} is not installed");
            }
            face.map(|(data, index)| FontFace { data, index })
        };
        let (ui, monospace) = (face(self.config.font(FontSlot::Ui)), face(self.config.font(FontSlot::Terminal)));
        // Headings: the menu font in bold; with egui's own font (which
        // comes without a bold one) the desktop's sans-serif.
        let bold = self.text.bold_face_data(self.config.font(FontSlot::Ui)).map(|(data, index)| FontFace { data, index });
        let fallback = face(Some(self.text.default_family()));
        crate::ui::theme::set_fonts(&self.ui.ctx, ui, monospace, bold, fallback);
    }

    /// Show an action's outcome where it was triggered.
    fn report(&mut self, origin: Origin, result: Result<String, String>) {
        match origin {
            Origin::Sidebar => self.sidebar.report(result),
            Origin::Settings => self.settings.report(result),
        }
    }

    /// An option changed under ⚙: applied right away where it can be,
    /// persisted with `save`. Sliders send one of these per step while
    /// dragged and a saving one once let go.
    fn change_setting(&mut self, setting: Setting, save: bool) {
        self.config.set(setting);
        match setting {
            // A size picked in the settings replaces any zoom.
            Setting::FontSize(_) => {
                self.font_zoom = 0.0;
                self.update_font();
            }
            Setting::LineHeight(_) => self.update_font(),
            Setting::Padding(_) => self.relayout(),
            Setting::TabBar(_) | Setting::IntegratedTitleBar(_) => {
                self.apply_decorations();
                self.refresh_window_buttons();
                self.tab_bar_height = self.current_tab_bar_height();
                self.set_hovered(None);
                self.set_resize_hovered(None);
                self.relayout();
            }
            // The panel gets the new width in the next UI pass, and
            // `run_ui` moves the console along.
            Setting::SidebarWidth(_) => {}
            Setting::CursorBlink(_) | Setting::CursorBlinkInterval(_) => self.reset_cursor_blink(),
            Setting::NotifyAfter(_) | Setting::Notifications(_) => {}
            Setting::QuakeHeight(percent) => match &self.window {
                AppWindow::Layer(window) => window.layer.borrow_mut().set_height(percent),
                AppWindow::Winit(window) if self.dropdown => {
                    if let Some(monitor) = window.current_monitor() {
                        let _ = window.request_inner_size(dropdown_size(&monitor, percent));
                    }
                }
                AppWindow::Winit(_) => {}
            },
            Setting::QuakeHideOnUnfocus(_) => {}
            // Off: the next start opens a fresh tab, so there's nothing to
            // keep. On: saved from now.
            Setting::RestoreSession(on) => match &mut self.session {
                Some(store) if !on => {
                    store.save_at = None;
                    store.saved = Session::default();
                    if let Err(err) = store.saved.save(&store.path) {
                        log::warn!("failed to remove session {}: {err}", store.path.display());
                    }
                }
                _ => self.session_changed(),
            },
            Setting::Opacity(_) | Setting::Blur(_) => {
                self.apply_transparency();
                self.follow_wallpaper(false);
            }
            Setting::AdaptToWallpaper(_) => {
                self.follow_wallpaper(false);
                self.apply_theme();
            }
            Setting::UiOpacity(_) => self.apply_theme(),
            // Only once let go: dragging down and back up would have
            // dropped the oldest lines on the way.
            Setting::ScrollbackLines(_) if save => self.apply_term_options(),
            Setting::SelectPathSegments(_) | Setting::KittyKeyboard(_) | Setting::ClipboardWrite(_) | Setting::Images(_) => {
                self.apply_term_options()
            }
            // Read where they're used, or only at the next start.
            Setting::ScrollbackLines(_)
            | Setting::ScrollLines(_)
            | Setting::ScrollSelectFactor(_)
            | Setting::Scrollbar(_)
            | Setting::WindowSize { .. }
            | Setting::Maximized(_)
            | Setting::Sidebar(_)
            | Setting::Splash(_)
            | Setting::CommandsRun(_)
            | Setting::CommandsAssumeYes(_)
            | Setting::CommandsWarned(_)
            | Setting::PasteWarning(_)
            | Setting::ClipboardRead(_)
            | Setting::UpdateCheck(_)
            | Setting::SilenceAfter(_) => {}
        }
        if save && let Err(err) = self.config.save(setting) {
            self.settings.report(Err(err));
        }
        self.window.request_redraw();
    }

    /// What the panes' terminals are built with, from the config.
    fn term_options(&self) -> TermOptions {
        TermOptions {
            scrollback: self.config.scrollback_lines,
            path_segments: self.config.select_path_segments,
            kitty_keyboard: self.config.kitty_keyboard,
            clipboard_write: self.config.clipboard_write,
            images: self.config.images,
        }
    }

    /// Hand every terminal the configured [`TermOptions`].
    fn apply_term_options(&self) {
        let options = self.term_options();
        for panes in self.tabs.iter().filter_map(Tab::panes) {
            for pane in &panes.panes {
                pane.terminal.set_options(options);
            }
        }
    }

    /// The font size in use: the configured one plus any zoom.
    fn font_size(&self) -> f32 {
        self.config.font_size + self.font_zoom
    }

    /// Font size or line height changed: new cell metrics, so everything
    /// shaped with the old ones goes, and the grid is laid out anew.
    fn update_font(&mut self) {
        let scale_factor = self.window.scale_factor() as f32;
        self.text.set_font(self.font_size() * scale_factor, self.config.line_height_factor);
        self.grid_text = GridText::default();
        self.tab_bar = self.new_tab_bar();
        self.tab_bar_height = self.current_tab_bar_height();
        // The shells learn the new cell size even if the grid keeps its
        // columns and rows.
        self.layout_panes(true);
    }

    /// At the right end of a prompt's row, how the command typed at it
    /// went: how long it ran, if that was a while, and `✘ code` if it
    /// failed -- where the row has room for it, never over text, nor under
    /// the search bar's rows `covered`. Adds to this frame's labels.
    fn build_prompt_labels(
        &mut self,
        prompts: &[(usize, integration::Finished)],
        row_lengths: &std::collections::HashMap<usize, usize>,
        geometry: grid::GridGeometry,
        cols: usize,
        covered: Option<std::ops::Range<usize>>,
        palette: &Palette,
    ) {
        let rgb = |c: Rgb| glyphon::Color::rgb(c.r, c.g, c.b);
        // On the background, like the text around them.
        let red = rgb(palette.readable(palette.named(NamedColor::Red), false));
        let weak = rgb(palette.readable(
            crate::theme::mix(palette.named(NamedColor::Foreground), palette.named(NamedColor::Background), 0.45),
            true,
        ));
        let cell = geometry.cell;
        for &(row, finished) in prompts {
            if covered.as_ref().is_some_and(|rows| rows.contains(&row)) {
                continue;
            }
            // Right to left: the exit code at the end, the run time before it.
            let parts = [
                finished.exit.filter(|&code| code != 0).map(|code| (t!("prompt-exit", code = prompts::exit_code_label(code)), red)),
                finished.duration.filter(|d| *d >= prompts::MIN_SHOWN_DURATION).map(|d| (prompts::duration_label(d), weak)),
            ];
            let parts: Vec<(String, glyphon::Color)> = parts.into_iter().flatten().collect();
            if parts.is_empty() {
                continue;
            }
            let len: usize = parts.iter().map(|(text, _)| text.chars().count()).sum::<usize>() + parts.len() - 1;
            let used = row_lengths.get(&row).copied().unwrap_or(0);
            let Some(start) = cols.checked_sub(len + 1).filter(|&col| col >= used + 2) else { continue };
            let mut end = start + len;
            for (text, color) in parts {
                let chars = text.chars().count();
                let col = end - chars;
                let (left, top) = (geometry.origin_x + col as f32 * cell.width, geometry.origin_y + row as f32 * cell.height);
                let clip = LabelRect { x: left, y: top, w: (chars + 1) as f32 * cell.width, h: cell.height };
                self.prompt_labels.push(&mut self.text, &text, left, top, clip, color);
                end = col.saturating_sub(1);
            }
        }
    }

    /// One pane's grid into this frame: its quads, the search bar if it
    /// has the keyboard, its exit codes. Returns its rows for shaping and
    /// where they go.
    fn build_pane(&mut self, pane: &PaneView) -> (Vec<(usize, grid::RowText)>, PaneText) {
        let geometry = self.pane_geometry(pane.rect);
        let cursor = match (pane.focused, self.cursor_visible) {
            (false, _) => CursorStyle::Outline,
            (true, true) => CursorStyle::Block,
            (true, false) => CursorStyle::Hidden,
        };
        let link = self.link.as_ref().filter(|(id, _)| *id == pane.id).map(|(_, link)| &link.cells);
        let palette = pane.palette.as_deref().unwrap_or(&self.palette);
        // The lock only covers copying the grid out; shaping happens after
        // it's released, so the PTY thread isn't blocked from parsing new
        // output meanwhile.
        let (rows, focus_rows, prompts, vi_place) = {
            let term = pane.term.lock();
            // The vi cursor doesn't blink: it's where the keys act.
            let vi = term.mode().contains(TermMode::VI);
            let cursor = if vi && pane.focused { CursorStyle::Block } else { cursor };
            // Its line counted from the top of the scrollback, of all,
            // and its row on screen.
            let vi_place = vi.then(|| {
                let line = term.vi_mode_cursor.point.line;
                let total = term.history_size() + term.screen_lines();
                let row = line.0 + term.grid().display_offset() as i32;
                ((line - term.topmost_line()).0 as usize + 1, total, row)
            });
            let prompts = if term.mode().contains(TermMode::ALT_SCREEN) { Vec::new() } else { prompts::visible(&term) };
            let selection_range = term.selection.as_ref().and_then(|s| s.to_range(&term));
            let search = self.search.as_mut().filter(|_| pane.focused);
            let matches = search.map(|search| search.visible_matches(&term)).unwrap_or_default();
            let focus = self.search.as_ref().filter(|_| pane.focused).and_then(Search::focus);
            // Hints are found afresh each frame: output or scrolling may
            // have moved them.
            let mut hint_cells = Vec::new();
            let mut hint_labels = Vec::new();
            if let Some(hints) = self.hints.as_mut().filter(|hints| hints.pane == pane.id) {
                hints.update(self.hint_finder.find(&term, hints.files, hints.cwd.as_deref()));
                let typed = hints.typed.len();
                for hint in hints.shown() {
                    let mut point = *hint.cells.start();
                    for letter in hint.label[typed..].chars() {
                        hint_labels.push((point, letter));
                        point = point.add(&*term, alacritty_terminal::index::Boundary::Grid, 1);
                    }
                    hint_cells.push(hint.cells.clone());
                }
                hint_labels.sort_by_key(|(point, _)| *point);
            }
            let highlight =
                grid::Highlights { matches: &matches, focus, link, hints: &hint_cells, hint_labels: &hint_labels };
            let offset = term.grid().display_offset() as i32;
            let focus_rows = focus.map(|m| (m.start().line.0 + offset, m.end().line.0 + offset));
            let rows =
                grid::build_frame(&term, selection_range, highlight, cursor, palette, &mut self.quads, geometry);
            let clip = [pane.rect.x as u32, pane.rect.y as u32, pane.rect.w as u32, pane.rect.h as u32];
            self.image_draws.extend(image_draws(&term, &pane.graphics, pane.id, geometry, clip));
            self.layers.push((self.quads.len(), self.image_draws.len()));
            (rows, focus_rows, prompts, vi_place)
        };
        let row_lengths: std::collections::HashMap<usize, usize> =
            rows.iter().map(|(row, text)| (*row, text.len())).collect();
        let mut cutout = None;
        if pane.focused
            && let Some(search) = &self.search
        {
            let prompt = if search.regex_mode() { t!("search-prompt-regex") } else { t!("search-prompt") };
            // Left of the keys: how many matches there are, or why there
            // are none.
            let found = match search.counted() {
                _ if search.invalid() => t!("search-invalid"),
                Some(counted) if counted.total == 0 => t!("search-no-match"),
                Some(counted) => {
                    let total = if counted.capped {
                        t!("search-matches-more", total = counted.total as u32)
                    } else {
                        counted.total.to_string()
                    };
                    match counted.index {
                        Some(index) => t!("search-matches", index = index as u32, total = &total),
                        None => total,
                    }
                }
                None if search.no_match() => t!("search-no-match"),
                None => String::new(),
            };
            let hint = if search.editing() { t!("search-hint-typing") } else { t!("search-hint-jumping") };
            let status = if found.is_empty() { hint } else { format!("{found}  ·  {hint}") };
            let view = SearchBarView {
                prompt: &prompt,
                query: search.query(),
                editing: search.editing(),
                status: &status,
                no_match: search.no_match() || search.invalid(),
                focus_rows,
            };
            let scale_factor = self.window.scale_factor() as f32;
            let size = (pane.size.columns, pane.size.screen_lines);
            self.search_bar.build(geometry, size, &view, scale_factor, &mut self.text, &mut self.quads);
            cutout = self.search_bar.cutout();
        }
        if let Some(hints) = self.hints.as_ref().filter(|hints| hints.pane == pane.id) {
            let count = hints.shown().count();
            let status = if count == 0 {
                t!("hints-none")
            } else {
                format!("{}  ·  {}", t!("hints-count", count = count as u32), t!("hints-keys"))
            };
            let view = SearchBarView {
                prompt: &t!("hints-prompt"),
                query: &hints.typed,
                editing: true,
                status: &status,
                no_match: count == 0,
                focus_rows: None,
            };
            let scale_factor = self.window.scale_factor() as f32;
            let size = (pane.size.columns, pane.size.screen_lines);
            self.search_bar.build(geometry, size, &view, scale_factor, &mut self.text, &mut self.quads);
            cutout = self.search_bar.cutout();
        }
        // Vi mode's bar, unless the search or the hints have it.
        if let Some((line, total, row)) = vi_place.filter(|_| pane.focused && self.search.is_none() && self.hints.is_none()) {
            let status = format!("{}  ·  {}", t!("vi-line", line = line as u32, total = total as u32), t!("vi-keys"));
            let view = SearchBarView {
                prompt: &t!("vi-prompt"),
                query: "",
                editing: false,
                status: &status,
                no_match: false,
                focus_rows: Some((row, row)),
            };
            let scale_factor = self.window.scale_factor() as f32;
            let size = (pane.size.columns, pane.size.screen_lines);
            self.search_bar.build(geometry, size, &view, scale_factor, &mut self.text, &mut self.quads);
            cutout = self.search_bar.cutout();
        }
        let covered = cutout.as_ref().map(|(rows, _)| rows.clone());
        let palette = *pane.palette.as_deref().unwrap_or(&self.palette);
        self.build_prompt_labels(&prompts, &row_lengths, geometry, pane.size.columns, covered, &palette);
        // Only the pane's own area, so nothing from its grid can bleed into
        // a neighbour, the tab bar or under the sidebar.
        let r = pane.rect;
        let bounds = glyphon::TextBounds {
            left: r.x as i32,
            top: r.y as i32,
            right: (r.x + r.w) as i32,
            bottom: (r.y + r.h) as i32,
        };
        (rows, PaneText { geometry, bounds, cutout })
    }

    /// The lines between the panes of a split tab, and a frame in the
    /// error color around those in the broadcast -- in the tab bar, the
    /// tab's line alone wouldn't say which of them -- or else in their
    /// host's color.
    fn build_pane_borders(&mut self, views: &[PaneView], area: LabelRect, split: bool) {
        let gap = self.divider_gap();
        let Some(panes) = self.tabs.get(self.active_tab).and_then(Tab::panes) else { return };
        let solid = |rect: LabelRect, color| QuadInstance { offset: [rect.x, rect.y], size: [rect.w, rect.h], color, radius: 0.0 };
        if split {
            let border = to_linear(self.theme.ui.border_strong, 1.0);
            let lines: Vec<QuadInstance> =
                panes.layout.dividers(area, gap).into_iter().map(|divider| solid(divider.rect, border)).collect();
            self.quads.extend(lines);
        }
        let t = 2.0 * gap;
        for view in views {
            // The broadcast only needs telling apart in a split.
            let color = match (view.broadcast && split, view.accent) {
                (true, _) => self.theme.ui.error,
                (false, Some(accent)) => accent,
                (false, None) => continue,
            };
            let error = to_linear(color, 1.0);
            let LabelRect { x, y, w, h } = view.rect;
            for edge in [
                LabelRect { x, y, w, h: t },
                LabelRect { x, y: y + h - t, w, h: t },
                LabelRect { x, y, w: t, h },
                LabelRect { x: x + w - t, y, w: t, h },
            ] {
                self.quads.push(solid(edge, error));
            }
        }
    }

    fn redraw(&mut self) {
        // The drop-down window is hidden.
        if self.gpu.surface.is_none() {
            return;
        }
        let t0 = Instant::now();
        self.run_ui();
        // What egui wants of the layer surface; egui-winit does it itself.
        if let Some(text) = self.ui.take_copied()
            && let Some(clipboard) = &mut self.clipboard
        {
            let _ = clipboard.set_text(text);
        }
        if let Some(icon) = self.ui.take_cursor() {
            self.window.set_cursor(icon);
        }
        let t_ui = Instant::now();
        self.quads.clear();
        self.image_draws.clear();
        self.layers.clear();
        self.prompt_labels.clear();
        self.search_bar.hide();

        // The settings tab has no grid; egui paints its page there.
        let (views, split) = match self.tabs.get(self.active_tab).and_then(Tab::panes) {
            Some(panes) => (
                panes
                    .visible()
                    .map(|pane| PaneView {
                        id: pane.id,
                        term: pane.terminal.term.clone(),
                        graphics: pane.terminal.graphics.clone(),
                        rect: pane.rect,
                        size: pane.size,
                        focused: pane.id == panes.focus,
                        broadcast: pane.broadcast,
                        accent: pane.look.accent,
                        palette: pane.look.palette.clone(),
                    })
                    .collect::<Vec<_>>(),
                panes.panes.len() > 1 && !panes.zoomed,
            ),
            None => (Vec::new(), false),
        };
        let show_grid = !views.is_empty();

        // A see-through window starts out empty (see the clear color): the
        // console's background is a quad of its own, drawn first, and the
        // sidebar's is egui's -- one under the other would double up.
        let opacity = self.opacity();
        let area = self.console_rect();
        // Panes and the lines between them cover the console; a pane whose
        // host has a theme of its own gets its background (the clear color
        // is the window's). See-through, every pane gets one, so nothing
        // lies under another.
        for view in &views {
            let own = view.palette.as_deref();
            if opacity < 1.0 || own.is_some() {
                let bg = own.unwrap_or(&self.palette).named(NamedColor::Background);
                self.quads.push(QuadInstance {
                    offset: [view.rect.x, view.rect.y],
                    size: [view.rect.w, view.rect.h],
                    color: to_linear(bg, opacity),
                    radius: 0.0,
                });
            }
        }

        let mut pane_rows = Vec::with_capacity(views.len());
        let mut pane_texts = Vec::with_capacity(views.len());
        for view in &views {
            let (rows, text) = self.build_pane(view);
            pane_rows.push(rows);
            pane_texts.push(text);
        }
        if show_grid {
            self.grid_text.update(&mut self.text, pane_rows);
        }
        self.build_scrollbars(&views);
        self.build_pane_borders(&views, area, split);

        if let Some(layout) = self.tab_bar_layout() {
            // How far the dragged tab has come from its slot: where the
            // pointer holds it, less where the slot starts.
            let drag = match self.drag {
                Some(Drag::Tab { index, grab }) => layout
                    .tabs
                    .get(index)
                    .map(|slot| (index, self.last_cursor_pos.0 as f32 - grab - slot.rect.x)),
                _ => None,
            };
            let state = tab_bar::BarState { active: self.active_tab, hovered: self.hovered, drag };
            self.tab_bar.build(&layout, self.tabs.iter().map(Tab::look), state, &mut self.text, &mut self.quads);
            match &layout.buttons {
                Some(buttons) => {
                    let state = ButtonsState {
                        hovered: match self.hovered {
                            Some(TabBarHit::Window(button)) => Some(button),
                            _ => None,
                        },
                        pressed: match self.drag {
                            Some(Drag::WindowButton(button)) => Some(button),
                            _ => None,
                        },
                        focused: self.focused,
                        maximized: self.maximized,
                    };
                    let bar = LabelRect { x: 0.0, y: 0.0, w: self.gpu.surface_config.width as f32, h: layout.height };
                    let scale = self.window.scale_factor() as f32;
                    self.window_buttons.build(buttons, bar, state, scale, &mut self.quads);
                }
                None => self.window_buttons.clear(),
            }
        } else {
            self.window_buttons.clear();
        }

        let t_build = Instant::now();
        self.quad_renderer.upload(&self.gpu.device, &self.gpu.queue, &self.quads);
        self.image_renderer.prepare(&self.gpu.device, &self.gpu.queue, &self.image_draws);

        self.text.viewport.update(
            &self.gpu.queue,
            glyphon::Resolution {
                width: self.gpu.surface_config.width,
                height: self.gpu.surface_config.height,
            },
        );

        let default_fg = self.palette.named(NamedColor::Foreground);
        let grid_areas =
            self.grid_text.text_areas(&pane_texts, glyphon::Color::rgb(default_fg.r, default_fg.g, default_fg.b));

        let window_buttons = &self.window_buttons;
        if let Err(err) = self.text.renderer.prepare_with_custom(
            &self.gpu.device,
            &self.gpu.queue,
            &mut self.text.font_system,
            &mut self.text.atlas,
            &self.text.viewport,
            grid_areas
                .chain(self.prompt_labels.text_areas())
                .chain(self.search_bar.text_areas())
                .chain(self.tab_bar.text_areas())
                .chain(window_buttons.text_area()),
            &mut self.text.swash_cache,
            |request| window_buttons.rasterize(request),
        ) {
            log::error!("glyphon prepare failed: {err:?}");
            return;
        }
        let t_prepare = Instant::now();

        // `Suboptimal` still hands us a presentable frame, so we render and
        // present it like `Success` and only reconfigure afterwards, once
        // `present` has actually consumed the SurfaceTexture. Reconfiguring
        // while it's still alive is what caused an earlier panic.
        let Some(surface) = &self.gpu.surface else { return };
        let (frame, needs_reconfigure) = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                self.window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.gpu.configure();
                self.window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                if let Some(target) = self.window.gpu_target() {
                    let size = (self.gpu.surface_config.width, self.gpu.surface_config.height);
                    self.gpu.set_target(target, size);
                }
                self.window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Validation => panic!("wgpu surface validation error"),
        };

        let t_acquire = Instant::now();
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame_encoder") });

        let clear = if opacity < 1.0 { [0.0; 4] } else { to_linear(self.palette.named(NamedColor::Background), 1.0) };
        let [r, g, b, a] = clear.map(f64::from);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Each pane's cells, its images, then the rest.
            let (mut quads_from, mut images_from) = (0, 0);
            for &(quads_to, images_to) in &self.layers {
                self.quad_renderer.render_range(&mut pass, quads_from as u32..quads_to as u32);
                self.image_renderer.render(&mut pass, images_from..images_to);
                (quads_from, images_from) = (quads_to, images_to);
            }
            self.quad_renderer.render_range(&mut pass, quads_from as u32..self.quads.len() as u32);
            self.text.renderer.render(&self.text.atlas, &self.text.viewport, &mut pass).unwrap();
        }

        let size = [self.gpu.surface_config.width, self.gpu.surface_config.height];
        let ui_uploads = self.ui.paint(&self.gpu.device, &self.gpu.queue, &mut encoder, &view, size);

        self.gpu.queue.submit(ui_uploads.into_iter().chain(Some(encoder.finish())));
        // On Wayland this requests a frame callback with the commit that
        // `present` does, and winit then holds back the next
        // `RedrawRequested` until the compositor sends it. A minimized or
        // otherwise hidden window gets no callbacks, so it simply stops
        // drawing -- instead of the next FIFO present blocking the event
        // loop (seen with NVIDIA), which left the window unrestorable.
        self.window.pre_present_notify();
        self.gpu.queue.present(frame);
        self.text.atlas.trim();
        self.ui.free_textures();
        let t_end = Instant::now();
        let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1000.0;
        log::debug!(
            target: "terminaal::timing",
            "frame {:.2}ms: ui {:.2} build {:.2} prepare {:.2} acquire {:.2} submit+present {:.2}",
            ms(t0, t_end),
            ms(t0, t_ui),
            ms(t_ui, t_build),
            ms(t_build, t_prepare),
            ms(t_prepare, t_acquire),
            ms(t_acquire, t_end),
        );

        if needs_reconfigure {
            self.gpu.configure();
            self.window.request_redraw();
        }
    }
}

/// The images whose anchor cells (`terminal::graphics`) are on screen --
/// or above it, close enough for the image to reach into view -- where
/// they go in pixels. An anchor whose placement was deleted shows nothing.
fn image_draws(
    term: &Term<EventProxyListener>,
    graphics: &SharedGraphics,
    pane: usize,
    geometry: grid::GridGeometry,
    clip: [u32; 4],
) -> Vec<ImageDraw> {
    let Ok(graphics) = graphics.lock() else { return Vec::new() };
    if !graphics.has_placements() {
        return Vec::new();
    }
    let offset = term.grid().display_offset() as i32;
    let bottom = term.screen_lines() as i32 - 1 - offset;
    // How far up an anchor may be: as far as the tallest image reaches,
    // but no more than a few screens -- placements outlive a `clear`.
    let reach = (graphics.tallest() as i32).min(4 * term.screen_lines() as i32);
    let top = (-offset - reach).max(term.topmost_line().0);
    let (cell_width, cell_height) = (geometry.cell.width, geometry.cell.height);
    let mut draws = Vec::new();
    for line in top..=bottom {
        let row = &term.grid()[Line(line)];
        for column in 0..term.columns() {
            let Some(link) = row[Column(column)].hyperlink() else { continue };
            let Some(key) = link.uri().strip_prefix(graphics::IMAGE_SCHEME).and_then(|key| key.parse().ok()) else { continue };
            let Some(placement) = graphics.placement(key) else { continue };
            let Some(image) = graphics.image(placement.image) else { continue };
            let [x, y, width, height] = placement.source.map(|value| value as f32);
            let cells = (placement.columns as f32 * cell_width, placement.rows as f32 * cell_height);
            let (shown_width, shown_height) = match placement.size {
                graphics::Size::Native => (width, height),
                graphics::Size::Fit => {
                    let scale = (cells.0 / width).min(cells.1 / height);
                    (width * scale, height * scale)
                }
                graphics::Size::Fill => cells,
            };
            let left = geometry.origin_x + column as f32 * cell_width + placement.offset[0] as f32;
            let top = geometry.origin_y + (line + offset) as f32 * cell_height + placement.offset[1] as f32;
            let (image_width, image_height) = (image.width as f32, image.height as f32);
            draws.push(ImageDraw {
                key: (pane, placement.image, image.serial),
                pixels: (image.width, image.height, image.rgba.clone()),
                rect: [left, top, shown_width, shown_height],
                uv: [x / image_width, y / image_height, width / image_width, height / image_height],
                clip,
            });
        }
    }
    draws
}

/// What a redraw needs of a pane on screen, copied out so the pane isn't
/// borrowed while the frame is built.
struct PaneView {
    id: usize,
    term: Arc<FairMutex<Term<EventProxyListener>>>,
    graphics: SharedGraphics,
    rect: LabelRect,
    size: GridSize,
    focused: bool,
    broadcast: bool,
    accent: Option<Rgb>,
    palette: Option<Box<Palette>>,
}

/// Host, port and user of an SSH target: what makes two terminals the same
/// login for a files tab.
/// Blur behind the drop-down window's layer surface, while it's up.
fn layer_blur(window: &AppWindow) -> Option<Blur> {
    let AppWindow::Layer(layer) = window else { return None };
    let surface = layer.layer.borrow().surface_ptr()?;
    // SAFETY: winit's display and our live surface; `hide_quake` drops the
    // blur before the surface.
    unsafe { Blur::for_surface(layer.display.as_ptr(), surface) }
}

/// The drop-down window: a layer surface at the top of the screen, where
/// the compositor has a layer shell.
fn quake_layer(event_loop: &ActiveEventLoop, height: f32) -> Option<AppWindow> {
    let RawDisplayHandle::Wayland(display) = event_loop.display_handle().ok()?.as_raw() else { return None };
    // SAFETY: winit's display, alive as long as the event loop.
    let mut layer = unsafe { Layer::new(display.display.as_ptr()) }?;
    let (_, (width, height), scale) = layer.show(height)?;
    Some(AppWindow::Layer(Box::new(LayerWindow {
        layer: std::cell::RefCell::new(layer),
        display: display.display,
        size: std::cell::Cell::new(PhysicalSize::new(width, height)),
        scale: std::cell::Cell::new(scale),
        redraw: std::cell::Cell::new(true),
    })))
}

fn login_of(target: &SshTarget) -> (String, u16, String) {
    (target.host.clone(), target.port, target.user.clone())
}

/// This machine's host name, as shells put it into OSC 7.
fn hostname() -> String {
    crate::platform::hostname()
}

/// A desktop notification that the command in the tab titled `tab`
/// finished, through `notify-send` if it's installed.
fn notify(tab: &str, exit: Option<i32>, elapsed: Duration) {
    let title = match exit {
        Some(code) if code != 0 => t!("notify-failed", code = prompts::exit_code_label(code)),
        _ => t!("notify-finished"),
    };
    desktop_notification(title, t!("notify-body", tab = tab, duration = duration_text(elapsed)));
}

/// A desktop notification that the watched terminal titled `tab` has been
/// quiet for `after`.
fn notify_silence(tab: &str, after: Duration) {
    desktop_notification(t!("notify-silent"), t!("notify-silent-body", tab = tab, duration = duration_text(after)));
}

fn desktop_notification(title: String, body: String) {
    let Some(mut command) = crate::platform::notify_command(title, body) else { return };
    let spawned = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match spawned {
        // Reaped on a thread of its own, so it doesn't linger as a zombie.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(err) => log::debug!("no desktop notification (notify-send): {err}"),
    }
}

/// Open a link with the desktop's default application (`xdg-open`). An
/// executable file isn't opened -- that could run it -- but the folder
/// it's in.
fn open_link(target: &links::Target) {
    let arg = match target {
        links::Target::Uri(uri) => uri.clone().into(),
        links::Target::Path(path) => {
            let executable = path.metadata().is_ok_and(|meta| crate::platform::is_executable(path, &meta));
            match path.parent().filter(|_| executable) {
                Some(dir) => dir.as_os_str().to_owned(),
                None => path.as_os_str().to_owned(),
            }
        }
    };
    let spawned = crate::platform::open_command(&arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match spawned {
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(err) => log::warn!("failed to open {arg:?} with xdg-open: {err}"),
    }
}

/// `42 s`, `3 min 5 s`, `2 h 10 min`.
fn duration_text(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    match (secs / 3600, secs / 60 % 60, secs % 60) {
        (0, 0, secs) => t!("duration-seconds", secs = secs),
        (0, mins, secs) => t!("duration-minutes", mins = mins, secs = secs),
        (hours, mins, _) => t!("duration-hours", hours = hours, mins = mins),
    }
}

/// Ask GitHub for a newer release on a thread of its own; the answer
/// comes as `UserEvent::UpdateChecked`.
fn spawn_update_check(proxy: EventLoopProxy<UserEvent>, manual: bool, installation: update::Installation) {
    let spawned = std::thread::Builder::new().name("update-check".into()).spawn(move || {
        let result = update::check(&update::Http::new(), update::current(), installation);
        let _ = proxy.send_event(UserEvent::UpdateChecked { result, manual });
    });
    if let Err(err) = spawned {
        log::warn!("failed to start the update check: {err}");
    }
}

/// Decode the splash on its own thread -- the first tab starts meanwhile;
/// the frames arrive as `UserEvent::SplashReady`.
fn spawn_splash_decoder(proxy: EventLoopProxy<UserEvent>, scale_factor: f32) -> Option<Splash> {
    let side = (splash::MAX_SIDE * scale_factor).round() as u32;
    let spawned = std::thread::Builder::new().name("splash".into()).spawn(move || {
        let started = Instant::now();
        let frames = splash::decode(side);
        log::debug!("splash decoded in {:.0?}", started.elapsed());
        let _ = proxy.send_event(UserEvent::SplashReady(frames));
    });
    match spawned {
        Ok(_) => Some(Splash::Loading { since: Instant::now() }),
        Err(err) => {
            log::warn!("failed to start splash decoder: {err}");
            None
        }
    }
}

/// Physical-pixel height of the tab bar; 0 when it's turned off.
/// A program waiting to read the clipboard, until the dialog is answered.
struct ClipboardRequest {
    pane: usize,
    /// Wraps the text into the reply (`TermEvent::ClipboardLoad`).
    format: Arc<dyn Fn(&str) -> String + Sync + Send + 'static>,
    prompt: ClipboardPrompt,
    expires: Instant,
}

/// The clipboard's text; none (or no clipboard) reads as empty.
fn clipboard_text(clipboard: &mut Option<Clipboard>) -> String {
    clipboard.as_mut().and_then(|clipboard| clipboard.get_text().ok()).unwrap_or_default()
}

/// The pointer over a window edge it can be resized from.
fn resize_cursor(edge: ResizeDirection) -> CursorIcon {
    match edge {
        ResizeDirection::North => CursorIcon::NResize,
        ResizeDirection::South => CursorIcon::SResize,
        ResizeDirection::East => CursorIcon::EResize,
        ResizeDirection::West => CursorIcon::WResize,
        ResizeDirection::NorthEast => CursorIcon::NeResize,
        ResizeDirection::NorthWest => CursorIcon::NwResize,
        ResizeDirection::SouthEast => CursorIcon::SeResize,
        ResizeDirection::SouthWest => CursorIcon::SwResize,
    }
}

/// The tab bar's height: as its text needs, or `header` (COSMIC's header
/// bars, for the window buttons) if that's more; 0 without it.
fn tab_bar_height(config: &Config, cell: CellMetrics, scale_factor: f32, header: Option<f32>) -> f32 {
    if config.tab_bar { tab_bar::bar_height(cell, scale_factor).max(header.unwrap_or(0.0)) } else { 0.0 }
}

/// How many cells fit a pane at `rect`, inside its padding.
fn grid_size(rect: LabelRect, padding: f32, cell: CellMetrics) -> GridSize {
    let usable_w = (rect.w - 2.0 * padding).max(cell.width);
    let usable_h = (rect.h - 2.0 * padding).max(cell.height);
    let columns = (usable_w / cell.width).floor().max(1.0) as usize;
    let screen_lines = (usable_h / cell.height).floor().max(1.0) as usize;
    GridSize { columns, screen_lines }
}

/// Convert a physical-pixel cursor position into a (col, row, side)
/// triple, clamped to the pane's grid. `side` is which half of the
/// cell's width the point falls in -- matters for selection boundaries
/// and matches how upstream Alacritty resolves click positions.
fn pixel_to_cell(x: f64, y: f64, geometry: grid::GridGeometry, size: GridSize) -> (usize, usize, Side) {
    let cell = geometry.cell;
    let rel_x = (x as f32 - geometry.origin_x).max(0.0);
    let rel_y = (y as f32 - geometry.origin_y).max(0.0);
    let col_f = rel_x / cell.width;
    let col = (col_f.floor() as usize).min(size.columns.saturating_sub(1));
    let row = ((rel_y / cell.height).floor() as usize).min(size.screen_lines.saturating_sub(1));
    let frac = col_f - col_f.floor();
    let side = if frac < 0.5 { Side::Left } else { Side::Right };
    (col, row, side)
}

/// A left press into a grid: which of a run of clicks it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Click {
    at: Instant,
    pane: usize,
    point: Point,
    /// 1 single, 2 double, 3 triple.
    count: u8,
}

impl Click {
    /// The press at `point` in `pane` after `last`: the next of the run if
    /// it's on the same cell within [`MULTI_CLICK_INTERVAL`] of the one
    /// before, else a single click. A fourth starts over, as in Alacritty.
    fn next(last: Option<Click>, at: Instant, pane: usize, point: Point) -> Self {
        let count = match last {
            Some(last)
                if last.pane == pane && last.point == point && at.saturating_duration_since(last.at) <= MULTI_CLICK_INTERVAL =>
            {
                last.count % 3 + 1
            }
            _ => 1,
        };
        Self { at, pane, point, count }
    }
}

/// Lines one tick scrolls while a selection is dragged past the edge of
/// its grid: none inside `top..bottom`, otherwise one per cell of
/// overshoot (positive into the scrollback, so above the grid), capped so
/// a flick of the wrist doesn't jump the whole scrollback at once.
fn drag_scroll_lines(y: f32, top: f32, bottom: f32, cell_height: f32) -> i32 {
    let over = if y < top {
        top - y
    } else if y > bottom {
        bottom - y
    } else {
        return 0;
    };
    let lines = (over.abs() / cell_height.max(1.0)).ceil().clamp(1.0, 8.0) as i32;
    if over > 0.0 { lines } else { -lines }
}

/// Lines to scroll for one wheel event (positive: into the scrollback).
/// A mouse wheel moves `lines_per_step` per notch, a touchpad follows its
/// pixels. Fractions add up in `remainder` rather than getting lost --
/// rounded one by one, a touchpad's small steps would never scroll at all.
fn wheel_lines(delta: MouseScrollDelta, lines_per_step: f32, cell_height: f32, remainder: &mut f32) -> i32 {
    let lines = *remainder
        + match delta {
            MouseScrollDelta::LineDelta(_, y) => y * lines_per_step,
            MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / cell_height.max(1.0),
        };
    let whole = lines.trunc();
    *remainder = lines - whole;
    whole as i32
}

impl ApplicationHandler<UserEvent> for App {
    /// However the loop ends: an update still waiting (Windows: its setup)
    /// goes in now, so the next start is the new version.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        let Some(state) = &mut self.state else { return };
        if let (Some(installed), Some(exe)) = (state.installed_update.take(), &state.exe) {
            update::apply_at_exit(exe, &installed);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        // What started Terminaal (launcher, dock) hands it a token that says
        // the user asked for this window; the window passes it on to get the
        // focus. It's good for one window: gone from the environment, so
        // nothing Terminaal starts (`xdg-open`, the editor) takes it for its
        // own.
        #[cfg(unix)]
        let token = event_loop.read_token_from_env();
        #[cfg(unix)]
        reset_activation_token_env();
        let quake = self.quake.take().map(|toggle| {
            let proxy = self.proxy.clone();
            toggle.listen(move || drop(proxy.send_event(UserEvent::QuakeToggle)));
            // Windows lets a program have a global shortcut of its own.
            #[cfg(windows)]
            if let Some(combo) = self.config.quake_hotkey() {
                let proxy = self.proxy.clone();
                if let Err(err) = crate::quake::hotkey::listen(combo, move || drop(proxy.send_event(UserEvent::QuakeToggle))) {
                    log::warn!("no global shortcut {combo} for the drop-down window: {err}");
                }
            }
        });
        if quake.is_some() {
            if let Some(window) = quake_layer(event_loop, self.config.quake_height()) {
                self.state = Some(AppState::new(window, event_loop, self.proxy.clone(), self.config.clone(), Cli::default(), true));
                return;
            }
            log::warn!("no layer shell: the drop-down Terminaal is a normal window");
        }
        let attrs = Window::default_attributes()
            .with_inner_size(LogicalSize::new(self.config.default_width, self.config.default_height))
            .with_title("Terminaal")
            // Deliberately never `with_transparent`: Wayland takes it later
            // (`apply_transparency`), and on X11 -- whose surface is opaque
            // anyway -- a window with an alpha visual crashed Xwayland
            // (abort in Mesa's libgallium, COSMIC), taking every X11 app
            // down with it.
            .with_window_icon(window_icon())
            // Windows: as it was when last closed (`maximized`).
            .with_maximized(cfg!(windows) && quake.is_none() && self.config.maximized)
            // The window buttons in the tab bar instead of the desktop's
            // title bar (`AppState::integrated_title_bar`).
            .with_decorations(cfg!(windows) || !(self.config.tab_bar && self.config.integrated_title_bar));
        // Without an app_id (Wayland) / WM_CLASS (X11) the dock can't tell
        // which app the window belongs to: COSMIC matched it to an unrelated
        // desktop entry, and clicking that never restored a minimized window.
        #[cfg(unix)]
        let attrs = WindowAttributesExtWayland::with_name(attrs, APP_ID, APP_ID);
        #[cfg(unix)]
        let attrs = WindowAttributesExtX11::with_name(attrs, APP_ID, APP_ID);
        #[cfg(unix)]
        let attrs = match token {
            Some(token) => attrs.with_activation_token(token),
            None => attrs,
        };
        // Without a layer shell the drop-down window can only ask: on top,
        // along the top edge (X11 takes that, Wayland places it itself).
        let attrs = match quake.and_then(|()| event_loop.primary_monitor()) {
            Some(monitor) => attrs
                .with_decorations(false)
                .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
                .with_position(monitor.position())
                .with_inner_size(dropdown_size(&monitor, self.config.quake_height())),
            None => attrs,
        };
        // Shown and hidden by its shortcut, not from the taskbar.
        #[cfg(windows)]
        let attrs = if quake.is_some() {
            winit::platform::windows::WindowAttributesExtWindows::with_skip_taskbar(attrs, true)
        } else {
            attrs
        };
        // Frames through DirectComposition (`gpu::composition`) need a
        // window without the redirection bitmap GDI would draw into: it
        // lies over the composition visual, and see-through frames would
        // show it instead of the desktop. And a theme of winit's own, so
        // it leaves the title bar to `apply_theme`: winit 0.30 sets the
        // system's mode again on every WM_SETTINGCHANGE unless the window
        // was made with one (`set_theme` doesn't count).
        #[cfg(windows)]
        let attrs = {
            let dark = Themes::load().get(self.config.theme.as_deref()).ui.is_dark();
            let theme = if dark { winit::window::Theme::Dark } else { winit::window::Theme::Light };
            winit::platform::windows::WindowAttributesExtWindows::with_no_redirection_bitmap(attrs, crate::gpu::composition())
                .with_theme(Some(theme))
        };
        let window = Arc::new(event_loop.create_window(attrs).expect("failed to create window"));
        let window = AppWindow::Winit(window);
        self.state = Some(AppState::new(window, event_loop, self.proxy.clone(), self.config.clone(), std::mem::take(&mut self.cli), quake.is_some()));
    }

    /// Fires the scheduled wakeups set in `about_to_wait`: flips the
    /// cursor blink and/or redraws for egui or the splash once their
    /// deadline is reached.
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        let Some(state) = &mut self.state else { return };
        if !matches!(cause, StartCause::ResumeTimeReached { .. }) {
            return;
        }
        let now = Instant::now();
        if state.config.cursor_blink && now >= state.next_blink {
            state.cursor_visible = !state.cursor_visible;
            state.next_blink = now + Duration::from_millis(state.config.cursor_blink_interval_ms);
            state.window.request_redraw();
        }
        if state.ui_repaint_at.is_some_and(|at| now >= at) {
            state.ui_repaint_at = None;
            state.window.request_redraw();
        }
        if state.splash_redraw_at.is_some_and(|at| now >= at) {
            state.splash_redraw_at = None;
            state.window.request_redraw();
        }
        if state.scrollbar_hide_at.is_some_and(|at| now >= at) {
            state.scrollbar_hide_at = None;
            state.window.request_redraw();
        }
    }

    /// Runs right before the loop sleeps, after this iteration's redraw
    /// may have scheduled an egui repaint -- so the deadline is set here
    /// rather than in `new_events`.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = &mut self.state else { return };
        if state.exiting {
            return event_loop.exit();
        }
        // winit woke up for whatever came in on the Wayland socket, the
        // drop-down window's events too.
        state.pump_layer();
        if state.exiting {
            return event_loop.exit();
        }
        // Here rather than in `new_events`: busy output never lets the
        // loop wake for its deadline.
        if state.session.as_ref().and_then(|store| store.save_at).is_some_and(|at| Instant::now() >= at) {
            state.save_session();
        }
        state.run_due_startups();
        if state.silence_due().is_some_and(|at| Instant::now() >= at) {
            state.check_silence();
        }
        if state.program_due().is_some_and(|at| Instant::now() >= at) {
            state.check_programs();
        }
        if state.drag_scroll_at.is_some_and(|at| Instant::now() >= at) {
            state.tick_drag_scroll();
        }
        if state.clipboard_request.as_ref().is_some_and(|request| Instant::now() >= request.expires) {
            log::debug!("clipboard request lapsed unanswered");
            state.clipboard_request = None;
            state.window.request_redraw();
        }
        let redraw_pending = matches!(&state.window, AppWindow::Layer(window) if window.redraw.get() && state.gpu.surface.is_some());
        let wakeup = if redraw_pending { Some(Instant::now()) } else { state.next_wakeup() };
        event_loop.set_control_flow(wakeup.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else { return };
        // The last tab is gone; nothing left to draw or type into.
        if state.exiting {
            return event_loop.exit();
        }

        // The splash ends with the first key or click. A click is used up
        // by that (neither egui nor the tab bar below should get it); a
        // key still goes on to the terminal.
        if let WindowEvent::MouseInput { state: ElementState::Pressed, .. } = &event
            && state.dismiss_splash()
        {
            return;
        }
        if let WindowEvent::KeyboardInput { event: key, is_synthetic: false, .. } = &event
            && key.state == ElementState::Pressed
        {
            state.dismiss_splash();
        }

        // egui sees every event first. A mouse move only needs a redraw
        // for egui if it's over (or just left) one of egui's parts -- the
        // sidebar, the settings page, the context menu (`over_ui`) --
        // otherwise every twitch over the terminal would redraw for nothing.
        // egui-winit also flags `RedrawRequested` itself as wanting a
        // repaint; honouring that would schedule the next frame from
        // every frame, redrawing nonstop at the display's refresh rate.
        // Key presses and IME input only reach egui while it has the
        // keyboard; releases always do, so no key stays "held".
        let for_ui = match &event {
            WindowEvent::KeyboardInput { event: key, .. } => {
                key.state == ElementState::Released || state.ui_has_keyboard()
            }
            WindowEvent::Ime(_) => state.ui_has_keyboard(),
            _ => true,
        };
        if for_ui
            && let Some(window) = state.window.winit()
            && state.ui.on_window_event(window, &event)
        {
            let relevant = match &event {
                WindowEvent::CursorMoved { position, .. } => {
                    state.over_ui((position.x, position.y)) || state.over_ui(state.last_cursor_pos)
                }
                WindowEvent::RedrawRequested => false,
                _ => true,
            };
            if relevant {
                state.window.request_redraw();
            }
        }

        match event {
            WindowEvent::CloseRequested => {
                state.save_session();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                state.note_maximized();
                state.resize(size.width, size.height);
            }
            WindowEvent::Focused(focused) => {
                state.focused = focused;
                // The window buttons' icons are in the accent color only
                // while it has the focus.
                if state.integrated_title_bar() {
                    state.window.request_redraw();
                }
                // The drop-down window as a plain window (no layer shell).
                if !focused
                    && state.dropdown
                    && state.config.quake_hide_on_unfocus
                    && let Some(window) = state.window.winit()
                {
                    window.set_visible(false);
                }
                // Releases of what's held now go to whichever window
                // gets the keyboard.
                if !focused {
                    state.pressed_keys.clear();
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                state.modifiers = modifiers.state();
                state.update_link();
            }
            // Not what winit makes up on focus for keys already held (Windows,
            // X11): the drop-down window, shown by Ctrl+Alt+T, typed the T.
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => state.handle_keyboard_input(KeyInput::from(&event)),
            WindowEvent::CursorMoved { position, .. } => state.on_cursor_moved(position),
            WindowEvent::CursorLeft { .. } => {
                state.set_hovered(None);
                state.set_resize_hovered(None);
                state.set_scrollbar_hover(None);
                if state.drag.is_none() {
                    state.set_divider_hovered(None);
                }
            }
            WindowEvent::MouseInput { state: button_state, button, .. } => state.on_mouse_input(button, button_state),
            WindowEvent::MouseWheel { delta, .. } => state.on_mouse_wheel(delta),
            WindowEvent::DroppedFile(path) => state.dropped_file(path),
            WindowEvent::RedrawRequested => state.redraw(),
            _ => {}
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let Some(state) = &mut self.state else { return };
        if state.exiting {
            return event_loop.exit();
        }
        let (pane_id, term_event) = match event {
            UserEvent::Terminal(pane_id, term_event) => (pane_id, term_event),
            UserEvent::SplashReady(frames) => {
                state.start_splash(frames);
                return;
            }
            UserEvent::WallpaperChanged => {
                state.follow_wallpaper(true);
                return;
            }
            UserEvent::Wallpaper { asked, backdrop } => {
                // Only the latest look; it may come after text stopped
                // following the wallpaper -- then it's just kept.
                if asked == state.backdrop_asked {
                    state.backdrop = backdrop;
                    state.apply_theme();
                }
                return;
            }
            UserEvent::DesktopThemeChanged => {
                state.reload_themes();
                // Windows' transparency effects may have changed with it.
                #[cfg(windows)]
                state.update_blur();
                return;
            }
            UserEvent::Shell(pane_id, event) => {
                state.shell_event(pane_id, event);
                return;
            }
            UserEvent::Files => {
                state.files_changed();
                return;
            }
            UserEvent::Sync => {
                state.sync_changed();
                return;
            }
            UserEvent::QuakeToggle => {
                state.toggle_quake();
                return;
            }
            UserEvent::UpdateChecked { result, manual } => {
                state.update_checked(result, manual);
                return;
            }
            UserEvent::UpdateInstalled(result) => {
                state.update_installed(result);
                return;
            }
        };

        // The event may have been queued before the pane closed (Exit
        // races a trailing Wakeup, for instance) -- nothing to do then.
        let Some(at) = state.locate(pane_id) else { return };
        let focused = at.0 == state.active_tab && state.current_pane().is_some_and(|pane| pane.id == pane_id);
        let hostname = state.hostname.clone();
        // Through the field, not `pane_mut`: the rest of `state` stays usable.
        let Some(pane) = state.tabs.get_mut(at.0).and_then(Tab::panes_mut).and_then(|panes| panes.panes.get_mut(at.1))
        else {
            return;
        };

        match term_event {
            // Every tab's title is visible in the tab bar, so unlike most
            // events these redraw even when they come from a background tab.
            TermEvent::Title(title) => {
                pane.program_title = match &pane.origin {
                    PaneOrigin::Shell(shell) => console_title(&title, &shell.path.to_string_lossy()),
                    _ => (!title.trim().is_empty()).then_some(title),
                };
                pane.refresh_title(&hostname);
                if focused {
                    state.update_window_title();
                }
                state.window.request_redraw();
            }
            TermEvent::ResetTitle => {
                pane.program_title = None;
                pane.refresh_title(&hostname);
                if focused {
                    state.update_window_title();
                }
                state.window.request_redraw();
            }

            // The terminal library asking *us* to write a reply back into
            // the PTY -- `PtyWrite` verbatim, `ColorRequest`/
            // `TextAreaSizeRequest` via a formatter closure called with
            // the actual value, `ClipboardLoad` similarly but from the
            // system clipboard. Routed through `send_input`/the notifier
            // (same path as real keystrokes) rather than written directly
            // from the PTY-reader thread in `listener.rs`, so replies stay
            // in order relative to whatever the user is typing -- upstream
            // Alacritty does this deliberately for the same reason.
            TermEvent::PtyWrite(text) => pane.terminal.send_input(text.into_bytes()),
            TermEvent::ColorRequest(index, format) => {
                let palette = pane.look.palette.as_deref().unwrap_or(&state.palette);
                let response = format(palette.get(index));
                pane.terminal.send_input(response.into_bytes());
            }
            TermEvent::TextAreaSizeRequest(format) => {
                let window_size = WindowSize {
                    num_lines: pane.size.screen_lines as u16,
                    num_cols: pane.size.columns as u16,
                    cell_width: state.text.cell.width as u16,
                    cell_height: state.text.cell.height as u16,
                };
                pane.terminal.send_input(format(window_size).into_bytes());
            }
            TermEvent::ClipboardStore(_ty, text) => {
                // Both `ClipboardType` variants (`Clipboard` and the X11
                // "primary selection" `Selection`) go to the same system
                // clipboard for now -- keeping them distinct needs a
                // Linux-specific arboard extension trait, not done here.
                if let Some(clipboard) = state.clipboard.as_mut() {
                    let _ = clipboard.set_text(text);
                }
            }
            // A program reading the clipboard: `clipboard_read` says
            // whether it may, or a dialog asks. Refused, it gets an empty
            // clipboard rather than no answer, so it needn't wait for one.
            TermEvent::ClipboardLoad(_ty, format) => {
                let read = if pane.clipboard_allowed { ClipboardRead::Always } else { state.config.clipboard_read() };
                match read {
                    ClipboardRead::Always => {
                        let text = clipboard_text(&mut state.clipboard);
                        pane.terminal.send_input(format(&text).into_bytes());
                    }
                    ClipboardRead::Never => pane.terminal.send_input(format("").into_bytes()),
                    ClipboardRead::Ask => match &mut state.clipboard_request {
                        // Only the newest reply is still awaited.
                        Some(request) if request.pane == pane_id => request.format = format,
                        Some(_) => {
                            log::debug!("clipboard read refused: another terminal is asking already");
                            pane.terminal.send_input(format("").into_bytes());
                        }
                        None => {
                            let chars = clipboard_text(&mut state.clipboard).chars().count();
                            state.clipboard_request = Some(ClipboardRequest {
                                pane: pane_id,
                                format,
                                prompt: ClipboardPrompt::new(pane.title.clone(), chars),
                                expires: Instant::now() + CLIPBOARD_REQUEST_TIMEOUT,
                            });
                            state.window.request_redraw();
                        }
                    },
                }
            }

            TermEvent::CursorBlinkingChange => {
                if focused {
                    state.reset_cursor_blink();
                }
            }

            // The shell exited (Ctrl+D, `exit`, the process dying, ...).
            // Closes that one pane, its tab with the last one; quits only
            // once that was the last tab.
            // Kept (`--hold`, or it failed right away): it says how it
            // ended where its output stopped. Once.
            TermEvent::Exit if kept_after_exit(pane.hold, pane.started.elapsed(), pane.exit_code) => {
                pane.hold_notice();
                pane.hold = false;
                pane.exit_code = None;
                state.window.request_redraw();
                return;
            }
            TermEvent::Exit => {
                state.close_pane(at.0, pane_id);
                if state.exiting {
                    event_loop.exit();
                }
                return;
            }

            TermEvent::Wakeup => {
                state.pane_output(at);
                state.key_installed(at);
                state.note_activity(at);
            }
            TermEvent::Bell => state.ring_bell(at),
            // Comes right before `Exit` (locally, and over SSH when the
            // server tells in time): the status `hold_notice` shows and
            // `kept_after_exit` goes by.
            TermEvent::ChildExit(status) => pane.exit_code = status.code(),
            TermEvent::MouseCursorDirty => {}
        }

        // Redrawing only matters if the event's pane is on screen.
        if state.pane_visible(pane_id) {
            state.window.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn panes_whose_program_fails_right_away_stay() {
        use super::{QUICK_FAILURE, kept_after_exit};
        use std::time::Duration;
        let soon = Duration::from_secs(1);
        assert!(kept_after_exit(false, soon, Some(1)));
        assert!(kept_after_exit(false, soon, Some(127)), "a shell that isn't there");
        assert!(!kept_after_exit(false, soon, Some(0)), "a clean exit closes however soon");
        assert!(!kept_after_exit(false, soon, None), "no status, no reason to stay");
        assert!(!kept_after_exit(false, QUICK_FAILURE, Some(1)), "a failure later closes");
        assert!(kept_after_exit(true, Duration::from_secs(3600), Some(0)), "--hold keeps it always");
        assert!(kept_after_exit(true, soon, None));
    }

    #[test]
    fn clicks_on_the_same_cell_in_quick_succession_count_up() {
        use super::{Click, MULTI_CLICK_INTERVAL};
        use alacritty_terminal::index::{Column, Line, Point};
        use std::time::{Duration, Instant};

        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let cell = Point::new(Line(2), Column(5));
        let first = Click::next(None, at(0), 1, cell);
        assert_eq!(first.count, 1);
        let second = Click::next(Some(first), at(150), 1, cell);
        assert_eq!(second.count, 2);
        let third = Click::next(Some(second), at(300), 1, cell);
        assert_eq!(third.count, 3);
        // A fourth starts over.
        assert_eq!(Click::next(Some(third), at(450), 1, cell).count, 1);
        // Too late, another cell, another pane: a single click again.
        let late = at(150) + MULTI_CLICK_INTERVAL + Duration::from_millis(1);
        assert_eq!(Click::next(Some(second), late, 1, cell).count, 1);
        assert_eq!(Click::next(Some(first), at(150), 1, Point::new(Line(2), Column(6))).count, 1);
        assert_eq!(Click::next(Some(first), at(150), 2, cell).count, 1);
    }

    #[test]
    fn double_click_marks_a_word_triple_click_a_line() {
        use alacritty_terminal::index::{Column, Line, Point, Side};
        use alacritty_terminal::selection::{Selection, SelectionType};
        use alacritty_terminal::term::test::TermSize;
        use alacritty_terminal::term::Term;
        use alacritty_terminal::event::VoidListener;
        use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

        use crate::terminal::session::{TermOptions, term_config};

        let options = TermOptions { scrollback: 100, path_segments: false, kitty_keyboard: true, clipboard_write: true, images: true };
        let mut term = Term::new(term_config(options), &TermSize::new(40, 3), VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut term, b"ping 192.168.178.20: ok\r\n~/Projekte/Terminal main");
        let select = |term: &mut Term<VoidListener>, kind, column| {
            term.selection = Some(Selection::new(kind, Point::new(Line(0), Column(column)), Side::Left));
            term.selection_to_string().unwrap()
        };
        // Inside the address, dots and all, without the colon after it.
        assert_eq!(select(&mut term, SelectionType::Semantic, 10), "192.168.178.20");
        assert_eq!(select(&mut term, SelectionType::Semantic, 1), "ping");
        let select_below = |term: &mut Term<VoidListener>, column| {
            term.selection = Some(Selection::new(SelectionType::Semantic, Point::new(Line(1), Column(column)), Side::Left));
            term.selection_to_string().unwrap()
        };
        // A path is one word, unless the option says otherwise: then only
        // the folder or file under the pointer.
        assert_eq!(select_below(&mut term, 14), "~/Projekte/Terminal");
        term.set_options(term_config(TermOptions { path_segments: true, ..options }));
        assert_eq!(select_below(&mut term, 14), "Terminal");
        assert_eq!(select_below(&mut term, 4), "Projekte");
        assert_eq!(select(&mut term, SelectionType::Lines, 10), "ping 192.168.178.20: ok\n");
    }

    /// OSC 52: setting the clipboard goes by `clipboard_write`; a read
    /// always comes through, for `app.rs` to answer by `clipboard_read`,
    /// and the reply is the clipboard in base64.
    #[test]
    fn osc52_writes_by_the_option_and_reads_reach_the_app() {
        use std::sync::{Arc, Mutex};

        use alacritty_terminal::event::{Event, EventListener};
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::term::Term;
        use alacritty_terminal::vte::ansi::Processor;

        use crate::terminal::session::{TermOptions, term_config};

        #[derive(Clone, Default)]
        struct Events(Arc<Mutex<Vec<String>>>);
        impl EventListener for Events {
            fn send_event(&self, event: Event) {
                let text = match event {
                    Event::ClipboardStore(_, text) => format!("store {text}"),
                    Event::ClipboardLoad(_, format) => format!("load {}", format("hi")),
                    _ => return,
                };
                self.0.lock().unwrap().push(text);
            }
        }
        struct Size;
        impl Dimensions for Size {
            fn total_lines(&self) -> usize {
                5
            }
            fn screen_lines(&self) -> usize {
                5
            }
            fn columns(&self) -> usize {
                20
            }
        }

        let events = Events::default();
        let options =
            TermOptions { scrollback: 10, path_segments: false, kitty_keyboard: false, clipboard_write: true, images: false };
        let mut term = Term::new(term_config(options), &Size, events.clone());
        let mut parser: Processor = Processor::new();
        // "copied" in base64, then a read of the clipboard.
        parser.advance(&mut term, b"\x1b]52;c;Y29waWVk\x07\x1b]52;c;?\x1b\\");
        assert_eq!(events.0.lock().unwrap().drain(..).collect::<Vec<_>>(), ["store copied", "load \x1b]52;c;aGk=\x1b\\"]);

        term.set_options(term_config(TermOptions { clipboard_write: false, ..options }));
        parser.advance(&mut term, b"\x1b]52;c;Y29waWVk\x07\x1b]52;c;?\x07");
        assert_eq!(events.0.lock().unwrap().drain(..).collect::<Vec<_>>(), ["load \x1b]52;c;aGk=\x07"]);
    }

    #[test]
    fn a_consoles_default_title_is_no_title() {
        use super::console_title;
        let shell = r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe";
        // What winget left behind, also elevated and in other casing.
        assert_eq!(console_title(shell, shell), None);
        assert_eq!(console_title(r"Administrator: C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", shell), None);
        assert_eq!(console_title("  ", shell), None, "empty clears it");
        // cmd's title while a command runs: the command.
        let cmd = r"C:\WINDOWS\system32\cmd.exe";
        assert_eq!(console_title(r"C:\WINDOWS\system32\cmd.exe - winget  upgrade", cmd).as_deref(), Some("winget  upgrade"));
        assert_eq!(console_title(r"Administrator: C:\WINDOWS\system32\cmd.exe - ping x", cmd).as_deref(), Some("ping x"));
        // Titles of their own stay as they are.
        assert_eq!(console_title("nvim", shell).as_deref(), Some("nvim"));
        assert_eq!(console_title("~/src: fish", "/usr/bin/fish").as_deref(), Some("~/src: fish"));
        assert_eq!(console_title("my/usr/bin/fish", "/usr/bin/fish").as_deref(), Some("my/usr/bin/fish"));
    }

    #[test]
    fn title_names_the_running_program_unless_it_titles_itself() {
        use std::path::PathBuf;

        use super::pane_title;

        let cwd = ("box".to_string(), PathBuf::from("/srv/www"));
        let title = |program, program_title, shell_title| {
            pane_title(program, program_title, shell_title, Some(&cwd), "bash", "box")
        };

        // At the prompt the shell's own title stands, then the directory.
        assert_eq!(title(None, Some("jan@box:~"), Some("jan@box:~")), "jan@box:~");
        assert_eq!(title(None, None, None), "/s/www");
        assert_eq!(pane_title(None, None, None, None, "bash", "box"), "bash");

        // A program that sets no title of its own is named after its
        // process -- the shell's title would still say the prompt.
        assert_eq!(title(Some("btop"), Some("jan@box:~"), Some("jan@box:~")), "btop");
        assert_eq!(title(Some("btop"), None, None), "btop");

        // One that does keeps it: it says more than the bare name.
        assert_eq!(title(Some("vim"), Some("notes.md (~) - VIM"), Some("jan@box:~")), "notes.md (~) - VIM");
    }

    #[test]
    fn dragging_past_the_edge_scrolls_by_the_overshoot() {
        use super::drag_scroll_lines;

        // Grid from y = 40 to y = 240, 20px lines.
        let lines = |y| drag_scroll_lines(y, 40.0, 240.0, 20.0);
        assert_eq!(lines(40.0), 0);
        assert_eq!(lines(150.0), 0);
        assert_eq!(lines(240.0), 0);
        // Above the top: into the scrollback, one line per cell over.
        assert_eq!(lines(39.0), 1);
        assert_eq!(lines(20.0), 1);
        assert_eq!(lines(0.0), 2);
        // Below the bottom: back towards the end, and never more than 8.
        assert_eq!(lines(241.0), -1);
        assert_eq!(lines(300.0), -3);
        assert_eq!(lines(1000.0), -8);
    }

    #[test]
    fn moving_a_tab_keeps_the_active_one_active() {
        use super::moved_index;

        // Tabs a b c d, dragging b (1) to the end (3): a c d b.
        assert_eq!(moved_index(1, 1, 3), 3);
        assert_eq!(moved_index(2, 1, 3), 1);
        assert_eq!(moved_index(3, 1, 3), 2);
        assert_eq!(moved_index(0, 1, 3), 0);
        // And d (3) to the front: d a b c.
        assert_eq!(moved_index(3, 3, 0), 0);
        assert_eq!(moved_index(0, 3, 0), 1);
        assert_eq!(moved_index(2, 3, 0), 3);
    }

    #[test]
    fn embedded_window_icon_decodes() {
        assert!(super::window_icon().is_some());
    }

    #[test]
    fn wheel_scrolls_lines_per_notch_and_touchpad_adds_up() {
        use super::wheel_lines;
        use winit::dpi::PhysicalPosition;
        use winit::event::MouseScrollDelta::{LineDelta, PixelDelta};

        let mut rest = 0.0;
        assert_eq!(wheel_lines(LineDelta(0.0, 1.0), 3.0, 20.0, &mut rest), 3);
        assert_eq!(wheel_lines(LineDelta(0.0, -2.0), 3.0, 20.0, &mut rest), -6);

        // 2.5 lines per notch: the half lines carry over.
        assert_eq!(wheel_lines(LineDelta(0.0, 1.0), 2.5, 20.0, &mut rest), 2);
        assert_eq!(wheel_lines(LineDelta(0.0, 1.0), 2.5, 20.0, &mut rest), 3);

        // 5 px steps on 20 px cells: every fourth one scrolls a line.
        let mut rest = 0.0;
        let steps: Vec<i32> =
            (0..8).map(|_| wheel_lines(PixelDelta(PhysicalPosition::new(0.0, 5.0)), 3.0, 20.0, &mut rest)).collect();
        assert_eq!(steps, [0, 0, 0, 1, 0, 0, 0, 1]);
    }

    #[test]
    fn activity_marks_and_screen_fingerprints() {
        use alacritty_terminal::event::VoidListener;
        use alacritty_terminal::term::{Config, Term};
        use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

        use super::{Activity, PaneActivity, screen_fingerprint};
        use crate::terminal::GridSize;

        let size = GridSize { columns: 20, screen_lines: 3 };
        let mut term = Term::new(Config { scrolling_history: 10, ..Config::default() }, &size, VoidListener);
        let mut parser = Processor::<StdSyncHandler>::new();
        parser.advance(&mut term, b"$ ");
        let before = screen_fingerprint(&term);
        assert_eq!(screen_fingerprint(&term), before, "nothing new, same print");
        parser.advance(&mut term, b"make\r\n");
        assert_ne!(screen_fingerprint(&term), before);
        // The same text again, once the screen is full: the scrollback grew.
        parser.advance(&mut term, b"a\r\nb\r\n");
        let full = screen_fingerprint(&term);
        parser.advance(&mut term, b"a\r\nb\r\n");
        assert_ne!(screen_fingerprint(&term), full);

        let mut activity = PaneActivity::default();
        assert_eq!(activity.mark(), None);
        activity.watch = Some(std::time::Instant::now());
        assert_eq!(activity.mark(), Some(Activity::Watching));
        activity.output = true;
        assert_eq!(activity.mark(), Some(Activity::Output));
        activity.bell = true;
        activity.silent = true;
        assert_eq!(activity.mark(), Some(Activity::Bell), "the bell first");
        activity.seen();
        assert_eq!(activity.mark(), Some(Activity::Watching), "seeing the tab doesn't stop watching");
        // The tab bar shows the most urgent of a tab's panes.
        assert_eq!([Activity::Output, Activity::Silent, Activity::Watching].into_iter().min(), Some(Activity::Silent));
    }
}
