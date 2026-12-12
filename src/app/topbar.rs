use std::f32::consts::TAU;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Layout, Sense, Stroke, Ui, pos2, vec2,
};

use crate::app::RgbStudioApp;
use crate::app::shell::Metrics;
use crate::app::theme::*;
use crate::app::widgets;
use crate::device::CapabilityTags;

const RESCAN_SPIN_SECS: f64 = 0.55;

impl RgbStudioApp {
    pub fn draw_top_bar(&mut self, ui: &mut Ui, m: Metrics) {
        let area = ui.available_rect_before_wrap();
        let mut next_target = self.status.target_fingerprint.clone();
        let mut trigger_rescan = false;
        let mut toggle_info = false;
        let mut toggle_power = false;

        let now = ui.input(|i| i.time);
        let spin_rad = if let Some(started) = self.rescan_spin_start {
            let elapsed = now - started;
            if elapsed < RESCAN_SPIN_SECS {
                ui.ctx().request_repaint();
                let t = (elapsed / RESCAN_SPIN_SECS).clamp(0.0, 1.0) as f32;
                let eased = 1.0 - (1.0 - t).powi(3);
                eased * TAU
            } else {
                self.rescan_spin_start = None;
                0.0
            }
        } else {
            0.0
        };

        let row_rect = egui::Rect::from_center_size(
            area.center(),
            vec2(area.width(), area.height().min(28.0)),
        );

        let title_font = FontId::new(if m.short { 14.5 } else { 16.0 }, semibold());
        let title_galley = ui.painter().layout_no_wrap(
            "Keys Studio".to_string(),
            title_font,
            TEXT,
        );
        let title_half_w = title_galley.size().x * 0.5;
        let center_x = row_rect.center().x;
        ui.painter().galley(
            pos2(
                center_x - title_half_w,
                row_rect.center().y - title_galley.size().y * 0.5,
            ),
            title_galley,
            TEXT,
        );

        let gap_from_title = 12.0;
        let left_max_x = (center_x - title_half_w - gap_from_title).max(row_rect.left() + 80.0);
        let right_min_x = (center_x + title_half_w + gap_from_title).min(row_rect.right() - 80.0);

        let left_rect = egui::Rect::from_min_max(row_rect.min, pos2(left_max_x, row_rect.bottom()));
        let mut left_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        left_ui.shrink_clip_rect(left_rect);
        left_ui.spacing_mut().item_spacing.x = 8.0;
        draw_keyboard_switcher(&self.status, &mut next_target, &mut left_ui, m);
        if draw_rescan_icon_button(&mut left_ui, spin_rad) {
            trigger_rescan = true;
        }

        let right_rect =
            egui::Rect::from_min_max(pos2(right_min_x, row_rect.top()), row_rect.right_bottom());
        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );
        right_ui.shrink_clip_rect(right_rect);
        right_ui.spacing_mut().item_spacing.x = 10.0;

        let mut enabled = self.config.enabled;
        if widgets::switch(&mut right_ui, &mut enabled, "Lighting on/off")
            .on_hover_text(
                "Toggle live RGB lighting ON/OFF (OFF restores keyboard onboard hardware RGB)",
            )
            .changed()
            && enabled != self.config.enabled
        {
            toggle_power = true;
        }
        right_ui.label(
            egui::RichText::new("Lighting on/off")
                .size(12.0)
                .color(if self.config.enabled { TEXT_2 } else { MUTED }),
        );

        let info_btn = egui::Button::new(
            egui::RichText::new("Device info")
                .size(12.0)
                .color(if self.device_view_open { TEXT } else { TEXT_2 }),
        )
        .fill(if self.device_view_open { SELECTED } else { CONTROL })
        .stroke(Stroke::new(
            1.0,
            if self.device_view_open { INFO } else { LINE_STRONG },
        ))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .min_size(vec2(86.0, 28.0));
        if right_ui
            .add(info_btn)
            .on_hover_text(
                "Inspect hardware identity, capability checks, tags & layout probe",
            )
            .clicked()
        {
            toggle_info = true;
        }

        if next_target != self.status.target_fingerprint {
            self.runner.set_target_keyboard(next_target);
        }
        if trigger_rescan {
            self.runner.rescan_keyboards();
            self.rescan_spin_start = Some(now);
            ui.ctx().request_repaint();
        }
        if toggle_info {
            self.device_view_open = !self.device_view_open;
        }
        if toggle_power {
            self.toggle_master_effect();
        }
    }
}

