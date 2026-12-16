//! The **Set active shaders** window, and the Shader mods page of the main window.
//!
//! A preset-and-feature pane on the left and the manual chain editor on the
//! right behind the `Modding >>>` toggle. The seven feature dropdowns are
//! *derived* from the chain rather than stored beside it. Changing one changes
//! only the shaders of its own effect.

use std::collections::BTreeMap;

use eframe::egui::{
    Align, Button, CentralPanel, Context, DragValue, Frame, Grid, Id, Label, Layout, Margin, Modal, Panel, Response,
    RichText, ScrollArea, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WidgetText, vec2,
};
use mge_config::Settings;
use rust_i18n::t;

use crate::{
    app::GuiApp,
    last_start::LastStart,
    shaders::{
        CUSTOM_PRESET, EFFECT_OPTIONS, ShaderCatalog, ShaderInfo, ShaderProblem, SwapBlock, chain_problems, chain_shaders,
        effect_selections, matching_preset, preset_labels,
    },
    style,
};

use super::widgets::{
    combo_index_localized_sized, labeled_row, preview_job, right_aligned, selectable_label, spinner_width, tooltip,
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
/// Name-column width of the active-chain rows (legacy `lvActive` column 0) and
/// of the rows with a warning.
const NAME_COL_W: f32 = 180.0;
/// Inner margin between a list box's border and its rows.
const LIST_MARGIN: f32 = 2.0;

/// Collapsed and expanded window sizes, the two states `Modding >>>` toggles
/// between. They differ in height as well as width: the modding pane is the
/// taller of the two, and denser egui rows would otherwise leave the collapsed
/// state with dead air above its buttons. The collapsed width is wide enough
/// for Polish and Russian effect labels beside their combo boxes. The expanded
/// width has room for a warning beside a name of the active chain.
const COLLAPSED_SIZE: [f32; 2] = [382.0, 344.0];
const EXPANDED_SIZE: [f32; 2] = [856.0, 456.0];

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

pub(crate) struct ShaderDialogs {
    pub(crate) catalog: ShaderCatalog,
    pub(crate) setup: Option<ShaderSetupState>,
}

pub struct ShaderSetupState {
    pub active: Vec<String>,
    /// The problems of the chain's shaders when the window opened, by name.
    pub problems: BTreeMap<String, ShaderProblem>,
    /// The chain's shaders when the window opened, by name ([`chain_shaders`]): the sort reads
    /// the names that the catalog does not list from here.
    pub others: BTreeMap<String, ShaderInfo>,
    /// Draft exposure time, committed to the settings by `Save` only, so
    /// `Cancel` discards it along with the chain.
    pub hdr_time: f32,
    pub selected_available: Option<usize>,
    pub selected_active: Option<usize>,
    /// Whether the modding pane is shown; drives the window width.
    pub expanded: bool,
    /// The first native viewport frame is rendered while hidden on Windows, then
    /// the next frame reveals it to avoid the non-root viewport white flash.
    pub viewport_ready: bool,
    /// The preset that waits for the player's answer: it replaces a chain of the player's own.
    pub pending_preset: Option<usize>,
}

impl ShaderSetupState {
    /// The state of the window for the saved `chain`. The list shows the chain in the order that
    /// the game uses (W805). This changes only the list: only Done writes it into the settings,
    /// so a window closed with Cancel leaves the saved chain as it was.
    fn new(
        catalog: &ShaderCatalog,
        chain: &[String],
        problems: BTreeMap<String, ShaderProblem>,
        others: BTreeMap<String, ShaderInfo>,
        hdr_time: f32,
    ) -> Self {
        let mut state = Self {
            active: chain.to_vec(),
            problems,
            others,
            hdr_time,
            selected_available: None,
            selected_active: None,
            expanded: false,
            viewport_ready: false,
            pending_preset: None,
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

    /// Done: the list and the exposure time go into the settings.
    fn commit(self, mge: &mut Settings) {
        mge.render.hdr_reaction_time = self.hdr_time;
        mge.shaders.chain = self.active;
        mge.render.enable_shaders = !mge.shaders.chain.is_empty();
    }
}

/// The width of the preset question, the width of the About modal.
const QUESTION_W: f32 = 370.0;

/// A preset replaces the whole chain. A chain that no preset makes is the player's own work,
/// so a preset over it asks first.
fn preset_needs_question(shown_preset: usize, active: &[String]) -> bool {
    shown_preset == CUSTOM_PRESET && !active.is_empty()
}

fn apply_preset(catalog: &ShaderCatalog, state: &mut ShaderSetupState, preset: usize) {
    state.active = catalog.preset_chain(preset);
    state.selected_active = None;
}

/// What the window body decided this frame.
enum Act {
    Done,
    Close,
}

impl GuiApp {
    /// Opens the window. It reads the shader files now, so both lists show the
    /// files and their problems of this moment.
    pub(crate) fn open_shader_setup(&mut self) {
        let root = self.store.root();
        let chain = &self.settings.mge.shaders.chain;
        self.ui.shaders.catalog = ShaderCatalog::scan(root);
        self.ui.shaders.setup = Some(ShaderSetupState::new(
            &self.ui.shaders.catalog,
            chain,
            chain_problems(root, chain),
            chain_shaders(root, chain),
            self.settings.mge.render.hdr_reaction_time,
        ));
    }

    /// Called every frame from `show_dialogs`; renders the child window while
    /// the setup state exists.
    pub(super) fn show_shader_setup_dialog(&mut self, ctx: &Context) {
        let Some(state) = self.ui.shaders.setup.as_ref() else {
            return;
        };

        let size = if state.expanded { EXPANDED_SIZE } else { COLLAPSED_SIZE };
        let viewport_ready = state.viewport_ready;
        let mut builder = ViewportBuilder::default()
            .with_title(t!("shaders.setup.title"))
            .with_inner_size(size)
            .with_resizable(false)
            .with_clamp_size_to_monitor_size(true)
            .with_visible(viewport_ready);
        if let Some(icon) = crate::load_icon() {
            builder = builder.with_icon(icon);
        }

        ctx.show_viewport_immediate(ViewportId::from_hash_of("mge_shader_setup"), builder, |ui, _class| {
            self.shader_setup_body(ui)
        });

        if let Some(state) = self.ui.shaders.setup.as_mut()
            && !state.viewport_ready
        {
            state.viewport_ready = true;
            ctx.request_repaint();
        }
    }

    fn shader_setup_body(&mut self, ui: &mut Ui) {
        let Some(mut state) = self.ui.shaders.setup.take() else {
            return;
        };

        // Dropped: the window closes and the draft goes with it, which is what
        // the legacy form's `CancelButton` did.
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            return;
        }

        let mut act = None;
        let mut toggled = false;

        let row_h = ui.spacing().interact_size.y;
        // The `ui.horizontal` wrapper is load-bearing here; see pitfall 23.
        Panel::bottom("shader_setup_footer").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_sized([BTN_W, row_h], Button::new(t!("common.actions.cancel")))
                        .clicked()
                    {
                        act = Some(Act::Close);
                    }
                    if ui.add_sized([BTN_W, row_h], Button::new(t!("common.actions.done"))).clicked() {
                        act = Some(Act::Done);
                    }
                });
            });
            ui.add_space(4.0);
        });

        CentralPanel::default().show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let height = ui.available_height();
                ui.allocate_ui_with_layout(vec2(LEFT_W, height), Layout::top_down(Align::Min), |ui| {
                    // `allocate_ui_with_layout` treats its size as an upper
                    // bound, so the pane needs its width pinning from the
                    // inside or it shrinks to its content (pitfall 21).
                    ui.set_min_width(LEFT_W);
                    toggled = options_pane(ui, &self.ui.shaders.catalog, &mut state);
                });
                if state.expanded {
                    let width = ui.available_width();
                    ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_width(width);
                        modding_pane(ui, &self.ui.shaders.catalog, &mut state);
                    });
                }
            });
        });

        if let Some(preset) = state.pending_preset
            && let Some(replace) = preset_question(ui.ctx())
        {
            state.pending_preset = None;
            if replace {
                apply_preset(&self.ui.shaders.catalog, &mut state, preset);
            }
        }

        if toggled {
            state.expanded = !state.expanded;
            // An immediate viewport's builder is replaced wholesale each frame
            // rather than diffed into commands, so the resize has to be asked
            // for explicitly.
            let size = if state.expanded { EXPANDED_SIZE } else { COLLAPSED_SIZE };
            ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(Vec2::from(size)));
        }

        match act {
            Some(Act::Done) => {
                state.commit(&mut self.settings.mge);
                self.set_success(t!("shaders.messages.chain_applied").into_owned());
            }
            Some(Act::Close) => {}
            None => self.ui.shaders.setup = Some(state),
        }
    }

    /// The Shader mods page: the post shaders of the shader folder and the core mods of the last
    /// start. Only `.wgsl` files act on wgpu, so an `.fx` without one is named.
    pub(crate) fn show_shader_mods(&mut self, ui: &mut Ui) {
        let catalog = &self.ui.shaders.catalog;
        let chain = &self.settings.mge.shaders.chain;
        style::card(ui, t!("shader_mods.post.title"), |ui| {
            if catalog.shaders.is_empty() {
                style::hint(ui, t!("shader_mods.post.none").as_ref());
            }
            Grid::new("shader_mods").num_columns(3).show(ui, |ui| {
                for shader in &catalog.shaders {
                    ui.label(shader.name.as_str());
                    ui.label(RichText::new(shader.category.as_str()).color(style::MUTED));
                    match &shader.problem {
                        Some(problem) => {
                            let reason = match problem {
                                ShaderProblem::NotFound => t!("shader_mods.post.unreadable").into_owned(),
                                ShaderProblem::BadHeader(reason) => reason.clone(),
                            };
                            tooltip(
                                ui.label(RichText::new(t!("shader_mods.post.problem")).color(style::BAD)),
                                reason,
                            );
                        }
                        None if chain.contains(&shader.name) => {
                            ui.label(RichText::new(t!("shader_mods.post.active")).color(style::GOOD));
                        }
                        None => {
                            ui.label(RichText::new(t!("shader_mods.post.available")).color(style::MUTED));
                        }
                    }
                    ui.end_row();
                }
            });
            if !catalog.fx_only.is_empty() {
                tooltip(
                    ui.label(
                        RichText::new(t!("shader_mods.post.fx_only", count = catalog.fx_only.len())).color(style::WARN),
                    ),
                    catalog.fx_only.join("\n"),
                );
            }
        });

        ui.add_space(3.0);
        let core_mods = LastStart::loaded_core_mods(self.last_start.as_ref());
        style::card(ui, t!("shader_mods.core.title"), |ui| {
            if core_mods.is_empty() {
                ui.label(LastStart::core_mods_line(self.last_start.as_ref()));
            }
            for name in core_mods {
                ui.label(name.as_str());
            }
            style::hint(ui, t!("shader_mods.core.hint").as_ref());
        });
    }
}

