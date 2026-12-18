use crate::core::explorer;
use crate::core::theme::AppTheme;
use crate::ui::state::ExplorerState;
use egui::{Color32, RichText, ScrollArea, Ui};
use std::path::Path;

pub enum ExplorerAction {
    OpenFile(String),
    RunSearch { query: String, case_sensitive: bool },
    RefreshAll,
}

pub fn render_explorer_panel(
    ui: &mut Ui,
    project_path: &str,
    state: &mut ExplorerState,
    theme: &AppTheme,
) -> Option<ExplorerAction> {
    let mut action = None;

    if state.loaded_project_path != project_path {
        state.loaded_project_path = project_path.to_string();
        state.dir_cache.clear();
        state.expanded_dirs.clear();
        if let Ok(entries) = explorer::list_dir(project_path) {
            state.dir_cache.insert(project_path.to_string(), entries);
        }
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new("EXPLORER").strong().color(theme.accent()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Refresh").clicked() {
                state.dir_cache.clear();
                if let Ok(entries) = explorer::list_dir(project_path) {
                    state.dir_cache.insert(project_path.to_string(), entries);
                }
                action = Some(ExplorerAction::RefreshAll);
            }
            if ui
                .selectable_label(state.search_mode, "Search")
                .clicked()
            {
                state.search_mode = !state.search_mode;
            }
        });
    });

    ui.separator();

    if state.search_mode {
        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut state.search_query)
                    .hint_text("Search in project files...")
                    .desired_width(ui.available_width() - 56.0),
            );
            let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Find").clicked() || submit {
                state.searching = true;
                action = Some(ExplorerAction::RunSearch {
                    query: state.search_query.clone(),
                    case_sensitive: state.search_case_sensitive,
                });
            }
        });
        ui.checkbox(&mut state.search_case_sensitive, "Case sensitive");
        if state.searching {
            ui.label(RichText::new("Searching...").color(theme.accent()));
        } else {
            ui.label(
                RichText::new(format!("{} matches", state.search_results.len()))
                    .size(11.0)
                    .color(theme.text_muted()),
            );
        }
        ui.separator();

        ScrollArea::vertical().show(ui, |ui| {
            for hit in &state.search_results {
                let rel = hit
                    .file_path
                    .strip_prefix(project_path)
                    .unwrap_or(&hit.file_path)
                    .trim_start_matches(['\\', '/']);
                let label = format!("{}:{}", rel, hit.line_number);
                if ui
                    .add(
                        egui::Button::new(RichText::new(&label).color(theme.accent()).size(11.5))
                            .frame(false),
                    )
                    .clicked()
                {
                    action = Some(ExplorerAction::OpenFile(hit.file_path.clone()));
                }
                ui.label(
                    RichText::new(hit.line_content.trim())
                        .monospace()
                        .size(11.0)
                        .color(theme.text_secondary()),
                );
                ui.add_space(4.0);
            }
        });
        return action;
    }

    // Inline create new file / folder in project root
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.new_entry_name)
                .hint_text("New file or folder...")
                .desired_width(ui.available_width() - 95.0),
        );
        if ui.small_button("+File").clicked() && !state.new_entry_name.trim().is_empty() {
            let full = Path::new(project_path)
                .join(state.new_entry_name.trim())
                .to_string_lossy()
                .to_string();
            match explorer::new_file(&full) {
                Ok(()) => {
                    state.new_entry_name.clear();
                    state.status_msg = "Created file".to_string();
                    if let Ok(entries) = explorer::list_dir(project_path) {
                        state.dir_cache.insert(project_path.to_string(), entries);
                    }
                    action = Some(ExplorerAction::OpenFile(full));
                }
                Err(e) => state.status_msg = e,
            }
        }
        if ui.small_button("+Dir").clicked() && !state.new_entry_name.trim().is_empty() {
            let full = Path::new(project_path)
                .join(state.new_entry_name.trim())
                .to_string_lossy()
                .to_string();
            match explorer::new_folder(&full) {
                Ok(()) => {
                    state.new_entry_name.clear();
                    state.status_msg = "Created folder".to_string();
                    if let Ok(entries) = explorer::list_dir(project_path) {
                        state.dir_cache.insert(project_path.to_string(), entries);
                    }
                }
                Err(e) => state.status_msg = e,
            }
        }
    });

    if !state.status_msg.is_empty() {
        ui.label(
            RichText::new(&state.status_msg)
                .size(11.0)
                .color(theme.text_muted()),
        );
    }

    ui.separator();

    ScrollArea::vertical().show(ui, |ui| {
        render_dir_entries(ui, project_path, 0, state, theme, &mut action);
    });

    action
}

