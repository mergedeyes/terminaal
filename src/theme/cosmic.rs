//! The "COSMIC" theme: colors taken from the COSMIC desktop's own theme,
//! following its dark/light mode. COSMIC keeps one RON file per key under
//! `~/.config/cosmic/com.system76.CosmicTheme.{Mode,Dark,Light}/vN/`, with
//! the system's defaults under `/usr/share/cosmic` for every key the user
//! never changed. The theme is at version 2 since COSMIC's first release
//! (colors as `"#RRGGBBAA"`); older systems only have version 1 (colors as
//! `(red: …)` structs), and a `v1` folder from back then stays around
//! after the update, no longer read. [`watch`] notices when the desktop's
//! theme changes.
//!
//! The console gets COSMIC's window background and text, its palette's
//! accent colors as the ANSI colors and its neutrals as black/white; the
//! chrome gets the "primary" container (as COSMIC's own navigation bars
//! do) and the accent color.
//!
//! [`header`] reads how COSMIC draws the buttons in a window's header bar
//! (`com.system76.CosmicTk` plus the theme), for the window buttons in the
//! tab bar.

#[cfg(unix)]
use std::ffi::CString;
use std::iter::Peekable;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::str::Chars;

use alacritty_terminal::vte::ansi::Rgb;

use super::{Source, TerminalColors, Theme, UiColors, mix};
use crate::i18n::t;

/// The theme's name in the list.
pub const NAME: &str = "COSMIC";

const MODE: &str = "com.system76.CosmicTheme.Mode";
const DARK: &str = "com.system76.CosmicTheme.Dark";
const LIGHT: &str = "com.system76.CosmicTheme.Light";
/// The toolkit's settings: header bar buttons and density, icon theme.
const TOOLKIT: &str = "com.system76.CosmicTk";
/// The versions of a component's settings Terminaal knows, newest first.
const VERSIONS: [&str; 2] = ["v2", "v1"];

/// A change to the theme usually touches many files at once; [`watch`]
/// waits until none has changed for this long.
#[cfg(unix)]
pub(super) const SETTLE_MS: i32 = 200;

/// Where COSMIC's config lives: the user's, then the system's defaults.
#[derive(Clone, Debug)]
pub struct Roots {
    user: Option<PathBuf>,
    system: Vec<PathBuf>,
}

impl Roots {
    /// `$XDG_CONFIG_HOME/cosmic` (or `~/.config/cosmic`), then `cosmic` in
    /// each of `$XDG_DATA_DIRS` (or `/usr/local/share`, `/usr/share`).
    pub fn system() -> Self {
        let user = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .map(|dir| dir.join("cosmic"));
        let data_dirs = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|dirs| !dirs.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".to_string());
        let system = data_dirs.split(':').filter(|dir| !dir.is_empty()).map(|dir| Path::new(dir).join("cosmic")).collect();
        Self { user, system }
    }

    /// One key's value: the user's if it's there and readable, else the
    /// system default -- both of the newest version there is of
    /// `component`, the one COSMIC reads.
    fn read(&self, component: &str, key: &str) -> Option<Value> {
        let version = self.version(component);
        self.user.iter().chain(&self.system).find_map(|root| {
            let text = std::fs::read_to_string(root.join(component).join(version).join(key)).ok()?;
            Value::parse(&text)
        })
    }

    /// The newest version of `component`'s settings, the user's or the
    /// system's.
    fn version(&self, component: &str) -> &'static str {
        VERSIONS
            .into_iter()
            .find(|version| self.user.iter().chain(&self.system).any(|root| root.join(component).join(version).is_dir()))
            .unwrap_or(VERSIONS[VERSIONS.len() - 1])
    }
}

/// The COSMIC theme as the desktop has it right now. `None` if there's no
/// COSMIC theme on this system; an error if there is one but it lacks
/// colors.
pub fn load(roots: &Roots) -> Option<Result<Theme, String>> {
    let dark = roots.read(MODE, "is_dark").and_then(|value| value.as_bool()).unwrap_or(true);
    let component = if dark { DARK } else { LIGHT };
    roots.read(component, "background")?;
    Some(build(roots, component).map_err(|key| t!("theme-missing-color", key = format!("{component}/v1/{key}"))))
}

