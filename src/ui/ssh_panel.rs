use crate::core::ssh::{SSHAuthMethod, SSHConnection, SSHHostTrustStatus};
use crate::core::theme::AppTheme;
use crate::ui::state::SshPanelState;
use egui::{Color32, RichText, ScrollArea, Ui};
use std::path::PathBuf;

pub enum SshUiAction {
    SaveConnection {
        is_global: bool,
        connection: SSHConnection,
        password_to_store: Option<String>,
    },
    DeleteConnection {
        is_global: bool,
        id: String,
    },
    TestConnection {
        connection: SSHConnection,
        password: Option<String>,
    },
    TrustHost {
        host: String,
        port: u16,
        fingerprint: String,
    },
    ConnectTerminal {
        connection: SSHConnection,
        password: Option<String>,
    },
    OpenSftp {
        connection: SSHConnection,
        password: Option<String>,
        path: String,
    },
    SftpDownload {
        connection: SSHConnection,
        password: Option<String>,
        remote_path: String,
        local_path: PathBuf,
    },
    SftpUpload {
        connection: SSHConnection,
        password: Option<String>,
        local_path: PathBuf,
        remote_path: String,
    },
    SftpMkdir {
        connection: SSHConnection,
        password: Option<String>,
        path: String,
    },
    SftpDelete {
        connection: SSHConnection,
        password: Option<String>,
        path: String,
        is_dir: bool,
    },
}

