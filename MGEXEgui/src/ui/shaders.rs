//! The Shaders page: the presets and the effects at the left, the lists of the chain at the right.
//!
//! The seven feature dropdowns are *derived* from the chain rather than stored beside it.
//! Changing one changes only the shaders of its own effect. A change goes into the settings at
//! once; the save bar saves it or takes it back. A shader with options has a button
//! in its row that opens them; which options there are, the files of the shader say.

use std::collections::BTreeMap;

use eframe::egui::{
    Align, Button, Context, DragValue, Frame, Id, Label, Layout, Margin, Modal, Response, RichText, ScrollArea, Ui,
    WidgetText, vec2,
};
use mge_config::{RenderSettings, Settings, post_options::PostOption};
use rust_i18n::t;

use crate::{
    app::GuiApp,
    last_start::LastStart,
    shader_values::ShaderValues,
    shaders::{
        CUSTOM_PRESET, EFFECT_OPTIONS, ShaderCatalog, ShaderInfo, ShaderProblem, SwapBlock, chain_problems, chain_shaders,
        effect_selections, matching_preset, preset_labels,
    },
    style,
};

use super::widgets::{
    combo_index_localized_sized, labeled_row, preview_job, selectable_label, spin_row, spinner_width, tooltip,
};

/// Left pane width, sized for translated effect names beside the fixed-width
/// combos.
const LEFT_W: f32 = 360.0;
/// Feature and preset dropdown width (legacy: 110–125 px).
const COMBO_W: f32 = 118.0;
/// Width of the `sec` unit label beside the exposure spinner.
const UNIT_W: f32 = 24.0;
/// Shared width of every command button (legacy: 79–95 px).
const BTN_W: f32 = 86.0;
/// List heights, sized so the shipped catalog and the largest preset chain
/// both fit without scrolling.
const AVAIL_H: f32 = 168.0;
const ACTIVE_H: f32 = 156.0;
const MODS_H: f32 = 124.0;
/// The space at the right of a row's button, for the scroll bar of the list.
const PARAMETERS_MARGIN: f32 = 12.0;
/// Name-column width of the active-chain rows (legacy `lvActive` column 0) and
/// of the rows with a warning.
const NAME_COL_W: f32 = 168.0;
/// Inner margin between a list box's border and its rows.
const LIST_MARGIN: f32 = 2.0;

/// Combo ids, one per entry of `EFFECT_OPTIONS`. The combo helper wants a
/// `&'static str` salt, so these cannot be generated from the loop index.
const EFFECT_COMBO_IDS: &[&str] = &[
    "shader_effect_hdr",
    "shader_effect_ssao",
    "shader_effect_bloom",
    "shader_effect_sunshafts",
    "shader_effect_dof",
    "shader_effect_water_sunshafts",
    "shader_effect_caustics",
];
const EFFECT_TIP_KEYS: &[&str] = &[
    "shaders.effects.hdr_tip",
    "shaders.effects.ssao_tip",
    "shaders.effects.bloom_tip",
    "shaders.effects.sunshafts_tip",
    "shaders.effects.depth_of_field_tip",
    "shaders.effects.underwater_sunshafts_tip",
    "shaders.effects.interior_caustics_tip",
];

pub(crate) struct ShaderPage {
    pub(crate) catalog: ShaderCatalog,
    /// `None` while another page shows: the page reads the shader files again when it opens.
    pub(crate) editor: Option<ChainEditor>,
}

pub(crate) struct ChainEditor {
    /// The chain of the settings that this state belongs to. Undo, a reset or an import gives
    /// the settings another one, and the page then starts again from it.
    source: Vec<String>,
    /// The chain in the order that the game uses (W805). It goes into the settings with the
    /// first change only, so that a look at the page changes nothing.
    active: Vec<String>,
    /// The problems of the chain's shaders when the page opened, by name.
    problems: BTreeMap<String, ShaderProblem>,
    /// The chain's shaders when the page opened, by name ([`chain_shaders`]): the sort reads
    /// the names that the catalog does not list from here.
    others: BTreeMap<String, ShaderInfo>,
    selected_available: Option<usize>,
    selected_active: Option<usize>,
    /// The shader whose parameters are open.
    pub(crate) parameters_of: Option<String>,
    /// The preset that waits for the player's answer: it replaces a chain of the player's own.
    pending_preset: Option<usize>,
    /// Whether the list of the shaders that mods control is open.
    mods_shown: bool,
}