/// The theme from `component`'s files; the error names what's missing.
fn build(roots: &Roots, component: &str) -> Result<Theme, String> {
    let read = |key: &str| roots.read(component, key).ok_or_else(|| key.to_string());
    let (background, primary, accent, palette) = (read("background")?, read("primary")?, read("accent")?, read("palette")?);
    let color = |value: &Value, file: &str, path: &str| value.rgba(path).map(|(rgb, _)| rgb).ok_or(format!("{file} → {path}"));
    let p = |name: &str| color(&palette, "palette", name);

    let bg = color(&background, "background", "base")?;
    let fg = color(&background, "background", "on")?;
    let (panel, panel_alpha) = primary.rgba("base").ok_or("primary → base")?;
    // Version 2 keeps frosted glass apart: how see-through the panels are
    // is in the transparent variant.
    let frosted = roots.read(component, "frosted_windows").and_then(|value| value.as_bool()).unwrap_or(false);
    let panel_alpha = match roots.read(component, "transparent_primary").and_then(|value| value.rgba("base")) {
        Some((_, alpha)) if frosted => alpha,
        _ => panel_alpha,
    };
    let panel_text = color(&primary, "primary", "on")?;
    let (divider, divider_alpha) = primary.rgba("divider").ok_or("primary → divider")?;
    let accent = color(&accent, "accent", "base")?;
    let optional = |key: &str| roots.read(component, key).and_then(|value| value.rgba("base")).map(|(rgb, _)| rgb);

    // Dark to light, whichever order the palette has them in.
    let mut neutrals = (0..=10).map(|i| p(&format!("neutral_{i}"))).collect::<Result<Vec<_>, _>>()?;
    neutrals.sort_by(|a, b| luminance(*a).total_cmp(&luminance(*b)));
    let white = Rgb { r: 255, g: 255, b: 255 };
    let normal = [
        neutrals[2],
        p("accent_red")?,
        p("accent_green")?,
        p("accent_yellow")?,
        p("accent_blue")?,
        p("accent_purple")?,
        p("ext_blue")?,
        neutrals[8],
    ];
    let bright = [
        neutrals[5],
        p("bright_red")?,
        p("bright_green")?,
        p("ext_yellow")?,
        mix(normal[4], white, 0.25),
        p("accent_pink")?,
        mix(normal[6], white, 0.25),
        neutrals[10],
    ];
    // Towards the background rather than black, so light themes dim too.
    let terminal = TerminalColors {
        foreground: fg,
        background: bg,
        bright_foreground: fg,
        dim_foreground: mix(fg, bg, 0.35),
        cursor: accent,
        selection: mix(bg, accent, 0.35),
        selection_text: None,
        search_match: (mix(bg, normal[3], 0.4), None),
        search_focus: (normal[3], Some(bg)),
        normal,
        bright,
        dim: normal.map(|c| mix(c, bg, 0.35)),
        // COSMIC's mid grey, the console's bright black, has 2.9:1 on its
        // dark backgrounds, and its accent colors were picked for the dark
        // ones: on a light background they wash out.
        min_contrast: super::READABLE,
    };
    let ui = UiColors {
        background: panel,
        row: color(&primary, "primary", "component.base")?,
        hover: color(&primary, "primary", "component.hover")?,
        selected: mix(panel, accent, 0.2),
        border: mix(panel, divider, divider_alpha),
        border_strong: color(&primary, "primary", "component.pressed")?,
        accent,
        text: panel_text,
        text_weak: mix(panel, panel_text, 0.6),
        error: optional("destructive").unwrap_or(bright[1]),
        success: optional("success").unwrap_or(bright[2]),
        input: bg,
        text_selection: mix(panel, accent, 0.4),
        // Below 1 with frosted glass on: how see-through COSMIC's own
        // panels are.
        opacity: Some(panel_alpha.clamp(0.0, 1.0)),
    };
    Ok(Theme { name: NAME.to_string(), source: Source::Cosmic, terminal, ui })
}

fn luminance(Rgb { r, g, b }: Rgb) -> f32 {
    0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
}

