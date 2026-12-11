//! Minimize, maximize and close at the right end of the tab bar, for a
//! window without the desktop's title bar ("integrated title bar"). They
//! look like the buttons of COSMIC's own header bars, which libcosmic
//! draws: 16 px symbolic icons from the icon theme, 8 px around them,
//! a background with the theme's corner radius under the pointer, icons
//! in the accent color while the window has the focus. What COSMIC lets
//! the user change (which buttons, density, icon theme, spacing, radius,
//! colors) comes from [`crate::theme::cosmic::header`].
//!
//! Like the tab bar: [`ButtonsLayout`] is pure geometry for drawing and
//! clicking alike, [`WindowButtons`] turns it into rounded quads and
//! icons -- glyphon custom glyphs, rasterized from the SVGs by
//! [`WindowButtons::rasterize`] in the same `prepare` as all other text,
//! so they land above every quad.

use alacritty_terminal::vte::ansi::Rgb;
use glyphon::{
    Buffer as TextBuffer, Color as TextColor, ContentType, CustomGlyph, Metrics, RasterizeCustomGlyphRequest,
    RasterizedCustomGlyph, TextArea, TextBounds,
};
use resvg::{tiny_skia, usvg};

use crate::icon_theme::IconThemes;
use crate::render::label::Rect;
use crate::render::palette::to_linear;
use crate::render::quad::QuadInstance;
use crate::render::text::TextRendererState;
use crate::theme::cosmic::{Header, HeaderColors};
use crate::theme::{UiColors, mix};

/// A button with its 8 px around the icon, logical pixels.
const BUTTON: f32 = 32.0;
/// The icon in it.
const ICON: f32 = 16.0;
/// Where the window can be resized from inside its edges, as libcosmic
/// does for its own windows.
pub const RESIZE_BORDER: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

impl WindowButton {
    const ALL: [WindowButton; 3] = [WindowButton::Minimize, WindowButton::Maximize, WindowButton::Close];

    /// The icon's name; maximize shows "restore" on a maximized window.
    fn icon(self, maximized: bool) -> &'static str {
        match self {
            WindowButton::Minimize => "window-minimize-symbolic",
            WindowButton::Maximize if maximized => "window-restore-symbolic",
            WindowButton::Maximize => "window-maximize-symbolic",
            WindowButton::Close => "window-close-symbolic",
        }
    }
}

/// libcosmic's padding around a header bar's content, logical pixels: top,
/// right, bottom. Without being maximized one pixel less where the
/// window's edge is.
fn padding(compact: bool, maximized: bool) -> (f32, f32, f32) {
    match (compact, maximized) {
        (true, true) => (4.0, 8.0, 4.0),
        (true, false) => (3.0, 7.0, 4.0),
        (false, true) => (8.0, 8.0, 8.0),
        (false, false) => (7.0, 7.0, 8.0),
    }
}

/// How tall COSMIC's header bars are -- the least the tab bar takes with
/// the buttons in it, physical pixels.
pub fn header_height(header: &Header, maximized: bool, scale: f32) -> f32 {
    let (top, _, bottom) = padding(header.compact, maximized);
    ((BUTTON + top + bottom) * scale).round()
}

/// Where the buttons are, physical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ButtonsLayout {
    pub buttons: Vec<(WindowButton, Rect)>,
    /// Where the tab bar's own content has to end: left of the first
    /// button, one gap before it.
    pub left: f32,
}

