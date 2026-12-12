use eframe::egui::{self, FontId, Sense, Stroke, Ui, vec2};

use crate::app::RgbStudioApp;
use crate::app::shell::Metrics;
use crate::app::theme::*;
use crate::app::widgets;
use crate::device::LayoutSelection;

impl RgbStudioApp {
    pub fn draw_device_view(&mut self, ui: &mut Ui, _m: Metrics) {
        ui.spacing_mut().item_spacing.y = 8.0;

        egui::Sides::new().shrink_left().show(
            ui,
            |ui| {
                ui.label(
                    egui::RichText::new("Device Info")
                        .font(FontId::new(16.0, semibold()))
                        .color(TEXT),
                );
            },
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui
                    .button(egui::RichText::new("Rescan").size(11.5).color(TEXT))
                    .on_hover_text("Re-scan USB HID & internal platform keyboards")
                    .clicked()
                {
                    self.runner.rescan_keyboards();
                    self.rescan_spin_start = Some(ui.input(|i| i.time));
                }
                if ui
                    .button(egui::RichText::new("Done").size(11.5).color(TEXT))
                    .on_hover_text("Return to Effect Inspector")
                    .clicked()
                {
                    self.device_view_open = false;
                }
            },
        );

        widgets::section_label(ui, "Identity");
        widgets::card().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            if let Some(id) = &self.status.identity {
                kv_row(ui, "Name", &id.display_name(), TEXT);
                kv_row(
                    ui,
                    "Bus",
                    id.transport,
                    if id.is_internal { INFO } else { LIVE },
                );
                kv_row(ui, "VID:PID", &id.vid_pid_hex(), TEXT_2);
                kv_row(
                    ui,
                    "Mfg",
                    id.manufacturer.as_deref().unwrap_or("Unknown"),
                    TEXT_2,
                );
                kv_row(
                    ui,
                    "Prod",
                    id.product.as_deref().unwrap_or("Unknown"),
                    TEXT_2,
                );
                kv_row(ui, "Serial", id.serial_display(), TEXT_2);
                kv_row(ui, "UID", &id.fingerprint, INFO);
            } else {
                ui.label(
                    egui::RichText::new("No keyboard currently attached.")
                        .size(12.0)
                        .color(MUTED),
                );
            }
        });

        widgets::section_label(ui, "Capabilities");
        widgets::card().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            for check in &self.status.capabilities.checks {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5.0, 2.0);
                    let (r, _) = ui.allocate_exact_size(vec2(7.0, 14.0), Sense::hover());
                    ui.painter()
                        .circle_filled(r.center(), 3.2, if check.present { LIVE } else { MUTED });
                    ui.label(
                        egui::RichText::new(format!("{}:", check.label))
                            .size(11.5)
                            .color(LABEL),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&check.detail)
                                .size(11.5)
                                .color(if check.present { TEXT } else { MUTED }),
                        )
                        .wrap(),
                    );
                });
            }
        });

        widgets::section_label(ui, "Tags");
        widgets::card().show(ui, |ui| {
            let tags = self.status.capabilities.tags.tag_names();
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 0,
                    right: 8,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        if tags.is_empty() {
                            widgets::badge(
                                ui,
                                None,
                                "SCREEN_PREVIEW_ONLY",
                                PANEL,
                                LINE_STRONG,
                                MUTED,
                            );
                        } else {
                            for tag in tags {
                                widgets::badge(ui, None, tag, PANEL, LINE_STRONG, INFO);
                            }
                        }
                    });
                });
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.status.capabilities.summary)
                        .size(11.5)
                        .color(MUTED),
                )
                .wrap(),
            );
        });

        widgets::section_label(ui, "Auto-Layout Probe");
        widgets::card().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            kv_row(
                ui,
                "Geometry",
                &format!(
                    "{} · {} keys",
                    self.snap.layout.spec.form_factor_badge(),
                    self.snap.layout.keys.len()
                ),
                TEXT,
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.snap.layout.detection_reason)
                        .size(11.5)
                        .color(WARN_TEXT),
                )
                .wrap(),
            );
            if self.status.layout_selection != LayoutSelection::Auto {
                ui.add_space(2.0);
                let btn = egui::Button::new(
                    egui::RichText::new("Reset to Auto-Layout")
                        .size(11.5)
                        .color(TEXT),
                )
                .fill(CONTROL)
                .stroke(Stroke::new(1.0, LINE_STRONG))
                .corner_radius(6);
                if ui.add(btn).clicked() {
                    self.runner.set_layout_selection(LayoutSelection::Auto);
                }
            }
        });
    }
}

fn kv_row(ui: &mut Ui, key: &str, value: &str, value_col: egui::Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
        ui.label(egui::RichText::new(format!("{key}:")).size(11.5).color(LABEL));
        ui.add(
            egui::Label::new(
                egui::RichText::new(value)
                    .font(FontId::monospace(11.0))
                    .color(value_col),
            )
            .wrap(),
        );
    });
}
