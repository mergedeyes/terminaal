//! The settings tab (⚙ in the sidebar, Ctrl+,): every option in
//! config.toml, on pages by topic -- general, appearance, terminal, shell
//! and keyboard shortcuts.
//!
//! Changes apply right away -- sliders already while being dragged, but
//! they're only written to the config once let go. Both are `app.rs`'s job
//! ([`SidebarAction::ChangeSetting`]); this only lays out the widgets. So
//! is recording a shortcut: the page marks which action waits for a key
//! ([`SettingsPanel::recording`]), and `app.rs` catches the next one.

use std::ops::RangeInclusive;

use egui::emath::Numeric;
use egui::{
    Align, Button, CornerRadius, DragValue, Frame, Label, Layout, Margin, Rect, Response, RichText, ScrollArea, Sense,
    Stroke, TextStyle, Ui, WidgetText, pos2, vec2,
};

use crate::commands::{self, Family};
use crate::config::{self, ClipboardRead, Config, FontSlot, Setting};
use crate::i18n::{Language, t};
use crate::render::text::FontFamilies;
use crate::shells::InstalledShell;
use crate::shortcuts::{Action, Group, KeyCombo, Keymap};
use crate::theme::{Source, Theme, Themes};
use crate::ui::sidebar::SidebarAction;
use crate::ui::theme;
use crate::ui::widgets::{Status, tilde, weak};

/// Fixed rather than stretching across the whole tab.
const SLIDER_WIDTH: f32 = 200.0;
/// Room for a long font name in its dropdown.
const COMBO_WIDTH: f32 = 260.0;
/// The page gets no wider: explanations wrap beside their settings
/// instead of running across a wide window.
const MAX_WIDTH: f32 = 760.0;
/// Below this a card puts a setting's control under its name rather than
/// beside it -- unless it's a switch, which needs little room.
const SIDE_BY_SIDE: f32 = 440.0;
const SWITCH_BESIDE: f32 = 220.0;
/// Above each section's heading.
const SECTION_GAP: f32 = 22.0;
const HEADING_SIZE: f32 = 16.0;
/// Explanations below a setting's name.
const HINT_SIZE: f32 = 12.0;
/// Above and below the line between two rows of a card.
const ROW_GAP: f32 = 9.0;

/// What the pages show, lent by `app.rs` for one pass.
pub struct SettingsView<'a> {
    pub config: &'a Config,
    pub shells: &'a [InstalledShell],
    /// The default shell.
    pub default: &'a InstalledShell,
    /// The window's current size in logical pixels.
    pub window_size: [f64; 2],
    pub keymap: &'a Keymap,
    pub themes: &'a Themes,
    /// The theme in use.
    pub theme: &'a Theme,
    /// Installed font families.
    pub fonts: &'a FontFamilies,
    /// The console font when none is chosen.
    pub default_font: &'a str,
    pub transparency: Transparency,
}

/// What driver and window system allow for a see-through window.
#[derive(Clone, Copy, Debug, Default)]
pub struct Transparency {
    /// The window can be see-through at all.
    pub supported: bool,
    /// The compositor blurs behind it (ext-background-effect).
    pub blur: bool,
    /// X11: see-through only from the next start.
    pub x11: bool,
    /// Windows' transparency effects are off: no blur.
    pub effects_off: bool,
    /// Drawn without graphics acceleration.
    pub software: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Page {
    #[default]
    General,
    Appearance,
    Terminal,
    Shell,
    Shortcuts,
}

impl Page {
    const ALL: [Page; 5] = [Page::General, Page::Appearance, Page::Terminal, Page::Shell, Page::Shortcuts];

    fn label(self) -> String {
        match self {
            Page::General => t!("settings-page-general"),
            Page::Appearance => t!("settings-appearance"),
            Page::Terminal => t!("settings-page-terminal"),
            Page::Shell => t!("settings-page-shell"),
            Page::Shortcuts => t!("settings-page-shortcuts"),
        }
    }
}

#[derive(Default)]
pub struct SettingsPanel {
    page: Page,
    status: Option<Status>,
    /// The sidebar width while its slider is dragged. Only applied once
    /// let go: the tab sits right of the sidebar, so a live change would
    /// move the slider away under the mouse.
    sidebar_width: Option<f32>,
    /// The action the next key press becomes a shortcut for.
    recording: Option<Action>,
    /// The editor command while it's being typed.
    editor: Option<String>,
}

impl SettingsPanel {
    pub fn report(&mut self, result: Result<String, String>) {
        self.status = Some(Status::from_result(result));
    }

    /// Waiting for a key to bind to this action.
    pub fn recording(&self) -> Option<Action> {
        self.recording
    }

    /// Stop waiting for a key; returns which action it was for.
    pub fn stop_recording(&mut self) -> Option<Action> {
        self.recording.take()
    }

    /// The whole tab: fills `ui`'s max rect (below the tab bar, right of
    /// the sidebar) -- the page tabs on top, the page below them, which
    /// scrolls when it doesn't fit.
    pub fn show_tab(&mut self, ui: &mut Ui, view: &SettingsView, actions: &mut Vec<SidebarAction>) {
        ui.painter().rect_filled(ui.max_rect(), CornerRadius::ZERO, theme::colors().panel);
        Frame::new().inner_margin(Margin { left: 24, right: 24, top: 4, bottom: 0 }).show(ui, |ui| {
            if let Some(page) = page_tabs(ui, self.page) {
                self.page = page;
                self.status = None;
                self.recording = None;
            }
        });
        ScrollArea::vertical().id_salt(("settings-page", self.page)).auto_shrink([false; 2]).show(ui, |ui| {
            Frame::new().inner_margin(Margin { left: 24, right: 24, top: 0, bottom: 24 }).show(ui, |ui| {
                // Narrower stays narrower: this sets the width outright.
                ui.set_max_width(ui.available_width().min(MAX_WIDTH));
                self.show(ui, view, actions);
            });
        });
    }