impl ButtonsLayout {
    /// The buttons `header` shows, at the right end of a bar `height`
    /// high and `right` wide.
    pub fn compute(header: &Header, maximized: bool, height: f32, right: f32, scale: f32) -> Self {
        let (top, right_pad, bottom) = padding(header.compact, maximized);
        let size = (BUTTON * scale).round();
        let gap = (header.spacing * scale).round();
        // Centered in the space between the paddings, which is a button
        // high in a bar exactly as tall as COSMIC's.
        let room = height - (top + bottom) * scale;
        let y = (top * scale + ((room - size) * 0.5).max(0.0)).round();
        let mut x = (right - right_pad * scale).round();
        let mut buttons = Vec::new();
        for button in WindowButton::ALL.into_iter().rev() {
            let shown = match button {
                WindowButton::Minimize => header.minimize,
                WindowButton::Maximize => header.maximize,
                WindowButton::Close => true,
            };
            if !shown {
                continue;
            }
            if !buttons.is_empty() {
                x -= gap;
            }
            x -= size;
            buttons.push((button, Rect { x, y, w: size, h: size }));
        }
        buttons.reverse();
        Self { buttons, left: x - gap }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<WindowButton> {
        self.buttons.iter().find(|(_, rect)| rect.contains(x, y)).map(|(button, _)| *button)
    }
}

/// One button's state this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonsState {
    pub hovered: Option<WindowButton>,
    /// Held down; drawn pressed while the pointer is still on it.
    pub pressed: Option<WindowButton>,
    /// The window has the keyboard: icons in the accent color.
    pub focused: bool,
    pub maximized: bool,
}

/// An icon, parsed once, drawn at whatever size the scale asks for.
struct Icon {
    name: &'static str,
    tree: Option<usvg::Tree>,
}

/// Draw-side state: what COSMIC says, colors, icons and this frame's
/// glyphs.
pub struct WindowButtons {
    header: Header,
    colors: HeaderColors,
    icons: Vec<Icon>,
    /// Bumped whenever the icons are loaded anew: part of the glyph IDs,
    /// so glyphon's cache never hands out an old theme's icon.
    generation: u16,
    /// glyphon draws custom glyphs as part of a text area, which needs a
    /// buffer -- an empty one.
    buffer: TextBuffer,
    glyphs: Vec<CustomGlyph>,
    bounds: Rect,
}

impl WindowButtons {
    pub fn new(text: &mut TextRendererState) -> Self {
        let buffer = TextBuffer::new(&mut text.font_system, Metrics::new(1.0, 1.0));
        let black = Rgb { r: 0, g: 0, b: 0 };
        Self {
            header: Header::default(),
            colors: HeaderColors { icon: black, icon_unfocused: black, hover: (black, 0.0), pressed: (black, 0.0) },
            icons: Vec::new(),
            generation: 0,
            buffer,
            glyphs: Vec::new(),
            bounds: Rect::default(),
        }
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Take what COSMIC says now; the icons come from `icons` anew when
    /// its icon theme changed.
    pub fn set_header(&mut self, header: Header, icons: &IconThemes) {
        if self.icons.is_empty() || header.icon_theme != self.header.icon_theme {
            let names = [
                WindowButton::Minimize.icon(false),
                WindowButton::Maximize.icon(false),
                WindowButton::Maximize.icon(true),
                WindowButton::Close.icon(false),
            ];
            self.icons = names.iter().map(|name| Icon { name, tree: load(icons, name, &header.icon_theme) }).collect();
            self.generation = (self.generation + 1) % (u16::MAX / 8);
        }
        self.header = header;
    }

    /// The colors: COSMIC's own with the theme "COSMIC", else the same
    /// rules on the theme's `ui` colors, as the tab bar shows them.
    pub fn set_colors(&mut self, cosmic_theme: bool, ui: &UiColors, ui_opacity: f32) {
        self.colors = match self.header.colors {
            Some(colors) if cosmic_theme => colors,
            _ => {
                let c = ui.see_through(ui_opacity);
                HeaderColors {
                    icon: c.accent,
                    icon_unfocused: mix(c.background, c.text, 0.5),
                    hover: (c.hover, 1.0),
                    pressed: (c.border_strong, 1.0),
                }
            }
        };
    }

    /// No buttons this frame.
    pub fn clear(&mut self) {
        self.glyphs.clear();
    }

    /// Append the buttons' backgrounds to `quads` and set up their icons
    /// for [`WindowButtons::text_area`].
    pub fn build(&mut self, layout: &ButtonsLayout, bar: Rect, state: ButtonsState, scale: f32, quads: &mut Vec<QuadInstance>) {
        self.glyphs.clear();
        self.bounds = bar;
        let radius = self.header.radius * scale;
        let icon = (ICON * scale).round();
        let color = if state.focused { self.colors.icon } else { self.colors.icon_unfocused };
        for &(button, rect) in &layout.buttons {
            let background = match (state.pressed, state.hovered) {
                (Some(pressed), Some(hovered)) if pressed == button && hovered == button => Some(self.colors.pressed),
                (None, Some(hovered)) if hovered == button => Some(self.colors.hover),
                _ => None,
            };
            if let Some((rgb, alpha)) = background.filter(|(_, alpha)| *alpha > 0.0) {
                quads.push(QuadInstance {
                    offset: [rect.x, rect.y],
                    size: [rect.w, rect.h],
                    color: to_linear(rgb, alpha),
                    radius,
                });
            }
            let name = button.icon(state.maximized);
            let Some(index) = self.icons.iter().position(|icon| icon.name == name) else { continue };
            self.glyphs.push(CustomGlyph {
                id: self.generation * 8 + index as u16,
                left: (rect.x + (rect.w - icon) * 0.5).round(),
                top: (rect.y + (rect.h - icon) * 0.5).round(),
                width: icon,
                height: icon,
                color: Some(TextColor::rgb(color.r, color.g, color.b)),
                snap_to_physical_pixel: true,
                metadata: 0,
            });
        }
    }

    /// The icons built by the last [`WindowButtons::build`], for glyphon.
    pub fn text_area(&self) -> Option<TextArea<'_>> {
        (!self.glyphs.is_empty()).then(|| TextArea {
            buffer: &self.buffer,
            left: 0.0,
            top: 0.0,
            scale: 1.0,
            bounds: TextBounds {
                left: self.bounds.x.floor() as i32,
                top: self.bounds.y.floor() as i32,
                right: (self.bounds.x + self.bounds.w).ceil() as i32,
                bottom: (self.bounds.y + self.bounds.h).ceil() as i32,
            },
            default_color: TextColor::rgb(0, 0, 0),
            custom_glyphs: &self.glyphs,
        })
    }