fn render_dir_entries(
    ui: &mut Ui,
    dir_path: &str,
    depth: usize,
    state: &mut ExplorerState,
    theme: &AppTheme,
    action: &mut Option<ExplorerAction>,
) {
    let Some(entries) = state.dir_cache.get(dir_path).cloned() else {
        return;
    };

    for entry in entries {
        ui.horizontal(|ui| {
            ui.add_space(depth as f32 * 12.0);
            if entry.is_dir {
                let expanded = state.expanded_dirs.contains(&entry.path);
                let prefix = if expanded { "v " } else { "> " };
                let text = RichText::new(format!("{}{}", prefix, entry.name))
                    .color(theme.text_primary());
                let resp = ui.add(egui::Button::new(text).frame(false));
                if resp.clicked() {
                    if expanded {
                        state.expanded_dirs.remove(&entry.path);
                    } else {
                        state.expanded_dirs.insert(entry.path.clone());
                        if !state.dir_cache.contains_key(&entry.path) {
                            if let Ok(children) = explorer::list_dir(&entry.path) {
                                state.dir_cache.insert(entry.path.clone(), children);
                            }
                        }
                    }
                }
                resp.context_menu(|ui| {
                    if ui.button("Open in OS").clicked() {
                        let _ = explorer::open_path(&entry.path);
                        ui.close_menu();
                    }
                    if ui
                        .button(RichText::new("Delete Folder").color(Color32::from_rgb(248, 113, 113)))
                        .clicked()
                    {
                        match explorer::delete(&entry.path) {
                            Ok(()) => {
                                state.dir_cache.remove(dir_path);
                                if let Ok(refreshed) = explorer::list_dir(dir_path) {
                                    state.dir_cache.insert(dir_path.to_string(), refreshed);
                                }
                            }
                            Err(e) => state.status_msg = e,
                        }
                        ui.close_menu();
                    }
                });
            } else {
                let color = if entry.is_hidden {
                    theme.text_muted()
                } else {
                    theme.text_secondary()
                };
                let resp = ui.add(
                    egui::Button::new(RichText::new(format!("  {}", entry.name)).color(color))
                        .frame(false),
                );
                if resp.clicked() {
                    *action = Some(ExplorerAction::OpenFile(entry.path.clone()));
                }
                resp.context_menu(|ui| {
                    if ui.button("Open in Editor").clicked() {
                        *action = Some(ExplorerAction::OpenFile(entry.path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Open with OS Default").clicked() {
                        let _ = explorer::open_path(&entry.path);
                        ui.close_menu();
                    }
                    if ui
                        .button(RichText::new("Delete File").color(Color32::from_rgb(248, 113, 113)))
                        .clicked()
                    {
                        match explorer::delete(&entry.path) {
                            Ok(()) => {
                                if let Ok(refreshed) = explorer::list_dir(dir_path) {
                                    state.dir_cache.insert(dir_path.to_string(), refreshed);
                                }
                            }
                            Err(e) => state.status_msg = e,
                        }
                        ui.close_menu();
                    }
                });
            }
        });

        if entry.is_dir && state.expanded_dirs.contains(&entry.path) {
            render_dir_entries(ui, &entry.path, depth + 1, state, theme, action);
        }
    }
}
