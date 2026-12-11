# Architecture

This page explains how Terminaal is put together – useful if you want to
contribute, or just wonder why it behaves the way it does.

## The big pieces

```
                ┌──────────────────── main thread ─────────────────────┐
 keyboard,      │ winit event loop (app.rs)                            │
 mouse, resize ─▶  ├─ routes input: egui (sidebar/settings) or terminal │
                │  ├─ egui pass: sidebar, settings, menus              │
                │  └─ wgpu frame: grid, tab bar, search bar, egui       │
                └───────────▲──────────────────────────────────────────┘
                            │ UserEvent (wakeup, title, shell events …)
          ┌─────────────────┼──────────────────┐
          │                 │                  │
 ┌────────┴────────┐ ┌──────┴───────┐  ┌───────┴────────┐
 │ PTY event loop  │ │ PTY filter   │  │ SSH worker     │  one per SSH pane
 │ (alacritty)     │◀┤ thread       │  │ (libssh2)      │
 │ parses into Term│ │ per local    │  │ parses into    │
 │                 │ │ pane         │  │ Term, forwards │
 └─────────────────┘ └──────────────┘  │                │
                                       └────────────────┘
```

- **`alacritty_terminal`** is the "brain" of each terminal – every pane of every
  tab has its own: it parses the byte stream
  (VT sequences) into a grid of cells with a scrollback. Terminaal doesn't use
  Alacritty's renderer – only this library.
- **The renderer** is Terminaal's own, on **wgpu**: colored rectangles
  ("quads") for backgrounds, selection, cursor and underlines, and glyphon for
  text.
- **egui** draws only the chrome – sidebar, settings, context menu – in a
  separate pass on top.
- **libssh2** (through the `ssh2` crate) runs SSH, on a worker thread per SSH pane.
- **SFTP** runs over the terminal's own connection: the SSH worker opens the
  `sftp` subsystem on a channel and ties it to a socket, like a port forward. A
  thread per files tab speaks SFTP over that socket with Terminaal's own client
  (`src/sftp/protocol.rs`), keeping many reads or writes in flight at once –
  one at a time, every chunk would cost a round trip.
- **Split panes** are a binary tree per tab (`src/panes.rs`): each split halves
  its rectangle side by side or one above the other at a draggable ratio, the
  leaves are the terminals. Every layout change resizes only the terminals whose
  grid actually changed. A frame builds the visible panes one after another into
  the same quads and shares one shaping cache between them.

## One frame

1. **UI pass:** egui lays out the sidebar and settings.
2. **Build:** under the terminal's lock, Terminaal walks the visible cells once,
   pushing background quads and copying each row's text and style runs. The lock
   is held only for this copy. Text right on the background is lifted to the
   contrast it needs here (the COSMIC theme's minimum, a bright wallpaper behind
   a see-through window) – a table lookup and a comparison per cell; the target
   is worked out once, when the theme or the wallpaper changes.
3. **Shape:** after releasing the lock, each row is turned into positioned
   glyphs – but rows are cached by their content, so a row that didn't change,
   or only scrolled, is never shaped again. Shaping is by far the most expensive
   step; caching it is what keeps scrolling fast.
4. **Draw:** per pane its cell backgrounds, then its images, then what lies over
   the cells (search bar, scrollbar, borders, tab bar); then all text, and egui
   on top – one render pass plus egui's.

The font size in physical pixels is rounded to whole pixels, so every glyph
lands exactly on its cell even at fractional scale factors (125 %, 150 %).

## When it redraws

Terminaal redraws only when there's a reason: output arrived, you typed or
clicked, the window changed, the cursor blinks, or egui asks for an animation
frame. An idle window draws about two frames per second – for the cursor. Turn
blinking off and it draws nothing.

On Wayland, a minimized or hidden window gets no frame callbacks from the
compositor, so it simply stops drawing instead of blocking.

## Input routing

The keyboard belongs to the terminal unless you clicked into the sidebar or
settings and a text field there has focus. This is deliberate: otherwise a
<kbd>Tab</kbd> meant for shell completion would move egui's focus into the
sidebar, and the next <kbd>Enter</kbd> would press a button. Clicking the
terminal, hiding the sidebar or switching tabs gives the keyboard back.

Keys that reach the terminal are encoded per terminal (`input/keyboard.rs`):
the classic xterm way, or the kitty keyboard protocol if the program in that
terminal switched it on – a broadcast can send the same key both ways. A key
release goes only to the terminals that got the press, and only if they asked
for releases.

## Images

Kitty graphics commands (APC `ESC _ G …`) are picked out of the output by the
same filter as the shell integration (`terminal/graphics.rs` decodes and keeps
them). The filter doesn't know the cursor position – the parser runs later – so
it writes an *anchor* instead: one blank cell with a hyperlink naming the
placement, then moves the cursor past the image. The anchor scrolls and gets
erased like any text; each frame the renderer looks for anchors on screen (and
a few screens above, for images reaching down into view) and draws their
images as textured quads (`render/image.rs`), between each pane's cell
backgrounds and what's drawn over the cells.

## The drop-down window

`terminaal --quake` needs a window along the top edge of the screen, above the
others. On Wayland only a *layer surface* (`zwlr_layer_shell_v1`) can be that,
and winit can't make one. So the drop-down Terminaal doesn't have a winit window
at all (`src/quake/layer.rs`):

- It speaks Wayland itself, on winit's own connection with an event queue of
  its own. winit still runs the event loop and wakes up for anything on the
  socket; before the loop sleeps, `app.rs` dispatches the layer surface's events.
- The keyboard goes through xkbcommon (`src/quake/keys.rs`) into the same key
  type the winit window produces. Key repeat is timed by Terminaal, as winit
  would do.
