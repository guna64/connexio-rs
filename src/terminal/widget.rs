use crate::core::clipboard_image;
use crate::core::settings::AppSettings;
use crate::core::theme::AppTheme;
use crate::terminal::emulator::{
    encode_key, terminal_cursor_color, terminal_default_bg, terminal_default_fg,
    vt100_color_to_egui, TerminalEmulator,
};
use egui::{
    Align2, Color32, Event, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

pub struct TerminalWidgetOutput {
    pub input_bytes: Vec<u8>,
    pub resized: Option<(u16, u16)>,
    pub copied_text: Option<String>,
    pub has_focus: bool,
}

pub fn render_terminal(
    ui: &mut Ui,
    id_salt: &str,
    emu: &mut TerminalEmulator,
    theme: &AppTheme,
    settings: &AppSettings,
) -> TerminalWidgetOutput {
    let mut output = TerminalWidgetOutput {
        input_bytes: Vec::new(),
        resized: None,
        copied_text: None,
        has_focus: false,
    };

    // Optional inline search bar (Ctrl+Shift+F)
    if emu.search_open {
        ui.horizontal(|ui| {
            ui.label("Find:");
            let resp = ui.text_edit_singleline(&mut emu.search_query);
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                emu.search_open = false;
            }
            if ui.small_button("Close").clicked() {
                emu.search_open = false;
                emu.search_query.clear();
            }
        });
    }

    let font_size = (settings.font_size as f32).clamp(10.0, 28.0);
    let font_id = FontId::monospace(font_size);

    let (char_w, line_h) = ui.fonts(|f| {
        let w = f.glyph_width(&font_id, 'W').max(font_size * 0.6);
        let h = f.row_height(&font_id).max(font_size * 1.25);
        (w, h)
    });

    let avail = ui.available_size();
    let alloc_size = Vec2::new(avail.x.max(120.0), avail.y.max(80.0));
    let widget_id = ui.make_persistent_id(("terminal_widget", id_salt));
    let (rect, _) = ui.allocate_exact_size(alloc_size, Sense::hover());
    let response = ui.interact(rect, widget_id, Sense::click_and_drag());
    ui.memory_mut(|m| m.interested_in_focus(widget_id, ui.layer_id()));

    if response.clicked() || response.drag_started() {
        response.request_focus();
    } else if !emu.search_open
        && !ui.ctx().wants_keyboard_input()
        && ui.memory(|m| m.focused().is_none() && !m.any_popup_open())
    {
        response.request_focus();
    }
    let has_focus = response.has_focus();
    output.has_focus = has_focus;
    if has_focus {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                widget_id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }

    // Calculate grid dimensions with slight padding
    let pad = 8.0;
    let inner = rect.shrink(pad);
    let target_cols = ((inner.width() / char_w).floor() as u16).clamp(20, 300);
    let target_rows = ((inner.height() / line_h).floor() as u16).clamp(5, 120);

    if emu.resize(target_rows, target_cols) {
        output.resized = Some((target_cols, target_rows));
    }

    // Handle scroll wheel over terminal
    if response.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 1.0 {
            let lines = (scroll_y / line_h).round() as isize;
            if lines != 0 {
                emu.scroll_by(lines);
            }
        }
    }

    // Handle keyboard input when focused
    if has_focus {
        let app_cursor = emu.screen().application_cursor();
        let events = ui.input(|i| i.events.clone());
        let had_paste_event = events.iter().any(|e| matches!(e, Event::Paste(_)));
        for event in events {
            match event {
                Event::Key {
                    key: Key::F,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.ctrl && modifiers.shift => {
                    emu.search_open = !emu.search_open;
                }
                Event::Key {
                    key: Key::C,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.ctrl && modifiers.shift => {
                    let text = emu.visible_text();
                    ui.ctx().copy_text(text.clone());
                    output.copied_text = Some(text);
                }
                Event::Paste(text) => {
                    emu.scroll_to_bottom();
                    output.input_bytes.extend_from_slice(text.as_bytes());
                }
                Event::Text(text) => {
                    // Ignore control characters that arrive alongside Event::Key
                    if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                        emu.scroll_to_bottom();
                        output.input_bytes.extend_from_slice(text.as_bytes());
                    }
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    // When Ctrl+V / Ctrl+Shift+V fires without a text Event::Paste,
                    // check if the OS clipboard holds an image and paste its saved PNG path.
                    if key == Key::V && modifiers.ctrl && !modifiers.alt {
                        if had_paste_event {
                            continue;
                        }
                        if let Ok(path) = clipboard_image::save_clipboard_image_to_temp() {
                            let path_str = path.to_string_lossy();
                            let formatted = if path_str.contains(' ') {
                                format!("\"{}\"", path_str)
                            } else {
                                path_str.to_string()
                            };
                            emu.scroll_to_bottom();
                            output.input_bytes.extend_from_slice(formatted.as_bytes());
                            continue;
                        }
                        if modifiers.shift {
                            continue;
                        }
                    }
                    if let Some(bytes) = encode_key(key, modifiers, app_cursor) {
                        emu.scroll_to_bottom();
                        output.input_bytes.extend_from_slice(&bytes);
                    }
                }
                _ => {}
            }
        }
    }

    // Paint background & border
    let painter = ui.painter_at(rect);
    let default_bg = terminal_default_bg(theme);
    let default_fg = terminal_default_fg(theme);
    let cursor_color = terminal_cursor_color(theme);

    painter.rect_filled(rect, 4.0, default_bg);
    let border_color = if has_focus {
        theme.accent()
    } else {
        theme.border()
    };
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0_f32, border_color),
        StrokeKind::Inside,
    );

    // Render VT100 screen cells
    let screen = emu.screen();
    let (rows, cols) = screen.size();
    let query_lower = if emu.search_open && !emu.search_query.is_empty() {
        Some(emu.search_query.to_lowercase())
    } else {
        None
    };

    for row in 0..rows {
        let y = inner.min.y + row as f32 * line_h;
        if y + line_h > rect.max.y + 1.0 {
            break;
        }

        // Precompute search highlight columns for this row
        let mut row_highlights: Vec<bool> = vec![false; cols as usize];
        if let Some(ref q) = query_lower {
            let mut row_str = String::with_capacity(cols as usize);
            for col in 0..cols {
                if let Some(cell) = screen.cell(row, col) {
                    let s = cell.contents();
                    if s.is_empty() {
                        row_str.push(' ');
                    } else {
                        row_str.push_str(&s);
                    }
                } else {
                    row_str.push(' ');
                }
            }
            let lower = row_str.to_lowercase();
            let mut start = 0;
            while let Some(pos) = lower[start..].find(q) {
                let abs = start + pos;
                let char_start = lower[..abs].chars().count();
                let char_len = q.chars().count();
                for c in char_start..(char_start + char_len).min(cols as usize) {
                    row_highlights[c] = true;
                }
                start = abs + q.len().max(1);
            }
        }

        // Group adjacent characters with matching fg color into runs for fast rendering
        let mut run_text = String::new();
        let mut run_start_col: u16 = 0;
        let mut run_fg = default_fg;

        let flush_run = |text: &mut String, start_col: u16, fg: Color32| {
            if !text.is_empty() && !text.chars().all(|c| c == ' ') {
                let x = inner.min.x + start_col as f32 * char_w;
                painter.text(
                    Pos2::new(x, y),
                    Align2::LEFT_TOP,
                    text.as_str(),
                    font_id.clone(),
                    fg,
                );
            }
            text.clear();
        };

        for col in 0..cols {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }

            let mut fg = vt100_color_to_egui(cell.fgcolor(), default_fg, theme);
            let mut bg = vt100_color_to_egui(cell.bgcolor(), default_bg, theme);
            if cell.inverse() {
                std::mem::swap(&mut fg, &mut bg);
            }
            if row_highlights.get(col as usize).copied().unwrap_or(false) {
                bg = Color32::from_rgb(180, 130, 20);
                fg = Color32::BLACK;
            }

            let cell_x = inner.min.x + col as f32 * char_w;
            let cell_w = if cell.is_wide() { char_w * 2.0 } else { char_w };

            if bg != default_bg {
                let cell_rect =
                    Rect::from_min_size(Pos2::new(cell_x, y), Vec2::new(cell_w + 0.5, line_h));
                painter.rect_filled(cell_rect, 0.0, bg);
            }

            if cell.underline() {
                painter.line_segment(
                    [
                        Pos2::new(cell_x, y + line_h - 1.0),
                        Pos2::new(cell_x + cell_w, y + line_h - 1.0),
                    ],
                    Stroke::new(1.0_f32, fg),
                );
            }

            let ch = cell.contents();
            if ch.is_empty() || ch == " " {
                if !run_text.is_empty() {
                    if run_fg == fg {
                        run_text.push(' ');
                    } else {
                        flush_run(&mut run_text, run_start_col, run_fg);
                    }
                }
            } else {
                if run_text.is_empty() {
                    run_start_col = col;
                    run_fg = fg;
                } else if run_fg != fg {
                    flush_run(&mut run_text, run_start_col, run_fg);
                    run_start_col = col;
                    run_fg = fg;
                }
                run_text.push_str(&ch);
            }
        }
        flush_run(&mut run_text, run_start_col, run_fg);
    }

    // Draw cursor when at live bottom and cursor is visible
    if emu.scrollback_offset == 0 && !screen.hide_cursor() && !emu.exited {
        let blink_visible = if settings.cursor_blink && has_focus {
            let t = ui.input(|i| i.time);
            ((t * 2.0) as u64) % 2 == 0
        } else {
            true
        };
        if blink_visible {
            let (crow, ccol) = screen.cursor_position();
            let cx = inner.min.x + ccol as f32 * char_w;
            let cy = inner.min.y + crow as f32 * line_h;
            match settings.cursor_style.as_str() {
                "block" => {
                    let crect = Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(char_w, line_h));
                    if has_focus {
                        painter.rect_filled(
                            crect,
                            1.0,
                            Color32::from_rgba_unmultiplied(
                                cursor_color.r(),
                                cursor_color.g(),
                                cursor_color.b(),
                                150,
                            ),
                        );
                    } else {
                        painter.rect_stroke(
                            crect,
                            1.0,
                            Stroke::new(1.0_f32, cursor_color),
                            StrokeKind::Inside,
                        );
                    }
                }
                "underline" => {
                    let crect = Rect::from_min_size(
                        Pos2::new(cx, cy + line_h - 2.5),
                        Vec2::new(char_w, 2.5),
                    );
                    painter.rect_filled(crect, 0.0, cursor_color);
                }
                _ => {
                    let crect = Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(2.0, line_h));
                    painter.rect_filled(crect, 0.0, cursor_color);
                }
            }
        }
        if settings.cursor_blink && has_focus {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    // Scrollback indicator pill
    if emu.scrollback_offset > 0 {
        let badge_pos = Pos2::new(rect.max.x - 14.0, rect.min.y + 10.0);
        painter.text(
            badge_pos,
            Align2::RIGHT_TOP,
            format!("SCROLLBACK +{} (type to jump to bottom)", emu.scrollback_offset),
            FontId::proportional(11.0),
            theme.accent(),
        );
    }

    if emu.exited {
        let badge_pos = Pos2::new(rect.max.x - 14.0, rect.max.y - 12.0);
        painter.text(
            badge_pos,
            Align2::RIGHT_BOTTOM,
            "[Process Exited]",
            FontId::proportional(12.0),
            Color32::from_rgb(248, 113, 113),
        );
    }

    // Context menu on right-click
    response.context_menu(|ui| {
        if ui.button("Copy Visible Screen (Ctrl+Shift+C)").clicked() {
            let text = emu.visible_text();
            ui.ctx().copy_text(text.clone());
            output.copied_text = Some(text);
            ui.close_menu();
        }
        if ui.button("Find in Terminal (Ctrl+Shift+F)").clicked() {
            emu.search_open = true;
            ui.close_menu();
        }
        if ui.button("Clear Screen").clicked() {
            emu.clear_screen();
            ui.close_menu();
        }
        if ui.button("Jump to Bottom").clicked() {
            emu.scroll_to_bottom();
            ui.close_menu();
        }
    });

    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{settings::AppSettings, theme};

    #[test]
    fn terminal_keeps_focus_across_frames_and_captures_text_input() {
        let ctx = egui::Context::default();
        let app_theme = theme::list().remove(0);
        let settings = AppSettings::default();
        let mut emu = TerminalEmulator::new(24, 80, 500);

        // Frame 1: auto-focuses terminal when nothing else is focused
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = render_terminal(ui, "tab-1", &mut emu, &app_theme, &settings);
            });
        });

        // Frame 2: focus must survive end_pass dead-man's-switch
        let mut raw2 = egui::RawInput::default();
        raw2.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
        let _ = ctx.run(raw2, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = render_terminal(ui, "tab-1", &mut emu, &app_theme, &settings);
            });
        });

        // Frame 3: typing text + Enter must emit bytes to PTY
        let mut raw3 = egui::RawInput::default();
        raw3.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)));
        raw3.events.push(Event::Text("dir".to_string()));
        raw3.events.push(Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut captured = Vec::new();
        let _ = ctx.run(raw3, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let out = render_terminal(ui, "tab-1", &mut emu, &app_theme, &settings);
                captured = out.input_bytes;
            });
        });

        assert_eq!(captured, b"dir\r");
    }
}
