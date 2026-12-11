# Appearance

Everything here is under **Settings → Appearance** and applies immediately.

## Themes

A theme colors the console and the interface (sidebar, tab bar, settings)
together.

**Built in:** Terminaal (the default), Catppuccin Mocha, Dracula, Gruvbox Dark,
Nord, Solarized Dark, Solarized Light.

**Your own:** TOML files in `~/.config/terminaal/themes/`, in Alacritty's color
format, optionally with a `[ui]` table for the interface. The name is the file
name, or `name = "…"` inside; one named like a built-in theme replaces it. After
editing, click **Reload**. Errors in a file show under the theme list.

The full format, step by step: [Make your own theme](../tutorials/05-make-your-own-theme.md).

A saved SSH host can have a theme of its own for its terminals, and a warning
color for its tabs: **Advanced → Look** in the host form, see
[SSH hosts](ssh-hosts.md#look).

Summary of what a theme file can contain:

| Table | Keys | Required |
| --- | --- | --- |
| `[colors.primary]` | `background`, `foreground`, `bright_foreground`, `dim_foreground` | background, foreground |
| `[colors.normal]` | `black` `red` `green` `yellow` `blue` `magenta` `cyan` `white` | all eight |
| `[colors.bright]`, `[colors.dim]` | same eight | no |
| `[colors.cursor]` | `cursor` | no |
| `[colors.selection]` | `background`, `text` | no |
| `[colors.search.matches]`, `[colors.search.focused_match]` | `background`, `foreground` | no |
| `[ui]` | `accent` `background` `row` `hover` `selected` `border` `border_strong` `text` `text_weak` `error` `success` `input` `text_selection`, and `opacity` (0–1, how opaque the panels are in a see-through window) | no |

Colors are `#rrggbb`, `#rgb` or `0xrrggbb`. Alacritty's `CellForeground` /
`CellBackground` values count as "not set", and unknown keys are ignored – so
Alacritty theme files load as they are.

## COSMIC

On the COSMIC desktop there's a **COSMIC** theme built from your desktop theme:

- Background and text from COSMIC's background colors, the ANSI colors from its
  palette, the cursor in your accent color
- Text kept readable on that background: COSMIC's palette wasn't made for a
  console – its grey (what programs use for secondary text) has too little
  contrast on the dark backgrounds, its colors wash out on the light ones. Text
  right on the background gets lighter (on a light theme darker) until it
  reaches 4.5:1, dimmed text 3:1. Text on a background of its own – a selected
  row, a status bar – keeps the colors the program chose
- The interface like COSMIC's own panels – with frosted glass on, as see-through
  as they are
- Follows changes live – switching between light and dark, a new accent color –
  without restarting
- With [window buttons in the tab bar](#window-buttons-in-the-tab-bar), the
  buttons in COSMIC's own colors

It doesn't copy COSMIC's "frosted" window look; use translucency below for that.

## Windows

On Windows there's a **Windows** theme instead: Windows' light or dark app mode
with its accent color, live when you change them, the console in Windows
Terminal's colors. The title bar follows whichever theme you pick – dark or
light. More in [Terminaal on Windows](windows.md#the-look).

## Translucency

- **Opacity** (0.2–1): below 1, the terminal background, tab bar, sidebar and
  settings become see-through. Text, lines, colored cells and popups stay solid.
- **Interface opacity**: how see-through the tab bar, sidebar and settings are –
  never more than the terminal. Text sits on them, and a bright wallpaper behind
  a dark theme's grey text leaves little to read, so by default they stay at 85 %
  (the COSMIC theme: whatever COSMIC's own panels use, a theme file: `[ui]
  opacity`). **Theme default** goes back to that. The lower it is, the more the
  interface text moves towards white (black for light themes).
- **Blur what's behind (frosted)**: blurs the desktop behind the window. Works on
  COSMIC and other compositors with `ext-background-effect`, and on KDE. On
  Windows it's Acrylic: Windows 11 22H2 or newer, a graphics card, and Windows'
  transparency effects on.
- **Adjust colors to the wallpaper** (Linux, on by default): behind a
  see-through window, a bright wallpaper makes the background lighter, and grey
  or colored text fades into it. With this on, Terminaal looks at COSMIC's
  wallpaper – again whenever it changes, a slideshow too – and makes text right
  on the background lighter (with a light theme darker) where it would fall
  below 4.5:1 (dimmed text 3:1), or below what it has on the solid background
  if that's less. Where the window sits isn't known, so the wallpaper's
  brightest tenth counts. Colored text keeps its color and only gets brighter;
  it turns paler only once it can't get any brighter. On a very bright picture,
  grey text can end up nearly white. Text on a background of its own isn't
  touched; other desktops don't say what their wallpaper is.

On Linux translucency needs **Wayland**. On X11 the window stays opaque, and the
settings say so. On Windows it works everywhere.

## Fonts

- **Console:** any installed monospace family. The tab bar uses it too. Default:
  Noto Sans Mono.
- **Menus:** any installed family, for the sidebar and settings.
- **Font size** and **line height** apply live. <kbd>Ctrl</kbd>+<kbd>+</kbd> /
  <kbd>-</kbd> / <kbd>0</kbd> zoom temporarily without changing the setting.

A font that's no longer installed falls back to the default; the list marks it
"(not installed)".

## Window

- **Padding** around the terminal grid (0–40 px)
- **Sidebar width** – applies when you let go of the slider
- **Show tab bar**
- **Window buttons in the tab bar** – see below
- **Cursor:** blinking on/off and interval

Window size at start, showing the sidebar at start and the start-up animation are
under **Settings → General** and apply at the next start. **Use current** takes
the window's current size.

## Window buttons in the tab bar

On Linux, **Settings → Appearance → Window buttons in the tab bar** drops the
desktop's title bar and puts minimize, maximize and close at the right end of the
tab bar instead – one bar less, and nothing that only repeats the tab's title.
It needs the tab bar, and applies immediately.

The buttons follow COSMIC's settings the way COSMIC's own apps draw them: which
buttons are shown (**Window controls** under **Settings → Desktop → Window
management** there), the interface density, the icon theme, spacing and
rounding – and with the **COSMIC** theme its colors too. With any other theme the
colors come from that theme; on other desktops the buttons look like COSMIC's
defaults.

Without the title bar:

- **Move** the window by dragging the empty part of the tab bar, right of the
  tabs
- **Double-click** it to maximize or restore
- **Right-click** it for the desktop's window menu
- **Resize** at the window's edges and corners (8 px wide, inside the window)

The area above the sidebar doesn't move the window. If something goes wrong,
turn the option off, or set `integrated_title_bar = false` in `config.toml`.
