//! The pages of the main window and the tabs that choose them (D1495).

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align, CollapsingHeader, Frame, Grid, Layout, Margin, Panel, RichText, ScrollArea, Stroke, TextEdit, TextStyle,
    text::{LayoutJob, TextFormat},
};
use rust_i18n::t;

use crate::{app::GuiApp, setting_labels, style};

use super::widgets::{selectable_label, tooltip};

/// The start size of the main window, and its least size.
pub(crate) const WINDOW_SIZE: [f32; 2] = [864.0, 584.0];
pub(crate) const WINDOW_MIN_SIZE: [f32; 2] = [840.0, 540.0];
/// The height of the row of tabs.
const TABS_H: f32 = 34.0;
const FIND_W: f32 = 180.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pane {
    /// The generator: the page that the window opens on.
    DistantLand,
    Settings,
    Tools,
    /// The look settings. They leave this program when the game's menu has all of them
    /// (D1494).
    Look,
}

/// A part of a page that folds.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Section {
    Shaders,
    Pbr,
    Keys,
    Game,
    Repair,
    Help,
    Distances,
    Water,
    Light,
    Sky,
}

impl Pane {
    /// The pages in the order of the tabs.
    pub(crate) const ALL: [Self; 4] = [Self::DistantLand, Self::Settings, Self::Tools, Self::Look];

    pub(crate) fn translation_key(self) -> &'static str {
        match self {
            Self::DistantLand => "pages.distant_land",
            Self::Settings => "pages.settings",
            Self::Tools => "pages.tools",
            Self::Look => "pages.look",
        }
    }

    /// The folding parts of the page, in their order.
    pub(crate) const fn sections(self) -> &'static [Section] {
        match self {
            Self::DistantLand | Self::Settings => &[],
            Self::Tools => &[
                Section::Shaders,
                Section::Pbr,
                Section::Keys,
                Section::Game,
                Section::Repair,
                Section::Help,
            ],
            Self::Look => &[Section::Distances, Section::Water, Section::Light, Section::Sky],
        }
    }
}

impl Section {
    fn key(self) -> &'static str {
        match self {
            Self::Shaders => "shaders",
            Self::Pbr => "pbr",
            Self::Keys => "keys",
            Self::Game => "game",
            Self::Repair => "repair",
            Self::Help => "help",
            Self::Distances => "distances",
            Self::Water => "water",
            Self::Light => "light",
            Self::Sky => "sky",
        }
    }
}

/// Where a setting has its control: a page, or a folding part of one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Spot {
    pub(crate) pane: Pane,
    pub(crate) section: Option<Section>,
}

impl Spot {
    pub(crate) const fn page(pane: Pane) -> Self {
        Self { pane, section: None }
    }

    pub(crate) const fn section(pane: Pane, section: Section) -> Self {
        Self {
            pane,
            section: Some(section),
        }
    }

    /// "Mods and tools: Keys and macros".
    fn text(self) -> String {
        let page = t!(self.pane.translation_key());
        match self.section {
            None => page.into_owned(),
            Some(section) => format!("{page}: {}", t!(format!("sections.{}", section.key()))),
        }
    }
}

impl GuiApp {
    pub(crate) fn show_main_ui(&mut self, ui: &mut egui::Ui) {
        self.show_tabs(ui);
        if !self.ui.find.trim().is_empty() {
            page_scroll(ui, "find", |ui| self.show_find_results(ui));
            return;
        }
        match self.ui.selected_pane {
            // Its Generate button stays in view, so the page scrolls its own part.
            Pane::DistantLand => self.show_generator(ui),
            Pane::Settings => page_scroll(ui, "settings", |ui| self.show_settings(ui)),
            Pane::Tools if self.tool_open() => self.show_tool(ui),
            pane @ (Pane::Tools | Pane::Look) => page_scroll(ui, pane.translation_key(), |ui| {
                if pane == Pane::Look {
                    style::hint(ui, t!("pages.look_hint"));
                    ui.add_space(4.0);
                }
                self.show_sections(ui, pane);
                if pane == Pane::Look {
                    // The fog follows the draw distance, also while its part is folded.
                    self.derive_distant_settings();
                }
            }),
        }
    }

