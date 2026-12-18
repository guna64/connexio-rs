use crate::core::explorer;
use crate::core::git::GitDiffResult;
use crate::core::settings::{AppSettings, ShellInfo};
use crate::core::theme::AppTheme;
use crate::terminal::emulator::TerminalEmulator;
use crate::terminal::widget::{render_terminal, TerminalWidgetOutput};
use crate::ui::sidebar::{paint_status_dot, COLOR_EXITED, COLOR_RUNNING_BUSY, COLOR_RUNNING_LIVE};
use crate::ui::state::{TabKind, WorkspaceTab};
use egui::{Color32, FontId, Key, RichText, ScrollArea, Ui};
use std::collections::HashMap;
use std::time::Duration;

pub enum WorkspaceAction {
    SelectTab(String),
    CloseTab(String),
    NewTerminal(Option<String>),
    TerminalInput { terminal_id: String, bytes: Vec<u8> },
    TerminalResize { terminal_id: String, cols: u16, rows: u16 },
    TerminalFocus(bool),
    SaveEditorFile { tab_id: String, file_path: String, content: String },
    ReloadEditorFile { tab_id: String, file_path: String },
    OpenExternal(String),
    PersistWorkspace,
}

pub fn render_workspace(
    ui: &mut Ui,
    project_name: &str,
    tabs: &mut [WorkspaceTab],
    active_tab_id: Option<&str>,
    emulators: &mut HashMap<String, TerminalEmulator>,
    terminal_children: &HashMap<String, Vec<String>>,
    shells: &[ShellInfo],
    theme: &AppTheme,
    settings: &AppSettings,
) -> Vec<WorkspaceAction> {
    let mut actions = Vec::new();

    // Tab bar
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for tab in tabs.iter_mut() {
            let is_active = active_tab_id == Some(tab.id.as_str());
            let fill = if is_active {
                theme.bg_tertiary()
            } else {
                theme.bg_secondary()
            };
            let stroke = if is_active {
                egui::Stroke::new(1.0_f32, theme.accent())
            } else {
                egui::Stroke::new(1.0_f32, theme.border())
            };

            egui::Frame::NONE
                .fill(fill)
                .stroke(stroke)
                .corner_radius(4.0)
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if tab.renaming {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut tab.rename_buf)
                                    .desired_width(90.0),
                            );
                            if resp.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter)) {
                                if !tab.rename_buf.trim().is_empty() {
                                    tab.label = tab.rename_buf.trim().to_string();
                                    actions.push(WorkspaceAction::PersistWorkspace);
                                }
                                tab.renaming = false;
                            }
                        } else {
                            let tab_status = match &tab.kind {
                                TabKind::Terminal { terminal_id, .. }
                                | TabKind::SshTerminal { terminal_id, .. } => {
                                    let emu = emulators.get(terminal_id);
                                    let exited = emu.map(|e| e.exited).unwrap_or(true);
                                    if exited {
                                        Some((COLOR_EXITED, false, "Terminal exited".to_string()))
                                    } else if let Some(procs) = terminal_children.get(terminal_id) {
                                        Some((
                                            COLOR_RUNNING_BUSY,
                                            true,
                                            format!("Running: {}", procs.join(", ")),
                                        ))
                                    } else if emu
                                        .map(|e| e.is_recently_active(Duration::from_millis(2500)))
                                        .unwrap_or(false)
                                    {
                                        Some((
                                            COLOR_RUNNING_BUSY,
                                            true,
                                            "Active output".to_string(),
                                        ))
                                    } else {
                                        Some((
                                            COLOR_RUNNING_LIVE,
                                            false,
                                            "Live terminal session".to_string(),
                                        ))
                                    }
                                }
                                _ => None,
                            };

                            if let Some((dot_color, pulsing, _)) = &tab_status {
                                paint_status_dot(ui, *dot_color, 2.8, *pulsing);
                            }

                            let dirty_mark = match &tab.kind {
                                TabKind::Editor { dirty: true, .. } => " *",
                                _ => "",
                            };
                            let text_color = if is_active {
                                theme.text_primary()
                            } else {
                                theme.text_secondary()
                            };
                            let btn = ui.add(
                                egui::Button::new(
                                    RichText::new(format!("{}{}", tab.label, dirty_mark))
                                        .size(12.0)
                                        .color(text_color),
                                )
                                .frame(false),
                            );
                            if btn.clicked() {
                                actions.push(WorkspaceAction::SelectTab(tab.id.clone()));
                            }
                            if btn.double_clicked() {
                                tab.renaming = true;
                                tab.rename_buf = tab.label.clone();
                            }
                            if let Some((_, _, tip)) = tab_status {
                                btn.on_hover_text(tip);
                            }
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("x").size(11.0).color(theme.text_muted()),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            actions.push(WorkspaceAction::CloseTab(tab.id.clone()));
                        }
                    });
                });
        }

        if ui.small_button("+ Terminal").clicked() {
            actions.push(WorkspaceAction::NewTerminal(None));
        }

        // Shell picker dropdown
        ui.menu_button("Shell v", |ui| {
            if shells.is_empty() {
                ui.label("No shells detected");
            }
            for sh in shells {
                if ui.button(&sh.name).clicked() {
                    actions.push(WorkspaceAction::NewTerminal(Some(sh.path.clone())));
                    ui.close_menu();
                }
            }
        });
    });

    ui.separator();

    // Active tab body
    let active_tab = tabs
        .iter_mut()
        .find(|t| active_tab_id == Some(t.id.as_str()));

    let Some(tab) = active_tab else {
        ui.centered_and_justified(|ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.label(
                    RichText::new(format!("{} — no open tabs", project_name))
                        .size(16.0)
                        .color(theme.text_secondary()),
                );
                ui.add_space(8.0);
                if ui.button("Open Terminal").clicked() {
                    actions.push(WorkspaceAction::NewTerminal(None));
                }
            });
        });
        return actions;
    };

    let tab_id = tab.id.clone();
    match &mut tab.kind {
        TabKind::Terminal { terminal_id, .. } | TabKind::SshTerminal { terminal_id, .. } => {
            if let Some(emu) = emulators.get_mut(terminal_id) {
                let TerminalWidgetOutput {
                    input_bytes,
                    resized,
                    has_focus,
                    ..
                } = render_terminal(ui, &tab_id, emu, theme, settings);
                actions.push(WorkspaceAction::TerminalFocus(has_focus));

                if let Some((cols, rows)) = resized {
                    actions.push(WorkspaceAction::TerminalResize {
                        terminal_id: terminal_id.clone(),
                        cols,
                        rows,
                    });
                }
                if !input_bytes.is_empty() {
                    actions.push(WorkspaceAction::TerminalInput {
                        terminal_id: terminal_id.clone(),
                        bytes: input_bytes,
                    });
                }
            } else {
                ui.label("Terminal session not initialized.");
            }
        }
        TabKind::Editor {
            file_path,
            content,
            dirty,
        } => {
            let save_shortcut = ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::S));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(file_path.as_str())
                        .monospace()
                        .size(11.5)
                        .color(theme.text_secondary()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Open External").clicked() {
                        actions.push(WorkspaceAction::OpenExternal(file_path.clone()));
                    }
                    if ui.small_button("Reload").clicked() {
                        actions.push(WorkspaceAction::ReloadEditorFile {
                            tab_id: tab_id.clone(),
                            file_path: file_path.clone(),
                        });
                    }
                    if ui.add_enabled(*dirty, egui::Button::new("Save (Ctrl+S)").small()).clicked()
                        || (save_shortcut && *dirty)
                    {
                        actions.push(WorkspaceAction::SaveEditorFile {
                            tab_id: tab_id.clone(),
                            file_path: file_path.clone(),
                            content: content.clone(),
                        });
                    }
                });
            });
            ui.separator();

            let line_count = content.lines().count().max(1);
            ScrollArea::both().show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let gutter: String = (1..=line_count)
                        .map(|n| format!("{:>4}\n", n))
                        .collect();
                    ui.label(
                        RichText::new(gutter)
                            .font(FontId::monospace(settings.font_size as f32))
                            .color(theme.text_muted()),
                    );
                    let resp = ui.add(
                        egui::TextEdit::multiline(content)
                            .font(FontId::monospace(settings.font_size as f32))
                            .code_editor()
                            .lock_focus(true)
                            .desired_width(f32::INFINITY)
                            .desired_rows(line_count.max(30)),
                    );
                    if resp.changed() {
                        *dirty = true;
                    }
                });
            });
        }
        TabKind::Diff { diff, staged } => {
            render_diff_viewer(ui, diff, *staged, theme, settings);
        }
    }

    actions
}

