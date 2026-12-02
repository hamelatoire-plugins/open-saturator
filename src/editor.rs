use crate::dsp::curves::Curve;
use crate::dsp::saturator::{auto_gain, harmonics, MAX_CHANNELS};
use crate::presets::{current, KEPT, PRESETS};
use crate::user_presets::{Factory, PresetMenu};
use crate::{CurveType, OversamplingFactor, SaturatorParams, SaturatorPlugin, Shared};
use egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2};
use nice_plug::{context::gui::GuiContext, editor::dpi::LogicalSize, prelude::*};
use nice_plug_egui::{
    create_egui_editor, resizable_window::ResizableWindow, EguiEditor, EguiEditorState,
    EguiNiceSettings, NiceEguiApp, RepaintNotifier,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const BACKGROUND: Color32 = Color32::from_rgb(22, 18, 18);
const PANEL: Color32 = Color32::from_rgb(36, 29, 28);
const GRAPH: Color32 = Color32::from_rgb(16, 13, 13);
const GRID: Color32 = Color32::from_rgb(52, 43, 41);
const LABEL: Color32 = Color32::from_rgb(160, 145, 138);
const ACCENT: Color32 = Color32::from_rgb(245, 140, 60);
const CURVE: Color32 = Color32::from_rgb(255, 196, 110);
const EVEN: Color32 = Color32::from_rgb(110, 200, 170);
const HOT: Color32 = Color32::from_rgb(255, 90, 80);

const HARMONICS: usize = 16;
/// The harmonics view's floor, relative to the fundamental.
const HARMONIC_FLOOR_DB: f32 = -90.0;
const METER_FLOOR_DB: f32 = -60.0;
const METER_TOP_DB: f32 = 6.0;
/// The level the harmonics are shown at when nothing is playing.
const IDLE_LEVEL_DB: f32 = -6.0;
/// The controls under the graphs: two rows in the simple view, three in the advanced one. The
/// window stays the same size, so the graphs take the height the simple view gives up.
const SIMPLE_STRIP_HEIGHT: f32 = 66.0;
const ADVANCED_STRIP_HEIGHT: f32 = 102.0;

/// The window's size when it first opens.
const WINDOW_SIZE: LogicalSize<f32> = LogicalSize::new(920.0, 560.0);
const MIN_SIZE: LogicalSize<f32> = LogicalSize::new(880.0, 480.0);

pub type Editor = EguiEditor<SaturatorEditor>;

pub fn default_state() -> Arc<EguiEditorState> {
    EguiEditorState::from_size(WINDOW_SIZE, 1.0)
}

pub fn create(
    editor_state: Arc<EguiEditorState>,
    params: Arc<SaturatorParams>,
    shared: Arc<Shared>,
) -> Option<Editor> {
    create_egui_editor(
        editor_state,
        RepaintNotifier::new(),
        EguiNiceSettings::new()
            .with_resize_hint(ResizeHint::resizable().with_min_logical_size(MIN_SIZE)),
        SaturatorEditor {
            presets: PresetMenu::new(SaturatorPlugin::NAME, SaturatorPlugin::CLAP_ID, &KEPT, params.user_preset.clone()),
            params,
            shared,
            gui: None,
            state: State::default(),
        },
    )
}

/// What the display remembers between frames: meter levels in dB, falling slowly.
struct State {
    input_db: [f32; MAX_CHANNELS],
    output_db: [f32; MAX_CHANNELS],
    /// The loudest output since the window opened or the readout was clicked.
    output_max_db: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            input_db: [METER_FLOOR_DB; MAX_CHANNELS],
            output_db: [METER_FLOOR_DB; MAX_CHANNELS],
            output_max_db: f32::NEG_INFINITY,
        }
    }
}

pub struct SaturatorEditor {
    params: Arc<SaturatorParams>,
    shared: Arc<Shared>,
    /// Only set while the window is open.
    gui: Option<GuiContext>,
    state: State,
    /// The preset menu, with the factory presets and the user presets (ADR 0014).
    presets: PresetMenu,
}