impl ChainEditor {
    fn new(
        catalog: &ShaderCatalog,
        chain: &[String],
        problems: BTreeMap<String, ShaderProblem>,
        others: BTreeMap<String, ShaderInfo>,
    ) -> Self {
        let mut state = Self {
            source: chain.to_vec(),
            active: chain.to_vec(),
            problems,
            others,
            selected_available: None,
            selected_active: None,
            parameters_of: None,
            pending_preset: None,
            mods_shown: false,
        };
        state.sort_active(catalog);
        state
    }

    /// Puts the list in the order that the game uses. The selected entry stays selected.
    fn sort_active(&mut self, catalog: &ShaderCatalog) {
        let selected = self.selected_active.and_then(|index| self.active.get(index)).cloned();
        catalog.sort_chain(&mut self.active, &self.others);
        self.selected_active = selected.and_then(|name| self.active.iter().position(|entry| *entry == name));
    }

    /// Runs `edit`, and puts the chain into the settings when it changed it.
    fn edit(&mut self, mge: &mut Settings, edit: impl FnOnce(&mut Self, &mut Settings)) {
        let before = self.active.clone();
        edit(self, mge);
        if self.active != before {
            // The first shader of an empty chain is to be seen.
            mge.render.enable_shaders |= before.is_empty();
            mge.shaders.chain.clone_from(&self.active);
            self.source.clone_from(&self.active);
        }
    }
}

/// The width of the preset question, the width of the About modal.
const QUESTION_W: f32 = 370.0;

/// A preset replaces the whole chain. A chain that no preset makes is the player's own work,
/// so a preset over it asks first.
fn preset_needs_question(shown_preset: usize, active: &[String]) -> bool {
    shown_preset == CUSTOM_PRESET && !active.is_empty()
}

fn apply_preset(catalog: &ShaderCatalog, state: &mut ChainEditor, preset: usize) {
    state.active = catalog.preset_chain(preset);
    state.selected_active = None;
}

impl GuiApp {
    /// The Shaders page.
    pub(super) fn show_shaders(&mut self, ui: &mut Ui) {
        let mut state = match self.ui.shaders.editor.take() {
            Some(state) if state.source == self.settings.mge.shaders.chain => state,
            _ => {
                let root = self.store.root();
                let chain = &self.settings.mge.shaders.chain;
                self.ui.shaders.catalog = ShaderCatalog::scan(root);
                ChainEditor::new(
                    &self.ui.shaders.catalog,
                    chain,
                    chain_problems(root, chain),
                    chain_shaders(root, chain),
                )
            }
        };
        let catalog = &self.ui.shaders.catalog;
        let last_start = self.last_start.as_ref();
        let values = &mut self.settings.shader_values;
        state.edit(&mut self.settings.mge, |state, mge| {
            ui.horizontal_top(|ui| {
                // The page scrolls, so each pane takes the height of its content.
                ui.allocate_ui_with_layout(vec2(LEFT_W, 0.0), Layout::top_down(Align::Min), |ui| {
                    // `allocate_ui_with_layout` treats its size as an upper
                    // bound, so the pane needs its width pinning from the
                    // inside or it shrinks to its content (pitfall 21).
                    ui.set_min_width(LEFT_W);
                    options_pane(ui, catalog, state, &mut mge.render);
                    ui.add_space(style::CARD_GAP);
                    core_mods_card(ui, last_start);
                });
                ui.add_space(style::COLUMN_GAP - ui.spacing().item_spacing.x);
                let width = ui.available_width();
                ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_min_width(width);
                    modding_pane(ui, catalog, state);
                });
            });
            show_parameters(ui.ctx(), catalog, state, values);
            if let Some(preset) = state.pending_preset
                && let Some(replace) = preset_question(ui.ctx())
            {
                state.pending_preset = None;
                if replace {
                    apply_preset(catalog, state, preset);
                }
            }
        });
        self.ui.shaders.editor = Some(state);
    }
}

