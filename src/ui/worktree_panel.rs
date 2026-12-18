use crate::core::theme::AppTheme;
use crate::core::worktree::WorktreeEntry;
use crate::ui::state::WorktreePanelState;
use egui::{Color32, RichText, ScrollArea, Ui};

pub enum WorktreeUiAction {
    Refresh,
    Create { name: String, base_ref: String },
    PreviewDiff(WorktreeEntry),
    OpenAsProject(WorktreeEntry),
    ConfirmDelete { entry: WorktreeEntry, confirm_branch: String },
}

pub fn render_worktree_panel(
    ui: &mut Ui,
    state: &mut WorktreePanelState,
    theme: &AppTheme,
) -> Option<WorktreeUiAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("GIT WORKTREES").strong().color(theme.accent()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!state.busy, egui::Button::new("Refresh").small()).clicked() {
                action = Some(WorktreeUiAction::Refresh);
            }
        });
    });
    ui.separator();

    ui.add(
        egui::TextEdit::singleline(&mut state.new_name)
            .hint_text("Worktree name (e.g. feat-auth)")
            .desired_width(f32::INFINITY),
    );
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.base_ref)
                .hint_text("Base ref (default: HEAD)")
                .desired_width(ui.available_width() - 68.0),
        );
        let can_create = !state.busy && !state.new_name.trim().is_empty();
        if ui
            .add_enabled(can_create, egui::Button::new("+ Create").small())
            .clicked()
        {
            action = Some(WorktreeUiAction::Create {
                name: state.new_name.trim().to_string(),
                base_ref: state.base_ref.trim().to_string(),
            });
            state.new_name.clear();
        }
    });

    if !state.status_msg.is_empty() {
        ui.label(
            RichText::new(&state.status_msg)
                .size(11.0)
                .color(theme.text_muted()),
        );
    }

    // Delete confirmation box
    if let Some(target) = state.delete_target.clone() {
        ui.add_space(6.0);
        egui::Frame::NONE
            .fill(theme.bg_tertiary())
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("Delete worktree '{}'", target.name))
                        .strong()
                        .color(Color32::from_rgb(248, 113, 113)),
                );
                ui.label(
                    RichText::new(format!("Type branch '{}' to confirm:", target.branch))
                        .size(11.0),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut state.delete_confirm_branch)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    let matched = state.delete_confirm_branch.trim() == target.branch;
                    if ui
                        .add_enabled(matched && !state.busy, egui::Button::new("Confirm Delete"))
                        .clicked()
                    {
                        action = Some(WorktreeUiAction::ConfirmDelete {
                            entry: target.clone(),
                            confirm_branch: state.delete_confirm_branch.trim().to_string(),
                        });
                        state.delete_target = None;
                        state.delete_confirm_branch.clear();
                    }
                    if ui.button("Cancel").clicked() {
                        state.delete_target = None;
                        state.delete_confirm_branch.clear();
                    }
                });
            });
    }

    ui.separator();

    ScrollArea::vertical().show(ui, |ui| {
        if state.entries.is_empty() {
            ui.label(
                RichText::new("No linked worktrees found for this repo.")
                    .color(theme.text_muted()),
            );
            return;
        }
        for entry in &state.entries {
            egui::Frame::NONE
                .fill(theme.bg_tertiary())
                .corner_radius(4.0)
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&entry.name).strong().color(theme.text_primary()));
                        if entry.is_dirty {
                            ui.label(
                                RichText::new("dirty")
                                    .size(10.0)
                                    .color(Color32::from_rgb(251, 191, 36)),
                            );
                        }
                    });
                    ui.label(
                        RichText::new(&entry.branch)
                            .monospace()
                            .size(11.0)
                            .color(theme.accent()),
                    );
                    ui.label(
                        RichText::new(&entry.path)
                            .size(10.5)
                            .color(theme.text_muted()),
                    );
                    if let Some(prev) = state.previews.get(&entry.id) {
                        ui.label(
                            RichText::new(format!(
                                "Changed: {} | Ahead: +{} | Behind: -{}",
                                prev.changed_files, prev.ahead, prev.behind
                            ))
                            .size(11.0)
                            .color(theme.text_secondary()),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button("Open Project").clicked() {
                            action = Some(WorktreeUiAction::OpenAsProject(entry.clone()));
                        }
                        if ui.small_button("Diff Stats").clicked() {
                            action = Some(WorktreeUiAction::PreviewDiff(entry.clone()));
                        }
                        if ui
                            .small_button(RichText::new("Delete").color(Color32::from_rgb(248, 113, 113)))
                            .clicked()
                        {
                            state.delete_target = Some(entry.clone());
                            state.delete_confirm_branch.clear();
                        }
                    });
                });
            ui.add_space(4.0);
        }
    });

    action
}
