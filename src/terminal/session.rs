//! One terminal session: an `alacritty_terminal::Term` (the "brain" --
//! grid, cursor, VT parser state) plus whatever feeds it bytes:
//!
//! - a local PTY running a shell, pumped by alacritty_terminal's own
//!   event loop,
//! - an SSH channel, pumped by our worker thread in `ssh::connection`, or
//! - an IBM i 5250 emulator (`tn5250`), which draws its screen into the
//!   `Term` and takes the keys the pane sends.
//!
//! Everything in `render/` and `input.rs` only ever sees `term`,
//! `send_input` and `resize`, so it works the same for all of them.

#[cfg(unix)]
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop as PtyEventLoop, Notifier};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config as TermConfig, Osc52, Term};
use alacritty_terminal::tty;

use crate::commands::{self, Target};
use crate::shells::launch::Launch;
use crate::ssh::SshTarget;
use crate::ssh::connection::{self, SshHandle};
use crate::ssh::forward::ForwardStatus;
use crate::ssh::install_key::KeyToInstall;
use crate::terminal::filtered_pty::FilteredPty;
use crate::terminal::graphics::{Graphics, SharedGraphics};
use crate::terminal::listener::EventProxyListener;
use crate::tn5250::{self, Tn5250Handle, Tn5250Target};

