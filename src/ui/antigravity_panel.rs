use crate::core::antigravity::{
    split_markdown_segments, AcpConfigOption, AcpEvent, AcpPermissionRequest, AcpSessionSummary,
    AcpSlashCommand, AcpUsageInfo, MessageSegment,
};
use crate::core::clipboard_image::{self, ImageAttachment};
use crate::core::theme::AppTheme;
use egui::{Color32, Key, RichText, ScrollArea, Stroke, Ui};
use serde_json::Value;
use std::collections::VecDeque;
use std::path::Path;

const MAX_STDERR_LINES: usize = 40;
const MAX_PENDING_IMAGES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgyConnectionStatus {
    #[default]
    Disconnected,
    Connecting,
    Ready,
    Running,
}

#[derive(Debug, Clone)]
pub enum ChatEntry {
    User {
        text: String,
        image_labels: Vec<String>,
    },
    Assistant {
        message_id: Option<String>,
        thought: String,
        text: String,
        thought_expanded: bool,
    },
    ToolCall {
        tool_call_id: String,
        name: String,
        title: String,
        kind: String,
        status: String,
        input_preview: String,
        output_preview: String,
        expanded: bool,
    },
    System {
        text: String,
        is_error: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct AntigravityPanelState {
    pub status: AgyConnectionStatus,
    pub detected_cli: Option<String>,
    pub agent_name: String,
    pub agent_version: String,
    pub tier_name: Option<String>,
    pub can_load_session: bool,
    pub can_list_sessions: bool,

    pub session_id: Option<String>,
    pub session_title: String,
    pub bound_cwd: String,
    pub config_options: Vec<AcpConfigOption>,
    pub available_commands: Vec<AcpSlashCommand>,
    pub usage: AcpUsageInfo,

    pub entries: Vec<ChatEntry>,
    pub pending_permission: Option<AcpPermissionRequest>,
    pub prompt_input: String,
    pub pending_images: Vec<ImageAttachment>,
    pub image_status_msg: String,
    pub composer_focused: bool,

    pub show_history: bool,
    pub loading_history: bool,
    pub saved_sessions: Vec<AcpSessionSummary>,

    pub show_commands_popup: bool,
    pub show_diagnostics: bool,
    pub stderr_lines: VecDeque<String>,
    pub auth_error: Option<String>,
}

impl AntigravityPanelState {
    pub fn is_connected(&self) -> bool {
        matches!(
            self.status,
            AgyConnectionStatus::Connecting
                | AgyConnectionStatus::Ready
                | AgyConnectionStatus::Running
        )
    }

    pub fn is_busy(&self) -> bool {
        self.status == AgyConnectionStatus::Running || self.pending_permission.is_some()
    }

    pub fn clear_for_new_session(&mut self) {
        self.entries.clear();
        self.pending_permission = None;
        self.pending_images.clear();
        self.image_status_msg.clear();
        self.session_title.clear();
        self.usage = AcpUsageInfo::default();
        self.auth_error = None;
    }

    pub fn reset_disconnected(&mut self, note: Option<String>) {
        self.status = AgyConnectionStatus::Disconnected;
        self.session_id = None;
        self.pending_permission = None;
        self.loading_history = false;
        if let Some(msg) = note {
            if !msg.is_empty() {
                self.entries.push(ChatEntry::System {
                    text: msg,
                    is_error: false,
                });
            }
        }
    }

    pub fn attach_clipboard_image(&mut self) -> Result<String, String> {
        if self.pending_images.len() >= MAX_PENDING_IMAGES {
            let msg = format!("Max {} images per turn.", MAX_PENDING_IMAGES);
            self.image_status_msg = msg.clone();
            return Err(msg);
        }
        match clipboard_image::read_clipboard_image() {
            Ok(img) => {
                let lbl = img.label.clone();
                self.pending_images.push(img);
                self.image_status_msg.clear();
                Ok(lbl)
            }
            Err(e) => {
                self.image_status_msg = e.clone();
                Err(e)
            }
        }
    }

    pub fn push_user_message(&mut self, text: String, image_labels: Vec<String>) {
        self.entries.push(ChatEntry::User { text, image_labels });
    }

    pub fn apply_event(&mut self, ev: AcpEvent) -> Option<(String, String)> {
        // Optionally returns (notif_title, notif_body) for Connexio NotificationCenter
        match ev {
            AcpEvent::Initialized {
                agent_name,
                agent_version,
                can_load_session,
                can_list_sessions,
            } => {
                self.agent_name = agent_name;
                self.agent_version = agent_version;
                self.can_load_session = can_load_session;
                self.can_list_sessions = can_list_sessions;
                self.auth_error = None;
                None
            }
            AcpEvent::SessionReady {
                session_id,
                cwd,
                config_options,
                tier_name,
                is_loaded,
            } => {
                self.session_id = Some(session_id);
                self.bound_cwd = cwd;
                if !config_options.is_empty() {
                    self.config_options = config_options;
                }
                if tier_name.is_some() {
                    self.tier_name = tier_name;
                }
                self.status = AgyConnectionStatus::Ready;
                self.auth_error = None;
                self.show_history = false;
                if !is_loaded && self.entries.is_empty() {
                    self.entries.push(ChatEntry::System {
                        text: format!(
                            "Connected to {} {}",
                            self.agent_name, self.agent_version
                        )
                        .trim()
                        .to_string(),
                        is_error: false,
                    });
                }
                None
            }
            AcpEvent::SessionsListed { sessions } => {
                self.saved_sessions = sessions;
                self.loading_history = false;
                None
            }
            AcpEvent::ConfigOptionsUpdated { config_options } => {
                self.config_options = config_options;
                None
            }
            AcpEvent::ModeUpdated { mode_id } => {
                for opt in &mut self.config_options {
                    if opt.id == "mode" || opt.category == "mode" {
                        opt.current_value = mode_id.clone();
                    }
                }
                None
            }
            AcpEvent::SessionTitleUpdated { title } => {
                self.session_title = title;
                None
            }
            AcpEvent::CommandsUpdated { commands } => {
                self.available_commands = commands;
                None
            }
            AcpEvent::UsageUpdated { usage } => {
                self.usage = usage;
                None
            }
            AcpEvent::UserMessageChunk { text, .. } => {
                if let Some(ChatEntry::User { text: existing, .. }) = self.entries.last_mut() {
                    existing.push_str(&text);
                } else {
                    self.entries.push(ChatEntry::User {
                        text,
                        image_labels: Vec::new(),
                    });
                }
                None
            }
            AcpEvent::AgentMessageChunk { message_id, text } => {
                let merge = matches!(
                    self.entries.last(),
                    Some(ChatEntry::Assistant { message_id: prev, .. })
                    if *prev == message_id || prev.is_none() || message_id.is_none()
                );
                if merge {
                    if let Some(ChatEntry::Assistant {
                        message_id: prev,
                        text: existing,
                        ..
                    }) = self.entries.last_mut()
                    {
                        if prev.is_none() && message_id.is_some() {
                            *prev = message_id;
                        }
                        existing.push_str(&text);
                    }
                } else {
                    self.entries.push(ChatEntry::Assistant {
                        message_id,
                        thought: String::new(),
                        text,
                        thought_expanded: false,
                    });
                }
                None
            }
            AcpEvent::AgentThoughtChunk { message_id, text } => {
                let merge = matches!(
                    self.entries.last(),
                    Some(ChatEntry::Assistant { message_id: prev, .. })
                    if *prev == message_id || prev.is_none() || message_id.is_none()
                );
                if merge {
                    if let Some(ChatEntry::Assistant {
                        message_id: prev,
                        thought,
                        ..
                    }) = self.entries.last_mut()
                    {
                        if prev.is_none() && message_id.is_some() {
                            *prev = message_id;
                        }
                        thought.push_str(&text);
                    }
                } else {
                    self.entries.push(ChatEntry::Assistant {
                        message_id,
                        thought: text,
                        text: String::new(),
                        thought_expanded: false,
                    });
                }
                None
            }
            AcpEvent::ToolCallUpdated {
                tool_call_id,
                name,
                title,
                kind,
                status,
                input_preview,
                output_preview,
            } => {
                if let Some(ChatEntry::ToolCall {
                    name: ex_name,
                    title: ex_title,
                    kind: ex_kind,
                    status: ex_status,
                    input_preview: ex_in,
                    output_preview: ex_out,
                    ..
                }) = self.entries.iter_mut().rev().find(|e| {
                    matches!(e, ChatEntry::ToolCall { tool_call_id: id, .. } if *id == tool_call_id)
                }) {
                    if !name.is_empty() {
                        *ex_name = name;
                    }
                    if !title.is_empty() {
                        *ex_title = title;
                    }
                    if !kind.is_empty() {
                        *ex_kind = kind;
                    }
                    *ex_status = status;
                    if let Some(inp) = input_preview {
                        *ex_in = inp;
                    }
                    if let Some(out) = output_preview {
                        *ex_out = out;
                    }
                } else {
                    self.entries.push(ChatEntry::ToolCall {
                        tool_call_id,
                        name,
                        title,
                        kind,
                        status,
                        input_preview: input_preview.unwrap_or_default(),
                        output_preview: output_preview.unwrap_or_default(),
                        expanded: false,
                    });
                }
                None
            }
            AcpEvent::PermissionRequested(req) => {
                let notif = (
                    "Antigravity Permission".to_string(),
                    format!("Approval needed for: {}", req.title),
                );
                self.pending_permission = Some(req);
                Some(notif)
            }
            AcpEvent::PromptFinished { stop_reason } => {
                self.status = AgyConnectionStatus::Ready;
                self.pending_permission = None;
                if stop_reason == "cancelled" {
                    self.entries.push(ChatEntry::System {
                        text: "Turn cancelled.".to_string(),
                        is_error: false,
                    });
                    None
                } else if stop_reason != "error" {
                    let title = if self.session_title.is_empty() {
                        "Antigravity finished".to_string()
                    } else {
                        format!("Antigravity: {}", self.session_title)
                    };
                    Some((title, format!("Turn completed ({}).", stop_reason)))
                } else {
                    None
                }
            }
            AcpEvent::Error {
                context,
                message,
                is_auth_error,
            } => {
                if is_auth_error {
                    self.auth_error = Some(message.clone());
                }
                if self.status == AgyConnectionStatus::Connecting && self.session_id.is_none() {
                    self.status = AgyConnectionStatus::Disconnected;
                }
                self.entries.push(ChatEntry::System {
                    text: format!("[{}] {}", context, message),
                    is_error: true,
                });
                None
            }
            AcpEvent::StderrLine(line) => {
                if self.stderr_lines.len() >= MAX_STDERR_LINES {
                    self.stderr_lines.pop_front();
                }
                self.stderr_lines.push_back(line);
                None
            }
            AcpEvent::Disconnected { reason } => {
                self.reset_disconnected(Some(reason));
                None
            }
        }
    }
}

pub enum AntigravityUiAction {
    Connect { cwd: String },
    Disconnect,
    NewSession { cwd: String },
    RefreshSessions { cwd: String },
    LoadSession { session_id: String, cwd: String },
    SendPrompt {
        text: String,
        images: Vec<ImageAttachment>,
    },
    CancelTurn,
    SetConfigOption { config_id: String, value: String },
    RespondPermission { rpc_id: Value, option_id: Option<String> },
    OpenSettings,
    RunLoginInTerminal,
}

pub fn render_antigravity_panel(
    ui: &mut Ui,
    state: &mut AntigravityPanelState,
    active_project_path: Option<&str>,
    active_project_name: Option<&str>,
    theme: &AppTheme,
) -> Option<AntigravityUiAction> {
    let mut action = None;
    let target_cwd = active_project_path.unwrap_or(".");

    // ─── Header Bar ──────────────────────────────────────────────────────────
    ui.horizontal(|ui| {
        ui.label(RichText::new("ANTIGRAVITY").strong().color(theme.accent()));

        let (badge_text, badge_color) = if state.pending_permission.is_some() {
            ("Approval", Color32::from_rgb(251, 191, 36))
        } else {
            match state.status {
                AgyConnectionStatus::Disconnected => ("Offline", theme.text_muted()),
                AgyConnectionStatus::Connecting => ("Connecting...", theme.accent()),
                AgyConnectionStatus::Ready => ("ACP Ready", Color32::from_rgb(74, 222, 128)),
                AgyConnectionStatus::Running => ("Running...", Color32::from_rgb(251, 191, 36)),
            }
        };
        ui.label(RichText::new(format!("• {}", badge_text)).size(11.0).color(badge_color));

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if state.is_connected() {
                if ui.small_button("Disconnect").clicked() {
                    action = Some(AntigravityUiAction::Disconnect);
                }
                if state.session_id.is_some() {
                    if ui
                        .small_button("+ New")
                        .on_hover_text("Start a fresh Antigravity session")
                        .clicked()
                    {
                        action = Some(AntigravityUiAction::NewSession {
                            cwd: target_cwd.to_string(),
                        });
                    }
                    if state.can_list_sessions {
                        let hist_label = if state.show_history { "Hide Hist" } else { "History" };
                        if ui.small_button(hist_label).clicked() {
                            state.show_history = !state.show_history;
                            if state.show_history {
                                state.loading_history = true;
                                action = Some(AntigravityUiAction::RefreshSessions {
                                    cwd: target_cwd.to_string(),
                                });
                            }
                        }
                    }
                }
            } else if ui
                .small_button("Connect")
                .on_hover_text("Connect directly to local agy acp --stdio")
                .clicked()
            {
                action = Some(AntigravityUiAction::Connect {
                    cwd: target_cwd.to_string(),
                });
            }
        });
    });