    /// The tabs, and "Find a setting" at the right.
    fn show_tabs(&mut self, ui: &mut egui::Ui) {
        Panel::top("tabs")
            .exact_size(TABS_H)
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.ui.find)
                            .hint_text(t!("find.hint"))
                            .desired_width(FIND_W),
                    );
                    let finding = !self.ui.find.trim().is_empty();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(12.0, 5.0);
                        for pane in Pane::ALL {
                            // While the results of Find show, no page is selected.
                            let selected = !finding && self.ui.selected_pane == pane;
                            let text = RichText::new(t!(pane.translation_key())).strong();
                            let tab = selectable_label(ui, selected, text);
                            if selected {
                                let line = Stroke::new(2.0, style::GOOD);
                                ui.painter().hline(tab.rect.x_range(), tab.rect.bottom() + 1.0, line);
                            }
                            if tab.clicked() {
                                self.ui.selected_pane = pane;
                                self.ui.find.clear();
                            }
                        }
                    });
                });
            });
    }

    /// The folding parts of `pane`.
    fn show_sections(&mut self, ui: &mut egui::Ui, pane: Pane) {
        let mut open = std::mem::take(&mut self.ui.open_sections);
        for &section in pane.sections() {
            show_section(ui, &mut open, section, |ui| match section {
                Section::Shaders => self.show_shaders(ui),
                Section::Pbr => self.show_pbr(ui),
                Section::Keys => self.show_keys(ui),
                Section::Game => self.show_game(ui),
                Section::Repair => self.show_repair(ui),
                Section::Help => self.show_help(ui),
                Section::Distances => self.show_distances(ui),
                Section::Water => self.show_water(ui),
                Section::Light => self.show_light_and_shadow(ui),
                Section::Sky => self.show_sky_and_weather(ui),
            });
            ui.add_space(4.0);
        }
        self.ui.open_sections = open;
    }

    /// Whether an editor or a log is open: it takes the place of the page's parts.
    fn tool_open(&self) -> bool {
        self.ui.shaders.setup.is_some()
            || self.ui.input.macro_editor.is_some()
            || self.ui.input.remap_editor.is_some()
            || self.ui.config.log_viewer.is_some()
    }

    /// Closes the open editor or log, without its unconfirmed changes. Call it also when other
    /// settings take the place of the ones that an editor started from.
    pub(crate) fn close_tool(&mut self) {
        self.ui.shaders.setup = None;
        self.ui.input.macro_editor = None;
        self.ui.input.remap_editor = None;
        self.ui.config.log_viewer = None;
    }

    /// The open editor or log, with a button back to the page. Back drops what an editor has
    /// not taken with its own Done.
    fn show_tool(&mut self, ui: &mut egui::Ui) {
        let title = if self.ui.shaders.setup.is_some() {
            t!("shaders.setup.title").into_owned()
        } else if let Some(editor) = &self.ui.input.macro_editor {
            editor.title()
        } else if self.ui.input.remap_editor.is_some() {
            t!("input.remap.title").into_owned()
        } else {
            t!("config.logs.title").into_owned()
        };
        let mut back = false;
        Panel::top("tool_head").show_separator_line(false).show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                back = tooltip(ui.button(t!("sections.back")), t!("sections.back_tip")).clicked();
                ui.label(RichText::new(title).strong());
            });
        });
        if back {
            self.close_tool();
        } else if self.ui.shaders.setup.is_some() {
            self.show_shader_setup(ui);
        } else if self.ui.input.macro_editor.is_some() {
            self.show_macro_editor(ui);
        } else if self.ui.input.remap_editor.is_some() {
            self.show_key_remapper(ui);
        } else {
            self.show_log(ui);
        }
    }

    /// The settings that match the text of "Find a setting": label, place and key. A click on a
    /// label opens its place.
    fn show_find_results(&mut self, ui: &mut egui::Ui) {
        let rows = setting_labels::find(&self.ui.find);
        let mut opened = None;
        style::card(ui, t!("find.title"), |ui| {
            if rows.is_empty() {
                style::hint(ui, t!("find.none"));
                return;
            }
            Grid::new("find_results").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
                for row in &rows {
                    let Some(spot) = row.spot else {
                        continue;
                    };
                    // The look of a tab: the theme's link colour is the card's.
                    if selectable_label(ui, false, row.text())
                        .on_hover_text(t!("find.open_tip"))
                        .clicked()
                    {
                        opened = Some(spot);
                    }
                    ui.label(RichText::new(spot.text()).color(style::MUTED));
                    ui.label(RichText::new(row.key).color(style::MUTED));
                    ui.end_row();
                }
            });
        });
        if let Some(spot) = opened {
            self.ui.selected_pane = spot.pane;
            self.ui.open_sections.extend(spot.section);
            if spot.pane == Pane::DistantLand
                && let Some(generator) = self.ui.distant.generator.as_mut()
            {
                generator.advanced_open = true;
            }
            self.ui.find.clear();
        }
    }
}

fn page_scroll(ui: &mut egui::Ui, id: &str, contents: impl FnOnce(&mut egui::Ui)) {
    ScrollArea::vertical()
        .id_salt(id)
        .content_margin(Margin::symmetric(6, 6))
        .auto_shrink([false, false])
        .show(ui, contents);
}

fn show_section(ui: &mut egui::Ui, open: &mut BTreeSet<Section>, section: Section, contents: impl FnOnce(&mut egui::Ui)) {
    let key = section.key();
    let font = TextStyle::Body.resolve(ui.style());
    let mut title = LayoutJob::default();
    title.append(
        &t!(format!("sections.{key}")),
        4.0,
        TextFormat::simple(font.clone(), style::TEXT),
    );
    title.append(
        &t!(format!("sections.{key}_line")),
        10.0,
        TextFormat::simple(font, style::MUTED),
    );
    Frame::new()
        .fill(style::CARD_HEADER)
        .stroke(Stroke::new(1.0, style::BORDER))
        .corner_radius(2.0)
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let header = CollapsingHeader::new(title)
                .id_salt(key)
                .open(Some(open.contains(&section)))
                .show_unindented(ui, |ui| {
                    ui.add_space(2.0);
                    contents(ui);
                })
                .header_response;
            if header.clicked() && !open.remove(&section) {
                open.insert(section);
            }
        });
}
