use crate::core::pinned::PinnedCommand;
use crate::core::tasks::TaskScript;
use crate::core::theme::AppTheme;
use crate::ui::state::TasksPanelState;
use egui::{Color32, RichText, ScrollArea, Ui};

pub enum TasksAction {
    RunInTerminal(String),
    AddPinned { label: String, command: String },
    DeletePinned(String),
    RefreshTasks,
}

pub fn render_tasks_panel(
    ui: &mut Ui,
    tasks: &[TaskScript],
    pinned: &[PinnedCommand],
    state: &mut TasksPanelState,
    theme: &AppTheme,
) -> Option<TasksAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("TASKS & PINNED").strong().color(theme.accent()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Refresh").clicked() {
                action = Some(TasksAction::RefreshTasks);
            }
        });
    });
    ui.separator();

    ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new("PINNED COMMANDS").size(11.0).strong().color(theme.text_muted()));
        ui.add_space(4.0);

        for pin in pinned {
            ui.horizontal(|ui| {
                if ui.small_button("Run").clicked() {
                    action = Some(TasksAction::RunInTerminal(pin.command.clone()));
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(&pin.label).strong().color(theme.text_primary()));
                    ui.label(
                        RichText::new(&pin.command)
                            .monospace()
                            .size(11.0)
                            .color(theme.text_muted()),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(RichText::new("x").color(Color32::from_rgb(248, 113, 113)))
                        .clicked()
                    {
                        action = Some(TasksAction::DeletePinned(pin.id.clone()));
                    }
                });
            });
            ui.add_space(3.0);
        }

        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.new_pin_label)
                .hint_text("Label (e.g. Build Release)")
                .desired_width(f32::INFINITY),
        );
        ui.add(
            egui::TextEdit::singleline(&mut state.new_pin_command)
                .hint_text("Command (e.g. cargo build --release)")
                .desired_width(f32::INFINITY),
        );
        let can_add =
            !state.new_pin_label.trim().is_empty() && !state.new_pin_command.trim().is_empty();
        if ui
            .add_enabled(can_add, egui::Button::new("+ Pin Command"))
            .clicked()
        {
            action = Some(TasksAction::AddPinned {
                label: state.new_pin_label.trim().to_string(),
                command: state.new_pin_command.trim().to_string(),
            });
            state.new_pin_label.clear();
            state.new_pin_command.clear();
        }

        ui.add_space(10.0);
        ui.separator();
        ui.label(
            RichText::new(format!("DETECTED TASKS ({})", tasks.len()))
                .size(11.0)
                .strong()
                .color(theme.text_muted()),
        );
        ui.add_space(4.0);

        if tasks.is_empty() {
            ui.label(
                RichText::new("No package.json, Cargo.toml, Makefile, or pyproject.toml scripts detected.")
                    .size(11.5)
                    .color(theme.text_muted()),
            );
        } else {
            for task in tasks {
                ui.horizontal(|ui| {
                    if ui.small_button("Run").clicked() {
                        action = Some(TasksAction::RunInTerminal(task.command.clone()));
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&task.name).strong().color(theme.text_primary()));
                        ui.label(
                            RichText::new(&task.source)
                                .size(10.5)
                                .color(theme.text_muted()),
                        );
                    });
                });
                ui.add_space(3.0);
            }
        }
    });

    action
}