    /// The current page.
    fn show(&mut self, ui: &mut Ui, view: &SettingsView, actions: &mut Vec<SidebarAction>) {
        let before = actions.len();
        ui.spacing_mut().slider_width = SLIDER_WIDTH;
        match self.page {
            Page::General => general(ui, view, actions),
            Page::Appearance => self.appearance(ui, view, actions),
            Page::Terminal => terminal(ui, view.config, actions),
            Page::Shell => self.shell(ui, view, actions),
            Page::Shortcuts => self.shortcuts(ui, view.keymap, actions),
        }

        ui.add_space(SECTION_GAP);
        let note = if self.page == Page::Shortcuts { t!("shortcuts-note") } else { t!("settings-note") };
        ui.add(Label::new(weak(note).size(HINT_SIZE)).wrap());

        if actions.len() > before {
            self.status = None;
        }
        if let Some(status) = &self.status {
            ui.add_space(8.0);
            status.show(ui);
        }
    }

    fn appearance(&mut self, ui: &mut Ui, view: &SettingsView, actions: &mut Vec<SidebarAction>) {
        let config = view.config;
        section(ui, &t!("settings-theme"), |card| {
            card.free(|ui| theme_choice(ui, view, actions));
        });

        section(ui, &t!("settings-transparency"), |card| transparency(card, view, actions));

        section(ui, &t!("settings-font"), |card| {
            let default = t!("settings-font-default", font = view.default_font);
            let (terminal, ui_font) = (t!("settings-font-terminal"), t!("settings-font-ui"));
            let note = hint(t!("settings-font-note"));
            font_choice(card, view, terminal, note, FontSlot::Terminal, &view.fonts.monospace, &default, actions);
            font_choice(card, view, ui_font, None, FontSlot::Ui, &view.fonts.all, &t!("common-default"), actions);
            let mut size = config.font_size;
            let moved = card.slider(&t!("settings-font-size"), "font_size", None, &mut size, config::FONT_SIZES, 1.0, pixels);
            change(actions, moved, Setting::FontSize(size));
            let mut factor = config.line_height_factor;
            let moved = card.slider(&t!("settings-line-height"), "line_height_factor", None, &mut factor, 1.0..=2.0, 0.05, |f| {
                t!("settings-line-height-value", factor = format!("{f:.2}"))
            });
            change(actions, moved, Setting::LineHeight(factor));
        });

        section(ui, &t!("settings-layout"), |card| {
            let mut padding = config.padding;
            let moved = card.slider(&t!("settings-padding"), "padding", None, &mut padding, 0.0..=40.0, 1.0, pixels);
            change(actions, moved, Setting::Padding(padding));
            let mut width = self.sidebar_width.unwrap_or(config.sidebar_width);
            // Narrower and the section tabs in the header no longer fit.
            let name = t!("settings-sidebar-width");
            let moved = card.slider(&name, "sidebar_width", None, &mut width, 260.0..=600.0, 10.0, pixels);
            match moved {
                Some(false) => self.sidebar_width = Some(width),
                Some(true) => {
                    self.sidebar_width = None;
                    change(actions, moved, Setting::SidebarWidth(width));
                }
                None => {}
            }
            switched(actions, card.toggle(t!("settings-tab-bar"), "tab_bar", None, config.tab_bar), Setting::TabBar);
            // Windows keeps its own title bar (snap layouts on maximize).
            if cfg!(not(windows)) {
                let (name, note) = (t!("settings-integrated-title-bar"), hint(t!("settings-integrated-title-bar-hint")));
                let on = card.enabled(config.tab_bar).toggle(name, "integrated_title_bar", note, config.integrated_title_bar);
                switched(actions, on, Setting::IntegratedTitleBar);
            }
        });

        section(ui, &t!("settings-cursor"), |card| {
            let on = card.toggle(t!("settings-cursor-blink"), "cursor_blink", None, config.cursor_blink);
            switched(actions, on, Setting::CursorBlink);
            let mut interval = config.cursor_blink_interval_ms;
            let name = t!("settings-cursor-interval");
            let moved = card.enabled(config.cursor_blink).slider(&name, "cursor_blink_interval_ms", None, &mut interval, 100..=2000, 50.0, |ms| {
                t!("settings-milliseconds", ms = ms)
            });
            change(actions, moved, Setting::CursorBlinkInterval(interval));
        });
    }

