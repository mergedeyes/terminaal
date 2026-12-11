//! The console's color table.
//!
//! `alacritty_terminal`'s own `Term::colors` table (`term::color::Colors`)
//! starts out completely empty -- every one of its 269 slots is `None` --
//! and only gets filled in when the running program issues an OSC 4/10/11
//! (etc.) color-change escape sequence. Everything else has to come from a
//! palette we own and fall back to. This module is that palette: the
//! theme's 16 ANSI colors (`crate::theme`), the 6x6x6 color cube, the
//! 24-step grayscale ramp, and the special foreground/background/cursor/dim
//! slots -- indexed exactly the way `term::color::Colors` expects, so
//! resolving a cell's color is just "ask the terminal's overrides first,
//! then fall back to this table".

use std::sync::LazyLock;

use alacritty_terminal::term::color::Colors as TermColors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

use crate::theme::wallpaper::Backdrop;
use crate::theme::{TerminalColors, READABLE, READABLE_DIM};

/// Total number of color slots, mirrors `alacritty_terminal::term::color::COUNT`.
pub const COUNT: usize = 269;

/// Where the theme's dim colors go, black to white.
const DIM: [NamedColor; 8] = [
    NamedColor::DimBlack,
    NamedColor::DimRed,
    NamedColor::DimGreen,
    NamedColor::DimYellow,
    NamedColor::DimBlue,
    NamedColor::DimMagenta,
    NamedColor::DimCyan,
    NamedColor::DimWhite,
];

/// Convert an sRGB color (as stored in the palette, or written in CSS)
/// to the linear `[r, g, b, a]` that quads and the clear color need.
/// The surface is `Bgra8UnormSrgb`, so the GPU treats shader output as
/// linear and sRGB-encodes it on write -- passing sRGB values straight
/// through makes every color come out too light. (Text is unaffected:
/// glyphon does this conversion itself.)
pub fn to_linear(c: Rgb, alpha: f32) -> [f32; 4] {
    let ch = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    [ch(c.r), ch(c.g), ch(c.b), alpha]
}

/// sRGB channel to linear light, looked up: [`Palette::readable`] runs for
/// every cell.
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    })
});

fn linear(v: u8) -> f32 {
    LINEAR[usize::from(v)]
}

/// Linear light back to an sRGB channel, rounded `up` or down.
fn encode(l: f32, up: bool) -> u8 {
    let l = l.clamp(0.0, 1.0);
    let v = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    let v = v * 255.0;
    (if up { v.ceil() } else { v.floor() }).clamp(0.0, 255.0) as u8
}

/// Relative luminance, as WCAG defines it.
pub fn luminance(c: Rgb) -> f32 {
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

/// WCAG's contrast ratio of two luminances, 1 to 21.
pub fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Where the background is drawn see-through, how bright it comes out:
/// `background` at `opacity` over `behind`, blended as the compositor
/// does -- in sRGB, our buffer holding the background premultiplied.
fn over(background: Rgb, behind: Rgb, opacity: f32) -> f32 {
    let channel = |bg: u8, behind: u8| {
        let ours = f32::from(encode(linear(bg) * opacity, false)) / 255.0;
        let theirs = f32::from(behind) / 255.0;
        (((ours + theirs * (1.0 - opacity)) * 255.0).round().min(255.0)) as u8
    };
    luminance(Rgb { r: channel(background.r, behind.r), g: channel(background.g, behind.g), b: channel(background.b, behind.b) })
}

/// What text right on the console's background needs to stay readable
/// ([`Palette::readable`]).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Contrast {
    /// The theme's minimum ([`TerminalColors::min_contrast`]).
    floor: f32,
    /// Luminance of the theme's background.
    solid: f32,
    /// Luminance of what text is seen against: `solid`, or the background
    /// over the wallpaper.
    behind: f32,
    /// Whether `behind` is the wallpaper's doing: then text also keeps
    /// the contrast it has on the solid background, up to [`READABLE`].
    wallpaper: bool,
    /// Text gets lighter (on a dark background) or darker.
    lighten: bool,
}

impl Contrast {
    fn new(floor: f32, background: Rgb) -> Self {
        let solid = luminance(background);
        // Whichever of white and black stands out more from it.
        let lighten = contrast(1.0, solid) >= contrast(0.0, solid);
        Self { floor, solid, behind: solid, wallpaper: false, lighten }
    }

