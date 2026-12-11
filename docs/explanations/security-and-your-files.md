# Security and your files

A terminal with an SSH manager handles sensitive things: credentials, other
people's servers, your dotfiles. This page describes what Terminaal does – and
deliberately doesn't – to keep them safe.

## Nothing secret is stored

- **Passwords and passphrases** are asked in the tab when needed and kept only
  as long as the login takes. They never reach a file, a log or the config.
- **`hosts.toml`** holds addresses, user names, key *names* and options.
- **`keys.toml`** holds key file *paths*, or the *public* half of agent keys.
- **The saved session** (`~/.local/state/terminaal/session.toml`; on Windows in
  `%LOCALAPPDATA%\terminaal`) holds shell
  paths, working directories, and host and user names – no scrollback, nothing
  you typed. Restored SSH terminals log in again, with prompts as usual.
- **Generating a key** is done in-process with the RustCrypto `ssh-key` library,
  not by calling `ssh-keygen` – a passphrase on a command line would be visible
  to other processes.
- Keys without a passphrase are stored unencrypted on disk, like OpenSSH does;
  the key form says so.

## Your files are changed precisely, or not at all

| File | What Terminaal may do |
| --- | --- |
| `~/.ssh/known_hosts` | Append a line for a new host. Remove the lines of one host – only when you ask, after confirming, leaving every other byte as it is |
| `~/.ssh/config` | Only read. Adopting a host copies it into `hosts.toml` |
| `config.toml` | Change the one key you changed in the settings, keeping comments |
| Key files | Create new ones (never overwriting an existing file, mode `0600`). Delete them only for keys generated in Terminaal, only after a second confirmation, and only if no other entry uses the file |
| Your shell configs (`.bashrc`, `.zshrc`, fish config) | Never touched. Terminaal's aliases and integration live in separate files that only Terminaal loads |
| `hosts.toml`, `keys.toml`, `snippets.toml` | Rewritten whole, atomically. If one can't be read, Terminaal refuses to save over it |
| `~/.ssh/authorized_keys` on a server | Only when you click **Install key**: append the key's public line, after a line break if the file lacks one – unless the key is in it already. A missing `~/.ssh` is created `0700`, a missing file `0600`; existing ones keep their mode |
| Files on a server (SFTP) | Copies never overwrite: a taken name gets a number. Deleting asks twice; on this computer it moves to the trash, on the server it's final (folders with everything in them, symlinks inside removed, not followed). Edited files are uploaded only after checking nobody changed them meanwhile, written next to the original and renamed over it (or in place where that would change the owner) |
| Synced folders (both sides) | Files are replaced by the other side's newer version and, only where you switched it on, deleted – see [Folder sync](#folder-sync) |

## Host keys

- A **changed** host key always aborts the connection, no matter what
  `StrictHostKeyChecking` says (`no` behaves like `accept-new`).
- The warning shows the stored and the new fingerprint side by side.
- Removing the old key and confirming the new one are two separate, deliberate
  steps.

## `~/.ssh/config`

`Match exec` is never evaluated. Otherwise just opening Terminaal – which reads
the file to list your hosts – would run commands from it.

## What a click can do