impl NiceEguiApp for SaturatorEditor {
    fn build(
        &mut self,
        ctx: egui::Context,
        gui: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        let mut style = (*ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BACKGROUND;
        style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.6);
        ctx.set_global_style(style);
        self.gui = Some(gui);
        self.presets.refresh();
        Ok(())
    }

    fn editor_closed(&mut self) {
        self.gui = None;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        let Some(gui) = self.gui.as_ref() else {
            return;
        };
        let setter = &gui.param_setter();
        let (params, shared, state, presets) = (&*self.params, &*self.shared, &mut self.state, &mut self.presets);

        // The meters move all the time, so draw every frame.
        ui.ctx().request_repaint();
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        for ch in 0..MAX_CHANNELS {
            let input = util::gain_to_db(shared.input_peak[ch].swap(0.0, Ordering::Relaxed));
            let output = util::gain_to_db(shared.output_peak[ch].swap(0.0, Ordering::Relaxed));
            state.input_db[ch] = input.max(state.input_db[ch] - 20.0 * dt).max(METER_FLOOR_DB);
            state.output_db[ch] = output.max(state.output_db[ch] - 20.0 * dt).max(METER_FLOOR_DB);
            state.output_max_db = state.output_max_db.max(output);
        }

        ResizableWindow::new("resize")
            .min_size(Vec2::new(MIN_SIZE.width, MIN_SIZE.height))
            .show(ui, |ui| {
                egui::Frame::default().inner_margin(10.0).show(ui, |ui| {
                    let advanced = params.advanced_view.load(Ordering::Relaxed);
                    top_bar(ui, gui, setter, params, advanced, presets);
                    ui.add_space(8.0);
                    let full = ui.available_rect_before_wrap();
                    let strip_height = if advanced { ADVANCED_STRIP_HEIGHT } else { SIMPLE_STRIP_HEIGHT };
                    let main_bottom = full.bottom() - strip_height - 8.0;
                    let curve_size = (main_bottom - full.top()).min(full.width() * 0.45);
                    let curve_rect = Rect::from_min_size(full.min, Vec2::splat(curve_size));
                    let meter_rect = Rect::from_min_max(
                        Pos2::new(full.right() - 112.0, full.top()),
                        Pos2::new(full.right(), main_bottom),
                    );
                    let harmonic_rect = Rect::from_min_max(
                        Pos2::new(curve_rect.right() + 8.0, full.top()),
                        Pos2::new(meter_rect.left() - 8.0, main_bottom),
                    );
                    let strip_rect = Rect::from_min_max(
                        Pos2::new(full.left(), main_bottom + 8.0),
                        full.max,
                    );
                    let level = state.input_db[0].max(state.input_db[1]);
                    transfer_curve(ui, curve_rect, params, level);
                    harmonic_view(ui, harmonic_rect, params, level);
                    meters(ui, meter_rect, state);
                    controls(ui, strip_rect, setter, params, advanced);
                    ui.allocate_rect(full, Sense::hover());
                });
            });
    }
}

fn set<P: Param>(setter: &ParamSetter, param: &P, value: P::Plain) {
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

fn top_bar(
    ui: &mut egui::Ui,
    gui: &GuiContext,
    setter: &ParamSetter,
    params: &SaturatorParams,
    advanced: bool,
    presets: &mut PresetMenu,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("OPEN SATURATOR").size(17.0).strong().color(Color32::from_gray(230)));
        ui.add_space(16.0);
        for (text, value, hover) in [
            ("SIMPLE", false, "The main controls only. The hidden ones keep working as set"),
            ("ADVANCED", true, "Every control: bias, emphasis, the DC filter and oversampling"),
        ] {
            if ui.add_sized([84.0, 22.0], egui::Button::selectable(advanced == value, text)).on_hover_text(hover).clicked() {
                params.advanced_view.store(value, Ordering::Relaxed);
            }
        }
        ui.add_space(16.0);
        ui.label(RichText::new("Preset").color(LABEL));
        let factory: Vec<Factory> = PRESETS.iter().map(|p| Factory { name: p.name, description: p.description }).collect();
        let selected = current(params).and_then(|c| PRESETS.iter().position(|p| p.name == c.name));
        if let Some(preset) = presets.ui(ui, params, gui, &factory, selected).and_then(|i| PRESETS.get(i)) {
            preset.apply(params, gui);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if advanced {
                let current = params.oversampling.value();
                egui::ComboBox::from_id_salt("oversampling")
                    .width(110.0)
                    .selected_text(format!("Oversampling {}", OversamplingFactor::variants()[current.to_index()]))
                    .show_ui(ui, |ui| {
                        for i in 0..OversamplingFactor::variants().len() {
                            let option = OversamplingFactor::from_index(i);
                            if ui.selectable_label(option == current, OversamplingFactor::variants()[i]).clicked() {
                                set(setter, &params.oversampling, option);
                            }
                        }
                    })
                    .response
                    .on_hover_text("Runs the curve at a higher rate to keep aliasing down, at the cost of a little latency and CPU");
            } else {
                hidden_warning(ui, params);
            }
        });
    });
}