/// How COSMIC draws the window buttons of a header bar, as libcosmic's
/// `header_bar` does (checked against libcosmic `d922ac3`, the one in
/// cosmic-comp 1.6.0). Sizes are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    /// Settings → Desktop → Windows: "Show minimize button".
    pub minimize: bool,
    /// "Show maximize button".
    pub maximize: bool,
    /// Header bars in the compact density (`header_size`): less padding.
    pub compact: bool,
    /// The icon theme (Settings → Appearance → Icons).
    pub icon_theme: String,
    /// Gap between the buttons: the theme's `space_xxs`.
    pub spacing: f32,
    /// Corner radius of a button's background: the theme's `radius_xl`
    /// (160 = round, the default style).
    pub radius: f32,
    /// The theme's colors for them; with the theme "COSMIC" only, other
    /// themes bring their own.
    pub colors: Option<HeaderColors>,
}

impl Default for Header {
    /// libcosmic's defaults: everything shown, standard density, the
    /// "Cosmic" icons, round buttons.
    fn default() -> Self {
        Self {
            minimize: true,
            maximize: true,
            compact: false,
            icon_theme: "Cosmic".to_string(),
            spacing: 8.0,
            radius: 160.0,
            colors: None,
        }
    }
}

/// The colors of the window buttons, sRGB with alpha where COSMIC has one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeaderColors {
    /// Icons while the window has the focus: the accent text color.
    pub icon: Rgb,
    /// Icons while it hasn't: between text and background.
    pub icon_unfocused: Rgb,
    /// A button's background under the pointer.
    pub hover: (Rgb, f32),
    /// And while it's pressed.
    pub pressed: (Rgb, f32),
}

/// How COSMIC's header bars look right now. Anything missing or
/// unreadable keeps libcosmic's default -- COSMIC adds and moves keys
/// between versions, and an older one may lack what a newer one writes.
pub fn header(roots: &Roots) -> Header {
    let mut header = Header::default();
    let toolkit = |key: &str| roots.read(TOOLKIT, key);
    if let Some(show) = toolkit("show_minimize").and_then(|value| value.as_bool()) {
        header.minimize = show;
    }
    if let Some(show) = toolkit("show_maximize").and_then(|value| value.as_bool()) {
        header.maximize = show;
    }
    if let Some(Value::Ident(density)) = toolkit("header_size") {
        header.compact = density == "Compact";
    }
    let dark = roots.read(MODE, "is_dark").and_then(|value| value.as_bool()).unwrap_or(true);
    let component = if dark { DARK } else { LIGHT };
    let theme = |key: &str| roots.read(component, key);
    // Current COSMIC keeps the icon theme in the theme (its system
    // default included); before, in the toolkit's settings, where an old
    // value stays behind unread.
    let text = |value: Option<Value>| match value {
        Some(Value::Text(text)) if !text.is_empty() => Some(text),
        _ => None,
    };
    if let Some(icons) = text(theme("icon_theme")).or_else(|| text(toolkit("icon_theme"))) {
        header.icon_theme = icons;
    }
    if let Some(space) = theme("spacing").and_then(|value| value.get("space_xxs")?.as_number()) {
        header.spacing = space.max(0.0) as f32;
    }
    if let Some(radius) = theme("corner_radii").and_then(|value| match value.get("radius_xl")? {
        Value::Items(corners) => corners.first()?.as_number(),
        _ => None,
    }) {
        header.radius = radius.max(0.0) as f32;
    }
    header.colors = header_colors(roots, component);
    header
}

/// The window buttons' colors in `component`'s theme, as libcosmic picks
/// them: icons in the accent text color, or -- without the focus -- the
/// component text color halfway to the background; backgrounds from the
/// icon button's states.
fn header_colors(roots: &Roots, component: &str) -> Option<HeaderColors> {
    let theme = |key: &str| roots.read(component, key);
    // With frosted windows, libcosmic takes the see-through variant.
    let frosted = theme("frosted_windows").and_then(|value| value.as_bool()).unwrap_or(false);
    let background = frosted.then(|| theme("transparent_background")).flatten().or_else(|| theme("background"))?;
    let (base, _) = background.rgba("base")?;
    let (on, _) = background.rgba("component.on").or_else(|| background.rgba("on"))?;
    let icon_button = theme("icon_button")?;
    // `accent_text` is `None` unless the user picked one: then the accent.
    let icon = match theme("accent_text") {
        Some(Value::Items(items)) => items.first().and_then(Value::color),
        _ => None,
    }
    .or_else(|| theme("accent")?.rgba("base"))?
    .0;
    Some(HeaderColors {
        icon,
        icon_unfocused: mix(base, on, 0.5),
        hover: icon_button.rgba("hover")?,
        pressed: icon_button.rgba("pressed")?,
    })
}