/// The core mods of the last start: the game reads them all, so there is nothing to choose.
fn core_mods_card(ui: &mut Ui, last_start: Option<&LastStart>) {
    let core_mods = LastStart::loaded_core_mods(last_start);
    style::card(ui, t!("shader_mods.core.title"), |ui| {
        if core_mods.is_empty() {
            ui.label(LastStart::core_mods_line(last_start));
        }
        for name in core_mods {
            ui.label(name.as_str());
        }
        style::hint(ui, t!("shader_mods.core.hint").as_ref());
    });
}

/// The left pane: quality preset, the seven feature dropdowns and the exposure
/// spinner.
///
/// Neither the preset nor the feature selections are stored: both are read back
/// out of the chain every frame, so a chain edited by hand on the right is
/// described correctly here without a sync step. A preset replaces the whole
/// chain. A changed dropdown changes only the shaders of its own effect.
fn options_pane(ui: &mut Ui, catalog: &ShaderCatalog, state: &mut ChainEditor, render: &mut RenderSettings) {
    style::card(ui, t!("shaders.setup.options"), |ui| {
        tooltip(
            ui.checkbox(&mut render.enable_shaders, t!("graphics.renderer.enable_shaders")),
            t!("graphics.renderer.enable_shaders_tip"),
        );
        tooltip(
            ui.checkbox(
                &mut render.bloom_ignores_weather,
                t!("graphics.renderer.bloom_ignores_weather"),
            ),
            t!("graphics.renderer.bloom_ignores_weather_tip"),
        );
        let labels = preset_labels();
        let mut preset = matching_preset(&state.active);
        let shown_preset = preset;
        tooltip(
            labeled_row(ui, t!("shaders.setup.quality_preset").as_ref(), |ui| {
                combo_index_localized_sized(ui, "shader_preset", &mut preset, labels.as_slice(), Some(COMBO_W));
            }),
            t!("shaders.setup.quality_preset_tip"),
        );
        if preset != shown_preset && preset != CUSTOM_PRESET {
            if preset_needs_question(shown_preset, &state.active) {
                state.pending_preset = Some(preset);
            } else {
                apply_preset(catalog, state, preset);
            }
        }

        ui.add_space(8.0);

        let mut selections = effect_selections(&state.active);
        let shown_selections = selections.clone();

        for (index, effect) in EFFECT_OPTIONS.iter().enumerate() {
            tooltip(
                labeled_row(ui, t!(effect.label).as_ref(), |ui| {
                    combo_index_localized_sized(
                        ui,
                        EFFECT_COMBO_IDS[index],
                        &mut selections[index],
                        effect.options,
                        Some(COMBO_W),
                    );
                }),
                t!(EFFECT_TIP_KEYS[index]),
            );
            // The legacy form drew the exposure spinner directly under the HDR
            // combo it belongs to, not with the other numeric settings.
            if index == 0 {
                tooltip(
                    labeled_row(ui, t!("shaders.setup.exposure_time").as_ref(), |ui| {
                        // Spinner plus unit span exactly one combo width, so the
                        // spinner's left edge lands on the dropdowns' left edge
                        // rather than floating between the two columns.
                        let spacing = ui.spacing().item_spacing.x;
                        ui.add_sized(
                            [UNIT_W, ui.spacing().interact_size.y],
                            Label::new(RichText::new(t!("shaders.setup.seconds")).color(style::MUTED)),
                        );
                        spinner_width(ui, COMBO_W - UNIT_W - spacing);
                        ui.add(
                            DragValue::new(&mut render.hdr_reaction_time)
                                .speed(0.1)
                                .range(0.01..=30.0)
                                .fixed_decimals(2),
                        );
                    }),
                    t!("shaders.setup.exposure_time_tip"),
                );
            }
        }

        for (index, (&selected, &shown)) in selections.iter().zip(&shown_selections).enumerate() {
            if selected != shown {
                catalog.set_effect(&mut state.active, index, selected);
                state.selected_active = None;
                // The place of the new shader comes from the chain of the dropdowns, which can
                // differ from the game's order of this list.
                state.sort_active(catalog);
            }
        }
    });
}

