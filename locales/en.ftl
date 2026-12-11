# Terminaal – English texts.
#
# Fluent syntax: https://projectfluent.org/fluent/guide/
# Every message here must exist in de.ftl too, with the same arguments
# (checked by `cargo test`). Terminal colors, and spaces or line breaks
# around a whole message, are added by the code.

## Common

common-save = Save
common-cancel = Cancel
common-close = Close
common-delete = Delete
common-edit = Edit
common-remove = Remove
common-no = No
common-reload = Reload
common-default = Default
common-name-missing = The name is missing.
common-saved = Saved “{ $name }”.
common-deleted = Deleted “{ $name }”.
common-home-unset = $HOME is not set.
common-file-unreadable = Could not read { $path }: { $err }
common-file-invalid = { $path } is invalid: { $err }

## Command line

cli-usage = Usage: terminaal [--connect [USER@]HOST] [-s SHELL] [-c LINE] [--hold]  |  terminaal --quake
cli-help =
    Usage: terminaal [OPTIONS]

      --connect [USER@]HOST  Open the first tab as an SSH connection to that
                             saved or ~/.ssh/config host
      -s [SHELL]             Shell for the first tab, by name (fish) or path;
                             without a name: list the installed shells and exit
      -c LINE                Have that shell run this line,
                             on the server with --connect
      --hold                 Keep the tab once the command has ended
      --quake                Show or hide the drop-down window;
                             goes with no other argument
      -h, --help             Show this help
      -V, --version          Show the version

    With --connect, -s or -c the saved session is neither restored nor
    overwritten. There is more in the manual page: man terminaal
cli-quake-failed = Couldn't start or toggle the drop-down terminal: { $err }
cli-unknown-argument = Unknown argument '{ $arg }'.
cli-needs-value = { $option } needs a value.
cli-quake-alone = --quake goes with no other argument.
cli-hold-alone = --hold needs --connect, -s or -c: on its own there's nothing to keep open.
cli-unknown-host = No saved or ~/.ssh/config host named '{ $host }'.
cli-command-not-for-5250 = '{ $host }' is an IBM i host: -c needs a shell, a 5250 screen has none.
cli-unknown-shell = No installed shell named '{ $shell }'.
cli-hold-exit = [ Finished. Close the tab with Ctrl+Shift+W ]
cli-hold-exit-code = [ Finished with status { $code }. Close the tab with Ctrl+Shift+W ]
pane-failed-at-start = [ Ended with status { $code } right after starting, kept open so you can read why. Close the tab with Ctrl+Shift+W ]

## Config file

config-invalid-toml = { $path } is not valid TOML: { $err }

## Actions carried out by the app

app-shell-start-failed = Could not start { $shell }: { $err }
app-ssh-tab-failed = Could not open an SSH tab for { $target }: { $err }
app-default-shell-set = { $shell } is now the default shell for new tabs.
app-language-changed = Language changed.

## Context menu (right-click into the terminal)

menu-copy = Copy
menu-copy-output = Copy output
menu-paste = Paste
menu-paste-run = Paste and run
menu-broadcast-on = Broadcast to this terminal
menu-broadcast-off = Stop broadcasting
menu-silence-on = Watch for silence
menu-silence-off = Stop watching for silence
menu-split-right = Split right
menu-split-down = Split down
menu-close-pane = Close pane
menu-files = Files (SFTP)

## Scrollback search (render/search_bar.rs)

vi-prompt = Vi mode
vi-line = Line { $line } of { $total }
vi-keys = v selects, y copies, / searches, Esc ends
hints-prompt = Hints:
hints-none = Nothing to pick on screen
hints-count = { $count ->
    [one] 1 match
   *[other] { $count } matches
}
hints-keys = letters copy, Shift opens, Alt inserts, Esc ends
search-prompt = Search:
search-prompt-regex = Search (regex):
search-no-match = No matches
search-invalid = Not a valid pattern
search-matches = { $index }/{ $total }
search-matches-more = { $total }+
search-hint-typing = Enter ↑ · Shift+Enter ↓ · Alt+R regex · Esc
search-hint-jumping = n ↑ · N ↓ · / edit · Alt+R regex · Esc

## Shell integration (terminal/integration.rs, app.rs)

notify-finished = Command finished
notify-failed = Command failed (exit code { $code })
notify-body = { $tab } – after { $duration }
notify-silent = Terminal is quiet
notify-silent-body = { $tab } – no output for { $duration }
duration-seconds = { $secs } s
duration-minutes = { $mins } min { $secs } s
duration-hours = { $hours } h { $mins } min
prompt-exit = ✘ { $code }
prompt-duration-seconds = { $value } s
prompt-duration-minutes = { $minutes } min { $seconds } s
prompt-duration-hours = { $hours } h { $minutes } min

## Key names in shortcuts

key-ctrl = Ctrl
key-shift = Shift
key-alt = Alt
key-super = Super
key-space = Space
key-backspace = Backspace
key-delete = Del
key-insert = Ins
key-home = Home
key-end = End
key-page-up = PgUp
key-page-down = PgDn

## Sidebar

sidebar-keys = Keys
sidebar-settings = Settings

## Sidebar: settings

settings-language = Language
settings-language-auto = Automatic · { $language }
settings-language-auto-hint = Follows the system locale (LANG): German for a German locale, English otherwise
settings-appearance = Appearance
settings-font-size = Font size
settings-line-height = Line height
settings-line-height-value = { $factor } ×
settings-padding = Padding
settings-pixels = { $px } px
settings-tab-bar = Show tab bar
settings-integrated-title-bar = Window buttons in the tab bar
settings-integrated-title-bar-hint = Instead of the desktop's title bar, minimize, maximize and close sit at the right end of the tab bar, the way COSMIC draws them. Drag the empty part of the tab bar to move the window, double-click it to maximize, right-click it for the window menu; resize at the window's edges.
settings-sidebar-width = Sidebar width
settings-cursor = Cursor
settings-cursor-blink = Blinking cursor
settings-cursor-interval = Blink interval
settings-milliseconds = { $ms } ms
settings-scroll = Scrolling
settings-scroll-speed = Mouse wheel
settings-scroll-lines = { $lines ->
    [one] { $lines } line per notch
   *[other] { $lines } lines per notch
}
settings-scroll-speed-hint = Default 3. Touchpads scroll smoothly.
settings-scroll-select = While marking
settings-scroll-select-times = { $factor }× as fast
settings-scroll-select-off = as usual
settings-scroll-select-hint = While you hold the button to mark text, the wheel scrolls this much further – a selection reaches over several screens without dragging to the edge. Default 3, 1× turns it off.
settings-select-path-segments = Double-click marks one part of a path
settings-select-path-segments-hint = On: in ~/Projects/Terminal, a double-click on “Terminal” marks only that folder. Off: the whole path. IP addresses and file names always stay whole; a triple-click marks the line.
settings-scrollbar = Scrollbar
settings-scrollbar-hint = At the right edge of each terminal while scrolled back, briefly after scrolling, and when the pointer is there. Drag it to scroll, click beside the thumb to jump.
settings-scrollback = Scrollback
settings-scrollback-lines = { $lines ->
    [one] { $lines } line
   *[other] { $lines } lines
}
settings-scrollback-note = Applies to all tabs once released; set lower, it drops the oldest lines.
settings-notifications-title = Notifications
settings-notifications = Desktop notifications
settings-notifications-hint = When a long command finishes or a watched terminal goes quiet while you're elsewhere: a notification, and the window is highlighted in the dock. The dots in the tab bar come either way.
settings-integration = Shell integration
settings-notify-after = Notify after
settings-notify-never = never
settings-seconds = { $secs } s
settings-integration-note = Notifies when a command ran this long and its tab isn't in view. fish, bash and zsh report prompts and directory in Terminaal by themselves, other shells with OSC 133 and OSC 7.
settings-activity = Background tabs
settings-silence-after = Quiet after
settings-activity-note = A tab in the background gets a dot before its title: blue for new output, red for the bell, green when a terminal watched for silence (right-click → Watch for silence) has had no output this long – then there's also a notification, if they're on.
clipboard-request-title = Read the clipboard?
clipboard-request-body = A program in “{ $title }” wants to read the clipboard ({ $chars ->
    [one] 1 character
   *[other] { $chars } characters
}).
clipboard-request-allow = Allow
clipboard-request-allow-terminal = Always for this terminal
clipboard-request-deny = Deny
clipboard-request-hint = Unanswered, the request lapses after 20 seconds. Whether to ask is up to the Terminal page of the settings.