/// Call `changed` whenever the desktop's theme (or its header bar
/// settings, [`header`]) changes. Runs a thread
/// blocked on inotify, so a quiet desktop costs nothing; `changed` comes
/// once a change has settled ([`SETTLE_MS`]). No thread without a COSMIC
/// theme folder to watch.
#[cfg(unix)]
pub fn watch(roots: &Roots, changed: impl Fn() + Send + 'static) {
    let Some(user) = &roots.user else { return };
    // Each version: the newest may appear only once the user changes
    // something; a new folder shows up in the component's.
    let dirs: Vec<PathBuf> = [MODE, DARK, LIGHT, TOOLKIT]
        .iter()
        .flat_map(|component| {
            let component = user.join(component);
            let versions = VERSIONS.map(|version| component.join(version));
            versions.into_iter().chain(std::iter::once(component))
        })
        .filter(|dir| dir.is_dir())
        .collect();
    if dirs.is_empty() {
        return;
    }
    // SAFETY: plain syscalls; the descriptor belongs to the thread below
    // (or is closed right here when that can't start).
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    if fd < 0 {
        log::warn!("can't watch the COSMIC theme: {}", std::io::Error::last_os_error());
        return;
    }
    // COSMIC replaces a file by renaming a new one over it.
    let mask = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE | libc::IN_DELETE;
    for dir in &dirs {
        let Ok(path) = CString::new(dir.as_os_str().as_bytes()) else { continue };
        if unsafe { libc::inotify_add_watch(fd, path.as_ptr(), mask) } < 0 {
            log::warn!("can't watch {}: {}", dir.display(), std::io::Error::last_os_error());
        }
    }
    let thread = std::thread::Builder::new().name("cosmic-theme".into()).spawn(move || {
        let mut events = [0u8; 4096];
        loop {
            if !readable_within(fd, -1) || !drain(fd, &mut events) {
                break;
            }
            while readable_within(fd, SETTLE_MS) {
                if !drain(fd, &mut events) {
                    return;
                }
            }
            log::debug!("COSMIC theme changed");
            changed();
        }
        log::warn!("stopped watching the COSMIC theme: {}", std::io::Error::last_os_error());
    });
    if let Err(err) = thread {
        log::warn!("can't watch the COSMIC theme: {err}");
        unsafe { libc::close(fd) };
    }
}

/// Whether `fd` has something to read within `ms` milliseconds (-1:
/// however long it takes).
#[cfg(unix)]
pub(super) fn readable_within(fd: libc::c_int, ms: libc::c_int) -> bool {
    let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    loop {
        match unsafe { libc::poll(&mut poll, 1, ms) } {
            n if n > 0 => return true,
            0 => return false,
            _ if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => continue,
            _ => return false,
        }
    }
}

/// Read (and drop) the pending inotify events; `false` if that failed.
#[cfg(unix)]
pub(super) fn drain(fd: libc::c_int, buf: &mut [u8]) -> bool {
    loop {
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n > 0 {
            return true;
        }
        if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        return false;
    }
}

/// No COSMIC on Windows.
#[cfg(windows)]
pub fn watch(_roots: &Roots, _changed: impl Fn() + Send + 'static) {}

/// Just enough of RON for COSMIC's theme files: structs (named or not),
/// tuples, lists, numbers, bools, strings and bare identifiers (`None`,
/// enum variants). `Some(x)` and named structs lose their name.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Number(f64),
    Bool(bool),
    Text(String),
    Ident(String),
    Fields(Vec<(String, Value)>),
    Items(Vec<Value>),
}

