use crate::core::antigravity;
use crate::core::discord::DiscordPresenceState;
use crate::core::network;
use crate::core::settings::{AppSettings, ShellInfo};
use crate::core::theme::{self, AppTheme};
use crate::ui::state::SettingsModalState;
use egui::{RichText, Ui};

pub struct SettingsOutcome {
    pub settings_changed: bool,
    pub theme_changed: Option<String>,
}

pub fn render_settings_modal(
    ctx: &egui::Context,
    modal: &mut SettingsModalState,
    settings: &mut AppSettings,
    active_theme: &AppTheme,
    shells: &[ShellInfo],
    discord: &DiscordPresenceState,
) -> SettingsOutcome {
    let mut outcome = SettingsOutcome {
        settings_changed: false,
        theme_changed: None,
    };

    if !modal.open {
        return outcome;
    }

    if modal.wol_broadcast.is_empty() {
        modal.wol_broadcast = "255.255.255.255".to_string();
    }
    if modal.wol_port.is_empty() {
        modal.wol_port = "9".to_string();
    }
    if modal.local_ip.is_none() {
        modal.local_ip = network::detect_local_ip();
        modal.tailscale_ip = network::detect_tailscale_ip();
    }

    let mut open = modal.open;
    egui::Window::new("Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(500.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                section_header(ui, "Appearance", active_theme);
                ui.horizontal(|ui| {
                    ui.label("Theme:");
                    for t in theme::list() {
                        let selected = t.id == active_theme.id;
                        if ui.selectable_label(selected, &t.name).clicked() && !selected {
                            outcome.theme_changed = Some(t.id);
                        }
                    }
                });

                ui.add_space(10.0);
                section_header(ui, "Terminal", active_theme);

                ui.horizontal(|ui| {
                    ui.label("Default Shell:");
                    let current_name = shells
                        .iter()
                        .find(|s| s.path == settings.default_shell)
                        .map(|s| s.name.as_str())
                        .unwrap_or("Auto-detect");
                    egui::ComboBox::from_id_salt("default_shell_combo")
                        .selected_text(current_name)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(&mut settings.default_shell, String::new(), "Auto-detect")
                                .changed()
                            {
                                outcome.settings_changed = true;
                            }
                            for sh in shells {
                                if ui
                                    .selectable_value(
                                        &mut settings.default_shell,
                                        sh.path.clone(),
                                        &sh.name,
                                    )
                                    .changed()
                                {
                                    outcome.settings_changed = true;
                                }
                            }
                        });
                });

                ui.horizontal(|ui| {
                    ui.label("Font Size:");
                    if ui
                        .add(egui::Slider::new(&mut settings.font_size, 10..=24).suffix(" px"))
                        .changed()
                    {
                        outcome.settings_changed = true;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Cursor Style:");
                    for style in ["bar", "block", "underline"] {
                        if ui
                            .selectable_value(&mut settings.cursor_style, style.to_string(), style)
                            .changed()
                        {
                            outcome.settings_changed = true;
                        }
                    }
                });

                if ui.checkbox(&mut settings.cursor_blink, "Cursor Blink").changed() {
                    outcome.settings_changed = true;
                }

                ui.horizontal(|ui| {
                    ui.label("Scrollback:");
                    if ui
                        .add(egui::Slider::new(&mut settings.scrollback, 200..=10000).suffix(" lines"))
                        .changed()
                    {
                        outcome.settings_changed = true;
                    }
                });

                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut settings.auto_run_terminal_command,
                        "Auto-run startup command when opening a project",
                    )
                    .changed()
                {
                    outcome.settings_changed = true;
                }
                ui.add_enabled_ui(settings.auto_run_terminal_command, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Startup Command:");
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut settings.terminal_startup_command)
                                    .hint_text("agy")
                                    .desired_width(220.0),
                            )
                            .changed()
                        {
                            outcome.settings_changed = true;
                        }
                    });
                });

                ui.add_space(10.0);
                section_header(ui, "Git Worktrees", active_theme);
                ui.horizontal(|ui| {
                    ui.label("Worktree Dir:");
                    if ui
                        .add(egui::TextEdit::singleline(&mut settings.worktree_dir).desired_width(280.0))
                        .changed()
                    {
                        outcome.settings_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Branch Prefix:");
                    if ui
                        .add(egui::TextEdit::singleline(&mut settings.branch_prefix).desired_width(140.0))
                        .changed()
                    {
                        outcome.settings_changed = true;
                    }
                    ui.label("Base Ref:");
                    if ui
                        .add(egui::TextEdit::singleline(&mut settings.default_base_ref).desired_width(100.0))
                        .changed()
                    {
                        outcome.settings_changed = true;
                    }
                });

                ui.add_space(10.0);
                section_header(ui, "Antigravity CLI (ACP)", active_theme);
                let detected = antigravity::detect_cli_binary(&settings.antigravity_cli_path);
                ui.horizontal(|ui| {
                    ui.label("CLI Path:");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut settings.antigravity_cli_path)
                                .hint_text("Auto-detect agy from PATH")
                                .desired_width(280.0),
                        )
                        .changed()
                    {
                        outcome.settings_changed = true;
                    }
                    if !settings.antigravity_cli_path.is_empty() && ui.button("Auto").clicked() {
                        settings.antigravity_cli_path.clear();
                        outcome.settings_changed = true;
                    }
                });
                match detected {
                    Some(path) => {
                        ui.label(
                            RichText::new(format!("Detected: {}", path.display()))
                                .monospace()
                                .size(11.0)
                                .color(active_theme.accent()),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new("agy CLI not detected in PATH. Install Antigravity CLI or enter path to agy.exe.")
                                .size(11.0)
                                .color(egui::Color32::from_rgb(248, 113, 113)),
                        );
                    }
                }

                ui.add_space(10.0);
                section_header(ui, "Discord Rich Presence", active_theme);
                let connected = discord.is_connected();
                ui.horizontal(|ui| {
                    ui.label(if connected { "Status: Connected" } else { "Status: Disconnected" });
                    if connected {
                        if ui.button("Disconnect").clicked() {
                            match discord.disconnect() {
                                Ok(_) => modal.discord_status = "Disconnected".to_string(),
                                Err(e) => modal.discord_status = e,
                            }
                        }
                    } else if ui.button("Connect").clicked() {
                        match discord.connect() {
                            Ok(_) => {
                                let _ = discord.update("Using Connexio (Rust)", Some("Native GUI"));
                                modal.discord_status = "Connected to Discord".to_string();
                            }
                            Err(e) => modal.discord_status = e,
                        }
                    }
                });
                if !modal.discord_status.is_empty() {
                    ui.label(
                        RichText::new(&modal.discord_status)
                            .size(11.0)
                            .color(active_theme.text_muted()),
                    );
                }

                ui.add_space(10.0);
                section_header(ui, "Network, Tailscale & Wake-on-LAN", active_theme);
                ui.label(format!(
                    "Local IP: {}  |  Tailscale IP: {}",
                    modal.local_ip.as_deref().unwrap_or("n/a"),
                    modal.tailscale_ip.as_deref().unwrap_or("not detected")
                ));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut modal.wol_mac)
                            .hint_text("MAC (AA:BB:CC:DD:EE:FF)")
                            .desired_width(170.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut modal.wol_broadcast)
                            .hint_text("255.255.255.255")
                            .desired_width(120.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut modal.wol_port)
                            .hint_text("9")
                            .desired_width(40.0),
                    );
                    if ui.button("Send WoL").clicked() {
                        let port = modal.wol_port.trim().parse::<u16>().unwrap_or(9);
                        match network::send_magic_packet(
                            modal.wol_mac.trim(),
                            modal.wol_broadcast.trim(),
                            port,
                        ) {
                            Ok(()) => modal.wol_status = "Magic packet sent!".to_string(),
                            Err(e) => modal.wol_status = e,
                        }
                    }
                });
                if !modal.wol_status.is_empty() {
                    ui.label(
                        RichText::new(&modal.wol_status)
                            .size(11.0)
                            .color(active_theme.accent()),
                    );
                }
            });
        });

    modal.open = open;
    outcome
}

fn section_header(ui: &mut Ui, title: &str, theme: &AppTheme) {
    ui.label(RichText::new(title).strong().color(theme.accent()));
    ui.separator();
}