fn render_diff_viewer(
    ui: &mut Ui,
    diff: &GitDiffResult,
    staged: bool,
    theme: &AppTheme,
    settings: &AppSettings,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "Diff: {} ({})",
                diff.file,
                if staged { "staged" } else { "working tree" }
            ))
            .strong()
            .color(theme.accent()),
        );
    });
    ui.separator();

    if diff.is_binary {
        ui.label("Binary file — diff not displayed.");
        return;
    }
    if diff.hunks.is_empty() {
        ui.label(RichText::new("No diff changes.").color(theme.text_muted()));
        return;
    }

    let font = FontId::monospace((settings.font_size as f32 - 1.0).max(11.0));
    ScrollArea::both().show(ui, |ui| {
        for hunk in &diff.hunks {
            ui.label(
                RichText::new(&hunk.header)
                    .font(font.clone())
                    .color(theme.accent()),
            );
            for line in &hunk.lines {
                let (prefix, fg, bg) = match line.line_type.as_str() {
                    "add" => (
                        "+",
                        Color32::from_rgb(134, 239, 172),
                        Color32::from_rgba_unmultiplied(34, 197, 94, 28),
                    ),
                    "remove" => (
                        "-",
                        Color32::from_rgb(252, 165, 165),
                        Color32::from_rgba_unmultiplied(239, 68, 68, 28),
                    ),
                    _ => (" ", theme.text_primary(), Color32::TRANSPARENT),
                };
                let old_no = line
                    .old_line_no
                    .map(|n| format!("{:>4}", n))
                    .unwrap_or_else(|| "    ".to_string());
                let new_no = line
                    .new_line_no
                    .map(|n| format!("{:>4}", n))
                    .unwrap_or_else(|| "    ".to_string());

                egui::Frame::NONE.fill(bg).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} {} {} ", old_no, new_no, prefix))
                                .font(font.clone())
                                .color(theme.text_muted()),
                        );
                        ui.label(RichText::new(&line.content).font(font.clone()).color(fg));
                    });
                });
            }
            ui.add_space(6.0);
        }
    });
}

pub fn load_editor_content(file_path: &str) -> Result<String, String> {
    explorer::read_file(file_path)
}