    fn shortcuts(&mut self, ui: &mut Ui, keymap: &Keymap, actions: &mut Vec<SidebarAction>) {
        for (i, group) in Group::ALL.into_iter().enumerate() {
            section(ui, &group.label(), |card| {
                card.free(|ui| {
                    // The names get at most this much and wrap beyond it, so
                    // a long one in a wide font doesn't push the
                    // combinations off the page.
                    let name_width = (ui.available_width() * 0.45).clamp(160.0, 320.0);
                    let grid = egui::Grid::new(("shortcuts", i)).num_columns(2).min_col_width(name_width).max_col_width(name_width);
                    grid.spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                        for action in Action::ALL.into_iter().filter(|action| action.group() == group) {
                            let key = t!("shortcuts-key-hint", key = action.name().into_owned());
                            ui.add(Label::new(action.label()).wrap()).on_hover_text(key);
                            ui.horizontal_wrapped(|ui| self.shortcut_combos(ui, keymap, action, actions));
                            ui.end_row();
                        }
                    });
                    if group == Group::Font {
                        ui.add(Label::new(weak(t!("shortcuts-font-note")).size(HINT_SIZE)).wrap());
                    }
                });
            });
        }
    }

    /// One action's combinations, each with a button to remove it, then
    /// one to record another and one back to the defaults.
    fn shortcut_combos(&mut self, ui: &mut Ui, keymap: &Keymap, action: Action, actions: &mut Vec<SidebarAction>) {
        let combos = keymap.combos(action);
        let recording = self.recording == Some(action);
        if combos.is_empty() && !recording {
            ui.label(weak(t!("shortcuts-none")));
        }
        for (i, combo) in combos.iter().enumerate() {
            // Also bound to an action listed earlier, which gets it.
            let taken_by = keymap.action(combo).filter(|owner| *owner != action);
            let mut text = RichText::new(combo.label()).monospace();
            if taken_by.is_some() {
                text = text.strikethrough().color(theme::colors().text_weak);
            }
            let chip = Frame::new()
                .fill(theme::colors().hover)
                .corner_radius(4)
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| ui.label(text))
                .inner;
            if let Some(owner) = taken_by {
                let _ = chip.on_hover_text(t!("shortcuts-shadowed", action = owner.label()));
            }
            let remove = t!("shortcuts-remove-hint", combo = combo.label());
            if ui.small_button("×").on_hover_text(remove).clicked() {
                let mut rest = combos.to_vec();
                rest.remove(i);
                actions.push(SidebarAction::SetShortcut(action, rest));
            }
        }

        let (text, hint) = if recording {
            (RichText::new(t!("shortcuts-press")).color(theme::colors().accent), t!("shortcuts-press-hint"))
        } else {
            (RichText::new("+"), t!("shortcuts-add-hint"))
        };
        if ui.add(Button::new(text).small()).on_hover_text(hint).clicked() {
            self.recording = if recording { None } else { Some(action) };
            self.status = None;
        }

        let defaults = action.defaults();
        if combos != defaults.as_slice() {
            let shown = if defaults.is_empty() {
                t!("shortcuts-none")
            } else {
                defaults.iter().map(KeyCombo::label).collect::<Vec<_>>().join(", ")
            };
            if ui.small_button("↺").on_hover_text(t!("shortcuts-reset-hint", combos = shown)).clicked() {
                actions.push(SidebarAction::SetShortcut(action, defaults));
            }
        }
    }
}

/// The page tabs along the top, underlined like the sidebar's sections.
/// Returns the page clicked.
fn page_tabs(ui: &mut Ui, current: Page) -> Option<Page> {
    let mut picked = None;
    ui.horizontal(|ui| {
        for page in Page::ALL {
            let active = page == current;
            let color = if active { theme::colors().text } else { theme::colors().text_weak };
            let button = Button::new(RichText::new(page.label()).color(color)).frame(false).min_size(vec2(0.0, 34.0));
            let response = ui.add(button).on_hover_cursor(egui::CursorIcon::PointingHand);
            if active {
                let rect = response.rect;
                let underline = Rect::from_min_max(pos2(rect.left() + 6.0, rect.bottom() - 2.0), pos2(rect.right() - 6.0, rect.bottom()));
                ui.painter().rect_filled(underline, CornerRadius::ZERO, theme::colors().accent);
            }
            if response.clicked() && !active {
                picked = Some(page);
            }
        }
    });
    let bottom = ui.min_rect().bottom();
    ui.painter().hline(ui.max_rect().x_range(), bottom, Stroke::new(1.0, theme::colors().border));
    picked
}

fn general(ui: &mut Ui, view: &SettingsView, actions: &mut Vec<SidebarAction>) {
    let config = view.config;
    section(ui, &t!("settings-language"), |card| {
        card.free(|ui| {
            let language = config.chosen_language();
            let auto = t!("settings-language-auto", language = Language::from_locale().native_name());
            let shown = language.map_or_else(|| auto.clone(), |language| language.native_name().to_string());
            egui::ComboBox::from_id_salt("settings-language")
                .width(COMBO_WIDTH)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(language.is_none(), auto).clicked() && language.is_some() {
                        actions.push(SidebarAction::SetLanguage(None));
                    }
                    for option in Language::ALL {
                        let chosen = language == Some(option);
                        if ui.selectable_label(chosen, option.native_name()).clicked() && !chosen {
                            actions.push(SidebarAction::SetLanguage(Some(option)));
                        }
                    }
                })
                .response
                .on_hover_text(key_hint("language"));
            ui.add(Label::new(weak(t!("settings-language-auto-hint")).size(HINT_SIZE)).wrap());
        });
    });

    section(ui, &t!("settings-startup"), |card| {
        switched(actions, card.toggle(t!("settings-startup-sidebar"), "sidebar", None, config.sidebar), Setting::Sidebar);
        switched(actions, card.toggle(t!("settings-startup-splash"), "splash", None, config.splash), Setting::Splash);
        let note = hint(t!("settings-startup-restore-hint"));
        let on = card.toggle(t!("settings-startup-restore"), "restore_session", note, config.restore_session);
        switched(actions, on, Setting::RestoreSession);

        let (mut width, mut height) = (config.default_width, config.default_height);
        let [current_w, current_h] = view.window_size.map(f64::round);
        let mut moved = None;
        card.row(t!("settings-window-size"), &["default_width", "default_height"], None, |ui| {
            let current = t!("settings-window-size-current-hint", width = current_w, height = current_h);
            if ui.button(t!("settings-window-size-current")).on_hover_text(current).clicked() {
                (width, height) = (current_w, current_h);
                moved = Some(true);
            }
            // Right to left: height first.
            let drag = |value| DragValue::new(value).range(300.0..=8000.0).speed(5.0).max_decimals(0);
            let h = ui.add(drag(&mut height));
            ui.label("×");
            let w = ui.add(drag(&mut width));
            moved = moved.or([changed(&w), changed(&h)].into_iter().flatten().reduce(|a, b| a || b));
        });
        change(actions, moved, Setting::WindowSize { width, height });
        // Only Windows lets a program open its window maximized; on Linux
        // the desktop decides.
        if cfg!(windows) {
            let note = hint(t!("settings-maximized-note"));
            switched(actions, card.toggle(t!("settings-maximized"), "maximized", note, config.maximized), Setting::Maximized);
        }
        card.below(|ui| {
            ui.add(Label::new(weak(t!("settings-startup-note")).size(HINT_SIZE)).wrap());
        });
    });

    section(ui, &t!("settings-quake"), |card| {
        let mut height = config.quake_height();
        let name = t!("settings-quake-height");
        let moved = card.slider(&name, "quake_height", None, &mut height, config::QUAKE_HEIGHTS, 5.0, |height| {
            t!("settings-percent", value = f64::from(height.round()))
        });
        change(actions, moved, Setting::QuakeHeight(height));
        let on = card.toggle(t!("settings-quake-hide"), "quake_hide_on_unfocus", None, config.quake_hide_on_unfocus);
        switched(actions, on, Setting::QuakeHideOnUnfocus);
        if cfg!(windows) {
            quake_hotkey(card, config, actions);
        }
        let note = if cfg!(windows) { t!("settings-quake-note-windows") } else { t!("settings-quake-note") };
        card.row(RichText::new(quake_command()).monospace(), &[], hint(note), |ui| {
            if ui.button(t!("settings-quake-copy")).clicked() {
                ui.ctx().copy_text(quake_command().to_string());
            }
        });
    });

    section(ui, &t!("settings-updates"), |card| {
        let version = t!("settings-update-version", version = crate::update::current().to_string());
        card.row(version, &[], None, |ui| {
            if ui.button(t!("settings-update-now")).clicked() {
                actions.push(SidebarAction::CheckForUpdates);
            }
        });
        let note = hint(t!("settings-update-check-hint"));
        switched(actions, card.toggle(t!("settings-update-check"), "update_check", note, config.update_check), Setting::UpdateCheck);
    });
}