/// The right pane: the available-shader list, the active chain, and the
/// command buttons of the chain.
fn modding_pane(ui: &mut Ui, catalog: &ShaderCatalog, state: &mut ChainEditor) {
    let row_h = ui.spacing().interact_size.y;

    style::card(ui, t!("shaders.setup.available"), |ui| {
        let list_w = ui.available_width();
        list_box(ui, "available_shaders", list_w, AVAIL_H, |ui| {
            if catalog.shaders.is_empty() {
                style::hint(ui, t!("shader_mods.post.none").as_ref());
            }
            catalog_rows(ui, catalog, state, false);
        });
    });

    ui.add_space(style::CARD_GAP);
    style::card(ui, t!("shaders.setup.active"), |ui| {
        ui.horizontal_top(|ui| {
            let list_w = ui.available_width() - BTN_W - ui.spacing().item_spacing.x * 2.0;
            let (mut remove, mut opened) = (None, None);
            list_box(ui, "active_shaders", list_w, ACTIVE_H, |ui| {
                for (index, name) in state.active.iter().enumerate() {
                    // Two columns: name, then category or warning. The legacy
                    // `SysListView32` had name and category, with its headers
                    // hidden.
                    let selected = state.selected_active == Some(index);
                    let response = match state.problems.get(name) {
                        Some(problem) => warning_row(ui, selected, name, problem),
                        None => {
                            let title = catalog.title_of(name, &state.others);
                            shader_row(ui, selected, title, name, catalog.category_of(name))
                        }
                    };
                    let options = catalog.chain_shader(name, &state.others).map(|shader| &shader.options);
                    if options.is_some_and(|options| parameters_button(ui, &response, options)) {
                        opened = Some(name.clone());
                    }
                    if response.clicked() {
                        state.selected_active = Some(index);
                    }
                    if response.double_clicked() {
                        remove = Some(index);
                    }
                }
            });
            state.parameters_of = opened.or(state.parameters_of.take());
            if let Some(index) = remove {
                state.active.remove(index);
                state.selected_active = None;
            }

            ui.vertical(|ui| {
                // Each button swaps a pair: the index is the pair's upper entry.
                let selected = state.selected_active;
                let up = selected.and_then(|index| index.checked_sub(1));
                let down = selected.filter(|index| index + 1 < state.active.len());
                if move_button(ui, catalog, state, up, t!("common.actions.move_up"))
                    && let Some(upper) = up
                {
                    state.active.swap(upper, upper + 1);
                    state.selected_active = Some(upper);
                }
                if move_button(ui, catalog, state, down, t!("common.actions.move_down"))
                    && let Some(upper) = down
                {
                    state.active.swap(upper, upper + 1);
                    state.selected_active = Some(upper + 1);
                }
                ui.add_space(row_h);
                if ui
                    .add_enabled(
                        !state.active.is_empty(),
                        Button::new(t!("common.actions.clear")).min_size(vec2(BTN_W, row_h)),
                    )
                    .clicked()
                {
                    state.active.clear();
                    state.selected_active = None;
                }
            });
        });
    });

    style::hint(ui, t!("shaders.setup.double_click_hint"));
    mods_card(ui, catalog, state);
    // Only `.wgsl` files act on wgpu, so an `.fx` without one is named.
    if !catalog.fx_only.is_empty() {
        tooltip(
            ui.label(RichText::new(t!("shader_mods.post.fx_only", count = catalog.fx_only.len())).color(style::WARN)),
            catalog.fx_only.join("\n"),
        );
    }
}

