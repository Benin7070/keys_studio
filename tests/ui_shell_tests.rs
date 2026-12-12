use eframe::egui::{self, Rect, vec2};

use evofox_ronin_rgb::app::shell::{Metrics, Regions, shell};
use evofox_ronin_rgb::app::{RgbStudioApp, theme};
use evofox_ronin_rgb::effects::ActiveEffect;

#[test]
fn shell_metrics_match_fixed_stage_dimensions_at_regular_and_compact() {
    let reg = Metrics::for_window(vec2(1240.0, 760.0));
    assert!(!reg.narrow && !reg.short);
    assert_eq!(1240.0 - reg.rail - reg.inspector, 728.0);
    assert_eq!(760.0 - reg.top - reg.status - reg.dock, 452.0);

    let cmp = Metrics::for_window(vec2(920.0, 600.0));
    assert!(cmp.narrow && cmp.short);
    assert_eq!(920.0 - cmp.rail - cmp.inspector, 600.0);
    assert_eq!(600.0 - cmp.top - cmp.status - cmp.dock, 340.0);
}

struct StageRecorder {
    inner: RgbStudioApp,
    top_content: Rect,
    rail_content: Rect,
    inspector_content: Rect,
    dock_content: Rect,
    recorded_stage: Rect,
}

impl Regions for StageRecorder {
    fn top_bar(&mut self, ui: &mut egui::Ui, m: Metrics) {
        self.top_content = ui.available_rect_before_wrap();
        self.inner.top_bar(ui, m);
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, m: Metrics) {
        self.inner.status_bar(ui, m);
    }

    fn effect_rail(&mut self, ui: &mut egui::Ui, m: Metrics) {
        self.rail_content = ui.available_rect_before_wrap();
        self.inner.effect_rail(ui, m);
    }

    fn inspector(&mut self, ui: &mut egui::Ui, m: Metrics) {
        self.inspector_content = ui.available_rect_before_wrap();
        self.inner.inspector(ui, m);
    }

    fn monitor_dock(&mut self, ui: &mut egui::Ui, m: Metrics) {
        self.dock_content = ui.available_rect_before_wrap();
        self.inner.monitor_dock(ui, m);
    }

    fn stage(&mut self, ui: &mut egui::Ui, m: Metrics) {
        self.recorded_stage = ui.available_rect_before_wrap();
        self.inner.stage(ui, m);
    }
}

#[test]
fn headless_egui_stage_rect_and_panel_padding_are_consistent() {
    for (w, h, exp_w, exp_h) in [(1240.0f32, 760.0f32, 728.0f32, 452.0f32), (920.0, 600.0, 600.0, 340.0)] {
        let ctx = egui::Context::default();
        theme::install(&ctx, theme::Fonts::default());
        let m = Metrics::for_window(vec2(w, h));

        let mut recorder = StageRecorder {
            inner: RgbStudioApp::new(),
            top_content: Rect::NOTHING,
            rail_content: Rect::NOTHING,
            inspector_content: Rect::NOTHING,
            dock_content: Rect::NOTHING,
            recorded_stage: Rect::NOTHING,
        };

        let mut expected_rect: Option<Rect> = None;
        for &eff in &ActiveEffect::ALL {
            for dev_open in [false, true] {
                recorder.inner.config.active_effect = eff;
                recorder.inner.device_view_open = dev_open;

                let raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    shell(ui, &mut recorder);
                });
                out.textures_delta.clear();

                let actual = recorder.recorded_stage;
                assert!(
                    (actual.width() - exp_w).abs() <= 1.0 && (actual.height() - exp_h).abs() <= 1.0,
                    "window {w}x{h} eff={eff:?} dev={dev_open}: expected {exp_w}x{exp_h}, got {}x{}",
                    actual.width(),
                    actual.height()
                );

                // Top bar has vertical padding at top & bottom
                assert!(recorder.top_content.top() >= 6.0, "top bar missing top padding");
                assert!(
                    m.top - recorder.top_content.bottom() >= 6.0,
                    "top bar missing bottom padding"
                );

                // Left rail has safe right padding before center divider (`x = m.rail`)
                let rail_right_pad = m.rail - recorder.rail_content.right();
                assert!(rail_right_pad >= 8.0, "left rail right pad too small: {rail_right_pad}");

                // Right inspector has safe left padding after center divider (`x = w - m.inspector`)
                let insp_left_pad = recorder.inspector_content.left() - (w - m.inspector);
                assert!(insp_left_pad >= 14.0, "right inspector left pad too small: {insp_left_pad}");

                // Center dock has safe left & right padding inside center column (`m.rail .. w - m.inspector`)
                let dock_left_pad = recorder.dock_content.left() - m.rail;
                let dock_right_pad = (w - m.inspector) - recorder.dock_content.right();
                assert!(
                    dock_left_pad >= 16.0 && dock_right_pad >= 16.0,
                    "center dock horizontal padding too small: L={dock_left_pad}, R={dock_right_pad}"
                );

                if let Some(prev) = expected_rect {
                    assert_eq!(
                        actual, prev,
                        "stage jumped on window {w}x{h} for eff={eff:?}, dev_open={dev_open}"
                    );
                } else {
                    expected_rect = Some(actual);
                }
            }
        }
    }
}