impl Value {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut parser = Parser { chars: text.chars().peekable() };
        let value = parser.value()?;
        parser.skip_blank();
        parser.chars.peek().is_none().then_some(value)
    }

    /// The value at a `.`-separated path of field names.
    fn get(&self, path: &str) -> Option<&Value> {
        path.split('.').try_fold(self, |value, key| match value {
            Value::Fields(fields) => fields.iter().find(|(name, _)| name == key).map(|(_, value)| value),
            _ => None,
        })
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(value) => Some(*value),
            _ => None,
        }
    }

    /// The `(red, green, blue, alpha)` struct at `path`: channels from 0 to
    /// 1, sRGB.
    fn rgba(&self, path: &str) -> Option<(Rgb, f32)> {
        self.get(path)?.color()
    }

    /// This value as a color: `"#RRGGBB[AA]"` or a `(red, green, blue,
    /// alpha)` struct.
    fn color(&self) -> Option<(Rgb, f32)> {
        if let Value::Text(text) = self {
            return hex_color(text);
        }
        let color = self;
        let channel = |key: &str| color.get(key)?.as_number();
        let byte = |key: &str| channel(key).map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8);
        let alpha = channel("alpha").unwrap_or(1.0).clamp(0.0, 1.0) as f32;
        Some((Rgb { r: byte("red")?, g: byte("green")?, b: byte("blue")? }, alpha))
    }
}

/// `#RRGGBB` or `#RRGGBBAA`.
fn hex_color(text: &str) -> Option<(Rgb, f32)> {
    let hex = text.strip_prefix('#')?;
    let byte = |at: usize| hex.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok());
    let alpha = match hex.len() {
        6 => 1.0,
        8 => f32::from(byte(6)?) / 255.0,
        _ => return None,
    };
    Some((Rgb { r: byte(0)?, g: byte(2)?, b: byte(4)? }, alpha))
}

struct Parser<'a> {
    chars: Peekable<Chars<'a>>,
}