/// In the simple view, names the controls it hides that are still shaping the sound. Clicking
/// it opens the advanced view.
fn hidden_warning(ui: &mut egui::Ui, params: &SaturatorParams) {
    let hidden = params.hidden_changes();
    if hidden.is_empty() {
        return;
    }
    let text = format!("Also set in Advanced: {}", hidden.join(", "));
    let label = egui::Label::new(RichText::new(text).size(11.0).color(ACCENT)).truncate().sense(Sense::click());
    if ui.add(label).on_hover_text("These controls are hidden here but still shape the sound. Click to show them").clicked() {
        params.advanced_view.store(true, Ordering::Relaxed);
    }
}

/// The curve as heard: drive, bias, the offset the DC filter takes out, and the auto gain.
fn heard_curve(params: &SaturatorParams) -> impl Fn(f32) -> f32 {
    let settings = params.settings();
    let curve: Curve = params.curve.value().curve();
    let offset = if settings.dc_block { curve.shape(settings.bias) } else { 0.0 };
    let gain = if settings.auto_gain { auto_gain(curve, settings.drive, settings.bias) } else { 1.0 };
    move |x| (curve.shape(settings.drive * x + settings.bias) - offset) * gain
}

fn transfer_curve(ui: &mut egui::Ui, rect: Rect, params: &SaturatorParams, level_db: f32) {
    const RANGE: f32 = 1.5;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, PANEL);
    let plot = rect.shrink2(Vec2::new(14.0, 14.0));
    painter.rect_filled(plot, 0.0, GRAPH);
    let to_screen = |x: f32, y: f32| {
        Pos2::new(
            plot.center().x + x / RANGE * plot.width() / 2.0,
            plot.center().y - (y / RANGE).clamp(-1.02, 1.02) * plot.height() / 2.0,
        )
    };
    for v in [-1.0, -0.5, 0.5, 1.0] {
        let stroke = Stroke::new(1.0_f32, if f32::abs(v) == 1.0 { GRID.gamma_multiply(1.6) } else { GRID });
        painter.line_segment([to_screen(v, -RANGE), to_screen(v, RANGE)], stroke);
        painter.line_segment([to_screen(-RANGE, v), to_screen(RANGE, v)], stroke);
    }
    let axis = Stroke::new(1.0_f32, GRID.gamma_multiply(2.2));
    painter.line_segment([to_screen(0.0, -RANGE), to_screen(0.0, RANGE)], axis);
    painter.line_segment([to_screen(-RANGE, 0.0), to_screen(RANGE, 0.0)], axis);
    // Unity, for comparison.
    painter.add(Shape::dashed_line(
        &[to_screen(-RANGE, -RANGE), to_screen(RANGE, RANGE)],
        Stroke::new(1.0_f32, LABEL.gamma_multiply(0.4)),
        4.0,
        4.0,
    ));
    painter.text(plot.left_top() + Vec2::new(6.0, 4.0), Align2::LEFT_TOP, "out", FontId::proportional(11.0), LABEL);
    painter.text(plot.right_bottom() - Vec2::new(6.0, 4.0), Align2::RIGHT_BOTTOM, "in", FontId::proportional(11.0), LABEL);

    // The input level, as a band either side of zero.
    if level_db > METER_FLOOR_DB {
        let level = util::db_to_gain(level_db).min(RANGE);
        let band = Rect::from_two_pos(to_screen(-level, -RANGE), to_screen(level, RANGE));
        painter.rect_filled(band, 0.0, ACCENT.gamma_multiply(0.07));
    }

    let shape = heard_curve(params);
    let columns = plot.width().max(2.0) as usize;
    let points: Vec<Pos2> = (0..=columns)
        .map(|i| {
            let x = -RANGE + 2.0 * RANGE * i as f32 / columns as f32;
            to_screen(x, shape(x))
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(2.5_f32, CURVE)));

    if level_db > METER_FLOOR_DB {
        let level = util::db_to_gain(level_db).min(RANGE);
        for x in [-level, level] {
            painter.circle_filled(to_screen(x, shape(x)), 4.0, ACCENT);
        }
    }
}