/// The rows of the available shaders: those that mods control, or the others. Every shader stays
/// listed, active or not.
fn catalog_rows(ui: &mut Ui, catalog: &ShaderCatalog, state: &mut ChainEditor, of_mods: bool) {
    for (index, shader) in catalog.shaders.iter().enumerate() {
        if shader.of_mod != of_mods {
            continue;
        }
        let selected = state.selected_available == Some(index);
        let response = match &shader.problem {
            Some(problem) => warning_row(ui, selected, &shader.name, problem),
            None => shader_row(ui, selected, &shader.title, &shader.name, &shader.category),
        };
        if parameters_button(ui, &response, &shader.options) {
            state.parameters_of = Some(shader.name.clone());
        }
        if response.clicked() {
            state.selected_available = Some(index);
        }
        if response.double_clicked() {
            state.selected_available = Some(index);
            catalog.insert_sorted(&mut state.active, &shader.name);
            // insert_sorted does not know the names outside the catalog.
            state.sort_active(catalog);
        }
    }
}

/// The shaders that mods control. The list is closed at first, because it can be long and the
/// player has nothing to adjust there. A double click still adds one to the chain, for a shader
/// file that comes without a mod to turn it on.
fn mods_card(ui: &mut Ui, catalog: &ShaderCatalog, state: &mut ChainEditor) {
    let count = catalog.shaders.iter().filter(|shader| shader.of_mod).count();
    if count == 0 {
        return;
    }
    ui.add_space(style::CARD_GAP);
    style::card(ui, t!("shaders.setup.mods"), |ui| {
        ui.horizontal(|ui| {
            ui.label(t!("shaders.setup.mods_count", count = count));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = if state.mods_shown {
                    t!("shaders.setup.mods_hide")
                } else {
                    t!("shaders.setup.mods_show")
                };
                let size = [BTN_W, ui.spacing().interact_size.y];
                if ui.add_sized(size, Button::new(text)).clicked() {
                    state.mods_shown = !state.mods_shown;
                }
            });
        });
        if state.mods_shown {
            style::hint(ui, t!("shaders.setup.mods_hint"));
            let width = ui.available_width();
            list_box(ui, "mod_shaders", width, MODS_H, |ui| catalog_rows(ui, catalog, state, true));
        }
    });
}

/// The small button at the right end of the row of a shader that has options. True when it was
/// clicked.
fn parameters_button(ui: &mut Ui, row: &Response, options: &[PostOption]) -> bool {
    if options.is_empty() {
        return false;
    }
    let mut place = row.rect.shrink2(vec2(0.0, 2.0));
    place.set_right(place.right() - PARAMETERS_MARGIN);
    place.set_left(place.right() - BTN_W);
    ui.put(
        place,
        Button::new(RichText::new(t!("shaders.setup.parameters")).small()).small(),
    )
    .clicked()
}

/// The parameters of a shader in a window over the page. The menu in the game has the same ones,
/// with the texts of the same file.
fn show_parameters(ctx: &Context, catalog: &ShaderCatalog, state: &mut ChainEditor, values: &mut ShaderValues) {
    let Some(name) = state.parameters_of.as_deref() else {
        return;
    };
    let options = catalog
        .chain_shader(name, &state.others)
        .map_or(&[][..], |shader| &shader.options);
    let mut close = false;
    let response = Modal::new(Id::new("shader_parameters")).show(ctx, |ui| {
        ui.set_width(QUESTION_W);
        let title = t!("shaders.setup.parameters_of", name = catalog.title_of(name, &state.others));
        ui.label(RichText::new(title).strong());
        ui.add_space(6.0);
        for option in options {
            option_row(ui, name, option, values);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let changed = options.iter().any(|option| values.get(name, option) != option.default);
            let reset = Button::new(t!("shaders.setup.parameters_reset"));
            if ui.add_enabled(changed, reset).clicked() {
                for option in options {
                    if values.get(name, option) != option.default {
                        values.set(name, &option.name, option.default);
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let size = [BTN_W, ui.spacing().interact_size.y];
                close = ui.add_sized(size, Button::new(t!("common.actions.close"))).clicked();
            });
        });
    });
    if close || response.should_close() {
        state.parameters_of = None;
    }
}