    // Sub-header: tier / usage / session title / stderr toggle
    ui.horizontal_wrapped(|ui| {
        if let Some(ref tier) = state.tier_name {
            ui.label(
                RichText::new(tier)
                    .size(10.5)
                    .color(theme.accent()),
            );
        }
        if state.usage.size > 0 {
            let pct = (state.usage.used as f64 / state.usage.size as f64 * 100.0).min(100.0);
            ui.label(
                RichText::new(format!(
                    "Ctx: {} / {} ({:.1}%)",
                    format_tokens(state.usage.used),
                    format_tokens(state.usage.size),
                    pct
                ))
                .size(10.5)
                .monospace()
                .color(theme.text_muted()),
            );
        }
        if !state.session_title.is_empty() {
            ui.label(
                RichText::new(format!("— {}", state.session_title))
                    .size(10.5)
                    .color(theme.text_secondary()),
            );
        }
        if !state.stderr_lines.is_empty() {
            let diag_label = if state.show_diagnostics {
                "Hide Logs"
            } else {
                "Logs"
            };
            if ui.small_button(diag_label).clicked() {
                state.show_diagnostics = !state.show_diagnostics;
            }
        }
    });

    // ─── Missing CLI or Auth Error Banners ───────────────────────────────────
    if state.detected_cli.is_none() && !state.is_connected() {
        ui.add_space(6.0);
        egui::Frame::NONE
            .fill(theme.bg_tertiary())
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(248, 113, 113)))
            .corner_radius(5.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Antigravity CLI (agy) tidak ditemukan di PATH.")
                        .strong()
                        .color(Color32::from_rgb(248, 113, 113)),
                );
                ui.label(
                    RichText::new(
                        "Pastikan agy sudah terinstall di PC atau set path manual ke agy.exe lewat Settings.",
                    )
                    .size(11.5)
                    .color(theme.text_secondary()),
                );
                ui.add_space(4.0);
                if ui.small_button("Open Settings").clicked() {
                    action = Some(AntigravityUiAction::OpenSettings);
                }
            });
    }

    if let Some(ref auth_err) = state.auth_error {
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(theme.bg_tertiary())
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(251, 191, 36)))
            .corner_radius(5.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Antigravity membutuhkan login")
                        .strong()
                        .color(Color32::from_rgb(251, 191, 36)),
                );
                ui.label(
                    RichText::new(auth_err)
                        .size(11.0)
                        .color(theme.text_secondary()),
                );
                ui.add_space(4.0);
                if ui.small_button("Run `agy login` in Terminal").clicked() {
                    action = Some(AntigravityUiAction::RunLoginInTerminal);
                }
            });
    }

    // ─── Project Switch Banner (if user clicked another project in sidebar) ──
    if state.is_connected() && !state.bound_cwd.is_empty() {
        if let Some(proj_path) = active_project_path {
            if !same_path(&state.bound_cwd, proj_path) {
                ui.add_space(4.0);
                egui::Frame::NONE
                    .fill(theme.bg_tertiary())
                    .stroke(Stroke::new(1.0_f32, theme.border()))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let bound_name = Path::new(&state.bound_cwd)
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| state.bound_cwd.clone());
                            ui.label(
                                RichText::new(format!("Session in: {}", bound_name))
                                    .size(11.0)
                                    .color(theme.text_secondary()),
                            );
                            let switch_label = format!(
                                "Switch to {}",
                                active_project_name.unwrap_or("active project")
                            );
                            if ui.small_button(switch_label).clicked() {
                                action = Some(AntigravityUiAction::NewSession {
                                    cwd: proj_path.to_string(),
                                });
                            }
                        });
                    });
            }
        }
    }

    // ─── Config Selectors (Model / Thinking / Mode) ──────────────────────────
    if state.session_id.is_some() && !state.config_options.is_empty() {
        ui.add_space(4.0);
        let disabled = state.status == AgyConnectionStatus::Running;
        ui.add_enabled_ui(!disabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for opt in &state.config_options {
                    let current_label = opt
                        .options
                        .iter()
                        .find(|o| o.value == opt.current_value)
                        .map(|o| o.name.as_str())
                        .unwrap_or(opt.current_value.as_str());

                    egui::ComboBox::from_id_salt(format!("agy_cfg_{}", opt.id))
                        .selected_text(RichText::new(current_label).size(11.0))
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for choice in &opt.options {
                                let selected = choice.value == opt.current_value;
                                let resp = ui.selectable_label(selected, &choice.name);
                                if let Some(ref desc) = choice.description {
                                    resp.clone().on_hover_text(desc);
                                }
                                if resp.clicked() && !selected {
                                    action = Some(AntigravityUiAction::SetConfigOption {
                                        config_id: opt.id.clone(),
                                        value: choice.value.clone(),
                                    });
                                }
                            }
                        });
                }
            });
        });
    }

    ui.separator();

    // ─── Optional Diagnostics Drawer ─────────────────────────────────────────
    if state.show_diagnostics && !state.stderr_lines.is_empty() {
        egui::Frame::NONE
            .fill(theme.bg_primary())
            .stroke(Stroke::new(1.0_f32, theme.border()))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("ACP stderr logs")
                        .size(10.5)
                        .strong()
                        .color(theme.text_muted()),
                );
                ScrollArea::vertical()
                    .id_salt("agy_stderr_scroll")
                    .max_height(90.0)
                    .show(ui, |ui| {
                        for line in &state.stderr_lines {
                            ui.label(
                                RichText::new(line)
                                    .monospace()
                                    .size(10.0)
                                    .color(theme.text_muted()),
                            );
                        }
                    });
            });
        ui.add_space(4.0);
    }

    // ─── Optional Saved Sessions History Drawer ──────────────────────────────
    if state.show_history {
        egui::Frame::NONE
            .fill(theme.bg_tertiary())
            .stroke(Stroke::new(1.0_f32, theme.border()))
            .corner_radius(5.0)
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Saved Sessions")
                            .strong()
                            .size(11.5)
                            .color(theme.accent()),
                    );
                    if ui.small_button("Refresh").clicked() {
                        state.loading_history = true;
                        action = Some(AntigravityUiAction::RefreshSessions {
                            cwd: target_cwd.to_string(),
                        });
                    }
                });
                if state.loading_history {
                    ui.label(RichText::new("Loading sessions...").size(11.0).color(theme.text_muted()));
                } else if state.saved_sessions.is_empty() {
                    ui.label(
                        RichText::new("No saved sessions for this project.")
                            .size(11.0)
                            .color(theme.text_muted()),
                    );
                } else {
                    ScrollArea::vertical()
                        .id_salt("agy_history_scroll")
                        .max_height(150.0)
                        .show(ui, |ui| {
                            for sess in &state.saved_sessions {
                                let is_cur = state.session_id.as_deref() == Some(sess.session_id.as_str());
                                ui.horizontal(|ui| {
                                    let label = if is_cur {
                                        format!("● {}", sess.title)
                                    } else {
                                        sess.title.clone()
                                    };
                                    if ui
                                        .selectable_label(is_cur, RichText::new(label).size(11.5))
                                        .on_hover_text(format!("{} ({})", sess.session_id, sess.updated_at))
                                        .clicked()
                                        && !is_cur
                                    {
                                        action = Some(AntigravityUiAction::LoadSession {
                                            session_id: sess.session_id.clone(),
                                            cwd: if sess.cwd.is_empty() {
                                                target_cwd.to_string()
                                            } else {
                                                sess.cwd.clone()
                                            },
                                        });
                                    }
                                });
                            }
                        });
                }
            });
        ui.add_space(4.0);
    }

    // Reserve space at bottom for permission prompt + attached images + slash popup + composer
    let images_extra = if state.pending_images.is_empty() && state.image_status_msg.is_empty() {
        0.0
    } else {
        34.0
    };
    let composer_reserve = if state.pending_permission.is_some() {
        220.0 + images_extra
    } else if state.show_commands_popup {
        200.0 + images_extra
    } else {
        104.0 + images_extra
    };
    let chat_height = (ui.available_height() - composer_reserve).max(120.0);

    // ─── Conversation Transcript ─────────────────────────────────────────────
    ScrollArea::vertical()
        .id_salt("agy_chat_scroll")
        .max_height(chat_height)
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.style_mut().interaction.selectable_labels = true;

            if state.entries.is_empty() {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Antigravity Native ACP")
                            .strong()
                            .size(14.0)
                            .color(theme.accent()),
                    );
                    ui.add_space(4.0);
                    let hint = if state.is_connected() {
                        "Ketik prompt di bawah untuk mulai ngobrol dengan Antigravity di folder proyek aktif."
                    } else if let Some(ref cli) = state.detected_cli {
                        &format!("CLI terdeteksi: {}\nKlik Connect untuk mulai sesi ACP native.", cli)
                    } else {
                        "Klik Connect setelah Antigravity CLI (agy) tersedia."
                    };
                    ui.label(RichText::new(hint).size(11.5).color(theme.text_muted()));
                    if !state.is_connected() && state.detected_cli.is_some() {
                        ui.add_space(10.0);
                        if ui.button("Connect to Antigravity").clicked() {
                            action = Some(AntigravityUiAction::Connect {
                                cwd: target_cwd.to_string(),
                            });
                        }
                    }
                });
            }

            for (idx, entry) in state.entries.iter_mut().enumerate() {
                match entry {
                    ChatEntry::User { text, image_labels } => {
                        egui::Frame::NONE
                            .fill(theme.bg_tertiary())
                            .stroke(Stroke::new(1.0_f32, theme.accent()))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("You")
                                        .size(10.5)
                                        .strong()
                                        .color(theme.accent()),
                                );
                                if !image_labels.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        for lbl in image_labels.iter() {
                                            ui.label(
                                                RichText::new(format!("[Img: {}]", lbl))
                                                    .monospace()
                                                    .size(10.5)
                                                    .color(theme.accent()),
                                            );
                                        }
                                    });
                                }
                                if !text.trim().is_empty() {
                                    ui.label(
                                        RichText::new(text.as_str())
                                            .size(12.5)
                                            .color(theme.text_primary()),
                                    );
                                }
                            });
                    }
                    ChatEntry::Assistant {
                        thought,
                        text,
                        thought_expanded,
                        ..
                    } => {
                        egui::Frame::NONE
                            .fill(theme.bg_primary())
                            .stroke(Stroke::new(1.0_f32, theme.border()))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Antigravity")
                                            .size(10.5)
                                            .strong()
                                            .color(Color32::from_rgb(74, 222, 128)),
                                    );
                                    if !thought.trim().is_empty() {
                                        let label = if *thought_expanded {
                                            "▾ Hide thinking"
                                        } else {
                                            "▸ Thinking"
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(label)
                                                        .size(10.0)
                                                        .color(theme.text_muted()),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            *thought_expanded = !*thought_expanded;
                                        }
                                    }
                                    if !text.trim().is_empty() {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Copy")
                                                                .size(10.0)
                                                                .color(theme.text_muted()),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .clicked()
                                                {
                                                    ui.ctx().copy_text(text.clone());
                                                }
                                            },
                                        );
                                    }
                                });

                                if *thought_expanded && !thought.trim().is_empty() {
                                    egui::Frame::NONE
                                        .fill(theme.bg_secondary())
                                        .corner_radius(4.0)
                                        .inner_margin(egui::Margin::same(6))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                RichText::new(thought.trim())
                                                    .size(11.0)
                                                    .italics()
                                                    .color(theme.text_muted()),
                                            );
                                        });
                                    ui.add_space(4.0);
                                }

                                if !text.is_empty() {
                                    render_assistant_markdown(ui, text, theme, idx);
                                } else if !thought.is_empty() {
                                    ui.label(
                                        RichText::new("Thinking...")
                                            .size(11.0)
                                            .italics()
                                            .color(theme.text_muted()),
                                    );
                                }
                            });
                    }
                    ChatEntry::ToolCall {
                        name,
                        title,
                        status,
                        input_preview,
                        output_preview,
                        expanded,
                        ..
                    } => {
                        let (status_tag, status_color) = match status.as_str() {
                            "completed" => ("DONE", Color32::from_rgb(74, 222, 128)),
                            "failed" | "error" => ("ERR", Color32::from_rgb(248, 113, 113)),
                            _ => ("RUN", Color32::from_rgb(251, 191, 36)),
                        };
                        egui::Frame::NONE
                            .fill(theme.bg_tertiary())
                            .stroke(Stroke::new(1.0_f32, theme.border()))
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("[{}]", status_tag))
                                            .monospace()
                                            .size(10.0)
                                            .strong()
                                            .color(status_color),
                                    );
                                    let arrow = if *expanded { "▾" } else { "▸" };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(format!("{} {}", arrow, title))
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(theme.text_primary()),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text(format!("Tool: {}", name))
                                        .clicked()
                                    {
                                        *expanded = !*expanded;
                                    }
                                });
                                if *expanded {
                                    if !input_preview.is_empty() {
                                        ui.label(
                                            RichText::new("Input:")
                                                .size(10.0)
                                                .color(theme.text_muted()),
                                        );
                                        ui.label(
                                            RichText::new(input_preview.as_str())
                                                .monospace()
                                                .size(10.5)
                                                .color(theme.text_secondary()),
                                        );
                                    }
                                    if !output_preview.is_empty() {
                                        ui.label(
                                            RichText::new("Output:")
                                                .size(10.0)
                                                .color(theme.text_muted()),
                                        );
                                        ui.label(
                                            RichText::new(output_preview.as_str())
                                                .monospace()
                                                .size(10.5)
                                                .color(theme.text_secondary()),
                                        );
                                    }
                                }
                            });
                    }
                    ChatEntry::System { text, is_error } => {
                        let color = if *is_error {
                            Color32::from_rgb(248, 113, 113)
                        } else {
                            theme.text_muted()
                        };
                        ui.label(RichText::new(text.as_str()).size(11.0).color(color));
                    }
                }
                ui.add_space(6.0);
            }
        });

    // ─── Pending Permission Approval Card ────────────────────────────────────
    if let Some(perm) = state.pending_permission.clone() {
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(theme.bg_tertiary())
            .stroke(Stroke::new(1.5_f32, Color32::from_rgb(251, 191, 36)))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("Permission Required: {}", perm.title))
                        .strong()
                        .size(12.0)
                        .color(Color32::from_rgb(251, 191, 36)),
                );
                if !perm.raw_input_preview.is_empty() {
                    ScrollArea::vertical()
                        .id_salt("agy_perm_input")
                        .max_height(60.0)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&perm.raw_input_preview)
                                    .monospace()
                                    .size(10.5)
                                    .color(theme.text_secondary()),
                            );
                        });
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for opt in &perm.options {
                        if ui.button(&opt.name).clicked() {
                            action = Some(AntigravityUiAction::RespondPermission {
                                rpc_id: perm.rpc_id.clone(),
                                option_id: Some(opt.option_id.clone()),
                            });
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        action = Some(AntigravityUiAction::RespondPermission {
                            rpc_id: perm.rpc_id.clone(),
                            option_id: None,
                        });
                    }
                });
            });
    }

    // ─── Optional Slash Commands Picker ──────────────────────────────────────
    if state.show_commands_popup && !state.available_commands.is_empty() {
        let query = state
            .prompt_input
            .trim_start()
            .strip_prefix('/')
            .unwrap_or("")
            .to_ascii_lowercase();
        egui::Frame::NONE
            .fill(theme.bg_tertiary())
            .stroke(Stroke::new(1.0_f32, theme.border()))
            .corner_radius(5.0)
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("agy_slash_scroll")
                    .max_height(96.0)
                    .show(ui, |ui| {
                        for cmd in &state.available_commands {
                            if !query.is_empty()
                                && !cmd.name.to_ascii_lowercase().contains(&query)
                            {
                                continue;
                            }
                            let label = format!("/{} — {}", cmd.name, truncate_one_line(&cmd.description, 52));
                            if ui.selectable_label(false, RichText::new(label).size(11.0)).clicked() {
                                state.prompt_input = format!("/{} ", cmd.name);
                                state.show_commands_popup = false;
                            }
                        }
                    });
            });
    }

    // ─── Prompt Composer ─────────────────────────────────────────────────────
    ui.separator();
    let can_send = state.session_id.is_some()
        && state.status == AgyConnectionStatus::Ready
        && state.pending_permission.is_none();

    // Handle drag-and-drop image files onto the window while Antigravity panel is open
    if can_send {
        let dropped = ui.ctx().input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            if let Some(path) = file.path {
                if clipboard_image::mime_for_image_path(&path).is_some() {
                    if state.pending_images.len() >= MAX_PENDING_IMAGES {
                        state.image_status_msg = format!("Max {} images per turn.", MAX_PENDING_IMAGES);
                        break;
                    }
                    match clipboard_image::load_image_file(&path) {
                        Ok(img) => {
                            state.pending_images.push(img);
                            state.image_status_msg.clear();
                        }
                        Err(e) => state.image_status_msg = e,
                    }
                }
            }
        }
    }

    // Attached image chips above composer
    if !state.pending_images.is_empty() {
        let mut remove_idx: Option<usize> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, img) in state.pending_images.iter().enumerate() {
                egui::Frame::NONE
                    .fill(theme.bg_tertiary())
                    .stroke(Stroke::new(1.0_f32, theme.accent()))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Img: {} ({})",
                                    img.label,
                                    clipboard_image::format_bytes(img.byte_len)
                                ))
                                .size(10.5)
                                .color(theme.text_primary()),
                            );
                            if ui.small_button("x").on_hover_text("Remove image").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    });
            }
        });
        if let Some(idx) = remove_idx {
            state.pending_images.remove(idx);
        }
        ui.add_space(3.0);
    }
    if !state.image_status_msg.is_empty() {
        ui.label(
            RichText::new(&state.image_status_msg)
                .size(10.5)
                .color(Color32::from_rgb(251, 191, 36)),
        );
    }

    let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift);

    let edit_resp = ui.add_enabled(
        can_send,
        egui::TextEdit::multiline(&mut state.prompt_input)
            .desired_rows(3)
            .desired_width(f32::INFINITY)
            .hint_text(if state.session_id.is_some() {
                "Ask Antigravity... (Enter send, Shift+Enter newline, Ctrl+V paste image)"
            } else {
                "Connect to Antigravity ACP first..."
            }),
    );
    state.composer_focused = edit_resp.has_focus();

    // Auto-open slash popup if user types `/` at start of empty prompt
    if edit_resp.changed() {
        let t = state.prompt_input.trim_start();
        if t.starts_with('/') && !t.contains(' ') && !t.contains('\n') {
            state.show_commands_popup = true;
        } else if !t.starts_with('/') {
            state.show_commands_popup = false;
        }
    }

    let has_payload = !state.prompt_input.trim().is_empty() || !state.pending_images.is_empty();
    let trigger_send = can_send && edit_resp.has_focus() && enter_pressed;
    if trigger_send && !has_payload {
        state.prompt_input.clear();
    }
    let trigger_send = trigger_send && has_payload;

    ui.horizontal(|ui| {
        if !state.available_commands.is_empty() {
            if ui
                .small_button("/")
                .on_hover_text("Insert Antigravity slash command")
                .clicked()
            {
                state.show_commands_popup = !state.show_commands_popup;
            }
        }
        if ui
            .add_enabled(can_send, egui::Button::new("Paste Img").small())
            .on_hover_text("Attach screenshot/image from clipboard (or press Ctrl+V)")
            .clicked()
        {
            if state.pending_images.len() >= MAX_PENDING_IMAGES {
                state.image_status_msg = format!("Max {} images per turn.", MAX_PENDING_IMAGES);
            } else {
                match clipboard_image::read_clipboard_image() {
                    Ok(img) => {
                        state.pending_images.push(img);
                        state.image_status_msg.clear();
                    }
                    Err(e) => state.image_status_msg = e,
                }
            }
        }
        if ui
            .add_enabled(can_send, egui::Button::new("+ Img").small())
            .on_hover_text("Attach image file from disk (PNG, JPG, WebP, GIF)")
            .clicked()
        {
            if state.pending_images.len() >= MAX_PENDING_IMAGES {
                state.image_status_msg = format!("Max {} images per turn.", MAX_PENDING_IMAGES);
            } else if let Some(path) = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
                .pick_file()
            {
                match clipboard_image::load_image_file(&path) {
                    Ok(img) => {
                        state.pending_images.push(img);
                        state.image_status_msg.clear();
                    }
                    Err(e) => state.image_status_msg = e,
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if state.status == AgyConnectionStatus::Running {
                if ui
                    .button(RichText::new("Stop").color(Color32::from_rgb(248, 113, 113)))
                    .clicked()
                {
                    action = Some(AntigravityUiAction::CancelTurn);
                }
            } else if ui
                .add_enabled(can_send && has_payload, egui::Button::new("Send"))
                .clicked()
                || trigger_send
            {
                let prompt = state.prompt_input.trim().to_string();
                let images = std::mem::take(&mut state.pending_images);
                if !prompt.is_empty() || !images.is_empty() {
                    state.prompt_input.clear();
                    state.image_status_msg.clear();
                    state.show_commands_popup = false;
                    action = Some(AntigravityUiAction::SendPrompt {
                        text: prompt,
                        images,
                    });
                }
            }
        });
    });

    action
}