fn harmonic_view(ui: &mut egui::Ui, rect: Rect, params: &SaturatorParams, level_db: f32) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, PANEL);
    let plot = Rect::from_min_max(rect.min + Vec2::new(40.0, 30.0), rect.max - Vec2::new(12.0, 24.0));
    painter.rect_filled(plot, 0.0, GRAPH);

    let playing = level_db > METER_FLOOR_DB + 1.0;
    let shown_db = if playing { level_db.min(0.0) } else { IDLE_LEVEL_DB };
    painter.text(
        rect.left_top() + Vec2::new(10.0, 8.0),
        Align2::LEFT_TOP,
        format!("Harmonics of a sine at {shown_db:.1} dBFS{}", if playing { "" } else { " (idle)" }),
        FontId::proportional(12.0),
        LABEL,
    );

    let y_of = |db: f32| plot.top() + (db / HARMONIC_FLOOR_DB).clamp(0.0, 1.0) * plot.height();
    let mut db = 0.0;
    while db >= HARMONIC_FLOOR_DB {
        let y = y_of(db);
        painter.line_segment([Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)], Stroke::new(1.0_f32, GRID));
        painter.text(Pos2::new(plot.left() - 6.0, y), Align2::RIGHT_CENTER, format!("{db:.0}"), FontId::proportional(11.0), LABEL);
        db -= 15.0;
    }

    let settings = params.settings();
    let mut levels = [0.0_f32; HARMONICS];
    harmonics(params.curve.value().curve(), settings.drive, settings.bias, util::db_to_gain(shown_db), &mut levels);
    let fundamental = levels[0].max(1e-9);
    let cell = plot.width() / HARMONICS as f32;
    for (i, &level) in levels.iter().enumerate() {
        let db = 20.0 * (level / fundamental).max(1e-9).log10();
        let x = plot.left() + cell * (i as f32 + 0.5);
        let color = if i == 0 { CURVE } else if i % 2 == 1 { EVEN } else { ACCENT };
        if db > HARMONIC_FLOOR_DB {
            let bar = Rect::from_min_max(Pos2::new(x - cell * 0.32, y_of(db)), Pos2::new(x + cell * 0.32, plot.bottom()));
            painter.rect_filled(bar, 2.0, color.gamma_multiply(0.85));
        }
        painter.text(Pos2::new(x, plot.bottom() + 4.0), Align2::CENTER_TOP, format!("{}", i + 1), FontId::proportional(11.0), LABEL);
    }
    // A key for the colours.
    let key = Pos2::new(plot.right(), rect.top() + 8.0);
    let even_text = painter.text(key, Align2::RIGHT_TOP, "even", FontId::proportional(11.0), EVEN);
    painter.text(Pos2::new(even_text.left() - 8.0, key.y), Align2::RIGHT_TOP, "odd", FontId::proportional(11.0), ACCENT);
}