fn draw_keyboard_switcher(
    status: &crate::device::DeviceStatus,
    next_target: &mut Option<String>,
    ui: &mut Ui,
    m: Metrics,
) {
    let caps = &status.capabilities;
    let (signal_col, signal_tag) = if status.connected {
        (LIVE, "LIVE")
    } else if caps.is_modifiable {
        (INFO, "INFO")
    } else if status.preview_only || status.identity.is_some() {
        (PREVIEW, "PREVIEW")
    } else {
        (SCANNING, "SCANNING")
    };

    let device_title = match &status.target_fingerprint {
        Some(fp) => {
            if let Some(id) = &status.identity
                && id.matches_fingerprint(fp)
            {
                widgets::truncate_text(&id.display_name(), if m.narrow { 16 } else { 24 })
            } else {
                format!("Pinned ({})", widgets::truncate_text(fp, 12))
            }
        }
        None => {
            if let Some(id) = &status.identity {
                widgets::truncate_text(&id.display_name(), if m.narrow { 16 } else { 24 })
            } else {
                format!("Auto ({} detected)", status.detected_keyboards.len())
            }
        }
    };

    let mut selected_job = egui::text::LayoutJob::default();
    selected_job.append(
        "● ",
        0.0,
        egui::TextFormat::simple(FontId::proportional(11.0), signal_col),
    );
    selected_job.append(
        &device_title,
        0.0,
        egui::TextFormat::simple(FontId::proportional(12.0), TEXT),
    );
    selected_job.append(
        &format!("  {signal_tag}"),
        0.0,
        egui::TextFormat::simple(FontId::monospace(10.5), signal_col),
    );

    egui::ComboBox::from_id_salt("keyboard_identity_selector")
        .selected_text(selected_job)
        .width(if m.narrow { 205.0 } else { 285.0 })
        .height(300.0)
        .truncate()
        .show_ui(ui, |ui| {
            ui.set_min_width(420.0);
            if ui
                .selectable_label(next_target.is_none(), "Auto (Prefer Compatible RGB)")
                .clicked()
            {
                *next_target = None;
            }
            ui.separator();
            for entry in &status.detected_keyboards {
                let id = &entry.identity;
                let origin_tag = if id.is_internal { "Internal" } else { "USB/HID" };
                let entry_caps = &entry.capabilities;
                let (title_col, status_tag, badge_col, detail_line) = if entry_caps
                    .tags
                    .contains(CapabilityTags::PER_KEY_RGB)
                    && entry_caps.is_modifiable
                {
                    (
                        TEXT,
                        "Per-Key RGB",
                        LIVE,
                        format!(
                            "{origin_tag} · {} ({} keys) · {} · SN:{}",
                            entry.form_factor_badge,
                            entry.key_count,
                            id.vid_pid_hex(),
                            id.serial_display()
                        ),
                    )
                } else if entry_caps.is_modifiable {
                    (
                        TEXT,
                        "Modifiable Backlight",
                        INFO,
                        format!(
                            "{origin_tag} · {} · {} ({} keys) · {}",
                            entry_caps.granularity.label(),
                            entry.form_factor_badge,
                            entry.key_count,
                            id.vid_pid_hex()
                        ),
                    )
                } else {
                    (
                        MUTED,
                        "Preview Only",
                        WARN_TEXT,
                        format!(
                            "Hardware unsupported: {} · {} ({})",
                            entry_caps.summary,
                            origin_tag,
                            id.vid_pid_hex()
                        ),
                    )
                };

                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &id.display_name(),
                    0.0,
                    egui::TextFormat::simple(FontId::proportional(12.5), title_col),
                );
                job.append(
                    &format!("  [{status_tag}]"),
                    0.0,
                    egui::TextFormat::simple(FontId::proportional(11.0), badge_col),
                );
                job.append(
                    &format!("\n{detail_line}"),
                    0.0,
                    egui::TextFormat::simple(FontId::proportional(11.0), LABEL),
                );

                let is_sel = next_target.as_deref() == Some(id.fingerprint.as_str());
                let resp = ui.selectable_label(is_sel, job);
                resp.clone().on_hover_text(&entry_caps.summary);
                if resp.clicked() {
                    *next_target = Some(id.fingerprint.clone());
                }
            }
        });
}

fn draw_rescan_icon_button(ui: &mut Ui, spin_rad: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let bg = if resp.hovered() { SELECTED } else { CONTROL };
    let stroke_col = if resp.hovered() { BORDER_HOVER } else { LINE_STRONG };
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(RADIUS_CONTROL),
        bg,
        Stroke::new(1.0, stroke_col),
        egui::StrokeKind::Inside,
    );

    let c = rect.center();
    let r = 5.8;
    let spinning = spin_rad > 0.001;
    let icon_col: Color32 = if spinning {
        LIVE
    } else if resp.hovered() {
        TEXT
    } else {
        TEXT_2
    };

    // Symmetrical 275 deg arc centered at `c`, rotated smoothly by `spin_rad`
    let start_a = spin_rad - TAU * 0.14;
    let end_a = start_a + TAU * 0.76;
    let segments = 20usize;
    let arc_pts: Vec<_> = (0..=segments)
        .map(|i| {
            let a = start_a + (i as f32 / segments as f32) * (end_a - start_a);
            pos2(c.x + a.cos() * r, c.y + a.sin() * r)
        })
        .collect();
    p.add(egui::Shape::line(arc_pts, Stroke::new(1.6, icon_col)));

    // Exact tangent arrowhead aligned cleanly to the arc end point
    let tip = pos2(c.x + end_a.cos() * r, c.y + end_a.sin() * r);
    let back_tan = vec2(end_a.sin(), -end_a.cos());
    let radial = vec2(end_a.cos(), end_a.sin());
    let wing_angle = 0.68f32; // ~39 deg
    let wing_len = 3.8;
    let wing_out = tip + (back_tan * wing_angle.cos() + radial * wing_angle.sin()) * wing_len;
    let wing_in = tip + (back_tan * wing_angle.cos() - radial * wing_angle.sin()) * wing_len;
    p.line_segment([tip, wing_out], Stroke::new(1.6, icon_col));
    p.line_segment([tip, wing_in], Stroke::new(1.6, icon_col));

    resp.on_hover_text("Re-scan USB HID & internal platform keyboards")
        .clicked()
}