fn option_row(ui: &mut Ui, shader: &str, option: &PostOption, values: &mut ShaderValues) {
    let before = values.get(shader, option);
    let mut value = before;
    let response = if option.switch {
        let mut on = value > 0.5;
        let response = ui.checkbox(&mut on, &option.label);
        if response.changed() {
            value = f32::from(u8::from(on));
        }
        response
    } else {
        let step = option.step.unwrap_or(0.01);
        let mut spinner = DragValue::new(&mut value).speed(step * 0.2).max_decimals(4);
        if let Some((least, most)) = option.range {
            spinner = spinner.range(least..=most);
        }
        spin_row(ui, &option.label, true, spinner)
    };
    if !option.about.is_empty() {
        tooltip(response, &option.about);
    }
    if value != before {
        values.set(shader, &option.name, value);
    }
}

/// Move up or Move down: true when it was clicked. It swaps the entries `upper` and `upper + 1`
/// of the list. It is off when there is no such pair, and when the game would sort the pair
/// back (W805); then its tooltip says why.
fn move_button(
    ui: &mut Ui,
    catalog: &ShaderCatalog,
    state: &ChainEditor,
    upper: Option<usize>,
    label: impl Into<WidgetText>,
) -> bool {
    let row_h = ui.spacing().interact_size.y;
    let blocker = upper.and_then(|upper| {
        let block = catalog.swap_blocker(&state.active, upper, &state.others)?;
        Some((upper, block))
    });
    let response = ui.add_enabled(
        upper.is_some() && blocker.is_none(),
        Button::new(label).min_size(vec2(BTN_W, row_h)),
    );
    let Some((upper, block)) = blocker else {
        return response.clicked();
    };

    let reason = match block {
        SwapBlock::Categories(first, second) => t!("shaders.setup.move_blocked", first = first, second = second),
        SwapBlock::Adjust => t!(
            "shaders.setup.move_blocked_adjust",
            first = catalog.title_of(&state.active[upper], &state.others),
            second = catalog.title_of(&state.active[upper + 1], &state.others)
        ),
    };
    response.on_disabled_hover_text(reason);
    false
}

/// A row with the title of a shader and its category. The tooltip gives the file, which is the
/// name in `mgeXE.toml` and in the log.
fn shader_row(ui: &mut Ui, selected: bool, title: &str, name: &str, category: &str) -> Response {
    let job = preview_job(ui, title, category, NAME_COL_W);
    tooltip(selectable_label(ui, selected, job), format!("{name}.wgsl"))
}

/// A row with the name of a shader and a warning beside it. The tooltip gives
/// the reason.
fn warning_row(ui: &mut Ui, selected: bool, name: &str, problem: &ShaderProblem) -> Response {
    let (warning, reason) = match problem {
        ShaderProblem::NotFound => (t!("shaders.warnings.not_found"), t!("shaders.warnings.not_found_tip")),
        ShaderProblem::BadHeader(reason) => (
            t!("shaders.warnings.bad_header"),
            t!("shaders.warnings.bad_header_tip", reason = reason),
        ),
    };
    let mut job = preview_job(ui, name, &warning, NAME_COL_W);
    if let Some(section) = job.sections.last_mut() {
        section.format.color = style::WARN;
    }
    tooltip(selectable_label(ui, selected, job), reason)
}