/// The drop-down window's global shortcut (Windows), typed like those in
/// `[shortcuts]`; saved once the field lets go. What's being typed waits
/// in egui's memory -- this page has no state of its own.
fn quake_hotkey(card: &mut Card, config: &Config, actions: &mut Vec<SidebarAction>) {
    let note = hint(t!("settings-quake-hotkey-hint"));
    card.row(t!("settings-quake-hotkey"), &["quake_hotkey"], note, |ui| {
        let id = ui.id().with("quake_hotkey");
        let saved = config.quake_hotkey.clone().unwrap_or_else(|| config::DEFAULT_QUAKE_HOTKEY.to_string());
        let mut text = ui.data(|data| data.get_temp::<String>(id)).unwrap_or_else(|| saved.clone());
        let field = ui.add(
            egui::TextEdit::singleline(&mut text)
                .desired_width(COMBO_WIDTH)
                .hint_text(t!("settings-quake-hotkey-none"))
                .font(TextStyle::Monospace),
        );
        if field.has_focus() {
            ui.data_mut(|data| data.insert_temp(id, text.clone()));
        }
        if field.lost_focus() {
            ui.data_mut(|data| data.remove::<String>(id));
            if text.trim() != saved {
                actions.push(SidebarAction::SetQuakeHotkey(text));
            }
        }
    });
}

/// `terminaal --quake` with this program's full path: shortcut settings
/// don't necessarily have `~/.cargo/bin` in their PATH.
fn quake_command() -> &'static str {
    static COMMAND: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    COMMAND.get_or_init(|| {
        let program = std::env::current_exe().map_or_else(|_| "terminaal".into(), |path| path.display().to_string());
        format!("{program} --quake")
    })
}

fn terminal(ui: &mut Ui, config: &Config, actions: &mut Vec<SidebarAction>) {
    section(ui, &t!("settings-scroll"), |card| {
        let mut lines = config.scroll_lines();
        let note = hint(t!("settings-scroll-speed-hint"));
        let moved = card.slider(&t!("settings-scroll-speed"), "scroll_lines", note, &mut lines, 1.0..=20.0, 1.0, |lines| {
            t!("settings-scroll-lines", lines = f64::from(lines))
        });
        change(actions, moved, Setting::ScrollLines(lines));
        let mut factor = config.scroll_select_factor();
        let note = hint(t!("settings-scroll-select-hint"));
        let name = t!("settings-scroll-select");
        let moved = card.slider(&name, "scroll_select_factor", note, &mut factor, config::SELECT_FACTORS, 1.0, |factor| {
            if factor <= 1.0 { t!("settings-scroll-select-off") } else { t!("settings-scroll-select-times", factor = f64::from(factor)) }
        });
        change(actions, moved, Setting::ScrollSelectFactor(factor));
        let note = hint(t!("settings-select-path-segments-hint"));
        let on = card.toggle(t!("settings-select-path-segments"), "select_path_segments", note, config.select_path_segments);
        switched(actions, on, Setting::SelectPathSegments);
        let note = hint(t!("settings-scrollbar-hint"));
        switched(actions, card.toggle(t!("settings-scrollbar"), "scrollbar", note, config.scrollbar), Setting::Scrollbar);
        let mut scrollback = config.scrollback_lines;
        let note = hint(t!("settings-scrollback-note"));
        let name = t!("settings-scrollback");
        let moved = card.slider(&name, "scrollback_lines", note, &mut scrollback, 0..=100_000, 1000.0, |lines| {
            t!("settings-scrollback-lines", lines = lines)
        });
        change(actions, moved, Setting::ScrollbackLines(scrollback));
    });

    section(ui, &t!("settings-notifications-title"), |card| {
        let note = hint(t!("settings-notifications-hint"));
        let on = card.toggle(t!("settings-notifications"), "notifications", note, config.notifications);
        switched(actions, on, Setting::Notifications);
    });

    section(ui, &t!("settings-integration"), |card| {
        let mut secs = config.notify_after_secs;
        let note = hint(t!("settings-integration-note"));
        let name = t!("settings-notify-after");
        let moved = card.enabled(config.notifications).slider(&name, "notify_after_secs", note, &mut secs, 0..=300, 5.0, |secs| {
            if secs == 0 { t!("settings-notify-never") } else { t!("settings-seconds", secs = secs) }
        });
        change(actions, moved, Setting::NotifyAfter(secs));
    });

    section(ui, &t!("settings-activity"), |card| {
        let mut silence = config.silence_secs;
        let note = hint(t!("settings-activity-note"));
        let name = t!("settings-silence-after");
        let moved = card.slider(&name, "silence_secs", note, &mut silence, 3..=300, 5.0, |secs| t!("settings-seconds", secs = secs));
        change(actions, moved, Setting::SilenceAfter(silence));
    });

    section(ui, &t!("settings-paste"), |card| {
        let note = hint(t!("settings-paste-warning-hint"));
        let on = card.toggle(t!("settings-paste-warning"), "paste_warning", note, config.paste_warning);
        switched(actions, on, Setting::PasteWarning);
    });

    section(ui, &t!("settings-keyboard"), |card| {
        let note = hint(t!("settings-kitty-keyboard-hint"));
        let on = card.toggle(t!("settings-kitty-keyboard"), "kitty_keyboard", note, config.kitty_keyboard);
        switched(actions, on, Setting::KittyKeyboard);
    });

    section(ui, &t!("settings-clipboard"), |card| {
        let note = hint(t!("settings-clipboard-write-hint"));
        let on = card.toggle(t!("settings-clipboard-write"), "clipboard_write", note, config.clipboard_write);
        switched(actions, on, Setting::ClipboardWrite);
        let read = config.clipboard_read();
        let note = hint(t!("settings-clipboard-read-hint"));
        card.row(t!("settings-clipboard-read"), &["clipboard_read"], note, |ui| {
            egui::ComboBox::from_id_salt("settings-clipboard-read").width(COMBO_WIDTH).selected_text(read.label()).show_ui(ui, |ui| {
                for value in ClipboardRead::ALL {
                    if ui.selectable_label(read == value, value.label()).clicked() && read != value {
                        actions.push(SidebarAction::ChangeSetting { setting: Setting::ClipboardRead(value), save: true });
                    }
                }
            });
        });
    });

    section(ui, &t!("settings-images-title"), |card| {
        let note = hint(t!("settings-images-hint"));
        switched(actions, card.toggle(t!("settings-images"), "images", note, config.images), Setting::Images);
    });
}