pub fn render_ssh_panel(
    ui: &mut Ui,
    project_conns: &[SSHConnection],
    global_conns: &[SSHConnection],
    state: &mut SshPanelState,
    theme: &AppTheme,
) -> Option<SshUiAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("SSH & SFTP").strong().color(theme.accent()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("+ Host").clicked() {
                state.form = Default::default();
                state.form.open = true;
                state.form.is_global = state.show_global;
            }
        });
    });

    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.show_global, false, format!("Project ({})", project_conns.len()));
        ui.selectable_value(&mut state.show_global, true, format!("Global ({})", global_conns.len()));
    });
    ui.separator();

    // Password prompt when connecting/SFTP without saved secret
    if let Some((conn, open_sftp)) = state.prompt_password_for.clone() {
        egui::Frame::NONE
            .fill(theme.bg_tertiary())
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("Password / Passphrase for {}@{}", conn.username, conn.host))
                        .strong(),
                );
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.prompt_password_buf)
                        .password(true)
                        .desired_width(f32::INFINITY),
                );
                let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    if ui.button("Continue").clicked() || submit {
                        let pw = if state.prompt_password_buf.is_empty() {
                            None
                        } else {
                            Some(state.prompt_password_buf.clone())
                        };
                        if open_sftp {
                            action = Some(SshUiAction::OpenSftp {
                                connection: conn.clone(),
                                password: pw,
                                path: "/".to_string(),
                            });
                        } else {
                            action = Some(SshUiAction::ConnectTerminal {
                                connection: conn.clone(),
                                password: pw,
                            });
                        }
                        state.prompt_password_for = None;
                        state.prompt_password_buf.clear();
                    }
                    if ui.button("Cancel").clicked() {
                        state.prompt_password_for = None;
                        state.prompt_password_buf.clear();
                    }
                });
            });
        ui.add_space(6.0);
    }

    // Add / Edit SSH Connection Form
    if state.form.open {
        egui::Frame::NONE
            .fill(theme.bg_tertiary())
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.label(RichText::new("SSH Host Config").strong().color(theme.accent()));
                ui.add(
                    egui::TextEdit::singleline(&mut state.form.name)
                        .hint_text("Display name")
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.form.host)
                            .hint_text("Host / IP")
                            .desired_width(ui.available_width() - 60.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut state.form.port)
                            .hint_text("22")
                            .desired_width(50.0),
                    );
                });
                ui.add(
                    egui::TextEdit::singleline(&mut state.form.username)
                        .hint_text("Username")
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut state.form.auth_method, SSHAuthMethod::Password, "Password");
                    ui.selectable_value(&mut state.form.auth_method, SSHAuthMethod::Key, "Key");
                    ui.selectable_value(&mut state.form.auth_method, SSHAuthMethod::Agent, "Agent");
                });
                if state.form.auth_method == SSHAuthMethod::Key {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.form.private_key_path)
                                .hint_text("Private key path")
                                .desired_width(ui.available_width() - 62.0),
                        );
                        if ui.small_button("Browse").clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_file() {
                                state.form.private_key_path = p.to_string_lossy().to_string();
                            }
                        }
                    });
                }
                if state.form.auth_method != SSHAuthMethod::Agent {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.form.password_input)
                            .password(true)
                            .hint_text("Password / Key passphrase (optional)")
                            .desired_width(f32::INFINITY),
                    );
                    ui.checkbox(&mut state.form.save_password_in_keyring, "Save in Windows Credential Manager");
                }
                ui.horizontal(|ui| {
                    let valid = !state.form.name.trim().is_empty()
                        && !state.form.host.trim().is_empty()
                        && !state.form.username.trim().is_empty();
                    if ui.add_enabled(valid, egui::Button::new("Save")).clicked() {
                        let port = state.form.port.trim().parse::<u16>().unwrap_or(22);
                        let mut conn = SSHConnection::new(
                            state.form.name.trim().to_string(),
                            state.form.host.trim().to_string(),
                            port,
                            state.form.username.trim().to_string(),
                        );
                        if let Some(id) = state.form.editing_id.clone() {
                            conn.id = id;
                        }
                        conn.auth_method = state.form.auth_method.clone();
                        if !state.form.private_key_path.trim().is_empty() {
                            conn.private_key_path = Some(state.form.private_key_path.trim().to_string());
                        }
                        let pw = if state.form.save_password_in_keyring
                            && !state.form.password_input.is_empty()
                        {
                            Some(state.form.password_input.clone())
                        } else {
                            None
                        };
                        action = Some(SshUiAction::SaveConnection {
                            is_global: state.form.is_global,
                            connection: conn,
                            password_to_store: pw,
                        });
                        state.form.open = false;
                    }
                    if ui.button("Cancel").clicked() {
                        state.form.open = false;
                    }
                });
            });
        ui.add_space(6.0);
    }

    // Last connection test result banner
    if let Some((conn, res)) = state.last_test.clone() {
        let color = if res.success {
            Color32::from_rgb(74, 222, 128)
        } else {
            Color32::from_rgb(248, 113, 113)
        };
        ui.label(RichText::new(format!("{}: {}", conn.name, res.message)).size(11.5).color(color));
        if let Some(fp) = res.fingerprint_sha256 {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Trust: {:?}", res.host_trust))
                        .size(10.5)
                        .color(theme.text_muted()),
                );
                if res.host_trust != SSHHostTrustStatus::Trusted && ui.small_button("Trust Host").clicked() {
                    action = Some(SshUiAction::TrustHost {
                        host: conn.host.clone(),
                        port: conn.port,
                        fingerprint: fp.clone(),
                    });
                }
            });
        }
        ui.separator();
    }

    // Active SFTP browser view if open
    if let Some(conn) = state.sftp.connection.clone() {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("SFTP: {} ({})", conn.name, state.sftp.current_path))
                    .strong()
                    .color(theme.accent()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Close").clicked() {
                    state.sftp.connection = None;
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.small_button("Up ..").clicked() {
                let parent = parent_remote_path(&state.sftp.current_path);
                action = Some(SshUiAction::OpenSftp {
                    connection: conn.clone(),
                    password: state.sftp.password.clone(),
                    path: parent,
                });
            }
            if ui.small_button("Upload").clicked() {
                if let Some(local) = rfd::FileDialog::new().pick_file() {
                    let fname = local
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "upload.bin".to_string());
                    let remote = join_remote_path(&state.sftp.current_path, &fname);
                    action = Some(SshUiAction::SftpUpload {
                        connection: conn.clone(),
                        password: state.sftp.password.clone(),
                        local_path: local,
                        remote_path: remote,
                    });
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut state.sftp.new_dir_name)
                    .hint_text("mkdir...")
                    .desired_width(75.0),
            );
            if ui.small_button("+Dir").clicked() && !state.sftp.new_dir_name.trim().is_empty() {
                let target = join_remote_path(&state.sftp.current_path, state.sftp.new_dir_name.trim());
                state.sftp.new_dir_name.clear();
                action = Some(SshUiAction::SftpMkdir {
                    connection: conn.clone(),
                    password: state.sftp.password.clone(),
                    path: target,
                });
            }
        });
        if !state.sftp.status_msg.is_empty() {
            ui.label(RichText::new(&state.sftp.status_msg).size(11.0).color(theme.text_muted()));
        }
        ScrollArea::vertical().id_salt("sftp_scroll").show(ui, |ui| {
            for entry in &state.sftp.entries {
                ui.horizontal(|ui| {
                    let label = if entry.is_dir {
                        format!("[DIR] {}", entry.name)
                    } else {
                        entry.name.clone()
                    };
                    if ui.add(egui::Button::new(&label).frame(false)).clicked() && entry.is_dir {
                        action = Some(SshUiAction::OpenSftp {
                            connection: conn.clone(),
                            password: state.sftp.password.clone(),
                            path: entry.path.clone(),
                        });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(RichText::new("x").color(Color32::from_rgb(248, 113, 113)))
                            .clicked()
                        {
                            action = Some(SshUiAction::SftpDelete {
                                connection: conn.clone(),
                                password: state.sftp.password.clone(),
                                path: entry.path.clone(),
                                is_dir: entry.is_dir,
                            });
                        }
                        if !entry.is_dir && ui.small_button("DL").clicked() {
                            if let Some(dest) =
                                rfd::FileDialog::new().set_file_name(&entry.name).save_file()
                            {
                                action = Some(SshUiAction::SftpDownload {
                                    connection: conn.clone(),
                                    password: state.sftp.password.clone(),
                                    remote_path: entry.path.clone(),
                                    local_path: dest,
                                });
                            }
                        }
                    });
                });
            }
        });
        return action;
    }

    // Host list
    let list = if state.show_global {
        global_conns
    } else {
        project_conns
    };

    ScrollArea::vertical().show(ui, |ui| {
        if list.is_empty() {
            ui.label(RichText::new("No SSH hosts saved yet.").color(theme.text_muted()));
            return;
        }
        for conn in list {
            egui::Frame::NONE
                .fill(theme.bg_tertiary())
                .corner_radius(4.0)
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.label(RichText::new(&conn.name).strong().color(theme.text_primary()));
                    ui.label(
                        RichText::new(format!("{}@{}:{}", conn.username, conn.host, conn.port))
                            .monospace()
                            .size(11.0)
                            .color(theme.text_secondary()),
                    );
                    ui.horizontal(|ui| {
                        if ui.small_button("Connect").clicked() {
                            let stored = crate::core::ssh::secret_get(&conn.id).ok().flatten();
                            if conn.auth_method == SSHAuthMethod::Password && stored.is_none() {
                                state.prompt_password_for = Some((conn.clone(), false));
                                state.prompt_password_buf.clear();
                            } else {
                                action = Some(SshUiAction::ConnectTerminal {
                                    connection: conn.clone(),
                                    password: stored,
                                });
                            }
                        }
                        if ui.small_button("SFTP").clicked() {
                            let stored = crate::core::ssh::secret_get(&conn.id).ok().flatten();
                            if conn.auth_method == SSHAuthMethod::Password && stored.is_none() {
                                state.prompt_password_for = Some((conn.clone(), true));
                                state.prompt_password_buf.clear();
                            } else {
                                action = Some(SshUiAction::OpenSftp {
                                    connection: conn.clone(),
                                    password: stored,
                                    path: "/".to_string(),
                                });
                            }
                        }
                        if ui.add_enabled(!state.testing, egui::Button::new("Test").small()).clicked() {
                            let stored = crate::core::ssh::secret_get(&conn.id).ok().flatten();
                            action = Some(SshUiAction::TestConnection {
                                connection: conn.clone(),
                                password: stored,
                            });
                        }
                        if ui
                            .small_button(RichText::new("Del").color(Color32::from_rgb(248, 113, 113)))
                            .clicked()
                        {
                            action = Some(SshUiAction::DeleteConnection {
                                is_global: state.show_global,
                                id: conn.id.clone(),
                            });
                        }
                    });
                });
            ui.add_space(4.0);
        }
    });

    action
}

fn parent_remote_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_string();
    }
    match trimmed.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => trimmed[..idx].to_string(),
    }
}

fn join_remote_path(base: &str, name: &str) -> String {
    if base.ends_with('/') {
        format!("{}{}", base, name)
    } else {
        format!("{}/{}", base, name)
    }
}
