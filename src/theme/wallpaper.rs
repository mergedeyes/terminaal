//! COSMIC's wallpaper, and how bright it gets behind a see-through window
//! ([`Backdrop`]) -- so text over it can stay readable
//! (`render::palette::Palette::over_wallpaper`).
//!
//! cosmic-bg notes the picture every output shows in its state,
//! `$XDG_STATE_HOME/cosmic/com.system76.CosmicBackground/v1/wallpapers`,
//! and a slideshow rewrites that file with each new picture: [`watch`]
//! tells when, [`current`] reads it, [`measure`] looks at the pictures.
//! Where the window sits on the wallpaper, Wayland doesn't say -- so it's
//! the whole picture's brightest (darkest) parts that count.

#[cfg(unix)]
use std::ffi::CString;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use alacritty_terminal::vte::ansi::Rgb;

use super::cosmic::Value;

/// cosmic-bg's settings and state.
const COMPONENT: &str = "com.system76.CosmicBackground";

/// A picture this big is no wallpaper anyone has (and not worth reading).
const MAX_FILE: u64 = 256 * 1024 * 1024;

/// Pictures are shrunk to fit this many pixels a side before looking at
/// them: about what the compositor's blur leaves of the detail.
const THUMBNAIL: u32 = 64;

/// Which part of the picture counts: the brightest (darkest) this share.
const WORST_SHARE: f32 = 0.1;

/// What's behind a see-through window, sRGB: the wallpaper where it's
/// brightest and where it's darkest -- what washes out light text and dark
/// text respectively.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    pub bright: Rgb,
    pub dark: Rgb,
}

/// What an output shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Picture(PathBuf),
    /// A plain color, or a gradient's colors.
    Colors(Vec<Rgb>),
}

/// The folder of cosmic-bg's state, if there's a home to have it in.
fn folder() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").filter(|home| !home.is_empty()).map(|home| PathBuf::from(home).join(".local/state")))?;
    Some(state.join("cosmic").join(COMPONENT).join("v1"))
}

/// What the outputs show right now; nothing without COSMIC.
pub fn current() -> Vec<Source> {
    folder().and_then(|folder| std::fs::read_to_string(folder.join("wallpapers")).ok()).map(|text| parse(&text)).unwrap_or_default()
}

/// cosmic-bg's `wallpapers`: a list of `(output, source)`, the source
/// `Path("…")` or `Color(Single((r, g, b)))` / `Color(Gradient((colors:
/// [(r, g, b), …], radius: …)))` with channels from 0 to 1.
fn parse(text: &str) -> Vec<Source> {
    let Some(Value::Items(entries)) = Value::parse(text) else { return Vec::new() };
    entries
        .iter()
        .filter_map(|entry| match entry {
            Value::Items(parts) => parts.get(1),
            _ => None,
        })
        .filter_map(|source| match first_text(source) {
            Some(path) => Some(Source::Picture(PathBuf::from(path))),
            None => {
                let mut colors = Vec::new();
                collect_colors(source, &mut colors);
                (!colors.is_empty()).then_some(Source::Colors(colors))
            }
        })
        .collect()
}

fn first_text(value: &Value) -> Option<&str> {
    match value {
        Value::Text(text) => Some(text),
        Value::Items(items) => items.iter().find_map(first_text),
        Value::Fields(fields) => fields.iter().find_map(|(_, value)| first_text(value)),
        _ => None,
    }
}

/// Every `(r, g, b)` in `value`.
fn collect_colors(value: &Value, colors: &mut Vec<Rgb>) {
    match value {
        Value::Items(items) => match items.as_slice() {
            [Value::Number(r), Value::Number(g), Value::Number(b)] => {
                let channel = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                colors.push(Rgb { r: channel(*r), g: channel(*g), b: channel(*b) });
            }
            _ => items.iter().for_each(|item| collect_colors(item, colors)),
        },
        Value::Fields(fields) => fields.iter().for_each(|(_, value)| collect_colors(value, colors)),
        _ => {}
    }
}

/// How bright the outputs' wallpapers get, all of them together (which one
/// the window is on isn't known); `None` if none could be looked at.
pub fn measure(sources: &[Source]) -> Option<Backdrop> {
    let measured: Vec<Backdrop> = sources
        .iter()
        .filter_map(|source| match source {
            Source::Picture(path) => match picture(path) {
                Ok(backdrop) => Some(backdrop),
                Err(err) => {
                    log::warn!("can't look at the wallpaper {}: {err}", path.display());
                    None
                }
            },
            Source::Colors(colors) => extremes(colors.iter().copied()),
        })
        .collect();
    let bright = measured.iter().map(|backdrop| backdrop.bright).max_by(|a, b| luminance(*a).total_cmp(&luminance(*b)))?;
    let dark = measured.iter().map(|backdrop| backdrop.dark).min_by(|a, b| luminance(*a).total_cmp(&luminance(*b)))?;
    Some(Backdrop { bright, dark })
}

/// The brightest and darkest of a few colors.
fn extremes(colors: impl Iterator<Item = Rgb>) -> Option<Backdrop> {
    let colors: Vec<Rgb> = colors.collect();
    let bright = *colors.iter().max_by(|a, b| luminance(**a).total_cmp(&luminance(**b)))?;
    let dark = *colors.iter().min_by(|a, b| luminance(**a).total_cmp(&luminance(**b)))?;
    Some(Backdrop { bright, dark })
}