fn meters(ui: &mut egui::Ui, rect: Rect, state: &mut State) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, PANEL);
    let top = rect.top() + 26.0;
    let bottom = rect.bottom() - 30.0;
    let y_of = |db: f32| {
        let t = ((db - METER_FLOOR_DB) / (METER_TOP_DB - METER_FLOOR_DB)).clamp(0.0, 1.0);
        bottom - t * (bottom - top)
    };
    let width = 12.0;
    let groups = [("IN", state.input_db, rect.left() + 18.0), ("OUT", state.output_db, rect.left() + 64.0)];
    for (name, levels, left) in groups {
        painter.text(Pos2::new(left + width, rect.top() + 8.0), Align2::CENTER_TOP, name, FontId::proportional(11.0), LABEL);
        for (ch, &db) in levels.iter().enumerate() {
            let x = left + ch as f32 * (width + 2.0);
            let track = Rect::from_min_max(Pos2::new(x, top), Pos2::new(x + width, bottom));
            painter.rect_filled(track, 2.0, GRAPH);
            if db > METER_FLOOR_DB {
                let color = if db > -0.1 { HOT } else if db > -6.0 { CURVE } else { ACCENT };
                painter.rect_filled(Rect::from_min_max(Pos2::new(x, y_of(db)), track.max), 2.0, color);
            }
        }
    }
    for db in [0.0, -12.0, -24.0, -48.0] {
        let y = y_of(db);
        painter.line_segment([Pos2::new(rect.left() + 14.0, y), Pos2::new(rect.right() - 6.0, y)], Stroke::new(1.0_f32, GRID.gamma_multiply(0.8)));
        painter.text(Pos2::new(rect.left() + 52.0, y), Align2::CENTER_CENTER, format!("{db:.0}"), FontId::proportional(10.0), LABEL);
    }
    // The loudest output so far; click to clear it.
    let readout = Rect::from_min_max(Pos2::new(rect.left() + 8.0, rect.bottom() - 26.0), Pos2::new(rect.right() - 8.0, rect.bottom() - 6.0));
    if ui.interact(readout, egui::Id::unique("peak-readout"), Sense::click()).clicked() {
        state.output_max_db = f32::NEG_INFINITY;
    }
    let text = if state.output_max_db < -99.0 { "-inf".to_owned() } else { format!("{:.1}", state.output_max_db) };
    let color = if state.output_max_db > -0.1 { HOT } else { LABEL };
    painter.rect_filled(readout, 4.0, GRAPH);
    painter.text(readout.center(), Align2::CENTER_CENTER, text, FontId::monospace(12.0), color);
}

/// A value you drag up or right to raise (hold Shift for fine steps) and double-click to
/// reset.
fn drag_field(ui: &mut egui::Ui, setter: &ParamSetter, param: &FloatParam, label: &str, rect: Rect) {
    let id = egui::Id::unique(("field", param.name()));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    if response.double_clicked() {
        set(setter, param, param.default_plain_value());
    } else if response.drag_started() {
        setter.begin_set_parameter(param);
        ui.data_mut(|d| d.insert_temp(id, param.unmodulated_normalized_value()));
    } else if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let d = response.drag_delta();
        let delta = (d.x - d.y) / if fine { 1500.0 } else { 300.0 };
        let normalized = ui.data_mut(|data| {
            let value = data.get_temp_mut_or(id, param.unmodulated_normalized_value());
            *value = (*value + delta).clamp(0.0, 1.0);
            *value
        });
        setter.set_parameter_normalized(param, normalized);
    }
    if response.drag_stopped() {
        setter.end_set_parameter(param);
    }

    let painter = ui.painter();
    let hovered = response.hovered() || response.dragged();
    painter.rect_filled(rect, 4.0, if hovered { Color32::from_gray(52) } else { Color32::from_gray(40) });
    let fill = Rect::from_min_max(
        Pos2::new(rect.left(), rect.bottom() - 2.0),
        Pos2::new(rect.left() + rect.width() * param.unmodulated_normalized_value(), rect.bottom()),
    );
    painter.rect_filled(fill, 1.0, ACCENT.gamma_multiply(0.85));
    painter.text(Pos2::new(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(12.0), LABEL);
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.center().y),
        Align2::RIGHT_CENTER,
        param.to_string(),
        FontId::proportional(13.0),
        Color32::from_gray(230),
    );
}

