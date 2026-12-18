use crate::core::projects::Project;
use crate::core::theme::{parse_hex_color, AppTheme};
use crate::ui::state::{AddProjectModal, ProjectRunStatus, SidebarState};
use egui::{Align, Color32, Layout, RichText, ScrollArea, Sense, Stroke, Ui};
use std::collections::{BTreeMap, HashMap};

pub const COLOR_RUNNING_BUSY: Color32 = Color32::from_rgb(34, 197, 94);
pub const COLOR_RUNNING_LIVE: Color32 = Color32::from_rgb(52, 211, 153);
pub const COLOR_EXITED: Color32 = Color32::from_rgb(248, 113, 113);

pub enum SidebarAction {
    SelectProject(String),
    StopProjectTerminals(String),
    StopGroupTerminals(String),
    OpenAddModal,
    EditProject(Project),
    DeleteProject(String),
    MoveProjectUp(String),
    MoveProjectDown(String),
    OpenFolderExternal(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupRunSummary {
    pub total_projects: usize,
    pub running_projects: usize,
    pub busy_projects: usize,
    pub live_terminals: usize,
}

pub fn summarize_group_running(
    items: &[&Project],
    statuses: &HashMap<String, ProjectRunStatus>,
) -> GroupRunSummary {
    let mut summary = GroupRunSummary {
        total_projects: items.len(),
        ..Default::default()
    };
    for p in items {
        if let Some(st) = statuses.get(&p.id) {
            if st.is_running() {
                summary.running_projects += 1;
                summary.live_terminals += st.live_terminals;
            }
            if st.is_busy() {
                summary.busy_projects += 1;
            }
        }
    }
    summary
}

pub fn count_running_projects(
    projects: &[Project],
    statuses: &HashMap<String, ProjectRunStatus>,
) -> (usize, usize) {
    let mut running_projects = 0usize;
    let mut live_terminals = 0usize;
    for p in projects {
        if let Some(st) = statuses.get(&p.id) {
            if st.is_running() {
                running_projects += 1;
                live_terminals += st.live_terminals;
            }
        }
    }
    (running_projects, live_terminals)
}

pub fn format_project_tooltip(project: &Project, status: Option<&ProjectRunStatus>) -> String {
    let mut lines = vec![project.path.clone()];
    if let Some(st) = status.filter(|s| s.is_running()) {
        if st.is_busy() && !st.running_processes.is_empty() {
            lines.push(format!(
                "Running: {} ({} live terminal{})",
                st.running_processes.join(", "),
                st.live_terminals,
                if st.live_terminals == 1 { "" } else { "s" }
            ));
        } else if st.is_busy() {
            lines.push(format!(
                "Running ({} live terminal{}, active output)",
                st.live_terminals,
                if st.live_terminals == 1 { "" } else { "s" }
            ));
        } else {
            lines.push(format!(
                "Active session: {} live terminal{}",
                st.live_terminals,
                if st.live_terminals == 1 { "" } else { "s" }
            ));
        }
        if st.ssh_terminals > 0 {
            lines.push(format!("SSH sessions: {}", st.ssh_terminals));
        }
    }
    lines.join("\n")
}

fn paint_status_dot_at(painter: &egui::Painter, ctx: &egui::Context, center: egui::Pos2, color: Color32, radius: f32, pulsing: bool) {
    if pulsing {
        let t = ctx.input(|i| i.time);
        let wave = ((t * 4.5).sin() * 0.5 + 0.5) as f32; // 0.0 .. 1.0
        let glow_radius = radius + 1.2 + wave * 1.8;
        let alpha = ((1.0 - wave * 0.65) * 110.0).round() as u8;
        let glow_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
        painter.circle_filled(center, glow_radius, glow_color);
    }
    painter.circle_filled(center, radius, color);
}

/// Draw a small status dot, with an animated pulse ring when `pulsing` is true.
pub fn paint_status_dot(ui: &mut Ui, color: Color32, radius: f32, pulsing: bool) {
    let size = (radius * 2.0 + 4.0).max(8.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    paint_status_dot_at(ui.painter(), ui.ctx(), rect.center(), color, radius, pulsing);
}

fn paint_chevron_at(painter: &egui::Painter, center: egui::Pos2, expanded: bool, color: Color32) {
    let points = if expanded {
        vec![
            egui::pos2(center.x - 3.5, center.y - 2.0),
            egui::pos2(center.x + 3.5, center.y - 2.0),
            egui::pos2(center.x, center.y + 2.5),
        ]
    } else {
        vec![
            egui::pos2(center.x - 2.0, center.y - 3.5),
            egui::pos2(center.x + 2.5, center.y),
            egui::pos2(center.x - 2.0, center.y + 3.5),
        ]
    };
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

/// Paint a compact square stop button (`■`) inside `rect`.
fn paint_stop_button(painter: &egui::Painter, rect: egui::Rect, hovered: bool) {
    let (bg, border, icon) = if hovered {
        (
            Color32::from_rgba_unmultiplied(COLOR_EXITED.r(), COLOR_EXITED.g(), COLOR_EXITED.b(), 55),
            COLOR_EXITED,
            COLOR_EXITED,
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(COLOR_EXITED.r(), COLOR_EXITED.g(), COLOR_EXITED.b(), 20),
            Color32::from_rgba_unmultiplied(COLOR_EXITED.r(), COLOR_EXITED.g(), COLOR_EXITED.b(), 95),
            Color32::from_rgba_unmultiplied(COLOR_EXITED.r(), COLOR_EXITED.g(), COLOR_EXITED.b(), 210),
        )
    };
    painter.rect(
        rect,
        4.0,
        bg,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    let sq = egui::Rect::from_center_size(rect.center(), egui::vec2(6.5, 6.5));
    painter.rect_filled(sq, 1.0, icon);
}

/// Paint a right-aligned pill badge (`[● text]`) pinned to `right_x` and return its left x coordinate.
fn paint_right_badge(
    painter: &egui::Painter,
    ctx: &egui::Context,
    row_rect: egui::Rect,
    right_x: f32,
    text: &str,
    font_size: f32,
    color: Color32,
    pulsing: bool,
    fill_alpha: u8,
    stroke_alpha: u8,
) -> f32 {
    let font_id = egui::FontId::proportional(font_size);
    let galley = painter.layout_no_wrap(text.to_string(), font_id, color);
    let dot_r = 2.8_f32;
    let pad_x = 6.0_f32;
    let gap = 5.0_f32;
    let pill_w = pad_x + dot_r * 2.0 + gap + galley.size().x + pad_x;
    let pill_h = (galley.size().y + 4.0).clamp(16.0, row_rect.height() - 4.0);

    let pill_rect = egui::Rect::from_min_max(
        egui::pos2(right_x - pill_w, row_rect.center().y - pill_h * 0.5),
        egui::pos2(right_x, row_rect.center().y + pill_h * 0.5),
    );

    painter.rect(
        pill_rect,
        pill_h * 0.5,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), fill_alpha),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), stroke_alpha),
        ),
        egui::StrokeKind::Inside,
    );