impl Parser<'_> {
    /// Skip whitespace and `//` comments.
    fn skip_blank(&mut self) {
        loop {
            match self.chars.peek() {
                Some(c) if c.is_whitespace() => {
                    self.chars.next();
                }
                Some('/') => {
                    let mut ahead = self.chars.clone();
                    ahead.next();
                    if ahead.peek() != Some(&'/') {
                        return;
                    }
                    while self.chars.next().is_some_and(|c| c != '\n') {}
                }
                _ => return,
            }
        }
    }

    fn value(&mut self) -> Option<Value> {
        self.skip_blank();
        match *self.chars.peek()? {
            '(' => self.group(')'),
            '[' => self.group(']'),
            '"' => self.text(),
            c if c.is_ascii_digit() || matches!(c, '-' | '+' | '.') => self.number(),
            c if c.is_alphabetic() || c == '_' => {
                let ident = self.ident();
                match ident.as_str() {
                    "true" => Some(Value::Bool(true)),
                    "false" => Some(Value::Bool(false)),
                    _ => {
                        self.skip_blank();
                        if self.chars.peek() == Some(&'(') { self.group(')') } else { Some(Value::Ident(ident)) }
                    }
                }
            }
            _ => None,
        }
    }

    /// `(...)` or `[...]`: fields if it has `name: value` entries, items
    /// otherwise.
    fn group(&mut self, close: char) -> Option<Value> {
        self.chars.next();
        let (mut fields, mut items) = (Vec::new(), Vec::new());
        loop {
            self.skip_blank();
            if self.chars.peek() == Some(&close) {
                self.chars.next();
                break;
            }
            let checkpoint = self.chars.clone();
            let name = if close == ')' && self.chars.peek().is_some_and(|c| c.is_alphabetic() || *c == '_') {
                let name = self.ident();
                self.skip_blank();
                if self.chars.peek() == Some(&':') {
                    self.chars.next();
                    Some(name)
                } else {
                    self.chars = checkpoint;
                    None
                }
            } else {
                None
            };
            let value = self.value()?;
            match name {
                Some(name) => fields.push((name, value)),
                None => items.push(value),
            }
            self.skip_blank();
            match self.chars.next()? {
                ',' => {}
                c if c == close => break,
                _ => return None,
            }
        }
        Some(if fields.is_empty() { Value::Items(items) } else { Value::Fields(fields) })
    }

    fn ident(&mut self) -> String {
        let mut ident = String::new();
        while let Some(&c) = self.chars.peek().filter(|c| c.is_alphanumeric() || **c == '_') {
            ident.push(c);
            self.chars.next();
        }
        ident
    }

    fn number(&mut self) -> Option<Value> {
        let mut number = String::new();
        while let Some(&c) = self.chars.peek().filter(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E')) {
            number.push(c);
            self.chars.next();
        }
        number.parse().ok().map(Value::Number)
    }

    fn text(&mut self) -> Option<Value> {
        self.chars.next();
        let mut text = String::new();
        loop {
            match self.chars.next()? {
                '"' => return Some(Value::Text(text)),
                '\\' => text.push(self.chars.next()?),
                c => text.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(v: f32) -> String {
        format!("(red: {v}, green: {v}, blue: {v}, alpha: 1.0)")
    }

    fn container(base: f32, on: f32) -> String {
        format!(
            "(\n    base: {},\n    component: (base: {}, hover: {}, pressed: {}),\n    divider: (red: {on}, green: {on}, blue: {on}, alpha: 0.2),\n    on: {},\n)",
            color(base),
            color(base + 0.05),
            color(base + 0.1),
            color(base + 0.15),
            color(on)
        )
    }

    fn palette(neutrals_descending: bool) -> String {
        let mut fields = vec!["    name: \"test\"".to_string()];
        for i in 0..=10 {
            let v = if neutrals_descending { 1.0 - i as f32 / 10.0 } else { i as f32 / 10.0 };
            fields.push(format!("    neutral_{i}: {}", color(v)));
        }
        for (i, name) in [
            "accent_red", "accent_green", "accent_yellow", "accent_blue", "accent_purple", "accent_pink", "ext_blue",
            "ext_yellow", "bright_red", "bright_green",
        ]
        .iter()
        .enumerate()
        {
            fields.push(format!("    {name}: (red: 0.{i}, green: 0.5, blue: 0.9, alpha: 1.0)"));
        }
        format!("(\n{},\n)", fields.join(",\n"))
    }

    fn write(root: &Path, component: &str, key: &str, text: &str) {
        write_in(root, component, "v1", key, text);
    }

    fn write_in(root: &Path, component: &str, version: &str, key: &str, text: &str) {
        let dir = root.join(component).join(version);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(key), text).unwrap();
    }

    /// A container in version 2's format: hex colors.
    fn container_v2(base: &str, on: &str) -> String {
        format!(
            "(\n    base: \"{base}\",\n    component: (base: \"#45272AFF\", hover: \"#583D3FFF\", pressed: \"#6A5354FF\", on: \"#E0E0E0FF\"),\n    divider: \"#584244FF\",\n    on: \"{on}\",\n)"
        )
    }

    #[test]
    fn reads_hex_colors() {
        assert_eq!(hex_color("#2E1315FF"), Some((Rgb { r: 0x2e, g: 0x13, b: 0x15 }, 1.0)));
        assert_eq!(hex_color("#785A6033"), Some((Rgb { r: 0x78, g: 0x5a, b: 0x60 }, 0.2)));
        assert_eq!(hex_color("#A47694"), Some((Rgb { r: 0xa4, g: 0x76, b: 0x94 }, 1.0)));
        assert_eq!(hex_color("A47694"), None);
        assert_eq!(hex_color("#A4769"), None);
        assert_eq!(hex_color("#GG7694"), None);
    }

    #[test]
    fn the_newest_version_wins_over_one_left_behind() {
        let (user, system) = (temp("v2-user"), temp("v2-system"));
        // An old v1 from before the update, never read again.
        write(&user, DARK, "background", &container(0.15, 0.9));
        write(&user, DARK, "accent", &format!("(base: {})", color(0.5)));
        // The system's defaults and the user's current theme in v2.
        write_in(&system, DARK, "v2", "background", &container_v2("#000000FF", "#FFFFFFFF"));
        write_in(&system, DARK, "v2", "primary", &container_v2("#111111FF", "#FFFFFFFF"));
        write_in(&system, DARK, "v2", "accent", "(base: \"#63D0DFFF\")");
        // Either color format reads.
        write_in(&system, DARK, "v2", "palette", &palette(false));
        write_in(&user, DARK, "v2", "background", &container_v2("#2E1315FF", "#FFFFFFFF"));
        write_in(&user, DARK, "v2", "accent", "(base: \"#A47694FF\")");
        let roots = Roots { user: Some(user.clone()), system: vec![system.clone()] };

        let theme = load(&roots).unwrap().unwrap();
        assert_eq!(theme.terminal.background, Rgb { r: 0x2e, g: 0x13, b: 0x15 });
        assert_eq!(theme.ui.accent, Rgb { r: 0xa4, g: 0x76, b: 0x94 });
        // Not in the user's v2: the system's v2, not the user's old v1.
        assert_eq!(theme.ui.background, Rgb { r: 0x11, g: 0x11, b: 0x11 });
        assert_eq!(theme.ui.opacity, Some(1.0));
        // Frosted windows: the panels as see-through as the transparent
        // variant.
        write_in(&user, DARK, "v2", "transparent_primary", &container_v2("#1111117A", "#FFFFFFFF"));
        assert_eq!(load(&roots).unwrap().unwrap().ui.opacity, Some(1.0));
        write_in(&user, DARK, "v2", "frosted_windows", "true");
        assert_eq!(load(&roots).unwrap().unwrap().ui.opacity, Some(122.0 / 255.0));
        std::fs::remove_dir_all(&user).unwrap();
        std::fs::remove_dir_all(&system).unwrap();
    }

    #[test]
    fn header_follows_cosmic() {
        let (user, system) = (temp("header-user"), temp("header-system"));
        let roots = Roots { user: Some(user.clone()), system: vec![system.clone()] };
        // Nothing there: libcosmic's defaults.
        assert_eq!(header(&roots), Header::default());

        write(&user, TOOLKIT, "show_minimize", "false\n");
        write(&user, TOOLKIT, "header_size", "Compact\n");
        write(&user, TOOLKIT, "icon_theme", "\"breeze-dark\"\n");
        write_in(&user, DARK, "v2", "spacing", "(space_none: 4, space_xxxs: 8, space_xxs: 12, space_xs: 16)");
        write_in(&user, DARK, "v2", "corner_radii", "(radius_0: (0.0, 0.0, 0.0, 0.0), radius_xl: (8.0, 8.0, 8.0, 8.0))");
        let header = header(&roots);
        assert!(!header.minimize);
        assert!(header.maximize);
        assert!(header.compact);
        assert_eq!((header.spacing, header.radius), (12.0, 8.0));
        // Before COSMIC kept it in the theme: the toolkit's.
        assert_eq!(header.icon_theme, "breeze-dark");
        assert_eq!(header.colors, None);

        // Now in the theme, with a system default: that one, the toolkit's
        // is left over from before.
        write_in(&system, DARK, "v2", "icon_theme", "\"Cosmic\"");
        assert_eq!(crate::theme::cosmic::header(&roots).icon_theme, "Cosmic");
        write_in(&user, DARK, "v2", "icon_theme", "\"Papirus\"");
        assert_eq!(crate::theme::cosmic::header(&roots).icon_theme, "Papirus");

        // Colors: icons in the accent text color, or the accent without
        // one; unfocused halfway between component text and background.
        write_in(&user, DARK, "v2", "background", &container_v2("#000000FF", "#FFFFFFFF"));
        write_in(&user, DARK, "v2", "accent", "(base: \"#A47694FF\")");
        write_in(&user, DARK, "v2", "accent_text", "None");
        write_in(&user, DARK, "v2", "icon_button", "(base: \"#00000000\", hover: \"#785A6033\", pressed: \"#250E1480\")");
        let colors = crate::theme::cosmic::header(&roots).colors.unwrap();
        assert_eq!(colors.icon, Rgb { r: 0xa4, g: 0x76, b: 0x94 });
        assert_eq!(colors.icon_unfocused, mix(Rgb { r: 0, g: 0, b: 0 }, Rgb { r: 0xe0, g: 0xe0, b: 0xe0 }, 0.5));
        assert_eq!(colors.hover, (Rgb { r: 0x78, g: 0x5a, b: 0x60 }, 0.2));
        write_in(&user, DARK, "v2", "accent_text", "Some(\"#DAA8C8FF\")");
        assert_eq!(crate::theme::cosmic::header(&roots).colors.unwrap().icon, Rgb { r: 0xda, g: 0xa8, b: 0xc8 });
        std::fs::remove_dir_all(&user).unwrap();
        std::fs::remove_dir_all(&system).unwrap();
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("terminaal-cosmic-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn parses_cosmic_ron() {
        let text = "(
    base: (
        red: 0.3882353,
        green: 0.8156863,
        blue: 0.8745098,
        alpha: 0.85,
    ),
    // a comment
    list: [1, 2.5, -3e-1],
    name: \"cosmic-\\\"dark\\\"\",
    maybe: Some((red: 1.0, green: 0.0, blue: 0.0, alpha: 1.0)),
    nothing: None,
    flag: true,
)
";
        let value = Value::parse(text).unwrap();
        assert_eq!(value.rgba("base"), Some((Rgb { r: 99, g: 208, b: 223 }, 0.85)));
        assert_eq!(value.get("list"), Some(&Value::Items(vec![Value::Number(1.0), Value::Number(2.5), Value::Number(-0.3)])));
        assert_eq!(value.get("name"), Some(&Value::Text("cosmic-\"dark\"".into())));
        assert_eq!(value.get("nothing"), Some(&Value::Ident("None".into())));
        assert_eq!(value.get("flag").and_then(Value::as_bool), Some(true));
        assert_eq!(Value::parse("true\n"), Some(Value::Bool(true)));
        assert_eq!(Value::parse("(base: (red: 1.0"), None);
        assert_eq!(Value::parse("(a: 1) trailing"), None);
    }

    #[test]
    fn follows_the_mode_and_falls_back_to_system_defaults() {
        let (user, system) = (temp("user"), temp("system"));
        // The system has both variants; the user switched to light and
        // changed the accent there.
        for (component, bg, fg) in [(DARK, 0.1, 0.9), (LIGHT, 0.95, 0.2)] {
            write(&system, component, "background", &container(bg, fg));
            write(&system, component, "primary", &container(bg - 0.05, fg));
            write(&system, component, "accent", &format!("(base: {})", color(0.5)));
            write(&system, component, "palette", &palette(component == LIGHT));
        }
        write(&user, MODE, "is_dark", "false\n");
        write(&user, LIGHT, "accent", "(base: (red: 1.0, green: 0.0, blue: 0.0, alpha: 1.0))");
        let roots = Roots { user: Some(user.clone()), system: vec![system.clone()] };

        let theme = load(&roots).unwrap().unwrap();
        assert_eq!(theme.name, NAME);
        assert_eq!(theme.source, Source::Cosmic);
        assert!(!theme.ui.is_dark());
        assert_eq!(theme.ui.accent, Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(theme.terminal.background, Rgb { r: 242, g: 242, b: 242 });
        let [black, .., white] = theme.terminal.normal;
        assert!(luminance(black) < luminance(white), "{black:?} vs {white:?}");

        assert_eq!(theme.ui.opacity, Some(1.0));

        write(&user, MODE, "is_dark", "true\n");
        let theme = load(&roots).unwrap().unwrap();
        assert!(theme.ui.is_dark());
        assert_eq!(theme.ui.accent, Rgb { r: 128, g: 128, b: 128 });

        // Frosted glass: the panels keep COSMIC's alpha.
        let frosted = container(0.15, 0.8).replacen("alpha: 1.0", "alpha: 0.85", 1);
        write(&user, DARK, "primary", &frosted);
        assert_eq!(load(&roots).unwrap().unwrap().ui.opacity, Some(0.85));

        // Unreadable in the user's folder: the system's value counts.
        write(&user, DARK, "palette", "(broken");
        assert!(load(&roots).unwrap().is_ok());
        std::fs::remove_dir_all(&user).unwrap();
        std::fs::remove_dir_all(&system).unwrap();
    }

    #[test]
    fn missing_theme_or_colors() {
        let user = temp("missing");
        let roots = Roots { user: Some(user.clone()), system: Vec::new() };
        assert!(load(&roots).is_none());

        write(&user, DARK, "background", &container(0.1, 0.9));
        let err = load(&roots).unwrap().unwrap_err();
        assert!(err.contains("primary"), "{err}");
        write(&user, DARK, "primary", "(base: (red: 1.0))");
        write(&user, DARK, "accent", &format!("(base: {})", color(0.5)));
        write(&user, DARK, "palette", &palette(false));
        let err = load(&roots).unwrap().unwrap_err();
        assert!(err.contains("primary → base"), "{err}");
        std::fs::remove_dir_all(&user).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn watch_reports_a_changed_theme() {
        let user = temp("watch");
        write(&user, MODE, "is_dark", "true\n");
        let roots = Roots { user: Some(user.clone()), system: Vec::new() };
        let (tx, rx) = std::sync::mpsc::channel();
        watch(&roots, move || {
            let _ = tx.send(());
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        write(&user, MODE, "is_dark", "false\n");
        assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok());
        std::fs::remove_dir_all(&user).unwrap();
    }
}