impl SettingsPanel {
    fn shell(&mut self, ui: &mut Ui, view: &SettingsView, actions: &mut Vec<SidebarAction>) {
        section(ui, &t!("settings-page-shell"), |card| {
            let note = hint(t!("settings-shell-aliases-hint"));
            card.row(t!("settings-shell"), &["shell"], note, |ui| default_shell(ui, view, actions));
        });

        commands(ui, view.config, actions);

        section(ui, &t!("settings-editor"), |card| {
            card.free(|ui| {
                let mut text = self.editor.clone().unwrap_or_else(|| view.config.editor().unwrap_or_default().to_string());
                let field = ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .desired_width(COMBO_WIDTH)
                        .hint_text(t!("settings-editor-default"))
                        .font(TextStyle::Monospace),
                );
                let field = field.on_hover_text(key_hint("editor"));
                if field.has_focus() {
                    self.editor = Some(text.clone());
                }
                if field.lost_focus() {
                    self.editor = None;
                    if text.trim() != view.config.editor().unwrap_or_default() {
                        actions.push(SidebarAction::SetEditor(text));
                    }
                }
                ui.add(Label::new(weak(t!("settings-editor-hint")).size(HINT_SIZE)).wrap());
            });
        });
    }
}

/// The dropdown of installed shells.
fn default_shell(ui: &mut Ui, view: &SettingsView, actions: &mut Vec<SidebarAction>) {
    egui::ComboBox::from_id_salt("settings-shell")
        .width(SLIDER_WIDTH)
        .selected_text(view.default.name.as_str())
        .show_ui(ui, |ui| {
            for shell in view.shells {
                let row = ui.selectable_label(shell.is(view.default), &shell.name);
                if row.on_hover_text(shell.path.display().to_string()).clicked() && !shell.is(view.default) {
                    actions.push(SidebarAction::SetDefaultShell(shell.clone()));
                }
            }
        })
        .response
        .on_hover_text(t!("shells-make-default-hint"));
}

/// The built-in commands: whether a click runs them, whether they may
/// skip their confirmation prompts, and which system they build for.
fn commands(ui: &mut Ui, config: &Config, actions: &mut Vec<SidebarAction>) {
    section(ui, &t!("cmd-title"), |card| {
        let note = hint(t!("settings-commands-run-hint"));
        switched(actions, card.toggle(t!("settings-commands-run"), "commands_run", note, config.commands_run), Setting::CommandsRun);
        // A warning while it's on.
        let note = hint(t!("settings-commands-yes-hint"))
            .map(|note| if config.commands_assume_yes { note.color(theme::colors().error) } else { note });
        let on = card.toggle(t!("settings-commands-yes"), "commands_assume_yes", note, config.commands_assume_yes);
        switched(actions, on, Setting::CommandsAssumeYes);

        let detected = commands::local().family;
        let configured = config.system();
        let selected = match configured {
            Some(family) => family.label(),
            None => t!("settings-commands-system-auto", system = detected.label()),
        };
        let note = hint(t!("settings-commands-system-hint"));
        card.row(t!("settings-commands-system"), &["system"], note, |ui| {
            egui::ComboBox::from_id_salt("settings-system").width(COMBO_WIDTH).selected_text(selected).show_ui(ui, |ui| {
                for family in Family::ALL {
                    let value = (family != Family::Unknown).then_some(family);
                    let label = match value {
                        Some(_) => family.label(),
                        None => t!("settings-commands-system-auto", system = detected.label()),
                    };
                    if ui.selectable_label(configured == value, label).clicked() && configured != value {
                        actions.push(SidebarAction::SetSystem(value));
                    }
                }
            });
        });
    });
}

