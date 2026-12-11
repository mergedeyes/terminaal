# Troubleshooting

## Getting more information

Start Terminaal from another terminal with logging:

```sh
RUST_LOG=terminaal=info terminaal                   # connection failures, warnings
RUST_LOG=terminaal=debug terminaal                  # plus per-frame timing
RUST_LOG=terminaal=trace terminaal --connect web1   # plus the SSH worker's timeline
```

## Installation and startup

**On Windows**: SmartScreen, an empty window, a WSL tab that ends at once, logs
and update logs are in [Terminaal on Windows](guides/windows.md#when-somethings-wrong).

**The launcher doesn't start Terminaal, or starts an old version.**
Run `./install.sh` again after updating the source. The desktop entry points at
`~/.cargo/bin/terminaal` (from source) or `~/.local/bin/terminaal` (from a
release) with its full path.

**The update dialog says Terminaal can't write to its folder.**
It was installed somewhere only root may change (a package manager, `/usr/bin`).
Update it the way it was installed, or install from a release, which goes to
`~/.local/bin`.

**"Checking for updates failed".**
No connection to `api.github.com`, or GitHub limits how often one address may ask
(60 times an hour). Terminaal just tries again at the next start.

**The dock shows a generic icon, or can't restore the window after minimizing.**
The desktop entry is missing. Run `./install.sh` (or `./install.sh --no-binary` if
you installed the binary another way).

**Build fails with errors about OpenSSL or libssh2.**
Install the C toolchain, `pkg-config`, and the OpenSSL and zlib development
packages (see [Getting started](getting-started.md#install)).

**My tabs didn't come back.**
Tabs are only restored by the first Terminaal that runs: a second window starts
with one tab, and so does a start with `--connect`, `-s` or `-c`. Closing the last tab (or `exit`
in the last shell) also leaves nothing to restore. Hosts that were deleted or
renamed are left out; `RUST_LOG=terminaal=info` names them. See
[Restoring the last session](guides/sessions.md).

**Terminaal keeps opening tabs I don't want.**
Close them before closing the window, delete
`~/.local/state/terminaal/session.toml`, or turn off **Restore last session**
under Settings → General.

**The shortcut for `terminaal --quake` does nothing.**
Put Terminaal's full path in the shortcut: shortcut settings often don't have
`~/.cargo/bin` in their `PATH`. Settings → General → Drop-down window shows the
exact command. Run it in a terminal first; errors show up there.

**The drop-down window is a normal window and doesn't hide.**
Your desktop has no layer shell (GNOME on Wayland). See
[Where it works](guides/drop-down-window.md#where-it-works).

**The drop-down window hides when I click a dialog or another window.**
That's **Hide when another window gets the focus** under Settings → General.
Turn it off to keep the window up.

**A warning about an sRGB framebuffer at start.**
Harmless – colors are correct.

## Display

**The window isn't see-through.**
Translucency needs Wayland; on X11 the window stays opaque. Also check the
settings: the page says when the driver or compositor doesn't offer it.

**Grey or colored text is hard to read over a bright wallpaper.**
Behind a see-through window, a bright wallpaper lightens the background.
**Settings → Appearance → Adjust colors to the wallpaper** keeps text readable
over COSMIC's wallpaper; on other desktops, raise **Opacity** (0.8 and up keeps
most wallpapers out of the way).

**No blur behind the window.**
Blur needs a compositor with `ext-background-effect` (COSMIC) or KDE.

**The window has no title bar.**
**Window buttons in the tab bar** is on (Settings → Appearance): move the window
by the empty part of the tab bar, right-click it for the window menu. Turning off
the tab bar brings the title bar back too, and so does `integrated_title_bar =
false` in `config.toml`.

**Text looks misaligned with the cursor.**
Choose a real monospace font under Settings → Appearance → Console.

**The font I set isn't used.**
The list marks fonts that aren't installed. Check the family name with
`fc-list : family`.

**Terminaal uses CPU while idle.**
It should draw about two frames per second for the blinking cursor. Check with
`RUST_LOG=terminaal=debug`: dozens of frames per second while idle is a bug worth
reporting.

**A program shows no images, or coloured blocks instead.**
Programs that ask the terminal (yazi, `kitten icat`) find the kitty graphics
protocol themselves; others go by the terminal's name – tell them: `chafa -f
kitty`, `timg -pk`. Check that **Settings → Terminal → Images** is on. Inside
tmux images don't work (that needs kitty's unicode placeholders, not
supported).

## Keyboard

**A shortcut does nothing.**
- A text field in the sidebar or settings may have the keyboard – click into the
  terminal.
- In full-screen programs, scrolling and prompt-jump keys go to the program.
- Your desktop may grab the combination first.
- Another action may use it: Settings → Shortcuts strikes shadowed combinations
  through.

**A program gets keys wrong, or shows things like `[99;5u` when I press a key.**
The program asked for the kitty keyboard protocol and doesn't understand all of
it, or one that crashed left it on. Turn it off under Settings → Terminal →
Keyboard (`kitty_keyboard = false`): that works at once, and every program gets
the classic xterm keys. `reset` in the shell clears what a crashed program left
behind, too.

**The settings refuse my shortcut.**
It's either taken, or it would swallow typing (no Ctrl/Alt/Super, and not an
F-key or Shift+navigation key). You can still set it in `config.toml`.

## Shell integration

**No prompt jumps, exit codes or directory titles.**
- The integration is set up for fish, bash and zsh started by Terminaal – not for
  a shell started from inside another shell.
- Over SSH, the remote shell has to send the sequences; see
  [Shell integration](guides/shell-integration.md#other-shells-or-shells-over-ssh).

**The tab title shows `user@host: dir` instead of just the directory.**
At the prompt, a title set by a program (often your distribution's bash setup)
wins over the directory.

**The tab isn't named after the program that's running.**
- Only local tabs can tell: over SSH the program runs on the server, so the tab
  shows whatever title it sends, if any.
- The shell needs job control, which it has when Terminaal starts it as an
  interactive shell.
- The name follows the output, a quarter of a second behind it.

**No notification when a command finishes.**
- **Desktop notifications** must be on (Settings → Terminal → Notifications,
  `notifications`).
- It only fires when the command ran at least `notify_after_secs` and the tab
  wasn't visible (window unfocused, or another tab active).
- `notify-send` must be installed (`libnotify`).
- The shell must send OSC 133 `C` and `D`.

**Ctrl+click on a file name does nothing.**
- The file must exist; relative names need shell integration (the working
  directory) and a local tab.
- `xdg-open` must be installed and have a default application for the type.

## SSH

**"Too many authentication failures".**
Your agent offered too many keys. Pick the host's key in its login, or enable
**Offer only configured keys**. The error message mentions this when the agent
tried three or more keys.

**Still asked for the password after installing a key.**
Check that the login uses the key (its form, or **From now on, log in as … with
this key** when installing) – a passphrase prompt is the key's, not the server's.
If the server still refuses it: its `sshd_config` may read keys from somewhere
else than `~/.ssh/authorized_keys` (`AuthorizedKeysFile`), or refuse them because
the home folder or `~/.ssh` can be written by others (`StrictModes`; the server's
log says so).

**Installing a key fails with "sh: not found" or similar.**
The server has no POSIX `sh` – a Windows OpenSSH server, for example. Put the key
there by hand: **📋 Copy public key** in the Keys section.

**The host key changed – I reinstalled the server.**
See [Host keys](guides/host-keys.md#removing-the-old-key).

**The tab hangs for a moment right after login.**
Terminaal asks the host which system it runs, for the command buttons (up to two
seconds). Set **Advanced → Session → System** to skip it.

**The connection drops after some idle time.**
Keepalives are on by default (30 s). If a firewall is stricter, lower
**ServerAliveInterval**.

**A dead connection takes a while to be noticed.**
With the defaults, after three unanswered keepalives 30 seconds apart – roughly a
minute and a half. Lower the interval or count for faster detection. Once noticed,
the tab reconnects by itself (see below), and a files tab carries on.

**The tab says "Connection lost" and counts down.**
Terminaal tries again after 2, 4, 8 … seconds (at most a minute), keeping the
scrollback. Press <kbd>Enter</kbd> to try right away, <kbd>Ctrl</kbd>+<kbd>D</kbd>
to close the tab. Programs that were running on the server are gone – use `tmux`
(see [Tips](tips.md)) to keep them.

**It says "Logging in needs an answer" and stops trying.**
Automatic attempts can't type a passphrase, a password or answer a host-key
question. Press <kbd>Enter</kbd> and answer in the tab – or use the SSH agent or a
key without passphrase for that host.

**`unknown terminal type` or broken colors on a server.**
Set `TERM=xterm-256color` (the default) or `TERM=xterm` under **Advanced →
Session → Environment variables**.

**`SetEnv`/`SendEnv` variables don't arrive.**
The server only accepts variables listed in its `AcceptEnv`.

**A port forward fails with "Address already in use".**
Something else listens on the port: `ss -ltnp | grep PORT`. Free it, then **Try
again** in the SSH section.

**A remote forward fails.**
The server may forbid it (`AllowTcpForwarding`, `GatewayPorts` for non-local
binds). The reason is shown in the SSH section and in the tab.

**Connecting through a remote forward's target freezes the tab for a moment.**
Connecting to the local target blocks the connection's worker for up to three
seconds if the target doesn't answer.

**A remote shell with `RemoteCommand` closes the tab immediately.**
The tab closes when the command ends, like a local shell. If it failed within five
seconds of starting, the tab stays with its output and a line naming the status;
a command that ended cleanly (status 0) closes it at once. Use something that
stays, e.g. `tmux new -A -s main`, or `--hold` on the
[command line](guides/command-line.md#--hold-keep-the-tab-when-the-command-ends).

**A tab says "Ended with status … right after starting".**
Its shell or command failed within five seconds of starting, so Terminaal kept the
tab instead of closing it with the error. Read what the program printed above that
line — a misconfigured shell, a startup file that fails, `wsl.exe` without a Linux
distribution — fix it, and close the tab with
<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>W</kbd>.

**Agent forwarding doesn't work.**
The server must allow it (`AllowAgentForwarding`), and the local agent socket must
exist – the tab prints a line when either fails.

## IBM i (5250)

**Umlauts, `@`, `#` or brackets come out wrong.**
The host's **Code page (CCSID)** doesn't match the system's language. Pick the
one for your language – 273 or 1141 for German, for example; see
[Code pages](guides/ibm-i-5250.md#code-pages).

**"TLS connection to … failed".**
The server doesn't speak TLS on that port (plain telnet is 23, TLS usually 992),
or its certificate isn't trusted by your system.

**The right or bottom of the screen is cut off.**
A 5250 screen is 24 × 80 (27 × 132 when wide) and doesn't shrink. Make the pane
bigger, hide the sidebar (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>B</kbd>), or
make the font smaller (<kbd>Ctrl</kbd>+<kbd>-</kbd>).

**Keys do nothing and the status line says `X SYSTEM`.**
The server hasn't answered yet; wait for the screen. `X II` means a key wasn't
allowed – the number says why; any key or <kbd>Ctrl</kbd>+<kbd>R</kbd> clears it.

**Field− or Field Exit don't work.**
Keypad <kbd>−</kbd> and <kbd>Ctrl</kbd>+<kbd>Enter</kbd> need the kitty keyboard
protocol (**Settings → Terminal → Keyboard**). Without it use
<kbd>Ctrl</kbd>+<kbd>K</kbd> for Field Exit.

## Files

**My hosts/keys/snippets disappeared, or saving says the file is unreadable.**
The file has a syntax error. Terminaal shows the error and refuses to save over the
file, so nothing is lost. Fix it in an editor, then click **Reload** in the SSH or
Keys section – for `snippets.toml`, restart Terminaal.

**Changes I made to `hosts.toml` by hand were lost.**
Edit it while Terminaal is closed – saving in the sidebar writes the whole file
from what Terminaal loaded at startup.