fn toggle(ui: &mut egui::Ui, setter: &ParamSetter, param: &BoolParam, label: &str, rect: Rect) {
    let on = param.value();
    let response = ui.interact(rect, egui::Id::unique(("toggle", param.name())), Sense::click());
    if response.clicked() {
        set(setter, param, !on);
    }
    let painter = ui.painter();
    let fill = if on { ACCENT.gamma_multiply(0.85) } else if response.hovered() { Color32::from_gray(52) } else { Color32::from_gray(40) };
    painter.rect_filled(rect, 4.0, fill);
    let text = if on { Color32::from_gray(20) } else { LABEL };
    painter.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.0), text);
}

/// A button drawn like the switches, for picking one of several options.
fn option_button(ui: &mut egui::Ui, id: egui::Id, selected: bool, label: &str, hover: &str, rect: Rect) -> bool {
    let response = ui.interact(rect, id, Sense::click()).on_hover_text(hover);
    let painter = ui.painter();
    let fill = if selected { ACCENT.gamma_multiply(0.85) } else if response.hovered() { Color32::from_gray(52) } else { Color32::from_gray(40) };
    painter.rect_filled(rect, 4.0, fill);
    let text = if selected { Color32::from_gray(20) } else { LABEL };
    painter.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.0), text);
    response.clicked() && !selected
}

fn curve_buttons(ui: &mut egui::Ui, setter: &ParamSetter, params: &SaturatorParams, rect: Rect) {
    let current = params.curve.value();
    let count = CurveType::variants().len();
    let width = (rect.width() - 6.0 * (count - 1) as f32) / count as f32;
    for i in 0..count {
        let option = CurveType::from_index(i);
        let button = Rect::from_min_size(Pos2::new(rect.left() + i as f32 * (width + 6.0), rect.top()), Vec2::new(width, rect.height()));
        let id = egui::Id::unique(("curve", i));
        if option_button(ui, id, option == current, CurveType::variants()[i], "The shape of the saturation. Switching crossfades", button) {
            set(setter, &params.curve, option);
        }
    }
}

/// The controls under the graphs. Both views have the curve, drive, output, mix and auto gain;
/// the advanced view adds bias, emphasis and the DC filter (ADR 0013).
fn controls(ui: &mut egui::Ui, rect: Rect, setter: &ParamSetter, params: &SaturatorParams, advanced: bool) {
    ui.painter().rect_filled(rect, 6.0, PANEL);
    let inner = rect.shrink(6.0);
    let rows = if advanced { 3 } else { 2 };
    let row = (inner.height() - 6.0 * (rows - 1) as f32) / rows as f32;
    let columns = 4;
    let cell = (inner.width() - 6.0 * (columns - 1) as f32) / columns as f32;
    let at = |r: usize, c: usize| {
        Rect::from_min_size(
            Pos2::new(inner.left() + c as f32 * (cell + 6.0), inner.top() + r as f32 * (row + 6.0)),
            Vec2::new(cell, row),
        )
    };
    curve_buttons(ui, setter, params, Rect::from_min_size(inner.min, Vec2::new(inner.width(), row)));
    if advanced {
        drag_field(ui, setter, &params.drive, "Drive", at(1, 0));
        drag_field(ui, setter, &params.bias, "Bias", at(1, 1));
        drag_field(ui, setter, &params.tilt, "Emphasis", at(1, 2));
        drag_field(ui, setter, &params.tilt_freq, "Emphasis Freq", at(1, 3));
        drag_field(ui, setter, &params.output, "Output", at(2, 0));
        drag_field(ui, setter, &params.mix, "Mix", at(2, 1));
        toggle(ui, setter, &params.dc_block, "DC Filter", at(2, 2));
        toggle(ui, setter, &params.auto_gain, "Auto Gain", at(2, 3));
    } else {
        drag_field(ui, setter, &params.drive, "Drive", at(1, 0));
        drag_field(ui, setter, &params.output, "Output", at(1, 1));
        drag_field(ui, setter, &params.mix, "Mix", at(1, 2));
        toggle(ui, setter, &params.auto_gain, "Auto Gain", at(1, 3));
    }
}