/// The theme dropdown -- built-in themes, then your own -- with a button
/// to read the themes folder again, a strip of the theme's colors, and
/// whatever went wrong reading the folder.
fn theme_choice(ui: &mut Ui, view: &SettingsView, actions: &mut Vec<SidebarAction>) {
    let current = &view.theme.name;
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("settings-theme")
            .width(COMBO_WIDTH)
            .height(400.0)
            .selected_text(current.as_str())
            .show_ui(ui, |ui| {
                let mut own_started = false;
                for theme in view.themes.all() {
                    let hint = match &theme.source {
                        Source::File(path) => {
                            if !own_started {
                                ui.separator();
                                own_started = true;
                            }
                            t!("settings-theme-own", path = tilde(path))
                        }
                        Source::Cosmic => t!("settings-theme-cosmic"),
                        Source::Windows => t!("settings-theme-windows"),
                        Source::Builtin => t!("settings-theme-builtin"),
                    };
                    let chosen = theme.name == *current;
                    if ui.selectable_label(chosen, &theme.name).on_hover_text(hint).clicked() && !chosen {
                        actions.push(SidebarAction::SetTheme(theme.name.clone()));
                    }
                }
            })
            .response
            .on_hover_text(key_hint("theme"));
        if ui.button(t!("common-reload")).clicked() {
            actions.push(SidebarAction::ReloadThemes);
        }
    });
    ui.add_space(2.0);
    swatches(ui, view.theme);
    ui.add_space(2.0);
    if let Some(dir) = Themes::dir() {
        ui.add(Label::new(weak(t!("settings-themes-folder", path = tilde(&dir))).size(HINT_SIZE)).wrap());
    }
    for err in view.themes.errors() {
        ui.add(Label::new(RichText::new(err).color(theme::colors().error)).wrap());
    }
}

/// The opacity sliders, blur and the wallpaper, each with what the system
/// can't do below it.
fn transparency(card: &mut Card, view: &SettingsView, actions: &mut Vec<SidebarAction>) {
    let (config, support) = (view.config, view.transparency);
    let percent = |opacity: f32| t!("settings-percent", value = f64::from((opacity * 100.0).round()));
    let see_through = support.supported && config.opacity() < 1.0;

    let mut notes = Vec::new();
    if !support.supported {
        notes.push(t!("settings-transparency-unsupported"));
    }
    if support.x11 {
        notes.push(t!("settings-transparency-x11"));
    }
    let note = (!notes.is_empty()).then(|| weak(notes.join("\n")).size(HINT_SIZE));
    let mut opacity = config.opacity();
    let moved = card.enabled(support.supported).slider(&t!("settings-opacity"), "opacity", note, &mut opacity, config::OPACITIES, 0.05, percent);
    change(actions, moved, Setting::Opacity(opacity));

    // The panels: never more see-through than the console, so the slider
    // starts where that one stands.
    let theme_value = view.theme.ui.opacity.unwrap_or(config::DEFAULT_UI_OPACITY);
    let mut ui_opacity = config.ui_opacity().unwrap_or(theme_value).max(config.opacity());
    let name = t!("settings-ui-opacity");
    let range = config.opacity()..=1.0;
    let moved = card.enabled(see_through).slider(&name, "ui_opacity", None, &mut ui_opacity, range, 0.05, percent);
    change(actions, moved, Setting::UiOpacity(Some(ui_opacity)));
    if config.ui_opacity().is_some() {
        let reset = card.below(|ui| {
            ui.add_enabled_ui(see_through, |ui| ui.small_button(t!("settings-ui-opacity-reset", value = f64::from((theme_value * 100.0).round()))))
                .inner
        });
        if reset.clicked() {
            change(actions, Some(true), Setting::UiOpacity(None));
        }
    }

    let note = if !support.supported {
        None
    } else if !support.blur && cfg!(windows) && support.software {
        hint(t!("settings-blur-software-windows"))
    } else if !support.blur {
        hint(if cfg!(windows) { t!("settings-blur-unsupported-windows") } else { t!("settings-blur-unsupported") })
    } else if support.effects_off && config.blur && config.opacity() < 1.0 {
        hint(t!("settings-blur-effects-off"))
    } else {
        None
    };
    switched(actions, card.enabled(see_through).toggle(t!("settings-blur"), "blur", note, config.blur), Setting::Blur);

    // The wallpaper comes from COSMIC.
    if cfg!(not(windows)) {
        let (name, note) = (t!("settings-adapt-to-wallpaper"), hint(t!("settings-adapt-to-wallpaper-hint")));
        let on = card.enabled(see_through).toggle(name, "adapt_to_wallpaper", note, config.adapt_to_wallpaper);
        switched(actions, on, Setting::AdaptToWallpaper);
    }
}

/// The console colors of `current` as a strip of small squares:
/// background, foreground, then the normal and the bright colors.
fn swatches(ui: &mut Ui, current: &Theme) {
    const SIZE: f32 = 14.0;
    let colors = &current.terminal;
    let all: Vec<_> = [colors.background, colors.foreground].into_iter().chain(colors.normal).chain(colors.bright).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(SIZE * all.len() as f32, SIZE), egui::Sense::hover());
    let painter = ui.painter();
    for (i, c) in all.iter().enumerate() {
        let square = Rect::from_min_size(pos2(rect.left() + i as f32 * SIZE, rect.top()), vec2(SIZE, SIZE));
        painter.rect_filled(square, CornerRadius::ZERO, egui::Color32::from_rgb(c.r, c.g, c.b));
    }
    painter.rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0, theme::colors().border), egui::StrokeKind::Outside);
}