/// A bordered, fixed-size scrolling list, standing in for the WinForms `ListBox`
/// and `ListView`.
///
/// Three things here are load-bearing. The box is pinned with `set_min_size` as
/// well as `set_max_size`, because an allocation is only an upper bound and a
/// short list would otherwise collapse the box to its contents (pitfall 21).
/// The layout is re-established as `top_down_justified` rather than inherited:
/// the active list sits inside a `horizontal_top` row, so without it the rows lay out
/// left to right. The `_justified` variant is what makes a selected row highlight the
/// full width, as the `ListView`'s `FullRowSelect` did.
fn list_box(ui: &mut Ui, id: &'static str, width: f32, height: f32, contents: impl FnOnce(&mut Ui)) {
    let stroke = ui.visuals().widgets.inactive.bg_stroke;
    let padding = 2.0 * (LIST_MARGIN + stroke.width);
    let outer = vec2(width, height);
    ui.allocate_ui_with_layout(outer, Layout::top_down(Align::Min), |ui| {
        ui.set_min_size(outer);
        ui.set_max_size(outer);
        Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(stroke)
            .corner_radius(2.0)
            .inner_margin(Margin::same(LIST_MARGIN as i8))
            .show(ui, |ui| {
                let inner = vec2(width - padding, height - padding);
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
                    ui.with_layout(Layout::top_down_justified(Align::Min), contents);
                });
            });
    });
}

/// Asks whether a preset may replace the chain. Returns the answer once the player gives one.
fn preset_question(ctx: &Context) -> Option<bool> {
    let mut answer = None;
    let response = Modal::new(Id::new("shader_preset_question")).show(ctx, |ui| {
        ui.set_width(QUESTION_W);
        ui.label(RichText::new(t!("shaders.setup.preset_question_title")).strong());
        ui.add_space(6.0);
        ui.add(Label::new(t!("shaders.setup.preset_question")).wrap());
        ui.add_space(10.0);
        let height = ui.spacing().interact_size.y;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_sized([BTN_W, height], Button::new(t!("common.actions.cancel")))
                    .clicked()
                {
                    answer = Some(false);
                }
                if ui
                    .add_sized([BTN_W, height], Button::new(t!("common.actions.continue")))
                    .clicked()
                {
                    answer = Some(true);
                }
            });
        });
    });
    if response.should_close() && answer.is_none() {
        answer = Some(false);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_asks_only_over_a_chain_of_the_players_own() {
        let chain = vec!["Bloom".to_owned()];
        assert!(preset_needs_question(CUSTOM_PRESET, &chain));
        assert!(!preset_needs_question(CUSTOM_PRESET, &[]));
        assert!(!preset_needs_question(0, &chain));
    }

    /// W805 (verdict 1244 C1): the page shows a saved chain in the game's order, but only a change
    /// writes that order into the settings, and with them into mgeXE.toml.
    #[test]
    fn the_sort_at_open_changes_only_the_list() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
        let catalog = ShaderCatalog::scan(&root);
        let mut settings = Settings::default();
        settings.shaders.chain = ["Eye Adaptation (HDR)", "Bloom", "SSAO S_A"].map(str::to_owned).to_vec();
        settings.render.enable_shaders = false;
        let saved = settings.clone();

        let chain = &settings.shaders.chain;
        let mut state = ChainEditor::new(&catalog, chain, chain_problems(&root, chain), chain_shaders(&root, chain));
        assert_eq!(state.active, ["SSAO S_A", "Bloom", "Eye Adaptation (HDR)"]);
        state.edit(&mut settings, |_, _| {});
        assert_eq!(settings, saved);

        state.edit(&mut settings, |state, _| drop(state.active.remove(1)));
        assert_eq!(settings.shaders.chain, ["SSAO S_A", "Eye Adaptation (HDR)"]);
        assert_eq!(state.source, settings.shaders.chain);
        // The switch is the player's; only the first shader of an empty chain turns it on.
        assert!(!settings.render.enable_shaders);
        state.edit(&mut settings, |state, _| state.active.clear());
        assert!(!settings.render.enable_shaders);
        state.edit(&mut settings, |state, _| state.active.push("SSAO S_A".to_owned()));
        assert!(settings.render.enable_shaders);
    }
}
