# Tips and tricks

## Tabs and windows

- **New tab where you are:** <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> opens in
  the active tab's directory (local tabs, with shell integration).
- **Reorder tabs** with <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>PageUp</kbd>/<kbd>PageDown</kbd>,
  close one with a middle click.
- **Maximum screen space:** hide the sidebar (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>B</kbd>),
  and turn off **Show sidebar** under Settings → General for future starts.
- **Presenting or pairing?** <kbd>Ctrl</kbd>+<kbd>+</kbd> zooms temporarily;
  <kbd>Ctrl</kbd>+<kbd>0</kbd> goes back. Nothing is saved.
- **A terminal one key away:** bind `terminaal --quake` to <kbd>F12</kbd> in
  your desktop's shortcut settings ([The drop-down window](guides/drop-down-window.md)).
  Keep a split with `htop` or logs in it, since it keeps running while hidden.
- **Keep your tabs for tomorrow:** close the window, not the last tab.
  Terminaal opens the same tabs, splits and folders at the next start
  ([Restoring the last session](guides/sessions.md)).
- **Launcher shortcuts:** make desktop entries or scripts with
  `terminaal --connect web1` for servers you open every day.

## Scrollback and output

- **Find where a command started:** <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>↑</kbd>
  jumps prompt by prompt – far faster than scrolling through long build output.
- **Spot failures at a glance:** failed commands have `✘ code` at the right of
  their prompt line.
- **Search for errors:** <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd>, type
  `error`, <kbd>Enter</kbd>, then <kbd>n</kbd> through them. Typing `Error` with a
  capital only finds that exact case.
- **Scroll `less` output in Terminaal's scrollback:** hold <kbd>Shift</kbd> while
  using the wheel.
- **Copy a commit hash or an IP without the mouse:** <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>H</kbd>,
  then the letters on it. With <kbd>Alt</kbd> on the last letter it's typed into
  the prompt instead – `git show ` plus a hint is two keystrokes
  ([Hints](guides/search-and-links.md#hints)).
- **Mark a block of output with the keyboard:** <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd>,
  `k` up to it, `V` for whole lines, `j` down, `y` – copied
  ([Vi mode](guides/search-and-links.md#vi-mode)).
- **Long-running jobs:** start the build, switch to another tab or app – you get
  a notification when it's done (after 10 s by default, adjustable).

## Clicking

- **Compiler errors:** <kbd>Ctrl</kbd>+click on `src/main.rs:42:7` opens the file.
- **`ls` output:** <kbd>Ctrl</kbd>+click a file name opens it; a folder opens in
  your file manager.
- **Real hyperlinks:** `ls --hyperlink=auto` makes every name a link, even from
  other directories.

## Tabs in the background

- **Waiting for a build?** Right-click → **Watch for silence**, then switch away.
  Once the terminal has printed nothing for 15 seconds (Settings → Terminal →
  Background tabs), its tab gets a green dot and you get a notification. With
  shell integration, a long command finishing notifies you anyway – watching
  helps where there's no prompt: a log you tail, a program that runs on, SSH to
  a server without OSC 133.
- **Rather not be notified at all?** Settings → Terminal → Notifications → turn
  off **Desktop notifications**. The dots in the tab bar stay.
- **Dots before tab titles**: blue-ish (the theme's accent) for new output, red
  for the bell, green for gone quiet, a hollow ○ while a terminal is watched.
  They go away when you switch to the tab.

## Pasting

- **Paste and run** (right-click menu) removes trailing newlines and presses Enter
  exactly once – handy for commands copied from docs. Bind it to a key under
  Settings → Shortcuts, e.g. <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd>
  (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> is already taken by maximizing a pane).
- **Copy from vim or tmux on a server** into your own clipboard: Terminaal
  takes OSC 52. tmux's copy mode does it by default, programs inside tmux need
  `set -g set-clipboard on`; Neovim ≥ 0.10 uses it by
  itself in an SSH session. Pasting with `"+p` reads the clipboard, and
  Terminaal asks first (see
  [Search, links and the scrollback](guides/search-and-links.md#programs-and-the-clipboard-osc-52)).
- **Multi-line pastes** are inserted, not executed line by line, in bash, zsh,
  fish and editors – review, then press Enter.
- **Asked before pasting?** Several lines that would run at once, `sudo`,
  `curl … | sh` or `rm -rf` get a look first – especially useful with the
  broadcast on. <kbd>Enter</kbd> pastes anyway; turn it off under Settings →
  Terminal → Pasting.

## SSH

- **One key per host** avoids "Too many authentication failures" when your agent
  holds many keys.
- **Several roles, one host:** add logins (`deploy`, `root`) instead of duplicate
  hosts. Each gets its own ▶ button.
- **Reconnect into tmux:** set **Advanced → Session → Command instead of login
  shell** to `tmux new -A -s main`. Dropped connections no longer lose your work.
- **Skip the system check:** set **Advanced → Session → System** for hosts you
  connect to often – the tab starts up to two seconds faster on slow links.
- **Mark production:** give the host **Advanced → Look → Warning color** red, or a
  theme of its own (a light one stands out well from a dark window). Every tab
  and split pane on it is then hard to mistake for a test box.
- **Old servers:** `kex_algorithms = "+diffie-hellman-group14-sha1"` or
  `host_key_algorithms = "+ssh-rsa"` in Advanced → Algorithms, instead of
  loosening your global config.
- **A port forward failed** because the port was taken? Free it and click **Try
  again** in the SSH section – no reconnect.
- **Terminal type problems** on a server (`unknown terminal type`)? Add
  `TERM=xterm-256color` under **Advanced → Session → Environment variables**.

## Commands and broadcast

- **Check a fleet:** open all servers, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>I</kbd>
  in each, then run `uptime`, `df -h` or a snippet once.
- **Review before running:** turn off **Run commands right away**; buttons then
  only type the command.
- **Host-specific runbooks:** snippets bound to a host appear only in that host's
  tabs – restart scripts, deploy steps, log locations.
- **Aliases stay out of your dotfiles:** manage them in the Shells section; other
  terminals don't see them.

## Looks

- **Any Alacritty theme** works – drop the `.toml` into
  `~/.config/terminaal/themes/` and click **Reload**.
- **Readable translucency:** opacity around 0.85–0.92 with blur keeps text crisp
  while showing the desktop. Going lower for the console? The interface keeps its
  own **Interface opacity**, so the tab bar and sidebar stay readable, and on
  COSMIC **Adjust colors to the wallpaper** lifts text a bright wallpaper would
  wash out.
- **On COSMIC**, pick the **COSMIC** theme and change your desktop's accent color –
  Terminaal follows immediately.

- **Image previews in yazi** work out of the box, locally and over SSH; tools
  that don't ask the terminal need a flag: `chafa -f kitty`, `timg -pk`
  ([Images](guides/images.md)).

## Config

- **Hover** any setting's name to see its key in `config.toml`.
- **Comment freely** in `config.toml`; the settings tab keeps your comments.
- **Share your setup:** `config.toml`, `snippets.toml` and `themes/` hold nothing
  secret and are fine to keep in a dotfiles repository. `hosts.toml` holds no
  secrets either, but reveals your servers' addresses.