/// The row for one font setting: a dropdown with `default` first, then
/// `families`. A chosen font that isn't installed says so.
#[allow(clippy::too_many_arguments)]
fn font_choice(
    card: &mut Card,
    view: &SettingsView,
    name: String,
    note: Option<RichText>,
    slot: FontSlot,
    families: &[String],
    default: &str,
    actions: &mut Vec<SidebarAction>,
) {
    let current = view.config.font(slot);
    let shown = match current {
        None => default.to_string(),
        Some(family) if view.fonts.all.iter().any(|installed| installed == family) => family.to_string(),
        Some(family) => t!("settings-font-missing", font = family),
    };
    card.row(name, &[slot.key()], note, |ui| {
        egui::ComboBox::from_id_salt(("settings-font", slot.key()))
            .width(COMBO_WIDTH)
            .height(400.0)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui.selectable_label(current.is_none(), default).clicked() && current.is_some() {
                    actions.push(SidebarAction::SetFont(slot, None));
                }
                ui.separator();
                for family in families {
                    let chosen = current == Some(family.as_str());
                    if ui.selectable_label(chosen, family).clicked() && !chosen {
                        actions.push(SidebarAction::SetFont(slot, Some(family.clone())));
                    }
                }
            });
    });
}

/// A section of a page: its heading in bold, then its settings on a card,
/// one per row.
fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Card)) {
    ui.add_space(SECTION_GAP);
    let family = theme::bold(ui.ctx());
    ui.label(RichText::new(title).family(family).size(HEADING_SIZE).color(theme::colors().text));
    ui.add_space(4.0);
    Frame::new().fill(theme::colors().card).corner_radius(8).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        add(&mut Card { ui, rows: 0, enabled: true });
    });
}

/// The settings of one [`section`], each in a row of its own.
struct Card<'a> {
    ui: &'a mut Ui,
    rows: usize,
    /// Whether the next row can be used.
    enabled: bool,
}

impl Card<'_> {
    /// The next row can only be used if `enabled`.
    fn enabled(&mut self, enabled: bool) -> &mut Self {
        self.enabled = enabled;
        self
    }

    /// Start a row, below a line unless it's the first. Whether it can be
    /// used.
    fn start(&mut self) -> bool {
        if self.rows > 0 {
            let ui = &mut *self.ui;
            ui.add_space(ROW_GAP - ui.spacing().item_spacing.y);
            let y = ui.cursor().top();
            ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, theme::colors().border));
            ui.add_space(ROW_GAP);
        }
        self.rows += 1;
        std::mem::replace(&mut self.enabled, true)
    }

    /// A row laid out by `add`.
    fn free<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> R {
        let enabled = self.start();
        self.ui.add_enabled_ui(enabled, add).inner
    }

    /// More of the row before, below it.
    fn below<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> R {
        add(self.ui)
    }

    /// One setting: `name` -- the config `keys` in its tooltip -- on the
    /// left, `control` on the right, `note` below both. `control` is
    /// laid out right to left: the first widget it adds is the rightmost.
    fn row<R>(
        &mut self,
        name: impl Into<WidgetText>,
        keys: &[&str],
        note: Option<RichText>,
        control: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        self.labelled(name, keys, note, false, control).0
    }

    /// [`Card::row`], and whether the name was clicked. A `switch` row
    /// makes the name clickable too and keeps the control beside it down
    /// to a narrower card.
    fn labelled<R>(
        &mut self,
        name: impl Into<WidgetText>,
        keys: &[&str],
        note: Option<RichText>,
        switch: bool,
        control: impl FnOnce(&mut Ui) -> R,
    ) -> (R, bool) {
        let enabled = self.start();
        let beside = if switch { SWITCH_BESIDE } else { SIDE_BY_SIDE };
        let name = |ui: &mut Ui| {
            let mut label = Label::new(name).wrap();
            if switch {
                label = label.selectable(false).sense(Sense::click());
            }
            let mut label = ui.add(label);
            if !keys.is_empty() {
                label = label.on_hover_text(keys.iter().map(|key| key_hint(key)).collect::<Vec<_>>().join("\n"));
            }
            label.clicked()
        };
        self.ui
            .add_enabled_ui(enabled, |ui| {
                // `horizontal` keeps the direction and centers the
                // control's widgets on each other (`×` between two fields).
                let (result, clicked) = if ui.available_width() < beside {
                    let clicked = name(ui);
                    let result = ui.with_layout(Layout::right_to_left(Align::Min), |ui| ui.horizontal(control).inner).inner;
                    (result, clicked)
                } else {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let result = ui.horizontal(control).inner;
                        // The name's first line beside the middle of the control.
                        let lift = (ui.min_rect().height() - ui.text_style_height(&TextStyle::Body)) / 2.0;
                        ui.add_space(16.0);
                        let clicked = ui
                            .with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.add_space(lift.max(0.0));
                                name(ui)
                            })
                            .inner;
                        (result, clicked)
                    })
                    .inner
                };
                // The whole width: beside a slider and its value it would
                // be squeezed into a narrow column.
                if let Some(note) = note {
                    ui.add(Label::new(note).wrap());
                }
                (result, clicked)
            })
            .inner
    }

    /// A switch for config key `key`, its name clickable as well;
    /// `Some(new value)` when switched.
    fn toggle(&mut self, name: String, key: &str, note: Option<RichText>, value: bool) -> Option<bool> {
        let (clicked, name_clicked) = self.labelled(name, &[key], note, true, |ui| switch(ui, value).clicked());
        (clicked || name_clicked).then_some(!value)
    }

    /// A slider for config key `key`, its value beside it. See [`changed`]
    /// for the result.
    #[allow(clippy::too_many_arguments)]
    fn slider<N: Numeric>(
        &mut self,
        name: &str,
        key: &str,
        note: Option<RichText>,
        value: &mut N,
        range: RangeInclusive<N>,
        step: f64,
        shown: impl Fn(N) -> String,
    ) -> Option<bool> {
        self.row(name, &[key], note, |ui| {
            // `Edits`: an out-of-range value from the config file only
            // gets clamped once the user moves the slider, not by merely
            // showing it.
            let slider = egui::Slider::new(value, range)
                .step_by(step)
                .show_value(false)
                .clamping(egui::SliderClamping::Edits);
            let response = ui.add(slider);
            ui.label(RichText::new(shown(*value)).color(theme::colors().text_weak));
            changed(&response)
        })
    }
}