    fn apply(&self, c: Rgb, dim: bool) -> Rgb {
        let l = luminance(c);
        let cap = if dim { READABLE_DIM } else { READABLE };
        let floor = self.floor.min(cap);
        let wanted = if self.wallpaper { floor.max(cap.min(contrast(l, self.solid))) } else { floor };
        if wanted <= 1.0 || contrast(l, self.behind) >= wanted {
            return c;
        }
        // The theme's way, as long as that gets to dimmed text's contrast
        // at least: text turning dark on a dark theme when a bright
        // picture comes up is worse than a little short. Only nearly
        // see-through over a bright wallpaper (or a dark one, for a light
        // theme) does the other way win.
        let (white, black) = (contrast(1.0, self.behind), contrast(0.0, self.behind));
        let enough = wanted.min(READABLE_DIM);
        let lighten = match self.lighten {
            true => white >= enough || white >= black,
            false => !(black >= enough || black >= white),
        };
        // In linear light the luminance moves in step with the channels --
        // so how far is a matter of arithmetic. As far as it goes.
        let channels = [linear(c.r), linear(c.g), linear(c.b)];
        let mixed = if lighten {
            lighter(channels, l, wanted * (self.behind + 0.05) - 0.05)
        } else {
            let needed = (self.behind + 0.05) / wanted - 0.05;
            let t = if l > 0.0 { (1.0 - needed.max(0.0) / l).clamp(0.0, 1.0) } else { 0.0 };
            channels.map(|v| v * (1.0 - t))
        };
        let up = lighten;
        Rgb { r: encode(mixed[0], up), g: encode(mixed[1], up), b: encode(mixed[2], up) }
    }
}

/// `channels` (linear light, luminance `l`) brought up to luminance
/// `needed`, keeping their hue: scaled first, which keeps the ratio
/// between the channels and with it how colorful they are, and only once
/// the strongest is full mixed with white for the rest. Mixing with white
/// alone turned the colors of a muted palette grey (fastfetch's logo).
fn lighter(channels: [f32; 3], l: f32, needed: f32) -> [f32; 3] {
    if needed <= l {
        return channels;
    }
    let top = channels.into_iter().fold(0.0, f32::max);
    if top <= 0.0 {
        return channels.map(|_| needed.min(1.0));
    }
    // The luminance with the strongest channel full.
    let full = l / top;
    if needed <= full {
        return channels.map(|v| v * needed / l);
    }
    let t = ((needed - full) / (1.0 - full)).clamp(0.0, 1.0);
    channels.map(|v| {
        let v = v / top;
        v + (1.0 - v) * t
    })
}

#[derive(Clone, Copy)]
pub struct Palette {
    colors: [Rgb; COUNT],
    selection: Rgb,
    selection_text: Option<Rgb>,
    search_match: (Rgb, Option<Rgb>),
    search_focus: (Rgb, Option<Rgb>),
    /// The theme's minimum contrast for text on the background.
    floor: f32,
    /// `None` while there's nothing to lift.
    contrast: Option<Contrast>,
}

impl Palette {
    pub fn new(theme: &TerminalColors) -> Self {
        let mut colors = [Rgb::default(); COUNT];
        colors[..8].copy_from_slice(&theme.normal);
        colors[8..16].copy_from_slice(&theme.bright);

        // 6x6x6 color cube (indices 16..232), standard xterm-256 levels.
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let mut i = 16;
        for r in LEVELS {
            for g in LEVELS {
                for b in LEVELS {
                    colors[i] = Rgb { r, g, b };
                    i += 1;
                }
            }
        }

        // Grayscale ramp (indices 232..256).
        for step in 0..24u8 {
            let v = 8 + step * 10;
            colors[232 + step as usize] = Rgb { r: v, g: v, b: v };
        }

        colors[NamedColor::Foreground as usize] = theme.foreground;
        colors[NamedColor::Background as usize] = theme.background;
        colors[NamedColor::Cursor as usize] = theme.cursor;
        colors[NamedColor::BrightForeground as usize] = theme.bright_foreground;
        colors[NamedColor::DimForeground as usize] = theme.dim_foreground;
        for (slot, color) in DIM.into_iter().zip(theme.dim) {
            colors[slot as usize] = color;
        }

        let floor = theme.min_contrast;
        Self {
            colors,
            selection: theme.selection,
            selection_text: theme.selection_text,
            search_match: theme.search_match,
            search_focus: theme.search_focus,
            floor,
            contrast: (floor > 1.0).then(|| Contrast::new(floor, theme.background)),
        }
    }