- **Links:** <kbd>Ctrl</kbd>+click – and opening a [hint](../guides/search-and-links.md#hints)
  with <kbd>Shift</kbd> – opens URLs only for a fixed set of schemes
  (`https`, `http`, `mailto`, `file`, `ftp`, `git`, `gemini`, `gopher`, `news`,
  `magnet`, `ipfs`, `ipns`). A program printing an OSC 8 hyperlink can't make a
  click launch an arbitrary URL handler.
- **Executable files** are never opened directly – their folder opens instead.
- **File links in SSH tabs** are never resolved: the names refer to the server,
  and opening a local file of the same name would be misleading.
- **Command buttons** show their exact line on hover; the first run explains that
  commands go straight to the shell. The update buttons (**Update the system**,
  **Update Flatpaks**, **Update AUR packages**) are the only built-in commands
  that change anything, and confirmation prompts stay on unless you turn that off.

## Pasting

Escape characters and Ctrl+C are removed from pasted text. With bracketed paste
active, this also prevents a crafted clipboard from ending the paste early and
running the rest as typed commands.

Before a paste that could do more than it looks like, Terminaal asks and shows
the text (**Settings → Terminal → Pasting**, `paste_warning`, on by default):

- line breaks while the program doesn't take bracketed paste – each line would
  run the moment it arrives; with paste and run, or going to several terminals
  by broadcast, already for several lines even with bracketed paste
- `sudo`, `doas` or `pkexec`
- something piped into a shell (`| sh`, `| sudo bash`) or a download run by one
  (`sh -c "$(curl …)"`, `bash <(wget …)`)
- `rm` with recursive and force flags, `mkfs`, `dd of=/dev/…`, a fork bomb

With the broadcast, the dialog says how many terminals the paste goes to.
<kbd>Enter</kbd> pastes, <kbd>Esc</kbd> or a click elsewhere cancels. Full-screen
programs such as editors are left alone. It's a look at the text, not a
guarantee: a command can do harm without matching any of these.

## Programs and the clipboard

Programs can set the clipboard through the OSC 52 escape sequence – on a server
too, which is what makes copying in a remote vim or tmux work (`clipboard_write`,
on by default). Reading it is the dangerous half: a program on a server you
logged into could otherwise pick up a password you just copied. So reading asks
first (`clipboard_read = "ask"`), the dialog shows only how long the clipboard
is, never its content, and it can't be answered by a key typed at the wrong
moment – only by a click. Denied, the program gets an empty clipboard.

## Images

Programs can show pictures (the kitty graphics protocol), but only by sending
the picture data themselves. Terminaal never reads a file, temporary file or
shared memory a program names – a program on a server could otherwise make it
read files on your computer. Images are size-capped and limited to 256 MB per
terminal; turn the protocol off with `images = false`.

## Broadcast

Input goes to other terminals only while the **focused** one is in the broadcast
group, and terminals in the group are marked red (the tab in the tab bar, the
pane in a split tab). Replies to terminal queries and mouse
events are never broadcast.

## Editing server files

- The local copy of a file you edit lives in `$XDG_RUNTIME_DIR` – in memory,
  private to you (`0700`/`0600`), gone at logout – and is deleted when you close
  it. On Windows it's in `%TEMP%\terminaal`, private through your user profile's
  permissions, and not in memory. Only a copy with changes the server never got is kept until you do.
- **sudo** is never run behind your back. Terminaal puts a script into
  `~/.cache/terminaal/sudo/` on the server and shows the command; it only goes
  into the terminal when you click **Run in terminal**, and sudo asks for the
  password there like at any other prompt – nothing of it is kept.
- The pasted command contains only the script's path, which Terminaal refuses
  to build from a home folder with quotes or backslashes in it; file paths only
  ever reach `sh` inside the script, properly quoted.

## Folder sync

Syncing never loses a version: a file changed on both sides (or, one-way, on the
target too) is kept next to the other as `name (conflict).ext`. Deletions only
travel in a direction you switched on, only for files synced before and unchanged
on the other side since, and never from a side whose folder is empty. Copies are
renamed into place at the end, so an interrupted sync leaves no half-written
files. The record of the last sync (`~/.local/state/terminaal/sync/`, on Windows under
`%LOCALAPPDATA%\terminaal`) holds paths,
sizes and times – no contents.

## Updates

The only connection Terminaal makes on its own: at start it asks
`api.github.com` for the latest release (turn it off under Settings → General →
Updates). Nothing is installed unless you click **Update now**; then the download
must match the SHA-256 checksum published with the release, or it's thrown away.
That catches broken downloads; the trust behind it is GitHub's – whoever controls
the releases controls the updates, as with most programs that update themselves.

## Agent forwarding

Off by default, as in OpenSSH. When on, anyone with root on that server can use
your agent while you're connected – enable it only for servers you trust.

## IBM i (5250)

- **Plain telnet is unencrypted.** On port 23 your sign-on, password included,
  crosses the network in the clear. Turn on **Encrypted (TLS)** (port 992)
  where the server offers it; the certificate is checked against your system's.
- **Nothing is stored:** you sign on on the server's screen, and Terminaal tells
  the server only the terminal type, the code page and – if you set one – the
  device name, never a user or password.
- **What the server sends is checked:** addresses, field lengths and records
  have limits, and a screen can't set your clipboard, show images or start
  anything. Data it can't use is answered with an error instead.

## Tests

Terminaal's tests never touch your real `~/.ssh` or config: UI tests run with
saving disabled, and end-to-end SSH tests use a throwaway `sshd`, agent and home
directory.