/// The left pane: quality preset, the seven feature dropdowns, the exposure
/// spinner, and the pane toggle. Returns whether the toggle was clicked.
///
/// Neither the preset nor the feature selections are stored: both are read back
/// out of the chain every frame, so a chain edited by hand on the right is
/// described correctly here without a sync step. A preset replaces the whole
/// chain. A changed dropdown changes only the shaders of its own effect.
fn options_pane(ui: &mut Ui, catalog: &ShaderCatalog, state: &mut ShaderSetupState) -> bool {
    style::card(ui, t!("shaders.setup.options"), |ui| {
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
                            DragValue::new(&mut state.hdr_time)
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

    ui.add_space(8.0);
    let row_h = ui.spacing().interact_size.y;
    let mut toggled = false;
    right_aligned(ui, |ui| {
        let label = if state.expanded {
            t!("shaders.setup.modding_collapse")
        } else {
            t!("shaders.setup.modding_expand")
        };
        if ui.add_sized([98.0, row_h], Button::new(label)).clicked() {
            toggled = true;
        }
    });
    toggled
}

/// The right pane: the available-shader list, the active chain, and the
/// command buttons of the chain.
fn modding_pane(ui: &mut Ui, catalog: &ShaderCatalog, state: &mut ShaderSetupState) {
    let row_h = ui.spacing().interact_size.y;

    style::card(ui, t!("shaders.setup.available"), |ui| {
        let list_w = ui.available_width();
        list_box(ui, "available_shaders", list_w, AVAIL_H, |ui| {
            // Every shader stays listed, active or not.
            for (index, shader) in catalog.shaders.iter().enumerate() {
                let selected = state.selected_available == Some(index);
                let response = match &shader.problem {
                    Some(problem) => warning_row(ui, selected, &shader.name, problem),
                    None => selectable_label(ui, selected, shader.name.as_str()),
                };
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
        });
    });

    style::card(ui, t!("shaders.setup.active"), |ui| {
        ui.horizontal_top(|ui| {
            let list_w = ui.available_width() - BTN_W - ui.spacing().item_spacing.x * 2.0;
            let mut remove = None;
            list_box(ui, "active_shaders", list_w, ACTIVE_H, |ui| {
                for (index, name) in state.active.iter().enumerate() {
                    // Two columns: name, then category or warning. The legacy
                    // `SysListView32` had name and category, with its headers
                    // hidden.
                    let selected = state.selected_active == Some(index);
                    let response = match state.problems.get(name) {
                        Some(problem) => warning_row(ui, selected, name, problem),
                        None => {
                            let job = preview_job(ui, name, catalog.category_of(name), NAME_COL_W);
                            selectable_label(ui, selected, job)
                        }
                    };
                    if response.clicked() {
                        state.selected_active = Some(index);
                    }
                    if response.double_clicked() {
                        remove = Some(index);
                    }
                }
            });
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
}

/// Move up or Move down: true when it was clicked. It swaps the entries `upper` and `upper + 1`
/// of the list. It is off when there is no such pair, and when the game would sort the pair
/// back (W805); then its tooltip says why.
fn move_button(
    ui: &mut Ui,
    catalog: &ShaderCatalog,
    state: &ShaderSetupState,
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
            first = state.active[upper],
            second = state.active[upper + 1]
        ),
    };
    response.on_disabled_hover_text(reason);
    false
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
        let chain = vec!["Bloom Fine".to_owned()];
        assert!(preset_needs_question(CUSTOM_PRESET, &chain));
        assert!(!preset_needs_question(CUSTOM_PRESET, &[]));
        assert!(!preset_needs_question(0, &chain));
    }

    /// W805 (verdict 1244 C1): the window shows a saved chain in the game's order, but only Done
    /// writes that order into the settings. Cancel drops the state, so the settings, and with
    /// them mgeXE.toml, keep the chain as it was.
    #[test]
    fn the_sort_at_open_changes_only_the_list() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
        let catalog = ShaderCatalog::scan(&root);
        let mut settings = Settings::default();
        settings.shaders.chain = ["Eye Adaptation (HDR)", "Bloom Fine", "SSAO Fast"]
            .map(str::to_owned)
            .to_vec();
        let saved = settings.clone();

        let chain = &settings.shaders.chain;
        let state = ShaderSetupState::new(
            &catalog,
            chain,
            chain_problems(&root, chain),
            chain_shaders(&root, chain),
            1.0,
        );
        assert_eq!(state.active, ["SSAO Fast", "Bloom Fine", "Eye Adaptation (HDR)"]);
        // Cancel: the window drops its state.
        drop(state);
        assert_eq!(settings, saved);

        let chain = &settings.shaders.chain;
        let state = ShaderSetupState::new(&catalog, chain, BTreeMap::new(), BTreeMap::new(), 1.0);
        state.commit(&mut settings);
        assert_eq!(settings.shaders.chain, ["SSAO Fast", "Bloom Fine", "Eye Adaptation (HDR)"]);
    }
}
