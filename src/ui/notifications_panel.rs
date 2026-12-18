use crate::core::notification::NotificationCenter;
use crate::core::theme::AppTheme;
use egui::{RichText, ScrollArea, Ui};

pub fn render_notifications_panel(ui: &mut Ui, center: &NotificationCenter, theme: &AppTheme) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("NOTIFICATIONS")
                .strong()
                .color(theme.accent()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Clear").clicked() {
                center.clear();
            }
            if ui.small_button("Mark Read").clicked() {
                center.mark_all_read();
            }
            if ui.small_button("Test").clicked() {
                center.push_local(
                    "Connexio Rust".to_string(),
                    "Notification channel active.".to_string(),
                    "test",
                );
            }
        });
    });

    if let Some(port) = center.server_port() {
        ui.label(
            RichText::new(format!("Hook TCP listener: 127.0.0.1:{}", port))
                .monospace()
                .size(11.0)
                .color(theme.text_muted()),
        );
    }
    ui.separator();

    let items = center.list();
    if items.is_empty() {
        ui.add_space(12.0);
        ui.label(RichText::new("No notifications.").color(theme.text_muted()));
        return;
    }

    ScrollArea::vertical().show(ui, |ui| {
        for n in items {
            let bg = if n.is_read {
                theme.bg_secondary()
            } else {
                theme.bg_tertiary()
            };
            egui::Frame::NONE
                .fill(bg)
                .corner_radius(4.0)
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&n.title).strong().color(theme.text_primary()));
                        ui.label(
                            RichText::new(format!("[{}]", n.source))
                                .size(10.0)
                                .color(theme.accent()),
                        );
                    });
                    if !n.body.is_empty() {
                        ui.label(RichText::new(&n.body).size(12.0).color(theme.text_secondary()));
                    }
                    if let Some(proj) = n.project_name {
                        ui.label(
                            RichText::new(format!("Project: {}", proj))
                                .size(10.5)
                                .color(theme.text_muted()),
                        );
                    }
                });
            ui.add_space(4.0);
        }
    });
}