- egui can't use egui-winit without a winit window, so `src/ui/mod.rs` builds
  egui's input from the layer surface's events by hand.
- `src/window.rs` hides the difference from the rest of the app: redraw
  requests, size, scale, cursor shape.
- Hiding destroys the surface, and showing makes a new one. The GPU surface and
  the blur are made again with it; the terminals and egui stay.

A second `--quake` finds the running drop-down Terminaal through a socket in
`$XDG_RUNTIME_DIR/terminaal/` and tells it to toggle, then exits.

## Local shells

A local tab runs its shell in a PTY. Output is read by alacritty's event loop –
but first it passes Terminaal's **shell integration filter**, on a thread of its
own, which picks out working-directory and prompt sequences. See
[How prompt marks work](prompt-marks.md).

## SSH tabs

Each SSH tab has a worker thread that owns its libssh2 session:

- **Connecting** plays out in the tab: host-key questions, passphrases and
  passwords are read from what you type, the way OpenSSH does it.
- **Jump hosts:** each hop is a session; the next one runs over a
  `direct-tcpip` channel bridged through a socket pair.
- **The pump loop** moves bytes between the shell channel and the terminal, and
  services every port forward on the same non-blocking session. It sleeps in
  `poll()` on the session socket, the forward sockets and a wakeup socket that
  input and resize messages ping.
- **Keepalives** detect a dead connection (30 s interval, 3 misses by default).
  The worker thread then stays and connects again into the same terminal: on its
  own after 2, 4, 8 … seconds (up to a minute) while no prompt is needed, at once
  on Enter. Other parts (a files tab) ask it for channels through a handle that
  doesn't keep the tab alive, and see a number that changes with each connection.

libssh2 can open only one channel at a time per session, so new forwarded
connections queue up briefly; and because it reads data for all channels
whenever it reads for one, the loop doesn't sleep while any channel still has
data buffered.

## IBM i (5250) tabs

A 5250 terminal works in whole screens with input fields, not as a stream of
VT output, so Terminaal emulates it in a worker thread of its own
(`src/tn5250/`): telnet negotiation and records, the screen buffer with its
format table, editing in the fields, and the replies to the server. It draws the
screen as VT output into the pane's ordinary terminal grid. Rendering,
selection, search and themes then need nothing special. Keys arrive as the
bytes the pane would send any program; the worker asks for the kitty keyboard
protocol so that keys like keypad <kbd>+</kbd> come through distinct, and turns
them back into 5250 keys.

## Files and settings

- `config.toml` is read with serde and **written with `toml_edit`**, one key at
  a time, so your comments and layout survive.
- Hosts, keys and snippets are written as whole files – first to a temporary file
  next to the real one, then renamed. Only after that succeeds does the change
  show in the sidebar, so a failed save never leaves the UI showing something
  that isn't on disk.
- All UI text comes from Fluent files (`locales/en.ftl`, `locales/de.ftl`)
  compiled into the binary.

## Module map

| Path | Responsibility |
| --- | --- |
| `src/app.rs` | Event loop, tabs and their panes, input routing, frame assembly |
| `src/panes.rs` | Split-pane layout: tree, rectangles, dividers, neighbours |
| `src/window.rs`, `src/quake/` | winit window or layer surface; the drop-down window: toggle socket, Wayland layer surface, xkb keyboard |
| `src/session.rs` | Saving and restoring the open tabs |
| `src/input.rs`, `src/input/keyboard.rs` | Keys, wheel and paste into bytes: the xterm encoding and the kitty keyboard protocol |
| `src/render/` | Grid, tab bar, window buttons, search bar, scrollbar, labels, quads (optionally rounded), images, palette |
| `src/icon_theme.rs` | Finding an icon in the freedesktop icon themes the way COSMIC does, for the window buttons |
| `src/gpu.rs`, `src/blur.rs`, `src/blur_windows.rs` | wgpu device and surface (on Windows through DirectComposition, so it can be see-through); blur behind a see-through window: `ext-background-effect` on Wayland, DWM's Acrylic and the dark title bar on Windows |
| `src/terminal/` | Sessions, PTY filter, shell integration, prompts, search, links, hints, vi mode, images (kitty graphics) |
| `src/sftp/` | SFTP client over the terminal's connection, its session thread (listing, pipelined transfers), editing files locally with sudo, folder sync |
| `src/tn5250/` | IBM i 5250 terminal: telnet, EBCDIC code pages, screen and fields, drawing it as VT, key decoding, the connection worker |
| `src/ssh/` | Host catalog, `~/.ssh/config` parser, connection worker, forwards, SOCKS, agent forwarding, keys, `known_hosts`, putting a key on a server (`install_key.rs`) |
| `src/ui/` | egui sidebar, settings, SSH/keys/commands panels, files tab, context menu, command palette, the paste, clipboard and update dialogs, splash |
| `src/update.rs` | Checking the GitHub releases, downloading and replacing the program |
| `src/shells/` | Shell detection, managed aliases, generated startup files |
| `src/commands.rs`, `src/snippets.rs` | Built-in commands, your own commands |
| `src/theme.rs`, `src/theme/cosmic.rs`, `src/theme/wallpaper.rs`, `src/theme/windows.rs` | Themes, the COSMIC theme (and how COSMIC draws window buttons) and its file watcher, COSMIC's wallpaper and how bright it is, the Windows theme and its registry watcher |
| `src/platform/` | What differs between Unix and Windows underneath: local socket pairs and polling, locks, file modes, the trash, links, the program running in a tab, Unix sockets on Windows |
| `build.rs`, `installer/` | Windows: the exe's icon and version info; the Inno Setup script |
| `src/shortcuts.rs`, `src/config.rs`, `src/i18n.rs` | Shortcuts, config, translations |