    /// Text right on the background, drawn see-through at `opacity` over
    /// a wallpaper like `backdrop`, keeps the contrast it has on the solid
    /// background -- up to [`READABLE`] ([`READABLE_DIM`] dimmed), at least
    /// the theme's minimum. A dark theme's text is checked against the
    /// wallpaper's brightest parts, a light one's against its darkest.
    pub fn over_wallpaper(&mut self, backdrop: &Backdrop, opacity: f32) {
        let background = self.named(NamedColor::Background);
        let mut contrast = Contrast::new(self.floor, background);
        let behind = if contrast.lighten { backdrop.bright } else { backdrop.dark };
        contrast.behind = over(background, behind, opacity.clamp(0.0, 1.0));
        contrast.wallpaper = true;
        self.contrast = Some(contrast);
    }

    /// `color` as text right on the console's background: lifted (on a
    /// light theme: darkened) as far as it takes to stay readable, if the
    /// theme asks for that or a wallpaper shines through
    /// ([`Self::over_wallpaper`]). `dim` for dimmed text (SGR 2).
    pub fn readable(&self, color: Rgb, dim: bool) -> Rgb {
        match &self.contrast {
            Some(contrast) => contrast.apply(color, dim),
            None => color,
        }
    }

    pub fn get(&self, index: usize) -> Rgb {
        self.colors[index]
    }

    pub fn named(&self, color: NamedColor) -> Rgb {
        self.get(color as usize)
    }

    /// Background and text of selected cells; no text color keeps each
    /// cell's own.
    pub fn selection(&self) -> (Rgb, Option<Rgb>) {
        (self.selection, self.selection_text)
    }

    /// Background and text of a search match on screen; `focus` for the
    /// one in focus.
    pub fn search(&self, focus: bool) -> (Rgb, Option<Rgb>) {
        if focus { self.search_focus } else { self.search_match }
    }

