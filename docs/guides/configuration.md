# Configuration reference

Terminaal keeps everything in `~/.config/terminaal/` – always under your home
folder, `$XDG_CONFIG_HOME` doesn't move it (only the generated
`shell-integration/` folder follows `$XDG_CONFIG_HOME`). On Windows it's
`%APPDATA%\terminaal` ([Terminaal on Windows](windows.md#where-things-are)). All
files are optional, and none holds a password or passphrase.

| File | What's in it | Who writes it |
| --- | --- | --- |
| [`config.toml`](#configtoml) | Options and shortcuts | You and the settings tab |
| [`hosts.toml`](#hoststoml) | Saved SSH and IBM i hosts | The SSH section (you may edit it) |
| [`keys.toml`](#keystoml) | Named SSH keys | The Keys section (you may edit it) |
| [`snippets.toml`](#snippetstoml) | Your own commands | "Your commands" (you may edit it) |
| `themes/*.toml` | Your color themes | You – see [Appearance](appearance.md) |
| `shell-integration/` | Startup files for bash, zsh and fish | Terminaal – don't edit, they're regenerated |

The open tabs are kept elsewhere, in `~/.local/state/terminaal/session.toml`
(or `$XDG_STATE_HOME/terminaal/`) – see [Restoring the last session](sessions.md).

## config.toml

The settings tab edits this file in place: it changes just the key you touched
and keeps your comments and formatting. A missing file means defaults.

### Appearance

| Key | Default | Meaning |
| --- | --- | --- |
| `theme` | `"Terminaal"` | Theme name, any case. See [Appearance](appearance.md) |
| `font_family` | Noto Sans Mono | Console and tab bar font; must be an installed monospace family |
| `ui_font_family` | built in | Font of the sidebar, menus and settings |
| `font_size` | `15.0` | In logical pixels |
| `line_height_factor` | `1.25` | Line height as a multiple of the font size |
| `padding` | `8.0` | Space around the terminal grid, in logical pixels |
| `opacity` | `1.0` | `0.2`–`1.0`; below 1 the window is see-through (Wayland only) |
| `ui_opacity` | theme's, else `0.85` | `0.2`–`1.0`; how opaque tab bar, sidebar and settings are in a see-through window, never below `opacity` |
| `blur` | `true` | Blur what's behind a see-through window |
| `adapt_to_wallpaper` | `true` | Linux, COSMIC: in a see-through window, text a bright wallpaper would wash out gets lighter (darker with a light theme), just enough to stay readable. See [Appearance](appearance.md#translucency) |
| `cursor_blink` | `true` | |
| `cursor_blink_interval_ms` | `600` | |

### Window and startup

| Key | Default | Meaning |
| --- | --- | --- |
| `default_width`, `default_height` | `1000.0`, `650.0` | Window size at start |
| `maximized` | `false` | Windows only: start maximized. Terminaal sets it whenever you maximize or restore the window |
| `tab_bar` | `true` | Show the tab bar |
| `integrated_title_bar` | `false` | Linux: minimize, maximize and close at the right end of the tab bar instead of the desktop's title bar. Needs `tab_bar`. See [Appearance](appearance.md#window-buttons-in-the-tab-bar) |
| `sidebar` | `true` | Show the sidebar at start |
| `sidebar_width` | `300.0` | |
| `splash` | `true` | Start-up animation |
| `quake_height` | `50` | Height of the drop-down window in percent of the screen, `20`–`100`. See [The drop-down window](drop-down-window.md) |
| `quake_hide_on_unfocus` | `true` | Hide the drop-down window when another window gets the keyboard |
| `quake_hotkey` | `"Ctrl+Alt+T"` | Windows only: the global shortcut that shows and hides the drop-down window once it runs, written like those in `[shortcuts]`; `""` for none. Applies from its next start |
| `update_check` | `true` | Ask GitHub for a newer release at start. See [Updates](updates.md) |
| `update_skipped` | not set | A version **Skip this version** was clicked for; not offered again |
| `restore_session` | `true` | Open last time's tabs again. Turning it off deletes the saved session. See [Restoring the last session](sessions.md) |
| `language` | from the locale | `"en"` or `"de"` |

### Terminal

| Key | Default | Meaning |
| --- | --- | --- |
| `shell` | `$SHELL` | Default shell for new tabs, a path |
| `scrollback_lines` | `10000` | Lines kept per tab; lowering it drops the oldest |
| `scroll_lines` | `3.0` | Lines per mouse-wheel notch |
| `scrollbar` | `true` | A scrollbar at the right edge of each terminal while scrolled back, after scrolling and on hover |
| `scroll_select_factor` | `3.0` | How much faster the wheel scrolls while text is being marked (1–10, `1` for the usual speed) |
| `select_path_segments` | `false` | A double-click in a path marks only the folder or file under the pointer instead of the whole path |
| `notifications` | `true` | Desktop notifications (and the dock highlight) when a long command finishes or a watched terminal goes quiet out of view. `false` turns them all off; the dots in the tab bar stay |
| `notify_after_secs` | `10` | Notify when a command that ran this long finishes unseen; `0` = never |
| `silence_secs` | `15` | A terminal watched for silence counts as quiet after this many seconds without output (3–300) |
| `paste_warning` | `true` | Ask before pasting several lines that would run at once, `sudo`, a download piped into a shell, `rm -rf` and the like |
| `kitty_keyboard` | `true` | Programs may switch on the kitty keyboard protocol (fish 4, Neovim, Helix). `false` keeps every program on the classic xterm keys |
| `clipboard_write` | `true` | Programs may put text into the clipboard (OSC 52) – vim, Neovim or tmux, on a server too |
| `images` | `true` | Programs may show images (kitty graphics protocol: yazi, `kitten icat`, chafa) |
| `clipboard_read` | `"ask"` | Whether programs may read the clipboard (OSC 52): `"never"` (they get an empty one), `"ask"` (a dialog each time) or `"always"` |

### Built-in commands

| Key | Default | Meaning |
| --- | --- | --- |
| `commands_run` | `true` | A click runs the command; `false` only types it into the prompt |
| `commands_assume_yes` | `false` | Add `-y`/`--noconfirm` so updates don't ask |
| `commands_warned` | `false` | Set once you confirmed the first-run warning |
| `commands_collapsed` | `[]` | Command groups folded away in the sidebar; set by clicking their headings (built-in groups by key, your categories as `custom:<name>`) |
| `system` | detected | Which system local tabs' commands are for: `arch`, `debian`, `fedora`, `suse`, `alpine`, `void`, `gentoo`, `nixos`, `macos`, `freebsd` |

### Files

| Key | Default | Meaning |
| --- | --- | --- |
| `editor` | unset | Command a server file edited locally opens with, its path appended (`code`, `gedit`, `alacritty -e nvim`). Unset: the desktop's default application. See [Files on a server](files-and-sftp.md) |

### Shortcuts

```toml
[shortcuts]
new_tab = "Ctrl+Alt+N"                    # one combination
copy = ["Ctrl+Shift+C", "Ctrl+Insert"]    # several
tab_9 = []                                # none
```

Actions left out keep their defaults. See [Keyboard shortcuts](keyboard-shortcuts.md)
for the action names and key syntax.

## hosts.toml

One `[[host]]` table per saved host. The keys of the per-host options are the
`ssh_config` keywords in `snake_case`. An IBM i host
(`protocol = "tn5250"`, see [IBM i green screens](ibm-i-5250.md)) uses only
`name`, `host`, `port`, `color`, `theme` and its own keys `tls`, `ccsid`, `wide`
and `device`.

```toml
[[host]]
name = "web1"                 # shown in the sidebar; defaults to `host`
host = "server.example.com"
port = 22
user = "deploy"               # empty: your local user name
key = "Work"                  # a name from keys.toml; leave out for automatic

# Further logins (the first one above is the default)
[[host.login]]
user = "root"
key = "1Password"

[[host]]
name = "db1"
host = "10.0.0.5"
user = "deploy"
proxy_jump = "web1"           # a host name, or [user@]host[:port], comma-separated for a chain
identity = ["~/.ssh/id_db"]   # IdentityFile, one or more
identities_only = true
identity_agent = "~/.1password/agent.sock"
connect_timeout = 10
server_alive_interval = 30    # 0 turns keepalives off
server_alive_count_max = 3
compression = true
address_family = "inet"       # any, inet, inet6
# proxy_command = "nc -X connect -x proxy:3128 %h %p"   # instead of proxy_jump, not both
preferred_authentications = "publickey,keyboard-interactive,password"
forward_agent = "yes"         # yes, a socket path, or $VARIABLE
strict_host_key_checking = "accept-new"   # ask, accept-new, yes
user_known_hosts_file = "~/.ssh/known_hosts_work"
remote_command = "tmux new -A -s main"
set_env = ["LANG=en_US.UTF-8", "TERM=xterm-256color"]
send_env = ["LC_*"]
local_forward = ["5432 db.internal:5432"]
remote_forward = ["8080 localhost:3000"]
dynamic_forward = ["1080"]
kex_algorithms = "+diffie-hellman-group14-sha1"
host_key_algorithms = "^ssh-ed25519"
ciphers = "aes256-gcm@openssh.com"
macs = "hmac-sha2-256"
system = "debian"             # Terminaal's own: skip detecting the system
color = "red"                 # Terminaal's own: red, orange, yellow, green, blue, purple or "#rrggbb"
theme = "Dracula"             # Terminaal's own: console colors of this host's terminals

# Folders kept in sync over SFTP, any number per host
[[host.sync]]
local = "~/www"
remote = "/srv/www"           # absolute, or relative to the login's home
direction = "both"            # both, upload, download
live = true                   # in the background, on every local change
exclude = ["node_modules", "*.log"]

# An IBM i 5250 screen instead of SSH
[[host]]
name = "PUB400"
host = "pub400.com"
port = 992                    # 23 for plain telnet
protocol = "tn5250"           # Terminaal's own: ssh (default) or tn5250
tls = true                    # telnet over TLS
ccsid = 273                   # the screen's code page (default 37)
wide = false                  # offer 27×132 screens too
# device = "MYDEV01"          # display device to ask for; default: the server picks
# delete_remote = true        # deletions may go to the server (upload/both)
# delete_local = true         # … or come from it (download/both)
```

`proxy_jump` and `proxy_command` exclude each other. Details on every option:
[SSH hosts](ssh-hosts.md); on folder sync: [Files on a server](files-and-sftp.md).

## keys.toml

```toml
[[key]]
name = "Work"
file = "~/.ssh/id_ed25519_work"
generated = true              # created in Terminaal: removing may delete the files

[[key]]
name = "1Password"
agent_key = "ssh-ed25519 AAAAC3Nza... laptop"   # public half of a key kept in the agent
```

## snippets.toml

```toml
[[snippet]]
name = "Follow logs"
command = "journalctl -f"
category = "Logs"             # optional: a heading the button sits under
system = "arch"               # optional: only on this system (same values as `system` above)

[[snippet]]
name = "Deploy"
command = """
cd /srv/app
./deploy.sh"""
host = "web1"                 # optional: only in SSH tabs of this host
# local = true                # optional instead of host: only in local terminals
autorun = "login"             # optional: run by itself -- "shell" in every new
                              # terminal, "login" in SSH terminals after login
hidden = true                 # optional: no button, only listed under Manage
```

## Editing files by hand

- Terminaal reads `hosts.toml`, `keys.toml` and `snippets.toml` at startup.
  Edit them while it's closed, or your change may be overwritten the next time
  you save something in the sidebar.
- If one of them can't be read, the sidebar shows the error and refuses to save
  over the file, so a typo never costs you your hosts.
- `config.toml` is safe to edit any time – the settings tab changes only the keys
  you touch there – but your own edits take effect at the next start.
- Theme files are read again with the **Reload** button.