/// An on/off switch the way COSMIC shows one.
fn switch(ui: &mut Ui, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), on, ""));
    if ui.is_rect_visible(rect) {
        let c = theme::colors();
        let how_on = ui.ctx().animate_bool_responsive(response.id, on);
        let off = if response.hovered() { c.border_strong } else { c.border };
        let radius = rect.height() / 2.0;
        ui.painter().rect_filled(rect, radius, off.lerp_to_gamma(c.accent, how_on));
        let x = egui::lerp(rect.left() + radius..=rect.right() - radius, how_on);
        ui.painter().circle_filled(pos2(x, rect.center().y), radius - 4.0, c.text.lerp_to_gamma(c.bg, how_on));
    }
    response
}

/// An explanation below a setting's name.
fn hint(text: String) -> Option<RichText> {
    Some(weak(text).size(HINT_SIZE))
}

fn change(actions: &mut Vec<SidebarAction>, moved: Option<bool>, setting: Setting) {
    if let Some(save) = moved {
        actions.push(SidebarAction::ChangeSetting { setting, save });
    }
}

/// Save a switched setting.
fn switched(actions: &mut Vec<SidebarAction>, on: Option<bool>, setting: impl FnOnce(bool) -> Setting) {
    if let Some(on) = on {
        actions.push(SidebarAction::ChangeSetting { setting: setting(on), save: true });
    }
}

fn key_hint(key: &str) -> String {
    t!("settings-key-hint", key = key)
}

fn pixels(px: f32) -> String {
    t!("settings-pixels", px = f64::from(px))
}

/// `Some(save)` if a dragged or typed-into widget changed the value:
/// sent on every step, `save` once it's let go (or set without dragging).
fn changed(response: &Response) -> Option<bool> {
    let save = response.drag_stopped() || (response.changed() && !response.dragged());
    (response.changed() || save).then_some(save)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn fonts() -> FontFamilies {
        FontFamilies { all: vec!["Hack".into(), "Inter".into()], monospace: vec!["Hack".into()] }
    }

    #[test]
    fn every_page_renders_headless_without_changing_anything() {
        let ctx = egui::Context::default();
        let shell = InstalledShell::new("/bin/bash");
        // Out of range on purpose: showing must not clamp it into a change.
        // A font that isn't installed mustn't turn into one either.
        let config = Config {
            font_size: 80.0,
            cursor_blink: false,
            font_family: Some("Gone Mono".into()),
            ..Config::default()
        };
        let keymap = Keymap::new(&BTreeMap::new());
        let (themes, fonts) = (Themes::builtin(), fonts());
        let view = SettingsView {
            config: &config,
            shells: std::slice::from_ref(&shell),
            default: &shell,
            window_size: [1000.0, 650.0],
            keymap: &keymap,
            themes: &themes,
            theme: themes.get(Some("Nord")),
            fonts: &fonts,
            default_font: "Noto Sans Mono",
            transparency: Transparency::default(),
        };
        let mut panel = SettingsPanel::default();
        let mut actions = Vec::new();
        for page in Page::ALL {
            panel.page = page;
            for _ in 0..2 {
                ctx.run_ui(egui::RawInput::default(), |ui| panel.show_tab(ui, &view, &mut actions))
                    .drop_without_applying_deltas();
            }
        }
        assert!(actions.is_empty());
    }

    /// Texts egui painted in a pass, with where.
    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.visual_bounding_rect())),
                _ => None,
            })
            .collect()
    }

    /// Hover the font size's name, then run passes only when egui asks
    /// for one -- like `app.rs` does -- until its key shows up.
    #[test]
    fn hovering_a_setting_name_shows_its_key() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, &crate::theme::default_theme().ui, 1.0);
        let shell = InstalledShell::new("/bin/bash");
        let config = Config::default();
        let keymap = Keymap::new(&BTreeMap::new());
        let (themes, fonts) = (Themes::builtin(), fonts());
        let view = SettingsView {
            config: &config,
            shells: std::slice::from_ref(&shell),
            default: &shell,
            window_size: [1000.0, 650.0],
            keymap: &keymap,
            themes: &themes,
            theme: themes.get(None),
            fonts: &fonts,
            default_font: "Noto Sans Mono",
            transparency: Transparency::default(),
        };
        let mut panel = SettingsPanel { page: Page::Appearance, ..SettingsPanel::default() };
        let mut actions = Vec::new();
        let mut pass = |time: f64, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 900.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            // Placed like `app.rs` does: right of the sidebar, below the tab bar.
            let page = egui::Rect::from_min_max(pos2(300.0, 36.0), pos2(1000.0, 900.0));
            let mut output = ctx.run_ui(input, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| panel.show_tab(ui, &view, &mut actions));
            });
            let shapes = std::mem::take(&mut output.shapes);
            let delay = output.viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.repaint_delay);
            output.drop_without_applying_deltas();
            (texts(&shapes), delay)
        };
        let (shown, _) = pass(0.0, Vec::new());
        let label = shown.iter().find(|(text, _)| text == &t!("settings-font-size")).expect("label").1;

        let mut time = 1.0;
        let (mut shown, mut delay) = pass(time, vec![egui::Event::PointerMoved(label.center())]);
        // The tooltip waits for the mouse to rest; well within 2 s.
        while time < 3.0 {
            if shown.iter().any(|(text, _)| text == &key_hint("font_size")) {
                return;
            }
            let Some(wait) = delay.filter(|d| d.as_secs() < 3600) else { break };
            time += wait.as_secs_f64().max(1.0 / 60.0);
            (shown, delay) = pass(time, Vec::new());
        }
        panic!("no tooltip; stopped at {time:.3} with delay {delay:?}");
    }
}
