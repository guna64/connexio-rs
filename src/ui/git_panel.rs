use crate::core::theme::AppTheme;
use crate::ui::state::{GitPanelState, GitSubTab};
use egui::{Color32, RichText, ScrollArea, Ui};

pub enum GitUiAction {
    Refresh,
    Fetch,
    Pull,
    Push,
    StageFile(String),
    StageAll,
    UnstageFile(String),
    UnstageAll,
    DiscardFile(String),
    ViewDiff { file: String, staged: bool, untracked: bool },
    Commit(String),
    CheckoutBranch(String),
    CreateBranch(String),
    PublishBranch,
    StashSave(String),
    StashPop(u32),
    StashApply(u32),
    StashDrop(u32),
}

pub fn render_git_panel(
    ui: &mut Ui,
    state: &mut GitPanelState,
    theme: &AppTheme,
) -> Option<GitUiAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("SOURCE CONTROL").strong().color(theme.accent()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!state.busy, egui::Button::new("Refresh").small()).clicked() {
                action = Some(GitUiAction::Refresh);
            }
        });
    });
    ui.separator();

    if !state.status.is_repo {
        ui.add_space(12.0);
        ui.label(
            RichText::new("Current project is not a Git repository.")
                .color(theme.text_muted()),
        );
        return action;
    }

    // Branch summary + remote controls
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Branch: {}", state.status.branch))
                .strong()
                .color(theme.text_primary()),
        );
        if state.status.ahead > 0 {
            ui.label(
                RichText::new(format!("+{}", state.status.ahead))
                    .color(Color32::from_rgb(74, 222, 128)),
            );
        }
        if state.status.behind > 0 {
            ui.label(
                RichText::new(format!("-{}", state.status.behind))
                    .color(Color32::from_rgb(251, 191, 36)),
            );
        }
    });

    ui.horizontal(|ui| {
        if ui.add_enabled(!state.busy, egui::Button::new("Fetch").small()).clicked() {
            action = Some(GitUiAction::Fetch);
        }
        if ui.add_enabled(!state.busy, egui::Button::new("Pull").small()).clicked() {
            action = Some(GitUiAction::Pull);
        }
        if ui.add_enabled(!state.busy, egui::Button::new("Push").small()).clicked() {
            action = Some(GitUiAction::Push);
        }
    });

    if !state.last_message.is_empty() {
        ui.label(
            RichText::new(&state.last_message)
                .size(11.0)
                .color(theme.text_muted()),
        );
    }

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.selectable_value(
            &mut state.sub_tab,
            GitSubTab::Changes,
            format!("Changes ({})", state.changed_files.len()),
        );
        ui.selectable_value(&mut state.sub_tab, GitSubTab::Branches, "Branches");
        ui.selectable_value(&mut state.sub_tab, GitSubTab::History, "History");
        ui.selectable_value(
            &mut state.sub_tab,
            GitSubTab::Stashes,
            format!("Stashes ({})", state.stashes.len()),
        );
    });
    ui.separator();

    ScrollArea::vertical().show(ui, |ui| match state.sub_tab {
        GitSubTab::Changes => {
            ui.add(
                egui::TextEdit::multiline(&mut state.commit_message)
                    .hint_text("Commit message...")
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                let can_commit = !state.busy && !state.commit_message.trim().is_empty();
                if ui.add_enabled(can_commit, egui::Button::new("Commit")).clicked() {
                    action = Some(GitUiAction::Commit(state.commit_message.trim().to_string()));
                }
                if ui.small_button("Stage All").clicked() {
                    action = Some(GitUiAction::StageAll);
                }
                if ui.small_button("Unstage All").clicked() {
                    action = Some(GitUiAction::UnstageAll);
                }
            });
            ui.add_space(6.0);

            if state.changed_files.is_empty() {
                ui.label(RichText::new("Working tree clean.").color(theme.text_muted()));
            } else {
                for f in &state.changed_files {
                    let is_untracked = f.index_status == "?" && f.work_tree_status == "?";
                    let is_staged = !is_untracked && f.index_status != " ";
                    let is_unstaged = !is_untracked && f.work_tree_status != " ";

                    ui.horizontal(|ui| {
                        let badge = format!("{}{}", f.index_status, f.work_tree_status);
                        let badge_color = if is_untracked {
                            Color32::from_rgb(74, 222, 128)
                        } else if is_staged {
                            theme.accent()
                        } else {
                            Color32::from_rgb(251, 191, 36)
                        };
                        ui.label(
                            RichText::new(badge)
                                .monospace()
                                .strong()
                                .color(badge_color),
                        );

                        if ui
                            .add(egui::Button::new(&f.path).frame(false))
                            .clicked()
                        {
                            action = Some(GitUiAction::ViewDiff {
                                file: f.path.clone(),
                                staged: is_staged && !is_unstaged,
                                untracked: is_untracked,
                            });
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if is_unstaged {
                                if ui
                                    .small_button(
                                        RichText::new("x").color(Color32::from_rgb(248, 113, 113)),
                                    )
                                    .on_hover_text("Discard changes")
                                    .clicked()
                                {
                                    action = Some(GitUiAction::DiscardFile(f.path.clone()));
                                }
                            }
                            if is_staged {
                                if ui.small_button("-").on_hover_text("Unstage").clicked() {
                                    action = Some(GitUiAction::UnstageFile(f.path.clone()));
                                }
                            }
                            if is_unstaged || is_untracked {
                                if ui.small_button("+").on_hover_text("Stage").clicked() {
                                    action = Some(GitUiAction::StageFile(f.path.clone()));
                                }
                            }
                        });
                    });
                }
            }
        }
        GitSubTab::Branches => {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_branch_name)
                        .hint_text("New branch name...")
                        .desired_width(ui.available_width() - 62.0),
                );
                if ui.small_button("Create").clicked() && !state.new_branch_name.trim().is_empty() {
                    action = Some(GitUiAction::CreateBranch(
                        state.new_branch_name.trim().to_string(),
                    ));
                    state.new_branch_name.clear();
                }
            });
            if ui.small_button("Publish Current Branch (push -u)").clicked() {
                action = Some(GitUiAction::PublishBranch);
            }
            ui.add_space(6.0);
            for br in &state.branches {
                ui.horizontal(|ui| {
                    let label = if br.current {
                        RichText::new(format!("* {}", br.name))
                            .strong()
                            .color(theme.accent())
                    } else if br.remote {
                        RichText::new(&br.name).color(theme.text_muted())
                    } else {
                        RichText::new(&br.name).color(theme.text_primary())
                    };
                    if ui.add(egui::Button::new(label).frame(false)).clicked() && !br.current {
                        action = Some(GitUiAction::CheckoutBranch(br.name.clone()));
                    }
                });
            }
        }
        GitSubTab::History => {
            for c in &state.history {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&c.short_hash)
                            .monospace()
                            .color(theme.accent()),
                    );
                    ui.label(RichText::new(&c.subject).color(theme.text_primary()));
                });
                ui.label(
                    RichText::new(format!("{} • {}", c.author, c.relative_time))
                        .size(10.5)
                        .color(theme.text_muted()),
                );
                ui.add_space(4.0);
            }
        }
        GitSubTab::Stashes => {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.stash_message)
                        .hint_text("Stash message (optional)")
                        .desired_width(ui.available_width() - 55.0),
                );
                if ui.small_button("Save").clicked() {
                    action = Some(GitUiAction::StashSave(state.stash_message.clone()));
                    state.stash_message.clear();
                }
            });
            ui.add_space(6.0);
            if state.stashes.is_empty() {
                ui.label(RichText::new("No stashes.").color(theme.text_muted()));
            } else {
                for s in &state.stashes {
                    ui.label(
                        RichText::new(format!("stash@{{{}}}: {}", s.index, s.message))
                            .color(theme.text_primary()),
                    );
                    ui.horizontal(|ui| {
                        if ui.small_button("Pop").clicked() {
                            action = Some(GitUiAction::StashPop(s.index));
                        }
                        if ui.small_button("Apply").clicked() {
                            action = Some(GitUiAction::StashApply(s.index));
                        }
                        if ui
                            .small_button(RichText::new("Drop").color(Color32::from_rgb(248, 113, 113)))
                            .clicked()
                        {
                            action = Some(GitUiAction::StashDrop(s.index));
                        }
                    });
                    ui.add_space(4.0);
                }
            }
        }
    });

    action
}