    let dot_center = egui::pos2(pill_rect.left() + pad_x + dot_r, pill_rect.center().y);
    paint_status_dot_at(painter, ctx, dot_center, color, dot_r, pulsing);

    let text_pos = egui::pos2(
        dot_center.x + dot_r + gap,
        pill_rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, color);

    pill_rect.left()
}

/// Paint single-line text clipped cleanly with an ellipsis if wider than `max_width`.
fn paint_truncated_text(
    painter: &egui::Painter,
    pos: egui::Pos2,
    text: &str,
    font_size: f32,
    color: Color32,
    max_width: f32,
) {
    if max_width <= 6.0 {
        return;
    }
    let font_id = egui::FontId::proportional(font_size);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font_id, color);
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    let draw_pos = egui::pos2(pos.x, pos.y - galley.size().y * 0.5);
    painter.galley(draw_pos, galley, color);
}

pub fn render_sidebar(
    ui: &mut Ui,
    projects: &[Project],
    active_project_id: Option<&str>,
    run_statuses: &HashMap<String, ProjectRunStatus>,
    sidebar: &mut SidebarState,
    theme: &AppTheme,
) -> Option<SidebarAction> {
    render_sidebar_inner(ui, projects, active_project_id, run_statuses, sidebar, theme).0
}

