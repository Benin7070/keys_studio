//! The fixed window layout. Every region has a size that depends only on the window size,
//! never on the selected effect, so the keyboard stage cannot jump.
use egui_imp::Margin;
use eframe::egui as egui_imp;
use eframe::egui::{
    CentralPanel, Color32, Frame, Panel, ScrollArea, Stroke, Ui, UiBuilder, Vec2, pos2,
};

use crate::app::theme::*;

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub narrow: bool,
    pub short: bool,
    pub top: f32,
    pub status: f32,
    pub rail: f32,
    pub inspector: f32,
    pub dock: f32,
    pub stage_header: f32,
}

impl Metrics {
    pub fn for_window(size: Vec2) -> Self {
        let narrow = size.x < 1100.0;
        let short = size.y < 700.0;
        Self {
            narrow,
            short,
            top: if short { 48.0 } else { 56.0 },
            status: if short { 24.0 } else { 28.0 },
            rail: if narrow { 56.0 } else { 216.0 },
            inspector: if narrow { 264.0 } else { 296.0 },
            dock: if short { 188.0 } else { 224.0 },
            stage_header: if short { 38.0 } else { 44.0 },
        }
    }
}

/// Implemented by `RgbStudioApp`; each method lives in its own UI module.
pub trait Regions {
    fn top_bar(&mut self, ui: &mut Ui, m: Metrics);
    fn status_bar(&mut self, ui: &mut Ui, m: Metrics);
    fn effect_rail(&mut self, ui: &mut Ui, m: Metrics);
    fn inspector(&mut self, ui: &mut Ui, m: Metrics);
    fn monitor_dock(&mut self, ui: &mut Ui, m: Metrics);
    fn stage(&mut self, ui: &mut Ui, m: Metrics);
}

#[derive(Clone, Copy)]
enum DividerEdge {
    Top,
    Bottom,
    Left,
    Right,
}

/// `exact_size` alone is not enough: in egui 0.38 the space a panel takes still follows its
/// content, so too little or too much of it moves the stage. Each region therefore claims its
/// whole unpadded outer area, draws its 1 px border on the true outer seam, and renders its
/// child content inside `outer - pad`.
fn fixed(
    ui: &mut Ui,
    panel: Panel,
    size: f32,
    bg: Color32,
    pad: Margin,
    edge: DividerEdge,
    add: impl FnOnce(&mut Ui),
) {
    panel
        .exact_size(size)
        .resizable(false)
        .frame(Frame::new().fill(bg))
        .show(ui, |ui| {
            let outer = ui.available_rect_before_wrap();
            ui.expand_to_include_rect(outer);

            let content_area = outer - pad;
            let mut child = ui.new_child(UiBuilder::new().max_rect(content_area));
            child.shrink_clip_rect(content_area);
            add(&mut child);

            let stroke = Stroke::new(1.0, LINE);
            let p = ui.painter();
            match edge {
                DividerEdge::Bottom => {
                    p.line_segment(
                        [pos2(outer.left(), outer.bottom()), pos2(outer.right(), outer.bottom())],
                        stroke,
                    );
                }
                DividerEdge::Top => {
                    p.line_segment(
                        [pos2(outer.left(), outer.top()), pos2(outer.right(), outer.top())],
                        stroke,
                    );
                }
                DividerEdge::Right => {
                    p.line_segment(
                        [pos2(outer.right(), outer.top()), pos2(outer.right(), outer.bottom())],
                        stroke,
                    );
                }
                DividerEdge::Left => {
                    p.line_segment(
                        [pos2(outer.left(), outer.top()), pos2(outer.left(), outer.bottom())],
                        stroke,
                    );
                }
            }
        });
}

/// Call from `App::ui`. Order matters: status bar spans the window, the dock only the centre.
pub fn shell(ui: &mut Ui, app: &mut impl Regions) {
    let m = Metrics::for_window(ui.max_rect().size());

    fixed(
        ui,
        Panel::top("top_bar"),
        m.top,
        PANEL,
        Margin::symmetric(20, if m.short { 8 } else { 12 }),
        DividerEdge::Bottom,
        |ui| app.top_bar(ui, m),
    );
    fixed(
        ui,
        Panel::bottom("status_bar"),
        m.status,
        DOCK,
        Margin::symmetric(20, 2),
        DividerEdge::Top,
        |ui| app.status_bar(ui, m),
    );
    fixed(
        ui,
        Panel::left("effect_rail"),
        m.rail,
        PANEL,
        Margin::symmetric(if m.narrow { 8 } else { 10 }, 14),
        DividerEdge::Right,
        |ui| app.effect_rail(ui, m),
    );
    fixed(
        ui,
        Panel::right("inspector"),
        m.inspector,
        PANEL,
        Margin {
            left: 16,
            right: 12,
            top: 14,
            bottom: 14,
        },
        DividerEdge::Left,
        |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::new()
                        .inner_margin(Margin {
                            left: 0,
                            right: 8,
                            top: 0,
                            bottom: 4,
                        })
                        .show(ui, |ui| app.inspector(ui, m));
                });
        },
    );
    fixed(
        ui,
        Panel::bottom("monitor_dock"),
        m.dock,
        DOCK,
        Margin::symmetric(if m.short { 16 } else { 20 }, if m.short { 10 } else { 12 }),
        DividerEdge::Top,
        |ui| app.monitor_dock(ui, m),
    );
    CentralPanel::default()
        .frame(Frame::new().fill(BG))
        .show(ui, |ui| app.stage(ui, m));
}