/// Terminal grid size, in cells. Implements `Dimensions` so it can be
/// handed straight to `Term::new` / `Term::resize`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub columns: usize,
    pub screen_lines: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.screen_lines
    }

    fn screen_lines(&self) -> usize {
        self.screen_lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

pub struct TerminalSession {
    pub term: Arc<FairMutex<Term<EventProxyListener>>>,
    /// Images the program sent (kitty graphics protocol).
    pub graphics: SharedGraphics,
    backend: Backend,
}

enum Backend {
    Local {
        notifier: Notifier,
        /// A duplicate of the PTY master: the event loop thread owns the
        /// original, and `tcgetpgrp` on this one says which program has
        /// the terminal ([`TerminalSession::foreground_program`]).
        #[cfg(unix)]
        master: OwnedFd,
        /// The shell itself -- on Unix it leads its own process group, so
        /// a different foreground group means a program is running; on
        /// Windows its child processes are what it runs.
        shell_pid: u32,
    },
    Ssh(SshHandle),
    Tn5250(Tn5250Handle),
}

impl TerminalSession {
    /// Spawn `launch` (a local shell, see `shells::launch`) in a PTY and
    /// start pumping its output into a fresh `Term`.
    pub fn spawn_local_shell(
        listener: EventProxyListener,
        launch: &Launch,
        working_directory: Option<PathBuf>,
        size: GridSize,
        cell_width: f32,
        cell_height: f32,
        options: TermOptions,
    ) -> std::io::Result<Self> {
        tty::setup_env();

        let term = new_term(&listener, size, options);
        let pty_options = tty::Options {
            shell: Some(tty::Shell::new(launch.program.clone(), launch.args.clone())),
            env: launch.env.clone(),
            working_directory,
            ..tty::Options::default()
        };
        let pty = tty::new(&pty_options, window_size(size, cell_width, cell_height), 0)?;
        #[cfg(unix)]
        let master = pty.file().try_clone()?.into();
        #[cfg(unix)]
        let shell_pid = pty.child().id();
        #[cfg(windows)]
        let shell_pid = pty.child_watcher().pid().map_or(0, std::num::NonZeroU32::get);
        let shell_events = listener.clone();
        let graphics = Graphics::new(options.images, (cell_width, cell_height));
        let pty = FilteredPty::new(pty, graphics.clone(), move |event| shell_events.send_shell(event))?;

        let pty_event_loop = PtyEventLoop::new(term.clone(), listener, pty, false, false)?;
        let notifier = Notifier(pty_event_loop.channel());
        // Runs the PTY read/write loop on its own thread for the lifetime
        // of the process; we don't need the join handle for the MVP.
        let _ = pty_event_loop.spawn();

        #[cfg(unix)]
        let backend = Backend::Local { notifier, master, shell_pid };
        #[cfg(windows)]
        let backend = Backend::Local { notifier, shell_pid };
        Ok(Self { term, graphics, backend })
    }

    /// Connect to `target` over SSH. Returns right away -- connecting,
    /// prompts and errors all play out inside the tab.
    /// `install`: put that key on the server instead of starting a shell.
    pub fn connect_ssh(
        listener: EventProxyListener,
        target: SshTarget,
        size: GridSize,
        cell_width: f32,
        cell_height: f32,
        options: TermOptions,
        install: Option<KeyToInstall>,
    ) -> std::io::Result<Self> {
        let term = new_term(&listener, size, options);
        let graphics = Graphics::new(options.images, (cell_width, cell_height));
        let size = window_size(size, cell_width, cell_height);
        let handle = connection::spawn(target, term.clone(), listener, size, graphics.clone(), install)?;
        Ok(Self { term, graphics, backend: Backend::Ssh(handle) })
    }

    /// Connect to an IBM i over TN5250. Returns right away, like SSH.
    pub fn connect_tn5250(
        listener: EventProxyListener,
        target: Tn5250Target,
        size: GridSize,
        cell_width: f32,
        cell_height: f32,
        options: TermOptions,
    ) -> std::io::Result<Self> {
        // No images or clipboard from a 5250 screen; it draws itself.
        let options = TermOptions { images: false, clipboard_write: false, ..options };
        let term = new_term(&listener, size, options);
        let graphics = Graphics::new(false, (cell_width, cell_height));
        let handle = tn5250::spawn(target, term.clone(), listener, window_size(size, cell_width, cell_height))?;
        Ok(Self { term, graphics, backend: Backend::Tn5250(handle) })
    }

    /// Send raw bytes (already encoded by `input.rs`, or a reply to a
    /// PTY-write/color/size request from `app.rs`) to the shell.
    pub fn send_input(&self, bytes: Vec<u8>) {
        match &self.backend {
            Backend::Local { notifier, .. } => notifier.notify(bytes),
            Backend::Ssh(handle) => handle.send_input(bytes),
            Backend::Tn5250(handle) => handle.send_input(bytes),
        }
    }

    /// Tell both the `Term` and the shell's PTY about a new size.
    pub fn resize(&mut self, size: GridSize, cell_width: f32, cell_height: f32) {
        self.term.lock().resize(size);
        if let Ok(mut graphics) = self.graphics.lock() {
            graphics.set_cell(cell_width, cell_height);
        }
        let window_size = window_size(size, cell_width, cell_height);
        match &mut self.backend {
            Backend::Local { notifier, .. } => notifier.on_resize(window_size),
            Backend::Ssh(handle) => handle.resize(window_size),
            Backend::Tn5250(handle) => handle.resize(window_size),
        }
    }

    /// The SSH connection's port forwards and how they're doing; none for
    /// a local shell.
    pub fn forwards(&self) -> Vec<ForwardStatus> {
        match &self.backend {
            Backend::Local { .. } | Backend::Tn5250(_) => Vec::new(),
            Backend::Ssh(handle) => handle.forwards(),
        }
    }

    /// Pause forward `index` or start it again (SSH only).
    pub fn set_forward(&self, index: usize, enabled: bool) {
        if let Backend::Ssh(handle) = &self.backend {
            handle.set_forward(index, enabled);
        }
    }

    /// The key this SSH tab was opened to install is on the server now.
    pub fn key_installed(&self) -> bool {
        match &self.backend {
            Backend::Local { .. } | Backend::Tn5250(_) => false,
            Backend::Ssh(handle) => handle.key_installed(),
        }
    }

    /// Opens channels on the SSH connection (the files tab); `None` for a
    /// local shell.
    pub fn opener(&self) -> Option<crate::ssh::connection::Opener> {
        match &self.backend {
            Backend::Local { .. } | Backend::Tn5250(_) => None,
            Backend::Ssh(handle) => Some(handle.opener()),
        }
    }

    /// The program that currently owns the terminal, if it isn't the
    /// shell itself: the name of the foreground process group's leader
    /// (`btop`, `vim`, ...). `None` for SSH -- that process lives on the
    /// server -- and for a shell without job control, whose jobs stay in
    /// its own process group.
    #[cfg(unix)]
    pub fn foreground_program(&self) -> Option<String> {
        let Backend::Local { master, shell_pid, .. } = &self.backend else { return None };
        // SAFETY: `master` is an open file descriptor we own.
        let group = unsafe { libc::tcgetpgrp(master.as_raw_fd()) };
        if group <= 0 || group as u32 == *shell_pid {
            return None;
        }
        let comm = std::fs::read_to_string(format!("/proc/{group}/comm")).ok()?;
        let name = comm.trim();
        (!name.is_empty()).then(|| name.to_string())
    }

    /// On Windows: the newest program the shell started (ConPTY has no
    /// foreground process group), see [`crate::platform::running_program`].
    #[cfg(windows)]
    pub fn foreground_program(&self) -> Option<String> {
        let Backend::Local { shell_pid, .. } = &self.backend else { return None };
        (*shell_pid != 0).then(|| crate::platform::running_program(*shell_pid)).flatten()
    }

    /// An IBM i 5250 screen rather than a shell.
    pub fn is_tn5250(&self) -> bool {
        matches!(self.backend, Backend::Tn5250(_))
    }

    /// A local shell rather than an SSH connection.
    pub fn is_local(&self) -> bool {
        matches!(self.backend, Backend::Local { .. })
    }

    /// What the built-in commands (`crate::commands`) should build for:
    /// this machine for a local shell, whatever the host turned out to be
    /// for SSH.
    pub fn command_target(&self) -> Target {
        match &self.backend {
            Backend::Local { .. } => Target { system: Some(commands::local()), ..Target::default() },
            Backend::Ssh(handle) => handle.target(),
            // An IBM i has none of the built-in commands' systems.
            Backend::Tn5250(_) => Target::default(),
        }
    }

    /// Take over changed `options`; less scrollback than before drops the
    /// oldest lines.
    pub fn set_options(&self, options: TermOptions) {
        self.term.lock().set_options(term_config(options));
        if let Ok(mut graphics) = self.graphics.lock() {
            graphics.enabled = options.images;
        }
    }
}

/// The settings a pane's `Term` is built with (`config.toml`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermOptions {
    /// Lines of scrollback.
    pub scrollback: usize,
    /// A double-click in a path marks only the folder or file under the
    /// pointer instead of the whole path.
    pub path_segments: bool,
    /// Programs may turn on the kitty keyboard protocol.
    pub kitty_keyboard: bool,
    /// Programs may set the clipboard (OSC 52). Reading always gets
    /// through to `app.rs`, which asks or answers by `clipboard_read`.
    pub clipboard_write: bool,
    /// Programs may show images (kitty graphics protocol).
    pub images: bool,
}

pub(crate) fn term_config(options: TermOptions) -> TermConfig {
    // What ends a word for a double-click: Alacritty's separators, so a
    // path, an IP address or a file name is one word; with
    // `path_segments`, `/` too.
    let mut separators = alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS.to_string();
    if options.path_segments {
        separators.push('/');
    }
    let osc52 = if options.clipboard_write { Osc52::CopyPaste } else { Osc52::OnlyPaste };
    TermConfig {
        scrolling_history: options.scrollback,
        semantic_escape_chars: separators,
        kitty_keyboard: options.kitty_keyboard,
        osc52,
        ..TermConfig::default()
    }
}

fn new_term(listener: &EventProxyListener, size: GridSize, options: TermOptions) -> Arc<FairMutex<Term<EventProxyListener>>> {
    Arc::new(FairMutex::new(Term::new(term_config(options), &size, listener.clone())))
}

fn window_size(size: GridSize, cell_width: f32, cell_height: f32) -> WindowSize {
    WindowSize {
        num_lines: size.screen_lines as u16,
        num_cols: size.columns as u16,
        cell_width: cell_width as u16,
        cell_height: cell_height as u16,
    }
}