fn render_assistant_markdown(ui: &mut Ui, text: &str, theme: &AppTheme, entry_idx: usize) {
    let segments = split_markdown_segments(text);
    for (seg_idx, seg) in segments.into_iter().enumerate() {
        match seg {
            MessageSegment::Text(t) => {
                let trimmed = t.trim_matches('\n');
                if !trimmed.is_empty() {
                    ui.label(
                        RichText::new(trimmed)
                            .size(12.5)
                            .color(theme.text_primary()),
                    );
                }
            }
            MessageSegment::CodeBlock { lang, code } => {
                ui.add_space(3.0);
                egui::Frame::NONE
                    .fill(theme.bg_secondary())
                    .stroke(Stroke::new(1.0_f32, theme.border()))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let tag = if lang.is_empty() { "code" } else { lang.as_str() };
                            ui.label(
                                RichText::new(tag)
                                    .monospace()
                                    .size(10.0)
                                    .color(theme.text_muted()),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button("Copy")
                                        .on_hover_text("Copy code block")
                                        .clicked()
                                    {
                                        ui.ctx().copy_text(code.clone());
                                    }
                                },
                            );
                        });
                        ScrollArea::horizontal()
                            .id_salt(("agy_code", entry_idx, seg_idx))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&code)
                                        .monospace()
                                        .size(11.5)
                                        .color(theme.text_primary()),
                                );
                            });
                    });
                ui.add_space(3.0);
            }
        }
    }
}