    /// An icon at the size glyphon asks for: a mask, colored by glyphon --
    /// symbolic icons are single-colored, as libcosmic tints them.
    pub fn rasterize(&self, request: RasterizeCustomGlyphRequest) -> Option<RasterizedCustomGlyph> {
        if request.id / 8 != self.generation {
            return None;
        }
        let icon = self.icons.get(usize::from(request.id % 8))?;
        let data = render_mask(icon.tree.as_ref().unwrap_or(fallback(icon.name)?), request.width, request.height)?;
        Some(RasterizedCustomGlyph { data, content_type: ContentType::Mask })
    }
}

/// The icon file for `name` as COSMIC would pick it, if it's an SVG that
/// parses.
fn load(icons: &IconThemes, name: &str, theme: &str) -> Option<usvg::Tree> {
    let path = icons.find(name, theme);
    log::debug!("window button icon {name} from {theme}: {path:?}");
    let path = path.filter(|path| path.extension().is_some_and(|ext| ext == "svg"))?;
    let data = std::fs::read(&path).ok()?;
    usvg::Tree::from_data(&data, &usvg::Options::default())
        .inspect_err(|err| log::warn!("can't read the icon {}: {err}", path.display()))
        .ok()
}

/// Our own icons, for when the icon themes have none.
fn fallback(name: &str) -> Option<&'static usvg::Tree> {
    use std::sync::OnceLock;
    static TREES: OnceLock<Vec<(&'static str, usvg::Tree)>> = OnceLock::new();
    let trees = TREES.get_or_init(|| {
        const ICONS: [(&str, &str); 4] = [
            ("window-minimize-symbolic", r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="4" y="10" width="8" height="2" rx="1"/></svg>"#),
            (
                "window-maximize-symbolic",
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="4" y="4" width="8" height="8" rx="1" fill="none" stroke="black" stroke-width="2"/></svg>"#,
            ),
            (
                "window-restore-symbolic",
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="3" y="6" width="7" height="7" rx="1" fill="none" stroke="black" stroke-width="2"/><path d="M6 3h7v7" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#,
            ),
            (
                "window-close-symbolic",
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><path d="M5 5l6 6M11 5l-6 6" stroke="black" stroke-width="2" stroke-linecap="round"/></svg>"#,
            ),
        ];
        ICONS
            .iter()
            .filter_map(|(name, svg)| Some((*name, usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?)))
            .collect()
    });
    trees.iter().find(|(icon, _)| *icon == name).map(|(_, tree)| tree)
}

/// `tree` scaled into `width` × `height` (centered, keeping its
/// proportions), as one coverage byte per pixel.
fn render_mask(tree: &usvg::Tree, width: u16, height: u16) -> Option<Vec<u8>> {
    let mut pixmap = tiny_skia::Pixmap::new(u32::from(width), u32::from(height))?;
    let size = tree.size();
    let scale = (f32::from(width) / size.width()).min(f32::from(height) / size.height());
    let (dx, dy) = ((f32::from(width) - size.width() * scale) * 0.5, (f32::from(height) - size.height() * scale) * 0.5);
    resvg::render(tree, tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy), &mut pixmap.as_mut());
    Some(pixmap.data().as_chunks::<4>().0.iter().map(|pixel| pixel[3]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(minimize: bool, maximize: bool, compact: bool) -> Header {
        Header { minimize, maximize, compact, spacing: 8.0, ..Header::default() }
    }

    #[test]
    fn buttons_sit_where_cosmic_puts_them() {
        // Standard density, not maximized: 7 px right, 7 above, 8 below,
        // 32 px buttons 8 apart.
        let layout = ButtonsLayout::compute(&header(true, true, false), false, 47.0, 1000.0, 1.0);
        let rects: Vec<_> = layout.buttons.iter().map(|(button, rect)| (*button, rect.x, rect.y, rect.w)).collect();
        assert_eq!(rects, [
            (WindowButton::Minimize, 881.0, 7.0, 32.0),
            (WindowButton::Maximize, 921.0, 7.0, 32.0),
            (WindowButton::Close, 961.0, 7.0, 32.0),
        ]);
        assert_eq!(layout.left, 873.0);
        assert_eq!(layout.hit_test(965.0, 10.0), Some(WindowButton::Close));
        assert_eq!(layout.hit_test(917.0, 10.0), None);
        assert_eq!(layout.hit_test(965.0, 3.0), None);
        assert_eq!(header_height(&header(true, true, false), false, 1.0), 47.0);
        assert_eq!(header_height(&header(true, true, false), true, 1.0), 48.0);
        assert_eq!(header_height(&header(true, true, true), false, 1.0), 39.0);
    }

    #[test]
    fn hidden_buttons_leave_no_gap() {
        let layout = ButtonsLayout::compute(&header(false, true, false), true, 48.0, 1000.0, 2.0);
        let buttons: Vec<_> = layout.buttons.iter().map(|(button, rect)| (*button, rect.x)).collect();
        // Maximized: 8 px right, at scale 2.
        assert_eq!(buttons, [(WindowButton::Maximize, 984.0 - 64.0 - 16.0 - 64.0), (WindowButton::Close, 984.0 - 64.0)]);
        let only_close = ButtonsLayout::compute(&header(false, false, false), false, 47.0, 500.0, 1.0);
        assert_eq!(only_close.buttons.len(), 1);
    }

    #[test]
    fn a_taller_bar_centers_them() {
        let layout = ButtonsLayout::compute(&header(true, true, false), false, 61.0, 1000.0, 1.0);
        // 7 above, 8 below: 46 px of room for 32.
        assert_eq!(layout.buttons[0].1.y, 14.0);
    }

    #[test]
    fn the_own_icons_draw() {
        for button in WindowButton::ALL {
            for maximized in [false, true] {
                let tree = fallback(button.icon(maximized)).expect("built-in icon");
                let mask = render_mask(tree, 16, 16).unwrap();
                assert_eq!(mask.len(), 256);
                assert!(mask.iter().any(|&a| a > 200), "{} draws nothing", button.icon(maximized));
            }
        }
    }
}