fn render_sidebar_inner(
    ui: &mut Ui,
    projects: &[Project],
    active_project_id: Option<&str>,
    run_statuses: &HashMap<String, ProjectRunStatus>,
    sidebar: &mut SidebarState,
    theme: &AppTheme,
) -> (Option<SidebarAction>, egui::Vec2) {
    let mut action = None;

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("CONNEXIO")
                .strong()
                .size(15.0)
                .color(theme.accent()),
        );
        ui.label(
            RichText::new("rust")
                .size(11.0)
                .color(theme.text_muted()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("+ Project").clicked() {
                action = Some(SidebarAction::OpenAddModal);
            }
        });
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let avail = if sidebar.filter.is_empty() {
            ui.available_width()
        } else {
            (ui.available_width() - 24.0).max(60.0)
        };
        ui.add(
            egui::TextEdit::singleline(&mut sidebar.filter)
                .hint_text("Filter projects...")
                .desired_width(avail),
        );
        if !sidebar.filter.is_empty() && ui.small_button("x").on_hover_text("Clear filter").clicked()
        {
            sidebar.filter.clear();
        }
    });

    // Quick filter strip: All vs Running
    let (total_running_projects, total_live_terminals) =
        count_running_projects(projects, run_statuses);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let all_selected = !sidebar.running_only;
        if ui
            .selectable_label(
                all_selected,
                RichText::new(format!("All ({})", projects.len())).size(11.5),
            )
            .clicked()
        {
            sidebar.running_only = false;
        }

        let run_label_color = if sidebar.running_only {
            theme.text_primary()
        } else if total_running_projects > 0 {
            COLOR_RUNNING_LIVE
        } else {
            theme.text_muted()
        };
        let dot_color = if total_running_projects > 0 {
            COLOR_RUNNING_LIVE
        } else {
            theme.text_muted()
        };
        let run_pill_bg = if sidebar.running_only {
            theme.bg_tertiary()
        } else {
            Color32::TRANSPARENT
        };
        let run_pill_stroke = if sidebar.running_only {
            Stroke::new(1.0_f32, theme.accent())
        } else {
            Stroke::NONE
        };
        let run_pill = egui::Frame::NONE
            .fill(run_pill_bg)
            .stroke(run_pill_stroke)
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(5, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    paint_status_dot(ui, dot_color, 3.0, false);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Running ({})", total_running_projects))
                                .size(11.5)
                                .color(run_label_color),
                        )
                        .selectable(false),
                    );
                });
            });
        let run_resp = ui.interact(
            run_pill.response.rect,
            ui.make_persistent_id("sidebar_running_only_toggle"),
            Sense::click(),
        );
        if run_resp.clicked() {
            sidebar.running_only = !sidebar.running_only;
        }
        if total_running_projects > 0 {
            run_resp.on_hover_text(format!(
                "{} project{} running ({} live terminal{})",
                total_running_projects,
                if total_running_projects == 1 { "" } else { "s" },
                total_live_terminals,
                if total_live_terminals == 1 { "" } else { "s" }
            ));
        }
    });

    ui.add_space(4.0);
    ui.separator();

    let filter_lower = sidebar.filter.trim().to_lowercase();
    let force_expand = !filter_lower.is_empty() || sidebar.running_only;

    // Group ALL projects first so group running counters stay accurate even when filtering
    let mut grouped_all: BTreeMap<String, Vec<&Project>> = BTreeMap::new();
    let mut grouped_visible: BTreeMap<String, Vec<&Project>> = BTreeMap::new();
    for p in projects {
        let g = if p.group.trim().is_empty() {
            "General".to_string()
        } else {
            p.group.clone()
        };
        grouped_all.entry(g.clone()).or_default().push(p);

        if sidebar.running_only
            && !run_statuses
                .get(&p.id)
                .map(|s| s.is_running())
                .unwrap_or(false)
        {
            continue;
        }
        if !filter_lower.is_empty()
            && !p.name.to_lowercase().contains(&filter_lower)
            && !p.group.to_lowercase().contains(&filter_lower)
            && !p.path.to_lowercase().contains(&filter_lower)
        {
            continue;
        }
        grouped_visible.entry(g).or_default().push(p);
    }

    let scroll_out = ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
        if grouped_visible.is_empty() {
            ui.add_space(16.0);
            let empty_msg = if projects.is_empty() {
                "No projects yet.\nClick '+ Project' to add a folder."
            } else if sidebar.running_only {
                "No running projects right now.\nSelect a project to start a terminal."
            } else {
                "No projects match the current filter."
            };
            ui.label(RichText::new(empty_msg).color(theme.text_muted()));
            return;
        }

        for (group, items) in grouped_visible {
            let full_items = grouped_all
                .get(&group)
                .map(|v| v.as_slice())
                .unwrap_or(items.as_slice());
            let summary = summarize_group_running(full_items, run_statuses);
            let is_collapsed = !force_expand && sidebar.collapsed_groups.contains(&group);

            ui.add_space(6.0);

            // Collapsible group header with fixed compact height, running badge, and inline stop-group button
            let row_w = ui.available_width();
            let header_h = 24.0_f32;
            let (header_rect, _) = ui.allocate_exact_size(egui::vec2(row_w, header_h), Sense::hover());

            let group_stop_rect = if summary.running_projects > 0 {
                let sz = 18.0_f32;
                Some(egui::Rect::from_min_max(
                    egui::pos2(header_rect.right() - 4.0 - sz, header_rect.center().y - sz * 0.5),
                    egui::pos2(header_rect.right() - 4.0, header_rect.center().y + sz * 0.5),
                ))
            } else {
                None
            };
            let header_click_rect = match group_stop_rect {
                Some(sr) => egui::Rect::from_min_max(
                    header_rect.min,
                    egui::pos2((sr.left() - 2.0).max(header_rect.left()), header_rect.max.y),
                ),
                None => header_rect,
            };

            let header_id = ui.make_persistent_id(("sidebar_group_header", &group));
            let header_resp = ui.interact(header_click_rect, header_id, Sense::click());
            let group_stop_resp = group_stop_rect.map(|sr| {
                let stop_id = ui.make_persistent_id(("sidebar_group_stop", &group));
                ui.interact(sr, stop_id, Sense::click())
            });

            let header_bg = if is_collapsed && summary.running_projects > 0 {
                Color32::from_rgba_unmultiplied(34, 197, 94, 22)
            } else if header_resp.hovered() {
                Color32::from_rgba_unmultiplied(255, 255, 255, 10)
            } else {
                Color32::TRANSPARENT
            };
            let header_stroke = if is_collapsed && summary.running_projects > 0 {
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(34, 197, 94, 70))
            } else {
                Stroke::NONE
            };

            let painter = ui.painter();
            painter.rect(
                header_rect,
                4.0,
                header_bg,
                header_stroke,
                egui::StrokeKind::Inside,
            );

            let badge_right_x = match (group_stop_rect, &group_stop_resp) {
                (Some(sr), Some(sresp)) => {
                    paint_stop_button(painter, sr, sresp.hovered());
                    sr.left() - 4.0
                }
                _ => header_rect.right() - 6.0,
            };

            let badge_left_x = if summary.running_projects > 0 {
                let badge_color = if summary.busy_projects > 0 {
                    COLOR_RUNNING_BUSY
                } else {
                    COLOR_RUNNING_LIVE
                };
                paint_right_badge(
                    painter,
                    ui.ctx(),
                    header_rect,
                    badge_right_x,
                    &format!("{}/{}", summary.running_projects, summary.total_projects),
                    10.0,
                    badge_color,
                    summary.busy_projects > 0,
                    32,
                    110,
                )
            } else {
                let count_galley = painter.layout_no_wrap(
                    format!("{}", summary.total_projects),
                    egui::FontId::proportional(10.0),
                    theme.text_muted(),
                );
                let x = header_rect.right() - 8.0 - count_galley.size().x;
                let y = header_rect.center().y - count_galley.size().y * 0.5;
                painter.galley(egui::pos2(x, y), count_galley, theme.text_muted());
                x
            };

            let chevron_center = egui::pos2(header_rect.left() + 10.0, header_rect.center().y);
            paint_chevron_at(painter, chevron_center, !is_collapsed, theme.text_muted());

            let group_color = if summary.running_projects > 0 {
                theme.text_secondary()
            } else {
                theme.text_muted()
            };
            let group_text_x = header_rect.left() + 20.0;
            paint_truncated_text(
                painter,
                egui::pos2(group_text_x, header_rect.center().y),
                &group.to_uppercase(),
                10.5,
                group_color,
                (badge_left_x - group_text_x - 6.0).max(16.0),
            );

            if let Some(sresp) = group_stop_resp {
                if sresp.clicked() {
                    action = Some(SidebarAction::StopGroupTerminals(group.clone()));
                }
                sresp.on_hover_text(format!(
                    "Stop all {} running project{} in '{}'",
                    summary.running_projects,
                    if summary.running_projects == 1 { "" } else { "s" },
                    group
                ));
            }
            if header_resp.clicked() && !force_expand {
                if sidebar.collapsed_groups.contains(&group) {
                    sidebar.collapsed_groups.remove(&group);
                } else {
                    sidebar.collapsed_groups.insert(group.clone());
                }
            }
            let group_tooltip = if summary.running_projects > 0 {
                format!(
                    "Group '{}': {}/{} running ({} live terminal{}, {} busy)\nClick to {}",
                    group,
                    summary.running_projects,
                    summary.total_projects,
                    summary.live_terminals,
                    if summary.live_terminals == 1 { "" } else { "s" },
                    summary.busy_projects,
                    if is_collapsed { "expand" } else { "collapse" }
                )
            } else {
                format!(
                    "Group '{}': {} project{}\nClick to {}",
                    group,
                    summary.total_projects,
                    if summary.total_projects == 1 { "" } else { "s" },
                    if is_collapsed { "expand" } else { "collapse" }
                )
            };
            header_resp.on_hover_text(group_tooltip);

            if is_collapsed {
                continue;
            }

            ui.add_space(2.0);

            for project in items {
                let is_active = active_project_id == Some(project.id.as_str());
                let status = run_statuses.get(&project.id);
                let is_running = status.map(|s| s.is_running()).unwrap_or(false);
                let is_busy = status.map(|s| s.is_busy()).unwrap_or(false);
                let live_count = status.map(|s| s.live_terminals).unwrap_or(0);

                let dot_color = project
                    .color
                    .as_deref()
                    .map(parse_hex_color)
                    .unwrap_or_else(|| theme.accent());

                let item_w = ui.available_width();
                let item_h = 28.0_f32;
                let (row_rect, _) =
                    ui.allocate_exact_size(egui::vec2(item_w, item_h), Sense::hover());

                let stop_rect = if is_running {
                    let sz = 18.0_f32;
                    Some(egui::Rect::from_min_max(
                        egui::pos2(row_rect.right() - 5.0 - sz, row_rect.center().y - sz * 0.5),
                        egui::pos2(row_rect.right() - 5.0, row_rect.center().y + sz * 0.5),
                    ))
                } else {
                    None
                };
                let row_click_rect = match stop_rect {
                    Some(sr) => egui::Rect::from_min_max(
                        row_rect.min,
                        egui::pos2((sr.left() - 2.0).max(row_rect.left()), row_rect.max.y),
                    ),
                    None => row_rect,
                };

                let row_id = ui.make_persistent_id(("sidebar_project_row", &project.id));
                let resp = ui.interact(row_click_rect, row_id, Sense::click());
                let stop_resp = stop_rect.map(|sr| {
                    let stop_id = ui.make_persistent_id(("sidebar_project_stop", &project.id));
                    ui.interact(sr, stop_id, Sense::click())
                });

                let frame_bg = if is_active {
                    theme.bg_tertiary()
                } else if resp.hovered() {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 12)
                } else if is_busy {
                    Color32::from_rgba_unmultiplied(
                        COLOR_RUNNING_BUSY.r(),
                        COLOR_RUNNING_BUSY.g(),
                        COLOR_RUNNING_BUSY.b(),
                        22,
                    )
                } else if is_running {
                    Color32::from_rgba_unmultiplied(
                        COLOR_RUNNING_LIVE.r(),
                        COLOR_RUNNING_LIVE.g(),
                        COLOR_RUNNING_LIVE.b(),
                        12,
                    )
                } else {
                    Color32::TRANSPARENT
                };

                let frame_stroke = if is_active {
                    Stroke::new(1.0_f32, theme.border())
                } else {
                    Stroke::NONE
                };

                let painter = ui.painter();
                painter.rect(
                    row_rect,
                    4.0,
                    frame_bg,
                    frame_stroke,
                    egui::StrokeKind::Inside,
                );

                // Crisp left accent bar on running projects so they stand out in long lists
                if is_running {
                    let bar_color = if is_busy {
                        COLOR_RUNNING_BUSY
                    } else {
                        COLOR_RUNNING_LIVE
                    };
                    let bar_rect = egui::Rect::from_min_max(
                        egui::pos2(row_rect.left() + 1.0, row_rect.top() + 4.0),
                        egui::pos2(row_rect.left() + 3.5, row_rect.bottom() - 4.0),
                    );
                    painter.rect_filled(bar_rect, 2.0, bar_color);
                }

                // Inline stop button (`■`) + right-pinned running badge (`● RUN` / `● ON`)
                let right_limit_x = if is_running {
                    let badge_right_x = match (stop_rect, &stop_resp) {
                        (Some(sr), Some(sresp)) => {
                            paint_stop_button(painter, sr, sresp.hovered());
                            sr.left() - 4.0
                        }
                        _ => row_rect.right() - 6.0,
                    };
                    let badge_color = if is_busy {
                        COLOR_RUNNING_BUSY
                    } else {
                        COLOR_RUNNING_LIVE
                    };
                    let badge_text = if is_busy {
                        if live_count > 1 {
                            format!("RUN {}", live_count)
                        } else {
                            "RUN".to_string()
                        }
                    } else if live_count > 1 {
                        format!("ON {}", live_count)
                    } else {
                        "ON".to_string()
                    };
                    paint_right_badge(
                        painter,
                        ui.ctx(),
                        row_rect,
                        badge_right_x,
                        &badge_text,
                        9.5,
                        badge_color,
                        is_busy,
                        if is_busy { 42 } else { 26 },
                        if is_busy { 170 } else { 110 },
                    )
                } else {
                    row_rect.right() - 6.0
                };

                // Left: project color dot + truncated project name
                let dot_center = egui::pos2(row_rect.left() + 13.0, row_rect.center().y);
                painter.circle_filled(dot_center, 4.0, dot_color);

                let label_color = if is_active || is_running {
                    theme.text_primary()
                } else {
                    theme.text_secondary()
                };
                let name_x = row_rect.left() + 23.0;
                paint_truncated_text(
                    painter,
                    egui::pos2(name_x, row_rect.center().y),
                    &project.name,
                    12.5,
                    label_color,
                    (right_limit_x - name_x - 6.0).max(16.0),
                );

                if let Some(sresp) = stop_resp {
                    if sresp.clicked() {
                        action = Some(SidebarAction::StopProjectTerminals(project.id.clone()));
                    }
                    sresp.on_hover_text(format!("Stop running terminals in {}", project.name));
                }
                if resp.clicked() {
                    action = Some(SidebarAction::SelectProject(project.id.clone()));
                }

                let tooltip = format_project_tooltip(project, status);
                let resp = resp.on_hover_text(tooltip);

                resp.context_menu(|ui| {
                    if is_running {
                        if ui
                            .button(
                                RichText::new("Stop All Terminals")
                                    .color(Color32::from_rgb(251, 191, 36)),
                            )
                            .clicked()
                        {
                            action = Some(SidebarAction::StopProjectTerminals(project.id.clone()));
                            ui.close_menu();
                        }
                        ui.separator();
                    }
                    if ui.button("Open Folder in OS").clicked() {
                        action = Some(SidebarAction::OpenFolderExternal(project.path.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Edit Project").clicked() {
                        action = Some(SidebarAction::EditProject(project.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Move Up").clicked() {
                        action = Some(SidebarAction::MoveProjectUp(project.id.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Move Down").clicked() {
                        action = Some(SidebarAction::MoveProjectDown(project.id.clone()));
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .button(RichText::new("Delete Project").color(COLOR_EXITED))
                        .clicked()
                    {
                        action = Some(SidebarAction::DeleteProject(project.id.clone()));
                        ui.close_menu();
                    }
                });
            }
        }
    });

    (action, scroll_out.content_size)
}

pub enum AddProjectResult {
    Save {
        editing_id: Option<String>,
        name: String,
        path: String,
        group: String,
        color: Option<String>,
    },
}

pub fn render_add_project_modal(
    ctx: &egui::Context,
    modal: &mut AddProjectModal,
) -> Option<AddProjectResult> {
    if !modal.open {
        return None;
    }

    let mut result = None;
    let title = if modal.editing_id.is_some() {
        "Edit Project"
    } else {
        "Add Project"
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            egui::Grid::new("add_project_grid")
                .num_columns(2)
                .spacing([8.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Folder:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut modal.path).desired_width(220.0),
                        );
                        if ui.button("Browse...").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                let path_str = dir.to_string_lossy().to_string();
                                if modal.name.trim().is_empty() {
                                    if let Some(n) = dir.file_name() {
                                        modal.name = n.to_string_lossy().to_string();
                                    }
                                }
                                modal.path = path_str;
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Name:");
                    ui.add(egui::TextEdit::singleline(&mut modal.name).desired_width(290.0));
                    ui.end_row();

                    ui.label("Group:");
                    ui.add(
                        egui::TextEdit::singleline(&mut modal.group)
                            .hint_text("General")
                            .desired_width(290.0),
                    );
                    ui.end_row();

                    ui.label("Color (hex):");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut modal.color)
                                .hint_text("#38bdf8")
                                .desired_width(120.0),
                        );
                        for preset in ["#38bdf8", "#4ade80", "#fbbf24", "#c084fc", "#f87171"] {
                            let c = parse_hex_color(preset);
                            let (r, resp) =
                                ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::click());
                            ui.painter().circle_filled(r.center(), 7.0, c);
                            if resp.clicked() {
                                modal.color = preset.to_string();
                            }
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let can_save = !modal.name.trim().is_empty() && !modal.path.trim().is_empty();
                if ui.add_enabled(can_save, egui::Button::new("Save")).clicked() {
                    result = Some(AddProjectResult::Save {
                        editing_id: modal.editing_id.clone(),
                        name: modal.name.trim().to_string(),
                        path: modal.path.trim().to_string(),
                        group: if modal.group.trim().is_empty() {
                            "General".to_string()
                        } else {
                            modal.group.trim().to_string()
                        },
                        color: if modal.color.trim().is_empty() {
                            None
                        } else {
                            Some(modal.color.trim().to_string())
                        },
                    });
                    modal.open = false;
                }
                if ui.button("Cancel").clicked() {
                    modal.open = false;
                }
            });
        });

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_group_running_and_busy_counts() {
        let p1 = Project::new("API".into(), "C:/api".into(), "Work".into(), None);
        let p2 = Project::new("Web".into(), "C:/web".into(), "Work".into(), None);
        let p3 = Project::new("Docs".into(), "C:/docs".into(), "Work".into(), None);

        let mut statuses = HashMap::new();
        statuses.insert(
            p1.id.clone(),
            ProjectRunStatus {
                live_terminals: 2,
                busy_terminals: 1,
                ssh_terminals: 0,
                running_processes: vec!["cargo.exe".into()],
            },
        );
        statuses.insert(
            p2.id.clone(),
            ProjectRunStatus {
                live_terminals: 1,
                busy_terminals: 0,
                ssh_terminals: 1,
                running_processes: vec![],
            },
        );

        let refs = vec![&p1, &p2, &p3];
        let summary = summarize_group_running(&refs, &statuses);
        assert_eq!(summary.total_projects, 3);
        assert_eq!(summary.running_projects, 2);
        assert_eq!(summary.busy_projects, 1);
        assert_eq!(summary.live_terminals, 3);

        let (running_count, total_terms) = count_running_projects(&[p1.clone(), p2.clone(), p3], &statuses);
        assert_eq!(running_count, 2);
        assert_eq!(total_terms, 3);

        let tip = format_project_tooltip(&p1, statuses.get(&p1.id));
        assert!(tip.contains("cargo.exe"));
        assert!(tip.contains("2 live terminals"));
    }

    #[test]
    fn sidebar_project_rows_stay_compact_vertically() {
        let ctx = egui::Context::default();
        let app_theme = crate::core::theme::list().remove(0);
        let p1 = Project::new("connexio-rs".into(), "D:/connexio-rs".into(), "General".into(), None);
        let p2 = Project::new("mt-digital".into(), "D:/mt-digital".into(), "General".into(), None);
        let projects = vec![p1.clone(), p2.clone()];

        let mut statuses = HashMap::new();
        statuses.insert(
            p1.id.clone(),
            ProjectRunStatus {
                live_terminals: 1,
                busy_terminals: 0,
                ssh_terminals: 0,
                running_processes: vec![],
            },
        );
        let mut state = SidebarState::default();

        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::new(1000.0, 700.0),
        ));
        let mut scroll_content_size = egui::Vec2::ZERO;
        let _ = ctx.run(raw, |ctx| {
            egui::SidePanel::left("test_sidebar")
                .exact_width(235.0)
                .show(ctx, |ui| {
                    let (_, size) = render_sidebar_inner(
                        ui,
                        &projects,
                        Some(&p1.id),
                        &statuses,
                        &mut state,
                        &app_theme,
                    );
                    scroll_content_size = size;
                });
        });

        // Two projects + one group header must stay compact (~95px), never stretch to ~700px
        assert!(
            scroll_content_size.y < 140.0,
            "sidebar scroll content stretched unexpectedly to {}px",
            scroll_content_size.y
        );
        assert!(
            scroll_content_size.x <= 235.0,
            "sidebar scroll content overflowed width: {}px",
            scroll_content_size.x
        );
    }
}