paste-warn-title = ⚠ Paste this?
paste-warn-broadcast = Goes to { $terminals } terminals (broadcast).
paste-warn-runs-lines = { $lines ->
    [one] The line runs as soon as it arrives – the program doesn't take pastes as a whole.
   *[other] { $lines } lines, each runs as soon as it arrives – the program doesn't take pastes as a whole.
}
paste-warn-lines = { $lines } lines at once.
paste-warn-sudo = Runs something with root rights (sudo, doas, pkexec).
paste-warn-pipe = Hands something to a shell to run, maybe a download (| sh, $(curl …)).
paste-warn-destructive = Can delete files or whole disks (rm -rf, mkfs, dd).
paste-warn-paste = Paste
paste-warn-paste-run = Paste and run
paste-warn-hint = Enter pastes · Esc cancels · turn off under Settings → Terminal
paste-warn-more-lines = { $lines ->
    [one] … 1 more line
   *[other] … { $lines } more lines
}
settings-paste = Pasting
settings-paste-warning = Ask before risky pastes
settings-paste-warning-hint = Several lines that would run right away, sudo, a download piped into a shell, rm -rf and the like – and several lines going to more than one terminal by broadcast.
settings-keyboard = Keyboard
settings-kitty-keyboard = Kitty keyboard protocol for programs that ask for it
settings-kitty-keyboard-hint = fish 4, Neovim, Helix and others tell keys apart with it that otherwise arrive the same – Ctrl+I and Tab, Esc and Alt+[, Ctrl+Shift+A and Ctrl+A – and can see keys being let go. Turn it off if a program gets keys wrong – that takes effect at once; switched on, programs use it from their next start.
settings-clipboard = Clipboard for programs (OSC 52)
settings-clipboard-write = Programs may write to the clipboard
settings-clipboard-write-hint = How vim, Neovim or tmux – on a server over SSH too – copy into this computer's clipboard.
settings-clipboard-read = Programs may read the clipboard
settings-clipboard-read-never = Never
settings-clipboard-read-ask = Ask every time
settings-clipboard-read-always = Always
settings-clipboard-read-hint = Reading is the risky part: the program would get whatever was copied last – a password too, on a server too. With “Never” it gets an empty clipboard.
settings-images-title = Images
settings-images = Programs may show images (kitty graphics protocol)
settings-images-hint = For kitten icat, yazi, chafa, timg and others that speak the protocol – over SSH too. Turned off, programs get no answer when they ask and show images some other way or not at all.
settings-shell = Default shell
settings-startup = At start
settings-startup-sidebar = Show sidebar
settings-startup-splash = Start-up animation
settings-startup-restore = Restore last session
settings-startup-restore-hint = Opens last time's tabs again: splits, shells with their directory, SSH connections, files and settings tabs. No scrollback. A second Terminaal window always starts fresh.
settings-window-size = Window size
settings-quake = Drop-down window
settings-quake-height = Height
settings-quake-hide = Hide when another window gets the focus
settings-quake-note = The command shows a terminal along the top of the screen and hides it again, starting it the first time. Add it as a custom shortcut in your system settings (COSMIC: Input Devices, Keyboard, View and customize shortcuts, Custom shortcuts). The drop-down window has tabs and a saved session of its own.
settings-quake-copy = Copy command
settings-quake-note-windows = The command shows a terminal along the top of the screen and hides it again, starting it the first time; after that the shortcut below does it too. To have it ready, put the command in your Startup folder (Win+R, shell:startup). The drop-down window has tabs and a saved session of its own.
settings-quake-hotkey = Shortcut
settings-quake-hotkey-none = none
settings-quake-hotkey-hint = Works everywhere once the drop-down window runs, e.g. “Ctrl+Alt+T” or “Ctrl+F12”; empty for none. Applies from its next start.
settings-window-size-current = Use current
settings-window-size-current-hint = Takes the window's current size ({ $width } × { $height })
settings-maximized = Start maximized
settings-maximized-note = Terminaal notes it whenever you maximize the window or restore it, so it opens the way you left it.
settings-startup-note = Takes effect the next time Terminaal starts.
settings-key-hint = config.toml: { $key }
settings-note = Changes apply right away and are saved to ~/.config/terminaal/config.toml, keeping its comments and formatting. Hover a setting's name to see its key.
settings-page-general = General
settings-page-terminal = Terminal
settings-page-shell = Shell
settings-page-shortcuts = Shortcuts
settings-font = Font
settings-layout = Window
settings-shell-aliases-hint = Aliases and functions per shell: sidebar, "Shells" section.
settings-editor = Editor for files from the server
settings-editor-default = Default application (xdg-open)
settings-editor-hint = A command the local copy's path is appended to, e.g. “code”, “gedit” or “kate”. Empty: the desktop's default application.
settings-commands-run = Run commands right away
settings-commands-run-hint = Off: the command only lands in the prompt, you press Enter yourself.
settings-commands-yes = Let commands skip their prompts
settings-commands-yes-hint = Adds --noconfirm or -y: updating then runs through without asking, even when that replaces or removes packages.
settings-commands-system = System
settings-commands-system-auto = Automatic · { $system }
settings-commands-system-hint = Decides which commands the sidebar offers for local tabs. For SSH hosts it's in the host form under “Advanced”.
settings-theme = Theme
settings-theme-builtin = Built-in theme
settings-theme-own = Your theme from { $path }
settings-theme-cosmic = Follows the desktop's COSMIC theme, switching between light and dark too
settings-theme-windows = Follows Windows' light or dark mode and accent colour, also when they change
settings-transparency = Translucency
settings-opacity = Opacity
settings-percent = { $value } %
settings-ui-opacity = Interface opacity
settings-ui-opacity-reset = Theme default ({ $value } %)
settings-blur = Blur what's behind (frosted)
settings-adapt-to-wallpaper = Adjust colors to the wallpaper
settings-adapt-to-wallpaper-hint = Text that a bright wallpaper behind the window would wash out gets lighter (darker with a light theme), just enough to stay readable. Follows COSMIC's wallpaper, slideshows too.
settings-blur-unsupported = Blur needs a compositor with ext-background-effect (such as COSMIC); on KDE it works anyway.
settings-blur-unsupported-windows = Blur needs Windows 11 22H2 or newer.
settings-blur-software-windows = Blur needs graphics hardware acceleration; without it (as in many virtual machines) Windows draws it as a solid colour.
settings-blur-effects-off = Windows' transparency effects are off (Settings → Personalization → Colors), so the window is see-through without blur.
settings-transparency-unsupported = The graphics driver or compositor offers no see-through windows.
settings-transparency-x11 = On X11 the window stays opaque; see-through needs Wayland.
settings-themes-folder = Your own themes: TOML files in { $path }, in Alacritty's format (its themes work as they are), optionally with [ui] for the interface. After changes, click "Reload".
settings-themes-reloaded = { $count ->
    [one] Loaded { $count } theme.
   *[other] Loaded { $count } themes.
}
settings-font-terminal = Console
settings-font-ui = Menus
settings-font-default = Default · { $font }
settings-font-missing = { $font } (not installed)
settings-font-note = The tab bar uses the console font.

## Themes

theme-missing-color = The color { $key } is missing.
theme-bad-color = { $key }: “{ $value }” is not a color (#rrggbb).
theme-bad-opacity = { $key }: the opacity must be between 0 and 1.

## Settings: keyboard shortcuts

shortcuts-group-tabs = Tabs
shortcuts-group-panes = Split panes
shortcuts-group-window = Window
shortcuts-group-clipboard = Clipboard
shortcuts-group-scroll = Scrolling
shortcuts-group-font = Font size
shortcut-new-tab = New tab with the default shell
shortcut-close-tab = Close tab with all its panes
shortcut-reopen-tab = Reopen closed tab
shortcut-next-tab = Next tab
shortcut-previous-tab = Previous tab
shortcut-select-tab = Tab { $number }
shortcut-move-tab-left = Move tab left
shortcut-move-tab-right = Move tab right
shortcut-split-right = Split right
shortcut-split-down = Split down
shortcut-close-pane = Close pane (the tab with its last one)
shortcut-focus-pane-left = Focus pane on the left
shortcut-focus-pane-right = Focus pane on the right
shortcut-focus-pane-up = Focus pane above
shortcut-focus-pane-down = Focus pane below
shortcut-resize-pane-left = Move the divider left
shortcut-resize-pane-right = Move the divider right
shortcut-resize-pane-up = Move the divider up
shortcut-resize-pane-down = Move the divider down
shortcut-swap-pane-left = Swap with the pane on the left
shortcut-swap-pane-right = Swap with the pane on the right
shortcut-swap-pane-up = Swap with the pane above
shortcut-swap-pane-down = Swap with the pane below
shortcut-zoom-pane = Maximize pane / restore
shortcut-toggle-broadcast = Broadcast on/off (input to all marked terminals)
shortcut-open-files = Open the SSH connection's files (SFTP)
shortcut-watch-silence = Watch for silence on/off (tell when the terminal goes quiet)
shortcut-toggle-sidebar = Show or hide the sidebar
shortcut-open-settings = Open settings
shortcut-command-palette = Command palette (actions, hosts, snippets, tabs, themes)
palette-placeholder = Search actions, hosts, snippets, tabs, themes …
palette-nothing-found = Nothing found.
palette-hint = ↑↓ choose · Enter run · Esc close
palette-kind-tab = Tab
palette-kind-host = Host
palette-kind-snippet = Snippet
palette-kind-theme = Theme
palette-kind-shell = Shell
palette-tab-number = Tab { $number }
palette-theme-current = current
palette-new-tab = New tab: { $shell }
shortcut-copy = Copy
shortcut-copy-last-output = Copy the last command's output
shortcut-hints = Hints: pick links, paths, IPs and hashes by letters
shortcut-paste = Paste
shortcut-paste-and-run = Paste and run
shortcut-scroll-page-up = One page up
shortcut-scroll-page-down = One page down
shortcut-scroll-to-top = To the top of the scrollback
shortcut-scroll-to-bottom = To the bottom
shortcut-search = Search the scrollback
shortcut-vi-mode = Vi mode: move through the scrollback with vi keys
shortcut-previous-prompt = To the previous prompt
shortcut-next-prompt = To the next prompt
shortcut-font-bigger = Bigger
shortcut-font-smaller = Smaller
shortcut-font-reset = Reset
shortcuts-none = not set
shortcuts-add-hint = Record another key combination
shortcuts-press = Press keys …
shortcuts-press-hint = Escape or a click here cancels
shortcuts-remove-hint = Remove { $combo }
shortcuts-reset-hint = Back to the default: { $combos }
shortcuts-shadowed = Also bound to "{ $action }", which gets it.
shortcuts-taken = { $combo } is already bound to "{ $action }"; remove it there first.
shortcuts-swallows-typing = { $combo } would catch normal typing. Shortcuts need Ctrl, Alt or Super, or are an F key or Shift with PgUp/PgDn, Home, End, Ins, Del or an arrow key.
shortcuts-key-hint = config.toml: [shortcuts] { $key }
shortcuts-font-note = Lasts until Terminaal quits; the saved size is under Appearance.
shortcuts-note = Changes apply right away and are saved under [shortcuts] in ~/.config/terminaal/config.toml. Keyboard scrolling doesn't apply in full-screen programs such as less or vim; they get the key.

## Sidebar: shells, aliases and functions

shells-installed = Installed shells
shells-double-click = Double-click opens a new tab
shells-new-tab = ▶  New tab
shells-new-tab-hint = Opens a new tab with { $shell }
shells-make-default = ★  Make default
shells-make-default-hint = New tabs (Ctrl+Shift+T, “+”) start with this shell
shells-managed-title = Aliases, functions & lines · { $shell }
shells-managed-unsupported = Terminaal can't manage anything for { $shell } – fish, bash and zsh are supported.
shells-managed-file-hint = Only loaded in Terminaal, not in other terminals. Changes apply to newly opened tabs.
shells-save-failed = Saving failed: { $err }
shells-aliases = Aliases ({ $count })
shells-functions = Functions ({ $count })
shells-no-aliases = No aliases yet.
shells-no-functions = No functions yet.
shells-add-alias = +  Add alias
shells-add-function = +  Add function
shells-new-alias = New alias
shells-edit-alias = Edit alias
shells-new-function = New function
shells-edit-function = Edit function
shells-command = Command
shells-body = Body
shells-args-fish = Arguments are in $argv.
shells-args-posix = Arguments: $1, $2, … or "$@".
shells-args-powershell = Arguments are in $args ($args[0], …).
shells-no-entry-open = No entry open.
shells-command-missing = The command is missing.
shells-body-missing = The body is missing.
shells-name-taken = “{ $name }” already exists ({ $kind }).
shells-saved = Saved “{ $name }” – applies to new { $shell } tabs.
shells-lines = Lines ({ $count })
shells-no-lines = No lines yet.
shells-add-lines = +  Add lines
shells-new-lines = New lines
shells-edit-lines = Edit lines
shells-lines-label = Lines
shells-lines-hint = Runs when a Terminaal tab with this shell starts – like an entry in the shell’s own startup file, but in Terminaal’s file.
shells-lines-missing = The lines are missing.

## Sidebar: built-in commands (commands.rs)

cmd-title = Commands
cmd-broadcast = Broadcast: goes to { $count } terminals
snip-title = Your commands
snip-manage = Manage
snip-manage-done = Done
snip-none = No commands of your own yet – “Manage” adds some.
snip-none-here = None of your commands are for this system or host.
snip-add = +  Add command
snip-new = New command
snip-edit = Edit command
snip-name-hint = e.g. Follow logs
snip-command-note = Several lines arrive together, as if pasted.
snip-system = Only on system
snip-all-systems = All systems
snip-host = Where
snip-autorun = Run automatically
snip-autorun-never = Never, button only
snip-autorun-shell = With the shell
snip-autorun-login = After login
snip-autorun-note = "With the shell": in every new terminal once its shell is ready, local and over SSH. "After login": in SSH terminals only, once logged in. Both again after a reconnect, only where system and host match, without asking. The button stays.
snip-hidden = Hide the button
snip-hidden-hint = No button among the commands; it's only listed under "Manage" and runs from there or automatically.
snip-hidden-short = hidden
snip-run = Run
snip-all-hidden = { $count ->
    [one] One hidden command – under "Manage".
   *[other] { $count } hidden commands – under "Manage".
}
snip-all-hosts = Everywhere (local and all hosts)
snip-local-only = Local only
snip-local-login = "After login" is for SSH terminals only and doesn't go with "Local only".
snip-everywhere = Everywhere
snip-on-host = on { $host }
snip-command-missing = The command is missing.
snip-category = Category
snip-category-hint = optional, e.g. Docker
snip-category-use = Use this category
snip-name-taken = There is already a command “{ $name }”.
cmd-system = System: { $system }
cmd-system-local-hint = Detected from /etc/os-release. If that's wrong, set it in the settings under “Shell”.
cmd-system-windows-hint = From the tab's shell: PowerShell or cmd. A setting under “Shell” overrides it.
cmd-system-remote-hint = Detected on { $host } while connecting. If that's wrong, set it in the host form under “Advanced”.
cmd-system-detect = The system is detected automatically again.
cmd-system-probing = Detecting the system…
cmd-system-unknown = System not recognized – the package commands stay hidden. You can set it in the settings under “Shell”.
cmd-no-tab = No terminal tab open – commands need a shell.
cmd-windows-local = The built-in commands are there for PowerShell and cmd here, and in SSH tabs – not yet for WSL or Git Bash.
cmd-run-hint = Runs right away: { $line }
cmd-type-hint = Types into the prompt: { $line }
cmd-new-tab-hint = Middle-click: in a new tab
cmd-warn-title = Commands run right away
cmd-warn-body = A click sends the command straight to the active tab's shell, Enter included. The settings under “Shell” can switch that to typing it out instead.
cmd-warn-run = Got it, run it
cmd-group-packages = Packages
cmd-group-disk = Disk
cmd-group-system = System
cmd-group-network = Network
cmd-group-collapse = Fold this group away
cmd-group-expand = Open this group
cmd-update = Update the system
cmd-update-flatpak = Update Flatpaks
cmd-update-aur = Update AUR packages
cmd-outdated = Available updates
cmd-disk-free = Free space
cmd-disk-usage = Folder sizes here
cmd-memory = Memory
cmd-processes = Top processes
cmd-uptime = Uptime
cmd-failed-services = Failed services
cmd-log-errors = Errors in the log
cmd-ports = Open ports
cmd-addresses = IP addresses
cmd-family-arch = Arch, CachyOS, Manjaro (pacman)
cmd-family-debian = Debian, Ubuntu, Mint (apt)
cmd-family-fedora = Fedora, RHEL, Rocky (dnf)
cmd-family-suse = openSUSE, SLES (zypper)
cmd-family-alpine = Alpine (apk)
cmd-family-void = Void (xbps)
cmd-family-gentoo = Gentoo (emerge)
cmd-family-nixos = NixOS (nixos-rebuild)
cmd-family-macos = macOS (brew)
cmd-family-freebsd = FreeBSD (pkg)
cmd-family-windows = Windows (PowerShell, winget)
cmd-family-windows-cmd = Windows (cmd, winget)
cmd-family-unknown = Detect automatically

## Managed alias/function files (shells/managed.rs)

managed-alias = alias
managed-function = function
managed-block = lines
managed-unsupported = this shell is not supported
managed-invalid-name = Only letters, digits and _ . : + - are allowed (and no - at the start).
managed-invalid-label = The name must fit on one line.
managed-marker-line = A line must not start with “# terminaal:” – those are the file’s markers.
managed-header =
    # Aliases, functions and lines of your own for Terminaal.
    #
    # Managed by Terminaal and only loaded in Terminaal. The blocks between
    # the markers may be edited by hand as well; anything outside of them
    # is lost the next time the sidebar saves this file.

## Sidebar: SSH hosts

ssh-store-unreadable = { $file } is unreadable – nothing is saved until “Reload”.
ssh-auto-key = Automatic (agent, ~/.ssh/id_*)
ssh-files-key = IdentityFile (see Advanced)
ssh-saved-hosts = Saved hosts
ssh-double-click-connects = Double-click connects
ssh-no-hosts = No saved hosts yet.
ssh-add-host = +  Add host
ssh-from-config = From ~/.ssh/config
ssh-connect = ▶  Connect
ssh-connect-as = Connect as { $login }
ssh-adopt = Adopt
ssh-adopt-hint = Copy into the saved hosts and edit
ssh-secrets-note = Passwords and passphrases are never saved; the tab asks for them. Host keys are checked against ~/.ssh/known_hosts.
ssh-via = { $address } · via { $jump }
ssh-more-logins =
    { $count ->
        [one] +1 login
       *[other] +{ $count } logins
    }
ssh-is-jump-host = “{ $name }” is the jump host of { $hosts } – change that first.

## Sidebar: host form

host-new = New host
host-edit = Edit host
host-host-hint = server.example.com or 192.168.1.10
host-name-optional = Name (optional)
host-name-hint = same as host
host-jump = Jump host (ProxyJump)
host-jump-none = None
host-no-host-open = No host open.
host-missing = The host is missing.
host-has-spaces = The host must not contain spaces.
host-bad-port = The port must be a number between 1 and 65535.
host-name-taken = There already is a host named “{ $name }”.
host-bad-user = A user name must contain neither spaces nor @.
host-login-twice = The login “{ $login }” is listed twice.
host-jumps-itself = A host can't jump via itself.
host-jump-and-proxy = Jump host and ProxyCommand exclude each other – clear one of them.
host-not-a-number = { $label }: “{ $value }” is not a whole number.
host-login = Login
host-login-more = Additional { $index }
host-remove-login = Remove login
host-make-default-login = Make default – double-click and jump host use this login
host-user-hint = User (default: { $user })
host-add-login = +  Another login
host-add-login-hint = Another user or key for the same host
host-keys-hint = Create your own keys in the “Keys” section.
host-forwards =
    { $count ->
        [0] Port forwarding
       *[other] Port forwarding ({ $count })
    }
host-forward-local = Local
host-forward-remote = Remote
host-forward-dynamic = SOCKS
host-forward-remote-dynamic = SOCKS on server
host-forward-local-hint = LocalForward: a port or socket here leads to a target the server can reach
host-forward-remote-hint = RemoteForward: a port on the server leads to a target this machine can reach
host-forward-dynamic-hint = DynamicForward: a SOCKS proxy here – programs say where to, and the connection continues from the server
host-forward-remote-dynamic-hint = RemoteForward without a target: a SOCKS proxy on the server – connections continue from this machine
host-remove-forward = Remove forward
host-local-listen-hint = Port here, e.g. 8080, or socket path
host-local-target-hint = Target as seen from the server, e.g. localhost:5432 or /run/app.sock
host-remote-listen-hint = Port on the server, e.g. 9000
host-remote-target-hint = Target as seen from here, e.g. localhost:3000 or ~/app.sock
host-dynamic-listen-hint = Port here for the proxy, e.g. 1080
host-remote-dynamic-listen-hint = Port on the server for the proxy, e.g. 1080
host-add-forward = +  Forward
host-forwards-note = Active while the tab is connected. The port may be preceded by an address, e.g. *:8080 for all network interfaces. Paths with a / are Unix sockets – though the server can only listen on ports.
host-forward-missing-port = Forward { $row } is missing the port or socket path.
host-forward-missing-target = Forward { $row } is missing the target.
host-forward-invalid = Forward { $row }: { $err }
host-syncs =
    { $count ->
        [0] Folder sync
       *[other] Folder sync ({ $count })
    }
host-sync-local = Folder here
host-sync-remote = Folder on the server
host-sync-remote-hint = site, ~/site or /srv/www
host-sync-live = In the background, live
host-sync-live-hint = Syncs while a terminal to this host is open – local changes right away. Otherwise when the files tab opens.
host-sync-delete-remote = Delete on the server what's deleted here
host-sync-delete-local = Delete here what's deleted on the server
host-sync-delete-hint = Only files that were synced before and haven't changed on the other side since. Otherwise a deleted file comes back from the other side.
host-sync-exclude = Leave out (comma-separated)
host-sync-remove = Remove folder pair
host-sync-add = +  Folder pair
host-syncs-note = Syncs when the files tab opens (Ctrl+Shift+O) and after every reconnect. Changed on both sides → both versions are kept, one as “name (conflict)”.
host-sync-invalid = Folder pair { $row }: { $err }
host-protocol-tn5250 = IBM i (5250)
host-protocol-tn5250-hint = An IBM i (AS/400) green screen over telnet, e.g. PUB400. Signing on happens on its screen.
host-tn5250-badge = 5250
host-tn5250-tls = Encrypted (TLS)
host-tn5250-tls-hint = Telnet over TLS, usually port 992. The server's certificate is checked against the system's.
host-tn5250-ccsid = Code page (CCSID)
host-tn5250-ccsid-note = The server sends text in this code page; it has to match the system's language for umlauts and accents.
host-tn5250-wide = 27 × 132 screens
host-tn5250-wide-hint = Offer the wide screen size as well (device type 3477 instead of 3179); programs that use it switch to it.
host-tn5250-device = Device name (optional)
host-tn5250-device-hint = chosen by the server, e.g. QPADEV0001
host-look =
    { $count ->
        [0] Appearance
       *[other] Appearance ({ $count })
    }
host-bad-ccsid = “{ $name }”: there's no table for code page { $ccsid }.
host-bad-device = “{ $name }”: a device name is up to 10 letters, digits, #, $, @ or _ and starts with a letter.
ccsid-entry = { $ccsid } – { $country }
ccsid-entry-euro = { $ccsid } – { $country }, with €
ccsid-us = USA, Canada
ccsid-germany = Germany, Austria
ccsid-denmark = Denmark, Norway
ccsid-sweden = Sweden, Finland
ccsid-italy = Italy
ccsid-spain = Spain
ccsid-uk = United Kingdom
ccsid-france = France
ccsid-international = International (Belgium, Switzerland)
ccsid-iceland = Iceland
host-advanced =
    { $count ->
        [0] Advanced
       *[other] Advanced ({ $count } set)
    }

## Sidebar: host form, advanced options

adv-connection = Connection
adv-connect-timeout = Connect timeout in s
adv-connect-timeout-name = Connect timeout
adv-alive-interval = Keepalive every … s (0 = off)
adv-alive-interval-name = Keepalive interval
adv-alive-count = Give up after … unanswered keepalives
adv-alive-count-name = Unanswered keepalives
adv-compression = Compression
adv-compression-hint = Compression – helps on slow links
adv-address-family = Address family
adv-proxy-command = Proxy command instead of TCP
adv-proxy-command-hint = e.g. nc -X connect -x proxy:3128 %h %p
adv-auth = Authentication
adv-identity-files = Key files, one per line
adv-identity-files-note = Used by logins with “Automatic” as their key.
adv-identities-only = Offer only configured keys
adv-identities-only-hint = IdentitiesOnly – no other keys from the agent
adv-agent-socket = Agent socket
adv-agent-socket-hint = $SSH_AUTH_SOCK · none = no agent
adv-forward-agent = Forward the agent to the server
adv-forward-agent-hint = ForwardAgent – programs on the server can sign with the agent's keys while connected. Only for servers you trust. Forwards the agent socket above, otherwise $SSH_AUTH_SOCK.
adv-forward-agent-socket = Forwards { $socket }
adv-methods = Methods in this order
adv-host-key = Host key
adv-unknown-host-keys = Unknown host keys
adv-changed-host-key-note = A changed host key always aborts the connection. 🔑 Host key on the selected host shows and removes the stored one.
adv-known-hosts-file = known_hosts file
adv-session = Session
adv-remote-command = Command instead of login shell
adv-remote-command-hint = e.g. tmux new -A -s main
adv-set-env = Environment variables, one NAME=value per line
adv-set-env-hint = LANG=en_US.UTF-8
adv-send-env = Pass on local variables
adv-env-note = The server only takes what its AcceptEnv list allows. TERM=… sets the terminal type.
adv-system = System (for the commands)
adv-system-hint = Decides which built-in commands the sidebar's shell section offers – package managers and service tools differ per system. Automatic: found out while connecting. Terminaal's own option, not an ssh_config keyword.
adv-look = Look
adv-color = Warning color
adv-color-hint = Marks this host's tabs with a colored line and its terminals with a frame – e.g. red for production servers. Terminaal's own option, not an ssh_config keyword.
adv-color-none = None
adv-color-red = Red
adv-color-orange = Orange
adv-color-yellow = Yellow
adv-color-green = Green
adv-color-blue = Blue
adv-color-purple = Purple
adv-color-custom = Custom
adv-theme = Theme
adv-theme-hint = The console colors of this host's terminals; the rest of the window keeps its theme. Terminaal's own option, not an ssh_config keyword.
adv-theme-window = Like the window
adv-look-note = Applies to terminals opened afterwards.
adv-algorithms = Algorithms
adv-kex = Key exchange
adv-host-key-types = Host key types
adv-ciphers = Encryption
adv-macs = Integrity
adv-algorithms-note = Empty = default. +list appends, -list removes, ^list moves to the front; * and ? are allowed.

## SSH options (ssh/options.rs)

opt-family-any = IPv4 and IPv6
opt-family-inet = IPv4 only
opt-family-inet6 = IPv6 only
opt-check-ask = Ask (ask)
opt-check-accept-new = Save new ones without asking (accept-new)
opt-check-yes = Known hosts only (yes)
opt-unknown-method = PreferredAuthentications: unknown method “{ $name }”.
opt-no-method = PreferredAuthentications names no method Terminaal supports (publickey, keyboard-interactive, password).
opt-no-algorithm = none of the algorithms “{ $spec }” is supported (possible: { $supported })
opt-list-empty = { $keyword }: the list is empty.
opt-bad-color = color: “{ $value }” is neither red, orange, yellow, green, blue, purple nor #rrggbb.
opt-forward-invalid = { $keyword } “{ $spec }”: { $reason }
opt-forward-remote-unix = with libssh2 the server can't listen on a Unix socket, only on a port
opt-forward-local-no-target = without a target, this only works as DynamicForward (SOCKS)
opt-forward-syntax = expected [address:]port or socket path, then target:port or socket path
opt-forward-dynamic-syntax = expected [address:]port
opt-forward-port = invalid port
opt-forward-port-zero = port 0 only works with RemoteForward
opt-forward-target-port = invalid target port
opt-forward-target-missing = the target is missing
opt-setenv-syntax = SetEnv “{ $entry }”: expected NAME=value.
opt-setenv-name = SetEnv “{ $entry }”: “{ $name }” is not a valid variable name.

## Resolving hosts (ssh/mod.rs)

catalog-jump-and-proxy = “{ $name }” has both ProxyJump and ProxyCommand – only one of them works.
catalog-jump-loop = The ProxyJump chain via “{ $name }” is too long or goes in circles.
catalog-not-ssh = “{ $name }” is an IBM i host, not an SSH host.
catalog-key-gone = The key “{ $key }” of “{ $host }” no longer exists.
catalog-bad-jump = Invalid jump host “{ $spec }” – expected a host name from the list or [user@]host[:port].

## Key store (ssh/keys.rs)

keystore-public-invalid = The public key of “{ $name }” is invalid: { $err }
keystore-no-source = “{ $name }” has neither a file nor an agent key.
keystore-unreadable-file = { $path } is not a readable OpenSSH key: { $err }
keystore-generate-failed = Could not generate the key: { $err }
keystore-exists = { $path } already exists.
keystore-delete-failed = could not delete { $path }: { $err }
keystore-no-agent = No SSH agent found ($SSH_AUTH_SOCK is not set).
keystore-agent-unreachable = SSH agent not reachable: { $err }

## Sidebar: keys

keys-unreadable = unreadable
keys-badge-agent = Agent
keys-badge-file = File
keys-click-details = Click for details
keys-none = No keys yet.
keys-generate = +  Generate
keys-add-file = +  File
keys-add-file-hint = Add an existing key file
keys-from-agent = +  From agent
keys-from-agent-hint = Take over a key from the SSH agent, e.g. 1Password
keys-note = New keys: Ed25519 in OpenSSH format. Passphrases are never saved. “Remove” deletes the entry – and, if you confirm, the files of keys generated here; other key files never.
keys-unknown = unknown
keys-type = Type: { $algorithm }
keys-comment-line = Comment: { $comment }
keys-file-line = File: { $file }
keys-agent-only = Only in the SSH agent.
keys-used-by = Used by: { $hosts }
keys-delete-files-question = “{ $name }” is removed from Terminaal. Delete the key files too?
keys-delete-files = Delete files
keys-keep-files = Keep files
keys-copy-public = 📋  Copy public key
keys-rename = Rename
keys-copied = Copied the public key of “{ $name }” – add it to ~/.ssh/authorized_keys on the server.
keys-still-used = “{ $name }” is still used by { $hosts }.
keys-removed-with-files = Removed “{ $name }” and deleted its key files.
keys-removed-but = Removed “{ $name }”, but { $err }
keys-removed-file-kept = Removed “{ $name }” – the key file itself is kept.
keys-removed = Removed “{ $name }”.
keys-new-title = New key (Ed25519)
keys-name-hint = Work
keys-comment = Comment
keys-location = Location
keys-passphrase-optional = Passphrase (optional)
keys-passphrase-repeat = Repeat passphrase
keys-no-passphrase-note = Without a passphrase the key is stored unencrypted on disk.
keys-add-file-title = Add key file
keys-private-file = Private key file
keys-agent-title = Key from the SSH agent
keys-agent-empty = The agent has no keys.
keys-no-comment = (no comment)
keys-rename-title = Rename key
keys-new-name = New name
keys-rename-note = Hosts using the key are updated too.
keys-no-form = No form open.
keys-passphrase-mismatch = The passphrases don't match.
keys-location-missing = The location is missing.
keys-generated = Generated “{ $name }” ({ $path }). Add the public key to ~/.ssh/authorized_keys on the server.
keys-file-missing = The file is missing.
keys-added = Added “{ $name }”.
keys-choose-from-list = Please choose a key from the list.
keys-agent-duplicate = This key already exists as “{ $name }”.
keys-taken-over = Took over “{ $name }”.
keys-gone = The key no longer exists.
keys-renamed = Renamed “{ $old }” to “{ $new }”.
keys-name-taken = There already is a key named “{ $name }”.

## SSH connection, shown in the tab (ssh/connection.rs)

conn-ssh-error = SSH error: { $err }
conn-io-error = I/O error: { $err }
conn-retry-in = Trying again in { $secs } s – Enter: try now · Ctrl+D: close the tab
conn-retry-or-close = Enter: try again · Ctrl+D: close the tab
conn-needs-input = Logging in needs an answer – an automatic attempt can't give one.
conn-reconnecting = Reconnecting to { $target } …
conn-reconnecting-auto = Reconnecting to { $target } (automatically) …
conn-connecting = Connecting to { $target } …
conn-connecting-via = Connecting to { $target } via { $hops } …
conn-tunnel-failed = { $hop } could not open a tunnel to { $host }:{ $port }: { $err }
conn-handshake-failed = SSH handshake with { $hop } failed: { $err }
conn-proxy-says = ProxyCommand says: { $output }
conn-session-closed = Terminaal: session closed
conn-tunnel-closed = Terminaal: tunnel closed
conn-resolve-failed = Could not resolve { $host }: { $err }
conn-connect-failed = Connection to { $host }:{ $port } failed: { $err }
conn-no-address = No address found for { $host } ({ $family }).
conn-proxy-start-failed = Could not start ProxyCommand “{ $command }”: { $err }
conn-no-host-key = The server sent no host key.
conn-unknown-type = unknown
conn-host-key-changed =
    WARNING: The host key of { $entry } has changed!
    This may be an attack (man-in-the-middle) – or the server was set up anew.
    Stored in { $file }:
    { $stored }
    New from the server: { $kind } { $fingerprint }
    Connection aborted. If the change is expected, remove the old entry
    in the sidebar (SSH → select the host → Host key) or with
      ssh-keygen -R '{ $entry }'{ $file_option }
conn-host-key-refused = The host key of “{ $entry }” is not in { $file }, and StrictHostKeyChecking only allows known hosts.
    { $kind } fingerprint: { $fingerprint }
conn-host-key-question =
    The authenticity of “{ $entry }” can't be established.
    { $kind } fingerprint: { $fingerprint }
    Connect and save the host key in { $file }? (yes/no):
conn-host-key-rejected = Aborted: host key not confirmed.
conn-known-hosts-failed = Could not add to { $file }: { $err }
conn-host-key-saved = Saved the host key of “{ $entry }” ({ $kind }, { $fingerprint }) in { $file }.
known-hosts-changed = The file has changed in the meantime – please reload.
conn-stored-key = { $kind } { $fingerprint } (line { $line })
known-hosts-button = 🔑 Host key
known-hosts-button-hint = Show or remove the host key stored in known_hosts
known-hosts-title = Host key of { $entry }
known-hosts-none = No entry stored – the next connection asks about the host key as StrictHostKeyChecking says.
known-hosts-line = Line { $line }
known-hosts-hashed = name hashed
known-hosts-also = applies to { $hosts }
known-hosts-remove =
    { $count ->
        [one] Remove entry
       *[other] Remove { $count } entries
    }
known-hosts-confirm = Only remove it if you know the server has a new key – otherwise this may be an attack. The whole line goes, for the other names in it too. The next connection shows the new host key for you to confirm.
known-hosts-removed = Removed the host key of { $entry } from { $file }.
known-hosts-failed = Could not change { $file }: { $err }
known-hosts-no-file = No known_hosts path ($HOME is not set).

install-key-button = 📤 Install key
install-key-button-hint = Add a key's public half to ~/.ssh/authorized_keys on the server, like ssh-copy-id – logging in once with the password
install-key-title = Install a key on the server
install-key-explain = Opens a tab that logs in – type the password there when asked. Then the key's public half goes into ~/.ssh/authorized_keys on the server, and the tab closes on Enter.
install-key-no-keys = No keys yet – generate or add one under “Keys” first.
install-key-login = Login
install-key-key = Key
install-key-use = From now on, log in as { $user } with this key
install-key-config-note = Hosts from ~/.ssh/config stay as they are: to log in with the key, adopt the host or add the key there as IdentityFile.
install-key-start = Install key
install-key-tab = Install key: { $target }
install-key-running = Adding the key “{ $key }” to ~/.ssh/authorized_keys …
install-key-added = The key “{ $key }” is now in ~/.ssh/authorized_keys on { $target }.
install-key-present = The key “{ $key }” was already in ~/.ssh/authorized_keys on { $target } – nothing changed.
install-key-close = Enter or Ctrl+D: close the tab
install-key-failed = Could not add the key on { $target } (exit status { $status }).
install-key-done = The key “{ $key }” is on { $target } now.
install-key-used = The key “{ $key }” is on { $target } now – { $host } logs in as { $user } with it from now on.
install-key-not-set = The key “{ $key }” is on { $target } now, but { $host } has changed in the meantime – choose the key for the login in the host's form.
conn-denied = Permission denied.
conn-password-prompt = Password for { $target }:
conn-auth-failed = Login as { $user } at { $host } failed (offered by the server: { $methods }).
conn-auth-failed-preferred = Login as { $user } at { $host } failed (offered by the server: { $methods }; PreferredAuthentications: { $preferred }).
conn-max-auth-tries = The SSH agent tried { $count } keys – many servers give up after a few attempts (MaxAuthTries). Fix: assign the host a fixed key in the “SSH” section.
conn-key-file-missing = Key file { $path } not found.
conn-wrong-passphrase = Wrong passphrase.
conn-passphrase-prompt = Passphrase for { $path }:
conn-keepalive-dead = Connection lost: { $target } stopped responding ({ $count } keepalives unanswered).
conn-lost = Connection lost: { $err }
conn-agent-forward-up = Forwarding the agent at { $socket }
conn-agent-forward-failed = Can't forward the agent: { $err }
conn-agent-forward-refused = the server doesn't allow it (AllowAgentForwarding)
conn-agent-forward-unset = { $var } isn't set
conn-agent-forward-off = IdentityAgent is none
conn-agent-forward-missing = no agent at { $socket }

## IBM i 5250 screens (tn5250)
tn5250-closed = The server closed the connection.
tn5250-tls-failed = TLS connection to { $host } failed: { $err }
tn5250-system = X SYSTEM
tn5250-inhibited = X II
tn5250-insert = INS
tn5250-message-waiting = MW
tn5250-reset-hint = Ctrl+R: Reset
tn5250-error-protected = Cursor in a protected area of the screen.
tn5250-error-alpha-only = The field only takes letters.
tn5250-error-numeric-only = The field only takes numbers.
tn5250-error-digits-only = Only digits 0 to 9 are allowed.
tn5250-error-sign-position = The sign position of the field takes no digit.
tn5250-error-no-room = No room to insert.
tn5250-error-field-minus = Field− is only for numeric fields.
tn5250-error-exit-required = The field is full: Field Exit (Ctrl+Enter) to leave it.
tn5250-error-undefined-character = The character isn't in the screen's code page.
conn-algorithms-failed = { $keyword } for { $hop }: { $err }
conn-unknown-key-type = unknown key type

## Port forwarding (ssh/forward.rs)

forward-up = Forwarding { $forward }
forward-failed = Forwarding { $forward } failed: { $err }
forward-no-address = no address found

## Port forwards of the active tab (ui/ssh_panel.rs)

fwd-title = Forwards · { $tab }
fwd-active = active
fwd-starting = setting up …
fwd-paused = paused
fwd-failed = failed: { $err }
fwd-pause = Pause
fwd-start = Start
fwd-retry = Try again
fwd-remote-paused-note = A paused remote forward keeps listening on the server but turns connections away.

## Files of an SSH connection (sftp/, ui/files_panel.rs)

files-tab = Files: { $host }
files-tab-attention = ⚠ Files: { $host }
files-title = Files on { $host }
files-connect-failed = SFTP not available: { $err }. Has the login in the terminal finished?
files-reconnect = Reconnect
files-waiting-login = Waiting for the login in the terminal …
files-waiting-reconnect = Connection interrupted – this carries on once the terminal is connected again.
files-terminal-closed = The terminal of this connection is closed. Open the host again – the files tab takes over the new connection.
files-offline = Not connected right now.
files-reconnected = The terminal reconnected.
files-stream-closed = SFTP channel closed.
files-transfer-waiting = waiting for the connection
files-local = This computer
files-remote = Server { $host }
files-up = Parent folder
files-home = Home folder
files-reload = Reload
files-upload = Upload
files-download = Download
files-edit = Edit
files-edit-hint = Open locally in an editor; every save goes back to the server
files-rename = Rename
files-rename-to = Rename “{ $name }” to:
files-new-folder = New folder
files-new-folder-name = Name of the new folder:
files-delete = Delete
files-delete-confirm = Really delete?
files-delete-hint = Files, and folders with everything in them; a second click deletes
files-ok = OK
files-cancel = Cancel
files-created = Created “{ $name }”.
files-renamed = Renamed to “{ $name }”.
files-removed = Deleted “{ $name }”.
files-list-failed = Can't open { $dir }: { $err }
files-local-failed = { $path }: { $err }
files-transfers = Transfers
files-clear-transfers = Remove finished
files-cancel-transfer = Cancel
files-transfer-done = done
files-transfer-cancelled = cancelled
files-edits = Edited locally
files-edits-note = Local copies live in a private folder and are deleted when closed. Before uploading, Terminaal checks whether the file on the server changed meanwhile.
files-edit-local = Local copy: { $path }
files-edit-synced = on the server
files-edit-uploading = uploading …
files-edit-conflict-state = changed on the server meanwhile – nothing overwritten
files-edit-denied-read = no permission to read
files-edit-denied-write = no permission to write – change not on the server yet
files-edit-overwrite = Overwrite
files-edit-overwrite-hint = Replace the changed file on the server with the local version
files-edit-take-theirs = Take the server's version
files-edit-take-theirs-hint = Discard the local changes and load the file from the server again
files-edit-reopen = Open in editor
files-edit-close = Close
files-edit-close-unsaved = Discard changes?
files-edit-close-hint = Delete the local copy
files-edit-saved = Saved “{ $name }” on the server.
files-edit-conflict = “{ $name }” changed on the server while you edited it. Nothing was overwritten.
files-edit-failed = Can't edit “{ $name }”: { $err }
files-edit-not-a-file = “{ $name }” isn't a regular file.
files-edit-too-big = “{ $name }” is too big to edit (more than { $limit } MB).
files-edit-upload-failed = Upload failed: { $err }
files-sudo-use = With sudo …
files-sudo-use-hint = Puts a small script on the server that you run in the terminal – sudo asks for the password there as usual
files-sudo-ready = run with sudo in the terminal:
files-sudo-run = Run in terminal
files-sudo-run-hint = Pastes the command into this connection's terminal and runs it
files-sudo-no-terminal = The terminal of this connection is closed
files-sudo-running = waiting for sudo in the terminal …
files-sudo-failed = sudo failed (exit code { $code }).
files-sudo-prepare-failed = Can't create the sudo script: { $err }
files-sudo-path = The home folder { $path } has characters that can't safely go into a command.
files-sudo-reading = Terminaal: reading { $path } with sudo
files-sudo-writing = Terminaal: writing { $path } with sudo
files-removed-many =
    { $count ->
        [one] Deleted { $count } item.
       *[other] Deleted { $count } items.
    }
files-remove-failed = Can't delete “{ $name }”: { $err }
files-trash-hint = Moves the selected entries to the trash; a second click does it
files-trashed = Moved “{ $name }” to the trash.
files-trashed-many =
    { $count ->
        [one] Moved { $count } item to the trash.
       *[other] Moved { $count } items to the trash.
    }
files-trash-failed = Not moved to the trash: { $err }
files-trash-no-gio = Moving to the trash needs “gio” (from GLib).
files-selected = { $count } selected
files-select-hint = Ctrl+click selects several, Shift+click a range
files-syncs = Synced folders
files-sync-now = Sync now
files-sync-stop = Stop
files-sync-live = live
files-sync-live-hint = Runs in the background while a terminal to this host is open; local changes go up right away.
files-sync-waiting = waiting for the connection
files-sync-scanning = comparing …
files-sync-copying = copying { $done } of { $total }
files-sync-done = in sync since { $time }
files-sync-done-changes = in sync since { $time } – { $copied } copied, { $deleted } deleted
files-sync-busy = running elsewhere right now (another tab or Terminaal) – trying again shortly
files-sync-more = … and { $count } more
files-sync-stopped = stopped
sync-direction-both = Two-way
sync-direction-upload = Upload only
sync-direction-download = Download only
sync-missing-folder = Both folders are needed.
sync-local-relative = The folder here must be absolute or start with ~/: { $path }
sync-record-failed = Can't keep the sync record: { $err }
sync-local-failed = { $path }: { $err }
sync-remote-failed = { $path } on the server: { $err }
sync-not-a-folder = { $path } isn't a folder.
sync-record-header = Terminaal folder sync: { $login }, { $local } ↔ { $remote }. Delete this file to start over.
sync-copy-failed = { $path }: { $err }
sync-type-differs = { $path }: a file on one side, a folder on the other – left alone.
sync-conflict-both = { $path }: changed on both sides – the older version is kept as “{ $copy }”.
sync-conflict-target = { $path }: changed { $side } too – that version is kept as “{ $copy }”.
sync-restored-local =
    { $count ->
        [one] A file deleted here came back from the server. To delete it there too, switch on “Delete on the server what's deleted here” for this folder pair in the host form.
       *[other] { $count } files deleted here came back from the server. To delete them there too, switch on “Delete on the server what's deleted here” for this folder pair in the host form.
    }
sync-restored-remote =
    { $count ->
        [one] A file deleted on the server came back from here. To delete it here too, switch on “Delete here what's deleted on the server” for this folder pair in the host form.
       *[other] { $count } files deleted on the server came back from here. To delete them here too, switch on “Delete here what's deleted on the server” for this folder pair in the host form.
    }
sync-side-local = here
sync-side-remote = on the server

update-title = Terminaal { $version } is available
update-current = You have { $version }.
update-install = Update now
update-later = Later
update-skip = Skip this version
update-notes = What's new?
update-open-page = Open the release page
update-no-binary = This release has no ready-made program for this machine – the release page says how to install it.
update-installing = Downloading and checking Terminaal { $version } …
update-installed = Terminaal { $version } is installed
update-installed-hint = It runs from the next start.
update-ready = Terminaal { $version } is ready to install
update-ready-hint = The setup runs when Terminaal restarts – or when you close it.
update-restart = Restart now
update-restart-hint = Restarting ends the programs in your tabs; with “Restore last session” the tabs themselves come back.
update-not-writable = Terminaal can't write to { $dir } – most likely the package manager installed it, and then it updates it too.
update-not-writable-windows = Terminaal can't write to { $dir }. Install it with the setup from the release page, or keep it in a folder of your own.
update-failed = Update failed
update-retry = Try again
update-up-to-date = Terminaal { $version } is up to date.
update-check-failed = Checking for updates failed: { $err }
update-checking = Checking for updates …
update-restart-failed = Restart failed: { $err }
settings-updates = Updates
settings-update-check = Check for updates at start
settings-update-check-hint = Asks GitHub for the latest release; nothing is installed until you confirm. The check doesn't hold up the start.
settings-update-now = Check now
settings-update-version = Installed version: { $version }