/// A picture's brightest and darkest tenth, shrunk like a blur would.
fn picture(path: &Path) -> Result<Backdrop, String> {
    let size = std::fs::metadata(path).map_err(|err| err.to_string())?.len();
    if size > MAX_FILE {
        return Err(format!("{size} bytes"));
    }
    let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
    // From memory: the decoders run as built in `image` (optimized in dev
    // builds too), not as instances in this crate.
    let image = image::load_from_memory(&bytes).map_err(|err| err.to_string())?;
    let small = image.thumbnail(THUMBNAIL, THUMBNAIL).to_rgb8();
    let pixels = small.pixels().map(|pixel| Rgb { r: pixel[0], g: pixel[1], b: pixel[2] });
    tails(pixels).ok_or_else(|| "no pixels".to_string())
}

/// The pixels at the brightest and darkest [`WORST_SHARE`].
fn tails(pixels: impl Iterator<Item = Rgb>) -> Option<Backdrop> {
    let mut pixels: Vec<(f32, Rgb)> = pixels.map(|pixel| (luminance(pixel), pixel)).collect();
    if pixels.is_empty() {
        return None;
    }
    pixels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let last = pixels.len() - 1;
    let at = |share: f32| pixels[(last as f32 * share).round() as usize].1;
    Some(Backdrop { bright: at(1.0 - WORST_SHARE), dark: at(WORST_SHARE) })
}

/// Rough luminance, for ordering only.
fn luminance(Rgb { r, g, b }: Rgb) -> f32 {
    0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
}

/// Call `changed` whenever another wallpaper comes up. Runs a thread
/// blocked on inotify; no thread without cosmic-bg's state to watch.
#[cfg(unix)]
pub fn watch(changed: impl Fn() + Send + 'static) {
    use super::cosmic::{drain, readable_within, SETTLE_MS};
    let Some(folder) = folder().filter(|folder| folder.is_dir()) else { return };
    let Ok(path) = CString::new(folder.as_os_str().as_bytes()) else { return };
    // SAFETY: plain syscalls; the descriptor belongs to the thread below
    // (or is closed right here when that can't start).
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    if fd < 0 {
        log::warn!("can't watch the wallpaper: {}", std::io::Error::last_os_error());
        return;
    }
    // cosmic-config replaces the file by renaming a new one over it.
    let mask = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE;
    if unsafe { libc::inotify_add_watch(fd, path.as_ptr(), mask) } < 0 {
        log::warn!("can't watch {}: {}", folder.display(), std::io::Error::last_os_error());
        unsafe { libc::close(fd) };
        return;
    }
    let thread = std::thread::Builder::new().name("cosmic-wallpaper".into()).spawn(move || {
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
            log::debug!("COSMIC wallpaper changed");
            changed();
        }
        log::warn!("stopped watching the wallpaper: {}", std::io::Error::last_os_error());
    });
    if let Err(err) = thread {
        log::warn!("can't watch the wallpaper: {err}");
        unsafe { libc::close(fd) };
    }
}

/// No COSMIC on Windows.
#[cfg(windows)]
pub fn watch(_changed: impl Fn() + Send + 'static) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_cosmic_bg_shows() {
        let text = r#"[
    ("eDP-1", Path("/home/me/Bilder/Wallpaper/lone-tree.jpg")),
    ("HDMI-A-1", Color(Single((1.0, 0.5, 0.0)))),
    ("DP-2", Color(Gradient((colors: [(0.0, 0.0, 0.0), (1.0, 1.0, 1.0)], radius: 270.0)))),
]
"#;
        assert_eq!(
            parse(text),
            [
                Source::Picture(PathBuf::from("/home/me/Bilder/Wallpaper/lone-tree.jpg")),
                Source::Colors(vec![Rgb { r: 255, g: 128, b: 0 }]),
                Source::Colors(vec![Rgb { r: 0, g: 0, b: 0 }, Rgb { r: 255, g: 255, b: 255 }]),
            ]
        );
        assert_eq!(parse("not ron"), []);
        assert_eq!(parse("[]"), []);
    }

    #[test]
    fn looks_at_the_brightest_and_darkest_tenth() {
        // A dark picture with a bright tenth (the moon), in a file like a
        // wallpaper.
        let dir = std::env::temp_dir().join(format!("terminaal-wallpaper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("night.png");
        let image = image::RgbImage::from_fn(200, 100, |x, _| if x < 30 { image::Rgb([250, 250, 240]) } else { image::Rgb([10, 12, 30]) });
        image.save(&path).unwrap();

        let backdrop = measure(&[Source::Picture(path.clone())]).unwrap();
        assert!(backdrop.bright.r > 200, "{backdrop:?}");
        assert!(backdrop.dark.r < 20, "{backdrop:?}");

        // Several outputs: the brightest of all, the darkest of all.
        let both = measure(&[Source::Picture(path), Source::Colors(vec![Rgb { r: 255, g: 255, b: 255 }])]).unwrap();
        assert_eq!(both.bright, Rgb { r: 255, g: 255, b: 255 });
        assert_eq!(both.dark, backdrop.dark);

        // What can't be read counts as nothing.
        assert_eq!(measure(&[Source::Picture(dir.join("gone.jpg"))]), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