    /// Resolve an `ansi::Color` to a concrete RGB value, preferring
    /// whatever the running program has overridden via escape sequences
    /// and falling back to this default palette otherwise.
    pub fn resolve(&self, color: Color, overrides: &TermColors) -> Rgb {
        match color {
            Color::Spec(rgb) => rgb,
            Color::Named(named) => overrides[named].unwrap_or_else(|| self.named(named)),
            Color::Indexed(idx) => overrides[idx as usize].unwrap_or_else(|| self.get(idx as usize)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgb = Rgb { r: 255, g: 255, b: 255 };
    /// COSMIC's mid grey, its bright black.
    const GREY: Rgb = Rgb { r: 0x63, g: 0x63, b: 0x63 };
    /// A dark COSMIC background.
    const DARK: Rgb = Rgb { r: 0x2e, g: 0x13, b: 0x15 };

    fn palette(background: Rgb, foreground: Rgb, min_contrast: f32) -> Palette {
        Palette::new(&TerminalColors {
            foreground,
            background,
            bright_foreground: foreground,
            dim_foreground: foreground,
            cursor: foreground,
            selection: foreground,
            selection_text: None,
            search_match: (foreground, None),
            search_focus: (foreground, None),
            normal: [foreground; 8],
            bright: [foreground; 8],
            dim: [foreground; 8],
            min_contrast,
        })
    }

    fn ratio(a: Rgb, b: Rgb) -> f32 {
        contrast(luminance(a), luminance(b))
    }

    #[test]
    fn contrast_is_wcag_s() {
        assert!((ratio(WHITE, Rgb::default()) - 21.0).abs() < 0.01);
        assert!((ratio(GREY, DARK) - 2.87).abs() < 0.02, "{}", ratio(GREY, DARK));
    }

    #[test]
    fn a_theme_s_own_colors_stay_without_a_minimum() {
        let palette = palette(DARK, WHITE, 1.0);
        assert_eq!(palette.readable(GREY, false), GREY);
        assert_eq!(palette.readable(DARK, true), DARK);
    }

    #[test]
    fn the_minimum_lifts_text_just_far_enough() {
        let palette = palette(DARK, WHITE, READABLE);
        let grey = palette.readable(GREY, false);
        assert!(ratio(grey, DARK) >= READABLE, "{grey:?}: {}", ratio(grey, DARK));
        assert!(ratio(grey, DARK) < READABLE + 0.2, "{grey:?}: {}", ratio(grey, DARK));
        // Still grey, only lighter.
        assert!(grey.r == grey.g && grey.g == grey.b && grey.r > GREY.r, "{grey:?}");
        // Dimmed text may step back further.
        let dim = palette.readable(GREY, true);
        assert!(ratio(dim, DARK) >= READABLE_DIM && ratio(dim, DARK) < READABLE, "{dim:?}");
        // What's readable already stays.
        assert_eq!(palette.readable(WHITE, false), WHITE);

        // On a light background text gets darker.
        let light = Rgb { r: 0xf0, g: 0xf0, b: 0xf0 };
        let palette = super::tests::palette(light, Rgb::default(), READABLE);
        let yellow = Rgb { r: 0xe0, g: 0xc0, b: 0x60 };
        let darker = palette.readable(yellow, false);
        assert!(ratio(darker, light) >= READABLE, "{darker:?}");
        assert!(luminance(darker) < luminance(yellow) && darker.r > darker.b, "{darker:?}");
    }

    #[test]
    fn a_bright_wallpaper_lifts_what_it_washes_out() {
        // A theme without a minimum, 60 % opaque over a white wallpaper.
        let mut palette = palette(DARK, WHITE, 1.0);
        let white_wall = Backdrop { bright: WHITE, dark: WHITE };
        palette.over_wallpaper(&white_wall, 0.6);
        let behind = palette.contrast.unwrap().behind;
        assert!(behind > luminance(DARK) * 5.0, "{behind}");
        // The grey keeps the contrast it has on the solid background.
        let grey = palette.readable(GREY, false);
        assert!(contrast(luminance(grey), behind) >= ratio(GREY, DARK), "{grey:?}");
        // White can't get any lighter.
        assert_eq!(palette.readable(WHITE, false), WHITE);

        // The COSMIC theme's minimum holds over the wallpaper too.
        let mut cosmic = super::tests::palette(DARK, WHITE, READABLE);
        cosmic.over_wallpaper(&white_wall, 0.7);
        let lifted = cosmic.readable(GREY, false);
        assert!(contrast(luminance(lifted), cosmic.contrast.unwrap().behind) >= READABLE, "{lifted:?}");

        // A dark wallpaper changes nothing.
        let mut night = super::tests::palette(DARK, WHITE, 1.0);
        night.over_wallpaper(&Backdrop { bright: Rgb { r: 20, g: 20, b: 40 }, dark: Rgb::default() }, 0.6);
        assert_eq!(night.readable(GREY, false), GREY);

        // Nearly see-through over white, the grey is readable for being
        // darker; white text can only get there by going dark too.
        let mut glass = super::tests::palette(DARK, WHITE, 1.0);
        glass.over_wallpaper(&white_wall, 0.2);
        assert_eq!(glass.readable(GREY, false), GREY);
        let white = glass.readable(WHITE, false);
        assert!(contrast(luminance(white), glass.contrast.unwrap().behind) >= READABLE, "{white:?}");
    }

    /// The share of each channel in linear light: what stays when a color
    /// only gets brighter.
    fn shares(c: Rgb) -> [f32; 3] {
        let channels = [linear(c.r), linear(c.g), linear(c.b)];
        let sum: f32 = channels.iter().sum();
        channels.map(|v| v / sum)
    }

    #[test]
    fn lifted_colors_keep_their_hue() {
        // A COSMIC palette generated from a wallpaper, 60 % opaque over a
        // pink one: the muted green, red and the bright green of
        // fastfetch's logo. Mixed with white they all came out grey.
        let mut palette = palette(DARK, WHITE, READABLE);
        palette.over_wallpaper(&Backdrop { bright: Rgb { r: 167, g: 71, b: 87 }, dark: Rgb { r: 8, g: 3, b: 33 } }, 0.6);
        let behind = palette.contrast.unwrap().behind;
        for color in [Rgb { r: 0x6a, g: 0x8c, b: 0x68 }, Rgb { r: 0xad, g: 0x74, b: 0x85 }, Rgb { r: 0x20, g: 0x98, b: 0x15 }] {
            let lifted = palette.readable(color, false);
            assert!(luminance(lifted) > luminance(color), "{color:?} → {lifted:?}");
            assert!(contrast(luminance(lifted), behind) >= READABLE - 0.05, "{color:?} → {lifted:?}");
            for (before, after) in shares(color).into_iter().zip(shares(lifted)) {
                assert!((before - after).abs() < 0.02, "{color:?} → {lifted:?}: {:?} vs {:?}", shares(color), shares(lifted));
            }
        }

        // Only past the brightest version of itself does a color turn
        // paler: then white makes up the rest.
        let blue = Rgb { r: 0x20, g: 0x30, b: 0xc0 };
        let lifted = palette.readable(blue, false);
        assert!(contrast(luminance(lifted), behind) >= READABLE - 0.05, "{lifted:?}");
        assert_eq!(lifted.b, 255, "{lifted:?}");
        assert!(lifted.r > blue.r && lifted.r < 200, "{lifted:?}");
    }
}