fn format_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn truncate_one_line(s: &str, max_chars: usize) -> String {
    let first_line = s.lines().next().unwrap_or("");
    let mut iter = first_line.chars();
    let head: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{}...", head)
    } else {
        head
    }
}

fn same_path(a: &str, b: &str) -> bool {
    let na = a.trim().trim_end_matches(['\\', '/']).replace('\\', "/");
    let nb = b.trim().trim_end_matches(['\\', '/']).replace('\\', "/");
    #[cfg(windows)]
    {
        na.eq_ignore_ascii_case(&nb)
    }
    #[cfg(not(windows))]
    {
        na == nb
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::antigravity::AcpPermissionOption;
    use serde_json::json;

    #[test]
    fn merges_streaming_thought_text_and_updates_tool_call_in_place() {
        let mut st = AntigravityPanelState::default();
        st.apply_event(AcpEvent::AgentThoughtChunk {
            message_id: Some("m1".to_string()),
            text: "Plan ".to_string(),
        });
        st.apply_event(AcpEvent::AgentThoughtChunk {
            message_id: Some("m1".to_string()),
            text: "step 1".to_string(),
        });
        st.apply_event(AcpEvent::AgentMessageChunk {
            message_id: Some("m1".to_string()),
            text: "Hello ".to_string(),
        });
        st.apply_event(AcpEvent::AgentMessageChunk {
            message_id: Some("m1".to_string()),
            text: "world".to_string(),
        });
        assert_eq!(st.entries.len(), 1);
        match &st.entries[0] {
            ChatEntry::Assistant { thought, text, .. } => {
                assert_eq!(thought, "Plan step 1");
                assert_eq!(text, "Hello world");
            }
            other => panic!("unexpected entry: {:?}", other),
        }

        st.apply_event(AcpEvent::ToolCallUpdated {
            tool_call_id: "c1".to_string(),
            name: "run_command".to_string(),
            title: "cargo test".to_string(),
            kind: "execute".to_string(),
            status: "in_progress".to_string(),
            input_preview: Some("cargo test".to_string()),
            output_preview: None,
        });
        st.apply_event(AcpEvent::ToolCallUpdated {
            tool_call_id: "c1".to_string(),
            name: "run_command".to_string(),
            title: "cargo test".to_string(),
            kind: "execute".to_string(),
            status: "completed".to_string(),
            input_preview: None,
            output_preview: Some("ok".to_string()),
        });
        assert_eq!(st.entries.len(), 2);
        match &st.entries[1] {
            ChatEntry::ToolCall {
                status,
                input_preview,
                output_preview,
                ..
            } => {
                assert_eq!(status, "completed");
                assert_eq!(input_preview, "cargo test");
                assert_eq!(output_preview, "ok");
            }
            other => panic!("unexpected entry: {:?}", other),
        }

        let notif = st.apply_event(AcpEvent::PermissionRequested(AcpPermissionRequest {
            rpc_id: json!(9),
            session_id: "s1".to_string(),
            tool_call_id: "c2".to_string(),
            title: "Write file".to_string(),
            tool_name: "write_file".to_string(),
            raw_input_preview: "foo.txt".to_string(),
            options: vec![AcpPermissionOption {
                option_id: "allow_once".to_string(),
                name: "Allow once".to_string(),
                kind: "allow_once".to_string(),
            }],
        }));
        assert!(notif.is_some());
        assert!(st.pending_permission.is_some());
    }
}
