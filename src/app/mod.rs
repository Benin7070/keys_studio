pub mod canvas;
pub mod device_view;
pub mod dock;
pub mod effect_rail;
pub mod inspector;
pub mod shell;
pub mod status_bar;
pub mod theme;
pub mod topbar;
pub mod widgets;

use eframe::egui::{self, Ui};

use crate::device::DeviceStatus;
use crate::effects::{ActiveEffect, EffectConfig};
use crate::runner::{EffectRunner, RenderSnapshot};
use shell::{Metrics, Regions};

pub struct RgbStudioApp {
    pub runner: EffectRunner,
    pub config: EffectConfig,
    pub last_keyboard_fp: Option<String>,
    pub last_hovered_key: Option<(usize, &'static str, usize)>,
    pub device_view_open: bool,
    pub rescan_spin_start: Option<f64>,
    pub status: DeviceStatus,
    pub snap: RenderSnapshot,
}

impl RgbStudioApp {
    pub fn new() -> Self {
        let config = EffectConfig::default();
        let runner = EffectRunner::start(config.clone());
        let status = runner.device_status();
        let snap = runner.snapshot();

        Self {
            runner,
            config,
            last_keyboard_fp: None,
            last_hovered_key: None,
            device_view_open: false,
            rescan_spin_start: None,
            status,
            snap,
        }
    }

    pub fn toggle_master_effect(&mut self) {
        self.config.enabled = !self.config.enabled;
        self.runner.update_input(&self.config, None);
    }

    fn sync_effect_for_active_keyboard(&mut self) {
        let caps = &self.status.capabilities;
        let active_fp = self.status.identity.as_ref().map(|id| id.fingerprint.clone());
        if active_fp != self.last_keyboard_fp {
            self.last_keyboard_fp = active_fp;
            if !self
                .config
                .active_effect
                .evaluate_compatibility(caps)
                .is_hardware_compatible()
                && let Some(&best) = ActiveEffect::ALL
                    .iter()
                    .find(|e| e.evaluate_compatibility(caps).is_hardware_compatible())
            {
                self.config.active_effect = best;
            }
        }
    }
}

impl Default for RgbStudioApp {
    fn default() -> Self {
        Self::new()
    }
}

impl Regions for RgbStudioApp {
    fn top_bar(&mut self, ui: &mut Ui, m: Metrics) {
        self.draw_top_bar(ui, m);
    }

    fn status_bar(&mut self, ui: &mut Ui, m: Metrics) {
        self.draw_status_bar(ui, m);
    }

    fn effect_rail(&mut self, ui: &mut Ui, m: Metrics) {
        self.draw_effect_rail(ui, m);
    }

    fn inspector(&mut self, ui: &mut Ui, m: Metrics) {
        if self.device_view_open {
            self.draw_device_view(ui, m);
        } else {
            self.draw_inspector(ui, m);
        }
    }

    fn monitor_dock(&mut self, ui: &mut Ui, m: Metrics) {
        self.draw_monitor_dock(ui, m);
    }

    fn stage(&mut self, ui: &mut Ui, m: Metrics) {
        self.draw_stage(ui, m);
    }
}

impl eframe::App for RgbStudioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.snap = self.runner.snapshot();
        self.status = self.runner.device_status();
        self.sync_effect_for_active_keyboard();
        shell::shell(ui, self);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.runner.shutdown();
    }
}

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Keys Studio")
            .with_inner_size([1240.0, 760.0])
            .with_min_inner_size([920.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Keys Studio",
        options,
        Box::new(|cc| {
            theme::install(&cc.egui_ctx, theme::Fonts::default());
            Ok(Box::new(RgbStudioApp::new()))
        }),
    )
}
