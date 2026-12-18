use crate::core::antigravity::{self, AcpEvent, AntigravityClient};
use crate::core::clipboard_image::{self, ImagePasteDetector};
use crate::core::discord::DiscordPresenceState;
use crate::core::explorer;
use crate::core::git;
use crate::core::notification::NotificationCenter;
use crate::core::pinned::{self, PinnedCommand};
use crate::core::projects::{self, Project};
use crate::core::pty::{self, PtyEvent, PtyManager, TerminalContext};
use crate::core::settings::{self, AppSettings, ShellInfo};
use crate::core::ssh::{self, SSHConnection};
use crate::core::storage::AppPaths;
use crate::core::tasks::{self, TaskScript};
use crate::core::theme::{self, AppTheme};
use crate::core::workspace::{self, WorkspaceState, WorkspaceTabState};
use crate::core::worktree;
use crate::terminal::emulator::TerminalEmulator;
use crate::ui::antigravity_panel::{
    render_antigravity_panel, AgyConnectionStatus, AntigravityPanelState, AntigravityUiAction,
};
use crate::ui::explorer_panel::{render_explorer_panel, ExplorerAction};
use crate::ui::git_panel::{render_git_panel, GitUiAction};
use crate::ui::notifications_panel::render_notifications_panel;
use crate::ui::settings_modal::render_settings_modal;
use crate::ui::sidebar::{
    count_running_projects, paint_status_dot, render_add_project_modal, render_sidebar,
    AddProjectResult, SidebarAction, COLOR_RUNNING_BUSY, COLOR_RUNNING_LIVE,
};
use crate::ui::ssh_panel::{render_ssh_panel, SshUiAction};
use crate::ui::state::{
    AddProjectModal, AsyncResult, ExplorerState, GitPanelState, ProjectRunStatus, RightPanel,
    SettingsModalState, SidebarState, SshPanelState, TabKind, TasksPanelState, ToastMessage,
    WorkspaceTab, WorktreePanelState,
};
use crate::ui::tasks_panel::{render_tasks_panel, TasksAction};
use crate::ui::workspace_view::{load_editor_content, render_workspace, WorkspaceAction};
use crate::ui::worktree_panel::{render_worktree_panel, WorktreeUiAction};
use egui::{Color32, RichText};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use uuid::Uuid;

pub struct ConnexioApp {
    paths: AppPaths,
    ctx: egui::Context,
    theme: AppTheme,
    settings: AppSettings,
    shells: Vec<ShellInfo>,

    projects: Vec<Project>,
    active_project_id: Option<String>,
    sidebar: SidebarState,
    add_project_modal: AddProjectModal,

    project_tabs: HashMap<String, Vec<WorkspaceTab>>,
    active_tab_ids: HashMap<String, String>,
    emulators: HashMap<String, TerminalEmulator>,
    terminal_children: HashMap<String, Vec<String>>,

    pty: Arc<PtyManager>,
    pty_rx: Receiver<PtyEvent>,
    async_tx: Sender<AsyncResult>,
    async_rx: Receiver<AsyncResult>,
    repaint: Arc<dyn Fn() + Send + Sync>,

    antigravity_client: Option<AntigravityClient>,
    antigravity_pending_cwd: Option<String>,
    antigravity_panel: AntigravityPanelState,
    acp_rx: Option<Receiver<AcpEvent>>,
    image_paste_detector: ImagePasteDetector,
    active_terminal_focused: bool,

    right_panel: RightPanel,
    last_right_panel: RightPanel,
    explorer: ExplorerState,
    git_panel: GitPanelState,
    tasks_panel: TasksPanelState,
    detected_tasks: Vec<TaskScript>,
    pinned_commands: Vec<PinnedCommand>,
    ssh_panel: SshPanelState,
    project_ssh: Vec<SSHConnection>,
    global_ssh: Vec<SSHConnection>,
    worktree_panel: WorktreePanelState,
    settings_modal: SettingsModalState,

    notifications: Arc<NotificationCenter>,
    discord: DiscordPresenceState,

    sys: System,
    pid: Pid,
    rss_bytes: u64,
    last_mem_poll: Instant,
    last_proc_poll: Instant,

    toast: Option<ToastMessage>,
}

impl ConnexioApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let paths = AppPaths::default_app_dir();
        let theme = theme::get_active(&paths);
        let settings = settings::get(&paths);
        let shells = settings::detect_shells();
        let projects = projects::list(&paths);
        let saved_ws = workspace::load(&paths);
        let global_ssh = ssh::list_global(&paths);

        apply_theme(&cc.egui_ctx, &theme);

        let (pty_tx, pty_rx) = mpsc::channel();
        let (async_tx, async_rx) = mpsc::channel();

        let repaint_ctx = cc.egui_ctx.clone();
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            repaint_ctx.request_repaint();
        });

        let notifications = NotificationCenter::new(paths.clone());
        let notif_port = notifications.start_tcp_listener(Some(Arc::clone(&repaint)));

        let pty = Arc::new(PtyManager::new(pty_tx, Arc::clone(&repaint)));
        pty.set_notification_port(notif_port);

        let mut antigravity_panel = AntigravityPanelState::default();
        antigravity_panel.detected_cli = antigravity::detect_cli_binary(&settings.antigravity_cli_path)
            .map(|p| p.to_string_lossy().to_string());

        let active_project_id = saved_ws
            .active_project_id
            .clone()
            .filter(|id| projects.iter().any(|p| p.id == *id))
            .or_else(|| projects.first().map(|p| p.id.clone()));

        let mut sys = System::new();
        let pid = sysinfo::get_current_pid().unwrap_or(Pid::from(0));
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::new().with_memory(),
        );
        let rss_bytes = sys.process(pid).map(|p| p.memory()).unwrap_or(0);

        let mut app = Self {
            paths,
            ctx: cc.egui_ctx.clone(),
            theme,
            settings,
            shells,
            projects,
            active_project_id: active_project_id.clone(),
            sidebar: SidebarState::default(),
            add_project_modal: AddProjectModal::default(),
            project_tabs: HashMap::new(),
            active_tab_ids: HashMap::new(),
            emulators: HashMap::new(),
            terminal_children: HashMap::new(),
            pty,
            pty_rx,
            async_tx,
            async_rx,
            repaint,
            antigravity_client: None,
            antigravity_pending_cwd: None,
            antigravity_panel,
            acp_rx: None,
            image_paste_detector: ImagePasteDetector::default(),
            active_terminal_focused: false,
            right_panel: RightPanel::None,
            last_right_panel: RightPanel::Explorer,
            explorer: ExplorerState::default(),
            git_panel: GitPanelState::default(),
            tasks_panel: TasksPanelState::default(),
            detected_tasks: vec![],
            pinned_commands: vec![],
            ssh_panel: SshPanelState::default(),
            project_ssh: vec![],
            global_ssh,
            worktree_panel: WorktreePanelState::default(),
            settings_modal: SettingsModalState::default(),
            notifications,
            discord: DiscordPresenceState::new(),
            sys,
            pid,
            rss_bytes,
            last_mem_poll: Instant::now(),
            last_proc_poll: Instant::now() - Duration::from_secs(2),
            toast: None,
        };

        // Restore persisted tabs for active project (or spawn one fresh terminal)
        if let Some(proj_id) = active_project_id {
            app.restore_or_init_project(&proj_id, Some(&saved_ws));
        }

        app
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toast = Some(ToastMessage {
            text: text.into(),
            is_error,
            created_at: Instant::now(),
        });
    }

    fn active_project(&self) -> Option<&Project> {
        let id = self.active_project_id.as_deref()?;
        self.projects.iter().find(|p| p.id == id)
    }

    fn restore_or_init_project(&mut self, project_id: &str, saved: Option<&WorkspaceState>) {
        let Some(project) = self.projects.iter().find(|p| p.id == project_id).cloned() else {
            return;
        };

        let needs_init = self
            .project_tabs
            .get(project_id)
            .map(|tabs| tabs.is_empty())
            .unwrap_or(true);
        if needs_init {
            let startup_cmd = settings::effective_startup_command(&self.settings).map(|s| s.to_string());
            let mut launched_startup_cmd = false;
            let mut restored_any = false;
            if let Some(ws) = saved {
                if let Some(saved_tabs) = ws.project_tabs.get(project_id) {
                    for st in saved_tabs {
                        match st.tab_type.as_deref().unwrap_or("terminal") {
                            "editor" => {
                                if let Some(ref fp) = st.file_path {
                                    if let Ok(content) = load_editor_content(fp) {
                                        let tab = WorkspaceTab {
                                            id: st.id.clone(),
                                            label: st.label.clone(),
                                            kind: TabKind::Editor {
                                                file_path: fp.clone(),
                                                content,
                                                dirty: false,
                                            },
                                            renaming: false,
                                            rename_buf: String::new(),
                                        };
                                        self.project_tabs
                                            .entry(project_id.to_string())
                                            .or_default()
                                            .push(tab);
                                        restored_any = true;
                                    }
                                }
                            }
                            _ => {
                                let tab_startup = if !launched_startup_cmd {
                                    startup_cmd.as_deref()
                                } else {
                                    None
                                };
                                if self
                                    .spawn_terminal_tab(
                                        &project,
                                        st.shell.as_deref(),
                                        Some(st.label.clone()),
                                        tab_startup,
                                    )
                                    .is_ok()
                                {
                                    if tab_startup.is_some() {
                                        launched_startup_cmd = true;
                                    }
                                    restored_any = true;
                                }
                            }
                        }
                    }
                    if let Some(aid) = ws.active_tab_ids.get(project_id) {
                        if self
                            .project_tabs
                            .get(project_id)
                            .map(|tabs| tabs.iter().any(|t| t.id == *aid))
                            .unwrap_or(false)
                        {
                            self.active_tab_ids
                                .insert(project_id.to_string(), aid.clone());
                        }
                    }
                }
            }
            if !restored_any {
                let _ = self.spawn_terminal_tab(&project, None, None, startup_cmd.as_deref());
            }
        }

        // Refresh side-panel data for this project
        self.detected_tasks = tasks::detect(&project.path);
        self.pinned_commands = pinned::list(&self.paths, &project.id);
        self.project_ssh = ssh::list_project(&self.paths, &project.id);
        self.tasks_panel.loaded_project_id = project.id.clone();
        self.trigger_git_refresh(project.path.clone());
        self.trigger_worktrees_refresh(project.path.clone());

        if self.discord.is_connected() {
            let _ = self
                .discord
                .update(&format!("Working on {}", project.name), Some("Connexio Rust"));
        }
    }

    fn spawn_terminal_tab(
        &mut self,
        project: &Project,
        shell_override: Option<&str>,
        label_override: Option<String>,
        startup_command: Option<&str>,
    ) -> Result<String, String> {
        let shell_path = shell_override
            .map(|s| s.to_string())
            .unwrap_or_else(|| settings::effective_default_shell(&self.settings));
        let tab_id = Uuid::new_v4().to_string();
        let existing_count = self
            .project_tabs
            .get(&project.id)
            .map(|v| v.len())
            .unwrap_or(0);
        let label = label_override.unwrap_or_else(|| {
            if let Some(cmd) = startup_command.map(str::trim).filter(|s| !s.is_empty()) {
                let first = cmd.split_whitespace().next().unwrap_or(cmd);
                if existing_count == 0 {
                    first.to_string()
                } else {
                    format!("{} {}", first, existing_count + 1)
                }
            } else {
                let sh_name = Path::new(&shell_path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Shell".to_string());
                format!("{} {}", sh_name, existing_count + 1)
            }
        });

        let term_id = self.pty.create_local(
            &project.path,
            Some(&shell_path),
            100,
            30,
            Some(TerminalContext {
                project_id: project.id.clone(),
                project_name: project.name.clone(),
                tab_id: tab_id.clone(),
                tab_label: label.clone(),
            }),
            startup_command,
        )?;

        self.emulators.insert(
            term_id.clone(),
            TerminalEmulator::new(30, 100, self.settings.scrollback as usize),
        );

        let tab = WorkspaceTab {
            id: tab_id.clone(),
            label,
            kind: TabKind::Terminal {
                terminal_id: term_id.clone(),
                shell: shell_path,
            },
            renaming: false,
            rename_buf: String::new(),
        };

        self.project_tabs
            .entry(project.id.clone())
            .or_default()
            .push(tab);
        self.active_tab_ids.insert(project.id.clone(), tab_id);
        self.persist_workspace();
        Ok(term_id)
    }

    fn open_editor_tab(&mut self, project_id: &str, file_path: String) {
        // Reuse existing editor tab for same file if already open
        if let Some(tabs) = self.project_tabs.get(project_id) {
            if let Some(existing) = tabs.iter().find(|t| match &t.kind {
                TabKind::Editor { file_path: fp, .. } => fp == &file_path,
                _ => false,
            }) {
                self.active_tab_ids
                    .insert(project_id.to_string(), existing.id.clone());
                self.persist_workspace();
                return;
            }
        }

        match load_editor_content(&file_path) {
            Ok(content) => {
                let label = Path::new(&file_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| file_path.clone());
                let tab_id = Uuid::new_v4().to_string();
                let tab = WorkspaceTab {
                    id: tab_id.clone(),
                    label,
                    kind: TabKind::Editor {
                        file_path,
                        content,
                        dirty: false,
                    },
                    renaming: false,
                    rename_buf: String::new(),
                };
                self.project_tabs
                    .entry(project_id.to_string())
                    .or_default()
                    .push(tab);
                self.active_tab_ids.insert(project_id.to_string(), tab_id);
                self.persist_workspace();
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    fn open_diff_tab(&mut self, project_id: &str, diff: git::GitDiffResult, staged: bool) {
        let label = format!("Diff: {}", diff.file);
        let tab_id = Uuid::new_v4().to_string();
        let tab = WorkspaceTab {
            id: tab_id.clone(),
            label,
            kind: TabKind::Diff { diff, staged },
            renaming: false,
            rename_buf: String::new(),
        };
        self.project_tabs
            .entry(project_id.to_string())
            .or_default()
            .push(tab);
        self.active_tab_ids.insert(project_id.to_string(), tab_id);
    }

    fn close_tab(&mut self, project_id: &str, tab_id: &str) {
        if let Some(tabs) = self.project_tabs.get_mut(project_id) {
            if let Some(idx) = tabs.iter().position(|t| t.id == tab_id) {
                let removed = tabs.remove(idx);
                match removed.kind {
                    TabKind::Terminal { terminal_id, .. }
                    | TabKind::SshTerminal { terminal_id, .. } => {
                        self.pty.close(&terminal_id);
                        self.emulators.remove(&terminal_id);
                        self.terminal_children.remove(&terminal_id);
                    }
                    _ => {}
                }
                if self.active_tab_ids.get(project_id).map(|s| s.as_str()) == Some(tab_id) {
                    if let Some(next) = tabs.get(idx.min(tabs.len().saturating_sub(1))) {
                        self.active_tab_ids
                            .insert(project_id.to_string(), next.id.clone());
                    } else {
                        self.active_tab_ids.remove(project_id);
                    }
                }
                self.persist_workspace();
            }
        }
    }

    fn persist_workspace(&self) {
        let mut serialized_tabs: HashMap<String, Vec<WorkspaceTabState>> = HashMap::new();
        for (pid, tabs) in &self.project_tabs {
            let list = tabs
                .iter()
                .filter_map(|t| match &t.kind {
                    TabKind::Terminal { shell, .. } => Some(WorkspaceTabState {
                        id: t.id.clone(),
                        label: t.label.clone(),
                        shell: Some(shell.clone()),
                        tab_type: Some("terminal".to_string()),
                        file_path: None,
                    }),
                    TabKind::Editor { file_path, .. } => Some(WorkspaceTabState {
                        id: t.id.clone(),
                        label: t.label.clone(),
                        shell: None,
                        tab_type: Some("editor".to_string()),
                        file_path: Some(file_path.clone()),
                    }),
                    TabKind::SshTerminal { .. } | TabKind::Diff { .. } => None,
                })
                .collect();
            serialized_tabs.insert(pid.clone(), list);
        }
        let state = WorkspaceState {
            active_project_id: self.active_project_id.clone(),
            project_tabs: serialized_tabs,
            active_tab_ids: self.active_tab_ids.clone(),
        };
        let _ = workspace::save(&self.paths, &state);
    }

    fn run_command_in_active_terminal(&mut self, command: &str) {
        let Some(project) = self.active_project().cloned() else {
            return;
        };
        let active_term_id = self
            .active_tab_ids
            .get(&project.id)
            .and_then(|tid| {
                self.project_tabs
                    .get(&project.id)?
                    .iter()
                    .find(|t| t.id == *tid)
            })
            .and_then(|t| match &t.kind {
                TabKind::Terminal { terminal_id, .. }
                | TabKind::SshTerminal { terminal_id, .. } => Some(terminal_id.clone()),
                _ => None,
            });

        let term_id = match active_term_id {
            Some(id) => id,
            None => match self.spawn_terminal_tab(&project, None, None, None) {
                Ok(id) => id,
                Err(e) => {
                    self.show_toast(e, true);
                    return;
                }
            },
        };

        let line = format!("{}\r", command);
        if let Err(e) = self.pty.write(&term_id, line.as_bytes()) {
            self.show_toast(e, true);
        }
    }

    // ─── Async Workers ───────────────────────────────────────────────────────

    fn trigger_git_refresh(&mut self, project_path: String) {
        self.git_panel.loaded_project_path = project_path.clone();
        self.git_panel.busy = true;
        let tx = self.async_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let status = git::status(&project_path);
            let (changed_files, branches, history, stashes) = if status.is_repo {
                (
                    git::changed_files(&project_path),
                    git::branches(&project_path),
                    git::history(&project_path, 40),
                    git::stash_list(&project_path),
                )
            } else {
                (vec![], vec![], vec![], vec![])
            };
            let _ = tx.send(AsyncResult::GitRefreshed {
                project_path,
                status,
                changed_files,
                branches,
                history,
                stashes,
            });
            ctx.request_repaint();
        });
    }

    fn trigger_git_op(
        &mut self,
        project_path: String,
        label: &'static str,
        op: impl FnOnce(&str) -> git::GitActionResult + Send + 'static,
    ) {
        self.git_panel.busy = true;
        let tx = self.async_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = op(&project_path);
            let _ = tx.send(AsyncResult::GitAction {
                project_path,
                label: label.to_string(),
                result,
            });
            ctx.request_repaint();
        });
    }

    fn trigger_worktrees_refresh(&mut self, project_path: String) {
        self.worktree_panel.loaded_project_path = project_path.clone();
        self.worktree_panel.busy = true;
        let tx = self.async_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = worktree::list(&project_path);
            let _ = tx.send(AsyncResult::WorktreesListed {
                project_path,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.pty_rx.try_recv() {
            match ev {
                PtyEvent::Output { terminal_id, bytes } => {
                    if let Some(emu) = self.emulators.get_mut(&terminal_id) {
                        emu.process(&bytes);
                    }
                }
                PtyEvent::Exited { terminal_id } => {
                    if let Some(emu) = self.emulators.get_mut(&terminal_id) {
                        emu.exited = true;
                    }
                    self.terminal_children.remove(&terminal_id);
                }
            }
        }

        let mut acp_events = Vec::new();
        if let Some(ref rx) = self.acp_rx {
            while let Ok(ev) = rx.try_recv() {
                acp_events.push(ev);
            }
        }
        for ev in acp_events {
            let is_initialized = matches!(ev, AcpEvent::Initialized { .. });
            let is_disconnected = matches!(ev, AcpEvent::Disconnected { .. });
            let is_permission = matches!(ev, AcpEvent::PermissionRequested(_));
            if let Some((title, body)) = self.antigravity_panel.apply_event(ev) {
                if is_permission || self.right_panel != RightPanel::Antigravity {
                    self.notifications
                        .push_local(title.clone(), body.clone(), "antigravity");
                    self.show_toast(format!("{}: {}", title, body), false);
                }
            }
            if is_initialized {
                let cwd = self
                    .antigravity_pending_cwd
                    .take()
                    .or_else(|| self.active_project().map(|p| p.path.clone()))
                    .unwrap_or_else(|| ".".to_string());
                if let Some(ref client) = self.antigravity_client {
                    if let Err(e) = client.new_session(&cwd) {
                        self.show_toast(e, true);
                    }
                }
            }
            if is_disconnected {
                self.antigravity_client = None;
                self.antigravity_pending_cwd = None;
                self.acp_rx = None;
            }
        }

        while let Ok(res) = self.async_rx.try_recv() {
            match res {
                AsyncResult::GitRefreshed {
                    project_path,
                    status,
                    changed_files,
                    branches,
                    history,
                    stashes,
                } => {
                    if self.git_panel.loaded_project_path == project_path {
                        self.git_panel.status = status;
                        self.git_panel.changed_files = changed_files;
                        self.git_panel.branches = branches;
                        self.git_panel.history = history;
                        self.git_panel.stashes = stashes;
                        self.git_panel.busy = false;
                    }
                }
                AsyncResult::GitAction {
                    project_path,
                    label,
                    result,
                } => {
                    self.git_panel.busy = false;
                    let msg = if result.message.is_empty() {
                        format!("{} completed", label)
                    } else {
                        result.message.clone()
                    };
                    self.git_panel.last_message = msg.clone();
                    if result.success && label == "Commit" {
                        self.git_panel.commit_message.clear();
                    }
                    self.show_toast(msg, !result.success);
                    self.trigger_git_refresh(project_path);
                }
                AsyncResult::SearchFinished { results } => {
                    self.explorer.searching = false;
                    self.explorer.search_results = results;
                }
                AsyncResult::SshTested { connection, result } => {
                    self.ssh_panel.testing = false;
                    self.ssh_panel.last_test = Some((connection, result));
                }
                AsyncResult::SshConnected {
                    project_id,
                    connection_name,
                    result,
                } => match result {
                    Ok(term_id) => {
                        self.emulators.insert(
                            term_id.clone(),
                            TerminalEmulator::new(30, 100, self.settings.scrollback as usize),
                        );
                        let tab_id = Uuid::new_v4().to_string();
                        let tab = WorkspaceTab {
                            id: tab_id.clone(),
                            label: format!("SSH: {}", connection_name),
                            kind: TabKind::SshTerminal {
                                terminal_id: term_id,
                                connection_name,
                            },
                            renaming: false,
                            rename_buf: String::new(),
                        };
                        self.project_tabs.entry(project_id.clone()).or_default().push(tab);
                        self.active_tab_ids.insert(project_id, tab_id);
                    }
                    Err(e) => self.show_toast(e, true),
                },
                AsyncResult::SftpListed { path, result } => {
                    self.ssh_panel.sftp.busy = false;
                    match result {
                        Ok(entries) => {
                            self.ssh_panel.sftp.current_path = path;
                            self.ssh_panel.sftp.entries = entries;
                            self.ssh_panel.sftp.status_msg.clear();
                        }
                        Err(e) => self.ssh_panel.sftp.status_msg = e,
                    }
                }
                AsyncResult::SftpOpDone {
                    message,
                    refresh_path,
                } => {
                    self.ssh_panel.sftp.busy = false;
                    match message {
                        Ok(m) => {
                            self.ssh_panel.sftp.status_msg = m.clone();
                            self.show_toast(m, false);
                        }
                        Err(e) => {
                            self.ssh_panel.sftp.status_msg = e.clone();
                            self.show_toast(e, true);
                        }
                    }
                    if let (Some(path), Some(conn)) =
                        (refresh_path, self.ssh_panel.sftp.connection.clone())
                    {
                        self.trigger_sftp_list(conn, self.ssh_panel.sftp.password.clone(), path);
                    }
                }
                AsyncResult::WorktreesListed {
                    project_path,
                    result,
                } => {
                    if self.worktree_panel.loaded_project_path == project_path {
                        self.worktree_panel.busy = false;
                        match result {
                            Ok(list) => self.worktree_panel.entries = list,
                            Err(_) => self.worktree_panel.entries.clear(),
                        }
                    }
                }
                AsyncResult::WorktreeCreated {
                    project_path,
                    result,
                } => {
                    self.worktree_panel.busy = false;
                    match result {
                        Ok(entry) => {
                            self.worktree_panel.status_msg =
                                format!("Created worktree '{}'", entry.name);
                            self.show_toast(format!("Worktree '{}' created", entry.name), false);
                            self.trigger_worktrees_refresh(project_path);
                        }
                        Err(e) => {
                            self.worktree_panel.status_msg = e.clone();
                            self.show_toast(e, true);
                        }
                    }
                }
                AsyncResult::WorktreeDeleted {
                    project_path,
                    result,
                } => {
                    self.worktree_panel.busy = false;
                    match result {
                        Ok(del) => {
                            let mut msg = "Worktree deleted.".to_string();
                            if let Some(br) = del.preserved_branch {
                                msg.push_str(&format!(" Preserved unmerged branch '{}'.", br));
                            }
                            if let Some(dir) = del.leftover_dir {
                                msg.push_str(&format!(" Leftover locked dir: {}", dir));
                            }
                            self.worktree_panel.status_msg = msg.clone();
                            self.show_toast(msg, false);
                            self.trigger_worktrees_refresh(project_path);
                        }
                        Err(e) => {
                            self.worktree_panel.status_msg = e.clone();
                            self.show_toast(e, true);
                        }
                    }
                }
                AsyncResult::WorktreePreviewed {
                    worktree_id,
                    result,
                } => match result {
                    Ok(summary) => {
                        self.worktree_panel.previews.insert(worktree_id, summary);
                    }
                    Err(e) => self.show_toast(e, true),
                },
            }
        }
    }

    fn trigger_sftp_list(&mut self, conn: SSHConnection, password: Option<String>, path: String) {
        self.ssh_panel.sftp.connection = Some(conn.clone());
        self.ssh_panel.sftp.password = password.clone();
        self.ssh_panel.sftp.busy = true;
        let tx = self.async_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = ssh::sftp_list(&conn, &path, password.as_deref());
            let _ = tx.send(AsyncResult::SftpListed { path, result });
            ctx.request_repaint();
        });
    }

    fn poll_memory(&mut self) {
        if self.last_mem_poll.elapsed() >= Duration::from_secs(3) {
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[self.pid]),
                true,
                ProcessRefreshKind::new().with_memory(),
            );
            if let Some(p) = self.sys.process(self.pid) {
                self.rss_bytes = p.memory();
            }
            self.last_mem_poll = Instant::now();
        }
    }

    fn poll_terminal_processes(&mut self) {
        if self.last_proc_poll.elapsed() < Duration::from_millis(1500) {
            return;
        }
        self.last_proc_poll = Instant::now();

        let shell_pids = self.pty.local_session_pids();
        if shell_pids.is_empty() {
            self.terminal_children.clear();
            return;
        }

        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::new(),
        );

        let snapshot: Vec<(u32, Option<u32>, String)> = self
            .sys
            .processes()
            .iter()
            .map(|(pid, proc_info)| {
                (
                    pid.as_u32(),
                    proc_info.parent().map(|p| p.as_u32()),
                    proc_info.name().to_string_lossy().to_string(),
                )
            })
            .collect();

        self.terminal_children = pty::detect_child_processes(&shell_pids, &snapshot);
    }

    fn compute_project_run_statuses(&self) -> HashMap<String, ProjectRunStatus> {
        const ACTIVE_OUTPUT_WINDOW: Duration = Duration::from_millis(2500);
        let mut statuses = HashMap::new();

        for (project_id, tabs) in &self.project_tabs {
            let mut status = ProjectRunStatus::default();
            for tab in tabs {
                let (terminal_id, is_ssh) = match &tab.kind {
                    TabKind::Terminal { terminal_id, .. } => (terminal_id, false),
                    TabKind::SshTerminal { terminal_id, .. } => (terminal_id, true),
                    _ => continue,
                };
                let Some(emu) = self.emulators.get(terminal_id) else {
                    continue;
                };
                if emu.exited {
                    continue;
                }
                status.live_terminals += 1;
                if is_ssh {
                    status.ssh_terminals += 1;
                }

                let mut term_busy = false;
                if let Some(procs) = self.terminal_children.get(terminal_id) {
                    if !procs.is_empty() {
                        term_busy = true;
                        for name in procs {
                            if !status
                                .running_processes
                                .iter()
                                .any(|existing| existing.eq_ignore_ascii_case(name))
                            {
                                status.running_processes.push(name.clone());
                            }
                        }
                    }
                }
                if !term_busy && emu.is_recently_active(ACTIVE_OUTPUT_WINDOW) {
                    term_busy = true;
                }
                if term_busy {
                    status.busy_terminals += 1;
                }
            }

            if status.is_running() {
                statuses.insert(project_id.clone(), status);
            }
        }

        statuses
    }

    fn stop_project_terminals_silent(&mut self, project_id: &str) -> usize {
        let mut stopped = 0usize;
        if let Some(tabs) = self.project_tabs.get_mut(project_id) {
            tabs.retain(|tab| match &tab.kind {
                TabKind::Terminal { terminal_id, .. }
                | TabKind::SshTerminal { terminal_id, .. } => {
                    self.pty.close(terminal_id);
                    self.emulators.remove(terminal_id);
                    self.terminal_children.remove(terminal_id);
                    stopped += 1;
                    false
                }
                _ => true,
            });
            if let Some(active_tid) = self.active_tab_ids.get(project_id) {
                if !tabs.iter().any(|t| t.id == *active_tid) {
                    if let Some(first) = tabs.first() {
                        self.active_tab_ids
                            .insert(project_id.to_string(), first.id.clone());
                    } else {
                        self.active_tab_ids.remove(project_id);
                    }
                }
            }
        }
        stopped
    }

    fn stop_project_terminals(&mut self, project_id: &str) {
        let proj_name = self
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "project".to_string());

        let stopped = self.stop_project_terminals_silent(project_id);
        if stopped > 0 {
            self.persist_workspace();
            self.show_toast(
                format!(
                    "Stopped {} terminal{} in {}",
                    stopped,
                    if stopped == 1 { "" } else { "s" },
                    proj_name
                ),
                false,
            );
        }
    }

    fn stop_group_terminals(&mut self, group_name: &str) {
        let matching_ids: Vec<String> = self
            .projects
            .iter()
            .filter(|p| {
                let g = if p.group.trim().is_empty() {
                    "General"
                } else {
                    p.group.as_str()
                };
                g == group_name
            })
            .map(|p| p.id.clone())
            .collect();

        let mut stopped_projects = 0usize;
        let mut stopped_terms = 0usize;
        for pid in matching_ids {
            let n = self.stop_project_terminals_silent(&pid);
            if n > 0 {
                stopped_projects += 1;
                stopped_terms += n;
            }
        }

        if stopped_terms > 0 {
            self.persist_workspace();
            self.show_toast(
                format!(
                    "Stopped {} project{} ({} terminal{}) in {}",
                    stopped_projects,
                    if stopped_projects == 1 { "" } else { "s" },
                    stopped_terms,
                    if stopped_terms == 1 { "" } else { "s" },
                    group_name
                ),
                false,
            );
        }
    }
}

impl Drop for ConnexioApp {
    fn drop(&mut self) {
        self.persist_workspace();
        if let Some(client) = self.antigravity_client.take() {
            client.shutdown();
        }
        self.pty.kill_all();
    }
}

impl eframe::App for ConnexioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        self.handle_global_image_paste(ctx);
        self.poll_memory();
        self.poll_terminal_processes();

        let project_run_statuses = self.compute_project_run_statuses();
        let any_busy = project_run_statuses.values().any(|s| s.is_busy());
        if any_busy {
            // Smooth pulse animation while a terminal is actively running/outputting.
            ctx.request_repaint_after(Duration::from_millis(90));
        } else if !project_run_statuses.is_empty() {
            // Keep periodic child-process checks running even when the window is idle.
            ctx.request_repaint_after(Duration::from_millis(1500));
        }

        // Expire toast after 4 seconds
        if let Some(ref toast) = self.toast {
            if toast.created_at.elapsed() >= Duration::from_secs(4) {
                self.toast = None;
            }
        }

        // Top toolbar
        egui::TopBottomPanel::top("top_toolbar")
            .frame(
                egui::Frame::NONE
                    .fill(self.theme.bg_secondary())
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(proj) = self.active_project() {
                        ui.label(
                            RichText::new(&proj.name)
                                .strong()
                                .size(14.0)
                                .color(self.theme.text_primary()),
                        );
                        ui.label(
                            RichText::new(&proj.path)
                                .size(11.5)
                                .color(self.theme.text_muted()),
                        );
                        if self.git_panel.status.is_repo && !self.git_panel.status.branch.is_empty() {
                            ui.separator();
                            ui.label(
                                RichText::new(format!("[{}]", self.git_panel.status.branch))
                                    .monospace()
                                    .color(self.theme.accent()),
                            );
                        }
                    } else {
                        ui.label(
                            RichText::new("Connexio — Native Rust Terminal Manager")
                                .strong()
                                .color(self.theme.text_primary()),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Settings").clicked() {
                            self.settings_modal.open = !self.settings_modal.open;
                        }
                        let unread = self.notifications.unread_count();
                        let bell = if unread > 0 {
                            format!("Notif ({})", unread)
                        } else {
                            "Notif".to_string()
                        };
                        toggle_panel_btn(ui, &mut self.right_panel, &mut self.last_right_panel, RightPanel::Notifications, &bell);
                        toggle_panel_btn(ui, &mut self.right_panel, &mut self.last_right_panel, RightPanel::Worktrees, "Worktrees");
                        toggle_panel_btn(ui, &mut self.right_panel, &mut self.last_right_panel, RightPanel::Ssh, "SSH");
                        toggle_panel_btn(ui, &mut self.right_panel, &mut self.last_right_panel, RightPanel::Tasks, "Tasks");
                        toggle_panel_btn(ui, &mut self.right_panel, &mut self.last_right_panel, RightPanel::Git, "Git");
                        toggle_panel_btn(ui, &mut self.right_panel, &mut self.last_right_panel, RightPanel::Explorer, "Explorer");
                        let agy_label = if self.antigravity_panel.pending_permission.is_some() {
                            "Antigravity (!)"
                        } else if self.antigravity_panel.status == AgyConnectionStatus::Running {
                            "Antigravity ●"
                        } else {
                            "Antigravity"
                        };
                        let was_agy = self.right_panel == RightPanel::Antigravity;
                        toggle_panel_btn(ui, &mut self.right_panel, &mut self.last_right_panel, RightPanel::Antigravity, agy_label);
                        if !was_agy
                            && self.right_panel == RightPanel::Antigravity
                            && !self.antigravity_panel.is_connected()
                            && self.antigravity_panel.detected_cli.is_some()
                        {
                            let cwd = self
                                .active_project()
                                .map(|p| p.path.clone())
                                .unwrap_or_else(|| ".".to_string());
                            self.connect_antigravity(cwd);
                        }
                    });
                });
            });

        // Bottom status bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::NONE
                    .fill(self.theme.bg_secondary())
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .size(11.0)
                            .color(self.theme.text_muted()),
                    );
                    ui.separator();
                    let mem_mb = self.rss_bytes as f64 / (1024.0 * 1024.0);
                    ui.label(
                        RichText::new(format!("RAM: {:.1} MB", mem_mb))
                            .size(11.0)
                            .color(self.theme.text_secondary()),
                    );
                    let (running_projects, live_terms) =
                        count_running_projects(&self.projects, &project_run_statuses);
                    if running_projects > 0 {
                        ui.separator();
                        let dot_color = if any_busy {
                            COLOR_RUNNING_BUSY
                        } else {
                            COLOR_RUNNING_LIVE
                        };
                        paint_status_dot(ui, dot_color, 3.0, any_busy);
                        let run_btn = ui.add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "{} running ({} term{})",
                                    running_projects,
                                    live_terms,
                                    if live_terms == 1 { "" } else { "s" }
                                ))
                                .size(11.0)
                                .color(dot_color),
                            )
                            .frame(false),
                        );
                        if run_btn
                            .on_hover_text("Click to toggle 'Running only' filter in sidebar")
                            .clicked()
                        {
                            self.sidebar.running_only = !self.sidebar.running_only;
                        }
                    }
                    if let Some(port) = self.notifications.server_port() {
                        ui.separator();
                        ui.label(
                            RichText::new(format!("Hook Port: {}", port))
                                .size(11.0)
                                .color(self.theme.text_muted()),
                        );
                    }
                    if let Some(ref toast) = self.toast {
                        ui.separator();
                        let color = if toast.is_error {
                            Color32::from_rgb(248, 113, 113)
                        } else {
                            self.theme.accent()
                        };
                        ui.label(RichText::new(&toast.text).size(11.5).color(color));
                    }
                });
            });

        // Left project sidebar
        egui::SidePanel::left("projects_sidebar")
            .frame(
                egui::Frame::NONE
                    .fill(self.theme.bg_secondary())
                    .inner_margin(egui::Margin::same(8)),
            )
            .resizable(true)
            .default_width(235.0)
            .min_width(175.0)
            .max_width(360.0)
            .show(ctx, |ui| {
                if let Some(act) = render_sidebar(
                    ui,
                    &self.projects,
                    self.active_project_id.as_deref(),
                    &project_run_statuses,
                    &mut self.sidebar,
                    &self.theme,
                ) {
                    self.handle_sidebar_action(act);
                }
            });

        // Right tool panel (Antigravity / Explorer / Git / Tasks / SSH / Worktrees / Notifications)
        if self.right_panel != RightPanel::None {
            let default_w = if self.right_panel == RightPanel::Antigravity {
                410.0
            } else {
                310.0
            };
            egui::SidePanel::right("right_tool_panel")
                .frame(
                    egui::Frame::NONE
                        .fill(self.theme.bg_secondary())
                        .inner_margin(egui::Margin::same(8)),
                )
                .resizable(true)
                .default_width(default_w)
                .min_width(240.0)
                .max_width(760.0)
                .show(ctx, |ui| {
                    // Compact minimize bar at top of right panel
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(right_panel_name(self.right_panel))
                                .size(10.5)
                                .color(self.theme.text_muted()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("Minimize »")
                                .on_hover_text("Minimize right panel to edge rail")
                                .clicked()
                            {
                                self.last_right_panel = self.right_panel;
                                self.right_panel = RightPanel::None;
                            }
                        });
                    });
                    ui.separator();

                    let active_proj = self.active_project().cloned();
                    match self.right_panel {
                        RightPanel::None => {}
                        RightPanel::Antigravity => {
                            let proj_path = active_proj.as_ref().map(|p| p.path.as_str());
                            let proj_name = active_proj.as_ref().map(|p| p.name.as_str());
                            if let Some(act) = render_antigravity_panel(
                                ui,
                                &mut self.antigravity_panel,
                                proj_path,
                                proj_name,
                                &self.theme,
                            ) {
                                self.handle_antigravity_action(act);
                            }
                        }
                        RightPanel::Notifications => {
                            render_notifications_panel(ui, &self.notifications, &self.theme);
                        }
                        RightPanel::Explorer => {
                            if let Some(proj) = active_proj {
                                if let Some(act) = render_explorer_panel(
                                    ui,
                                    &proj.path,
                                    &mut self.explorer,
                                    &self.theme,
                                ) {
                                    self.handle_explorer_action(&proj, act);
                                }
                            } else {
                                ui.label("Select a project first.");
                            }
                        }
                        RightPanel::Git => {
                            if let Some(proj) = active_proj {
                                if let Some(act) =
                                    render_git_panel(ui, &mut self.git_panel, &self.theme)
                                {
                                    self.handle_git_action(&proj, act);
                                }
                            } else {
                                ui.label("Select a project first.");
                            }
                        }
                        RightPanel::Tasks => {
                            if let Some(proj) = active_proj {
                                if let Some(act) = render_tasks_panel(
                                    ui,
                                    &self.detected_tasks,
                                    &self.pinned_commands,
                                    &mut self.tasks_panel,
                                    &self.theme,
                                ) {
                                    self.handle_tasks_action(&proj, act);
                                }
                            } else {
                                ui.label("Select a project first.");
                            }
                        }
                        RightPanel::Ssh => {
                            if let Some(act) = render_ssh_panel(
                                ui,
                                &self.project_ssh,
                                &self.global_ssh,
                                &mut self.ssh_panel,
                                &self.theme,
                            ) {
                                self.handle_ssh_action(active_proj.as_ref(), act);
                            }
                        }
                        RightPanel::Worktrees => {
                            if let Some(proj) = active_proj {
                                if let Some(act) =
                                    render_worktree_panel(ui, &mut self.worktree_panel, &self.theme)
                                {
                                    self.handle_worktree_action(&proj, act);
                                }
                            } else {
                                ui.label("Select a project first.");
                            }
                        }
                    }
                });
        } else {
            // Minimized right-edge restore rail
            egui::SidePanel::right("right_tool_rail")
                .frame(
                    egui::Frame::NONE
                        .fill(self.theme.bg_secondary())
                        .inner_margin(egui::Margin::symmetric(3, 8)),
                )
                .resizable(false)
                .exact_width(30.0)
                .show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        let restore_target = if self.last_right_panel == RightPanel::None {
                            RightPanel::Explorer
                        } else {
                            self.last_right_panel
                        };
                        if ui
                            .small_button("«")
                            .on_hover_text(format!("Restore {}", right_panel_name(restore_target)))
                            .clicked()
                        {
                            self.right_panel = restore_target;
                            if restore_target == RightPanel::Antigravity
                                && !self.antigravity_panel.is_connected()
                                && self.antigravity_panel.detected_cli.is_some()
                            {
                                let cwd = self
                                    .active_project()
                                    .map(|p| p.path.clone())
                                    .unwrap_or_else(|| ".".to_string());
                                self.connect_antigravity(cwd);
                            }
                        }
                        ui.separator();
                        let quick_items = [
                            ("AI", RightPanel::Antigravity, "Antigravity ACP"),
                            ("Ex", RightPanel::Explorer, "Explorer"),
                            ("Gt", RightPanel::Git, "Git"),
                            ("Tk", RightPanel::Tasks, "Tasks"),
                            ("SS", RightPanel::Ssh, "SSH"),
                            ("Wt", RightPanel::Worktrees, "Worktrees"),
                            ("Nf", RightPanel::Notifications, "Notifications"),
                        ];
                        for (short, target, tip) in quick_items {
                            if ui.small_button(short).on_hover_text(tip).clicked() {
                                self.right_panel = target;
                                self.last_right_panel = target;
                                if target == RightPanel::Antigravity
                                    && !self.antigravity_panel.is_connected()
                                    && self.antigravity_panel.detected_cli.is_some()
                                {
                                    let cwd = self
                                        .active_project()
                                        .map(|p| p.path.clone())
                                        .unwrap_or_else(|| ".".to_string());
                                    self.connect_antigravity(cwd);
                                }
                            }
                        }
                    });
                });
        }

        // Center Workspace
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(self.theme.bg_primary())
                    .inner_margin(egui::Margin::same(8)),
            )
            .show(ctx, |ui| {
                let Some(proj) = self.active_project().cloned() else {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(60.0);
                            ui.label(
                                RichText::new("Welcome to Connexio (Pure Rust)")
                                    .size(22.0)
                                    .strong()
                                    .color(self.theme.accent()),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(
                                    "Organize your native PTY terminals, Git, Worktrees, SSH/SFTP, Tasks, and Code Editor by project.",
                                )
                                .color(self.theme.text_secondary()),
                            );
                            ui.add_space(16.0);
                            if ui.button("+ Add Your First Project").clicked() {
                                self.add_project_modal = AddProjectModal {
                                    open: true,
                                    group: "General".to_string(),
                                    ..Default::default()
                                };
                            }
                        });
                    });
                    return;
                };

                let active_tab_id = self.active_tab_ids.get(&proj.id).cloned();
                let tabs = self.project_tabs.entry(proj.id.clone()).or_default();
                let actions = render_workspace(
                    ui,
                    &proj.name,
                    tabs,
                    active_tab_id.as_deref(),
                    &mut self.emulators,
                    &self.terminal_children,
                    &self.shells,
                    &self.theme,
                    &self.settings,
                );
                self.active_terminal_focused = false;
                for act in actions {
                    self.handle_workspace_action(&proj, act);
                }
            });

        // Modals
        if let Some(AddProjectResult::Save {
            editing_id,
            name,
            path,
            group,
            color,
        }) = render_add_project_modal(ctx, &mut self.add_project_modal)
        {
            if let Some(id) = editing_id {
                if let Some(mut existing) = self.projects.iter().find(|p| p.id == id).cloned() {
                    existing.name = name;
                    existing.path = path;
                    existing.group = group;
                    existing.color = color;
                    self.projects = projects::update(&self.paths, existing);
                }
            } else {
                let proj = Project::new(name, path, group, color);
                let new_id = proj.id.clone();
                self.projects = projects::add(&self.paths, proj);
                self.active_project_id = Some(new_id.clone());
                self.restore_or_init_project(&new_id, None);
            }
            self.persist_workspace();
        }

        let settings_outcome = render_settings_modal(
            ctx,
            &mut self.settings_modal,
            &mut self.settings,
            &self.theme,
            &self.shells,
            &self.discord,
        );
        if settings_outcome.settings_changed {
            let _ = settings::set(&self.paths, &self.settings);
            self.antigravity_panel.detected_cli =
                antigravity::detect_cli_binary(&self.settings.antigravity_cli_path)
                    .map(|p| p.to_string_lossy().to_string());
        }
        if let Some(new_theme_id) = settings_outcome.theme_changed {
            let _ = theme::set_active(&self.paths, &new_theme_id);
            self.theme = theme::get_active(&self.paths);
            apply_theme(ctx, &self.theme);
        }
    }
}

impl ConnexioApp {
    fn handle_sidebar_action(&mut self, action: SidebarAction) {
        match action {
            SidebarAction::SelectProject(id) => {
                self.active_project_id = Some(id.clone());
                self.restore_or_init_project(&id, None);
                self.persist_workspace();
            }
            SidebarAction::StopProjectTerminals(id) => {
                self.stop_project_terminals(&id);
            }
            SidebarAction::StopGroupTerminals(group) => {
                self.stop_group_terminals(&group);
            }
            SidebarAction::OpenAddModal => {
                self.add_project_modal = AddProjectModal {
                    open: true,
                    group: "General".to_string(),
                    ..Default::default()
                };
            }
            SidebarAction::EditProject(p) => {
                self.add_project_modal = AddProjectModal {
                    open: true,
                    editing_id: Some(p.id),
                    name: p.name,
                    path: p.path,
                    group: p.group,
                    color: p.color.unwrap_or_default(),
                };
            }
            SidebarAction::DeleteProject(id) => {
                if let Some(tabs) = self.project_tabs.remove(&id) {
                    for t in tabs {
                        if let TabKind::Terminal { terminal_id, .. }
                        | TabKind::SshTerminal { terminal_id, .. } = t.kind
                        {
                            self.pty.close(&terminal_id);
                            self.emulators.remove(&terminal_id);
                            self.terminal_children.remove(&terminal_id);
                        }
                    }
                }
                self.active_tab_ids.remove(&id);
                self.projects = projects::delete(&self.paths, &id);
                if self.active_project_id.as_deref() == Some(id.as_str()) {
                    self.active_project_id = self.projects.first().map(|p| p.id.clone());
                    if let Some(next_id) = self.active_project_id.clone() {
                        self.restore_or_init_project(&next_id, None);
                    }
                }
                self.persist_workspace();
            }
            SidebarAction::MoveProjectUp(id) => {
                if let Some(idx) = self.projects.iter().position(|p| p.id == id) {
                    if idx > 0 {
                        let mut ids: Vec<String> =
                            self.projects.iter().map(|p| p.id.clone()).collect();
                        ids.swap(idx, idx - 1);
                        self.projects = projects::reorder(&self.paths, &ids);
                    }
                }
            }
            SidebarAction::MoveProjectDown(id) => {
                if let Some(idx) = self.projects.iter().position(|p| p.id == id) {
                    if idx + 1 < self.projects.len() {
                        let mut ids: Vec<String> =
                            self.projects.iter().map(|p| p.id.clone()).collect();
                        ids.swap(idx, idx + 1);
                        self.projects = projects::reorder(&self.paths, &ids);
                    }
                }
            }
            SidebarAction::OpenFolderExternal(path) => {
                if let Err(e) = explorer::open_path(&path) {
                    self.show_toast(e, true);
                }
            }
        }
    }

    fn handle_workspace_action(&mut self, project: &Project, action: WorkspaceAction) {
        match action {
            WorkspaceAction::SelectTab(tab_id) => {
                self.active_tab_ids.insert(project.id.clone(), tab_id);
                self.persist_workspace();
            }
            WorkspaceAction::CloseTab(tab_id) => {
                self.close_tab(&project.id, &tab_id);
            }
            WorkspaceAction::NewTerminal(shell) => {
                if let Err(e) = self.spawn_terminal_tab(project, shell.as_deref(), None, None) {
                    self.show_toast(e, true);
                }
            }
            WorkspaceAction::TerminalInput { terminal_id, bytes } => {
                if let Err(e) = self.pty.write(&terminal_id, &bytes) {
                    self.show_toast(e, true);
                }
            }
            WorkspaceAction::TerminalResize {
                terminal_id,
                cols,
                rows,
            } => {
                let _ = self.pty.resize(&terminal_id, cols, rows);
            }
            WorkspaceAction::TerminalFocus(focused) => {
                self.active_terminal_focused = focused;
            }
            WorkspaceAction::SaveEditorFile {
                tab_id,
                file_path,
                content,
            } => match explorer::write_file(&file_path, &content) {
                Ok(()) => {
                    if let Some(tabs) = self.project_tabs.get_mut(&project.id) {
                        if let Some(tab) = tabs.iter_mut().find(|t| t.id == tab_id) {
                            if let TabKind::Editor { dirty, .. } = &mut tab.kind {
                                *dirty = false;
                            }
                        }
                    }
                    self.show_toast("File saved", false);
                }
                Err(e) => self.show_toast(e, true),
            },
            WorkspaceAction::ReloadEditorFile { tab_id, file_path } => {
                match load_editor_content(&file_path) {
                    Ok(new_content) => {
                        if let Some(tabs) = self.project_tabs.get_mut(&project.id) {
                            if let Some(tab) = tabs.iter_mut().find(|t| t.id == tab_id) {
                                if let TabKind::Editor { content, dirty, .. } = &mut tab.kind {
                                    *content = new_content;
                                    *dirty = false;
                                }
                            }
                        }
                        self.show_toast("File reloaded", false);
                    }
                    Err(e) => self.show_toast(e, true),
                }
            }
            WorkspaceAction::OpenExternal(path) => {
                if let Err(e) = explorer::open_path(&path) {
                    self.show_toast(e, true);
                }
            }
            WorkspaceAction::PersistWorkspace => {
                self.persist_workspace();
            }
        }
    }

    fn handle_explorer_action(&mut self, project: &Project, action: ExplorerAction) {
        match action {
            ExplorerAction::OpenFile(path) => {
                self.open_editor_tab(&project.id, path);
            }
            ExplorerAction::RunSearch {
                query,
                case_sensitive,
            } => {
                let path = project.path.clone();
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let results = explorer::search_in_files(&path, &query, case_sensitive, 200);
                    let _ = tx.send(AsyncResult::SearchFinished { results });
                    ctx.request_repaint();
                });
            }
            ExplorerAction::RefreshAll => {}
        }
    }

    fn handle_git_action(&mut self, project: &Project, action: GitUiAction) {
        let path = project.path.clone();
        match action {
            GitUiAction::Refresh => self.trigger_git_refresh(path),
            GitUiAction::Fetch => self.trigger_git_op(path, "Fetch", git::fetch),
            GitUiAction::Pull => self.trigger_git_op(path, "Pull", git::pull),
            GitUiAction::Push => self.trigger_git_op(path, "Push", git::push),
            GitUiAction::StageFile(file) => {
                let _ = git::stage(&path, &file);
                self.trigger_git_refresh(path);
            }
            GitUiAction::StageAll => {
                let _ = git::stage_all(&path);
                self.trigger_git_refresh(path);
            }
            GitUiAction::UnstageFile(file) => {
                let _ = git::unstage(&path, &file);
                self.trigger_git_refresh(path);
            }
            GitUiAction::UnstageAll => {
                let _ = git::unstage_all(&path);
                self.trigger_git_refresh(path);
            }
            GitUiAction::DiscardFile(file) => {
                let _ = git::discard(&path, &file);
                self.trigger_git_refresh(path);
            }
            GitUiAction::ViewDiff {
                file,
                staged,
                untracked,
            } => {
                let diff = if untracked {
                    git::diff_untracked(&path, &file)
                } else {
                    git::diff(&path, &file, staged)
                };
                self.open_diff_tab(&project.id, diff, staged);
            }
            GitUiAction::Commit(msg) => {
                self.trigger_git_op(path, "Commit", move |cwd| git::commit(cwd, &msg));
            }
            GitUiAction::CheckoutBranch(br) => {
                self.trigger_git_op(path, "Checkout", move |cwd| git::checkout(cwd, &br));
            }
            GitUiAction::CreateBranch(br) => {
                self.trigger_git_op(path, "Create Branch", move |cwd| {
                    git::create_branch(cwd, &br)
                });
            }
            GitUiAction::PublishBranch => {
                self.trigger_git_op(path, "Publish Branch", git::publish_branch);
            }
            GitUiAction::StashSave(msg) => {
                self.trigger_git_op(path, "Stash Save", move |cwd| {
                    git::stash_save(cwd, Some(&msg))
                });
            }
            GitUiAction::StashPop(idx) => {
                self.trigger_git_op(path, "Stash Pop", move |cwd| git::stash_pop(cwd, idx));
            }
            GitUiAction::StashApply(idx) => {
                self.trigger_git_op(path, "Stash Apply", move |cwd| git::stash_apply(cwd, idx));
            }
            GitUiAction::StashDrop(idx) => {
                self.trigger_git_op(path, "Stash Drop", move |cwd| git::stash_drop(cwd, idx));
            }
        }
    }

    fn handle_tasks_action(&mut self, project: &Project, action: TasksAction) {
        match action {
            TasksAction::RunInTerminal(cmd) => {
                self.run_command_in_active_terminal(&cmd);
            }
            TasksAction::AddPinned { label, command } => {
                self.pinned_commands.push(PinnedCommand::new(label, command));
                let _ = pinned::save(&self.paths, &project.id, &self.pinned_commands);
            }
            TasksAction::DeletePinned(id) => {
                self.pinned_commands.retain(|c| c.id != id);
                let _ = pinned::save(&self.paths, &project.id, &self.pinned_commands);
            }
            TasksAction::RefreshTasks => {
                self.detected_tasks = tasks::detect(&project.path);
            }
        }
    }

    fn handle_ssh_action(&mut self, project: Option<&Project>, action: SshUiAction) {
        match action {
            SshUiAction::SaveConnection {
                is_global,
                connection,
                password_to_store,
            } => {
                if let Some(pw) = password_to_store {
                    let _ = ssh::secret_set(&connection.id, &pw);
                }
                if is_global {
                    self.global_ssh.retain(|c| c.id != connection.id);
                    self.global_ssh.push(connection);
                    let _ = ssh::save_global(&self.paths, &self.global_ssh);
                } else if let Some(proj) = project {
                    self.project_ssh.retain(|c| c.id != connection.id);
                    self.project_ssh.push(connection);
                    let _ = ssh::save_project(&self.paths, &proj.id, &self.project_ssh);
                }
            }
            SshUiAction::DeleteConnection { is_global, id } => {
                let _ = ssh::secret_delete(&id);
                if is_global {
                    self.global_ssh.retain(|c| c.id != id);
                    let _ = ssh::save_global(&self.paths, &self.global_ssh);
                } else if let Some(proj) = project {
                    self.project_ssh.retain(|c| c.id != id);
                    let _ = ssh::save_project(&self.paths, &proj.id, &self.project_ssh);
                }
            }
            SshUiAction::TestConnection {
                connection,
                password,
            } => {
                self.ssh_panel.testing = true;
                let paths = self.paths.clone();
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = ssh::test_connection(&paths, &connection, password.as_deref());
                    let _ = tx.send(AsyncResult::SshTested { connection, result });
                    ctx.request_repaint();
                });
            }
            SshUiAction::TrustHost {
                host,
                port,
                fingerprint,
            } => {
                match ssh::trust_host(&self.paths, host, port, fingerprint) {
                    Ok(()) => self.show_toast("Host fingerprint trusted", false),
                    Err(e) => self.show_toast(e, true),
                }
            }
            SshUiAction::ConnectTerminal {
                connection,
                password,
            } => {
                let Some(proj) = project else {
                    self.show_toast("Select a project first to attach SSH tab", true);
                    return;
                };
                let project_id = proj.id.clone();
                let name = connection.name.clone();
                let pty = Arc::clone(&self.pty);
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                self.show_toast(format!("Connecting SSH to {}...", connection.host), false);
                std::thread::spawn(move || {
                    let result = pty.create_ssh(&connection, password.as_deref(), 100, 30);
                    let _ = tx.send(AsyncResult::SshConnected {
                        project_id,
                        connection_name: name,
                        result,
                    });
                    ctx.request_repaint();
                });
            }
            SshUiAction::OpenSftp {
                connection,
                password,
                path,
            } => {
                self.trigger_sftp_list(connection, password, path);
            }
            SshUiAction::SftpDownload {
                connection,
                password,
                remote_path,
                local_path,
            } => {
                self.ssh_panel.sftp.busy = true;
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let res =
                        ssh::sftp_download(&connection, &remote_path, &local_path, password.as_deref())
                            .map(|()| format!("Downloaded to {}", local_path.display()));
                    let _ = tx.send(AsyncResult::SftpOpDone {
                        message: res,
                        refresh_path: None,
                    });
                    ctx.request_repaint();
                });
            }
            SshUiAction::SftpUpload {
                connection,
                password,
                local_path,
                remote_path,
            } => {
                self.ssh_panel.sftp.busy = true;
                let current_dir = self.ssh_panel.sftp.current_path.clone();
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let res =
                        ssh::sftp_upload(&connection, &local_path, &remote_path, password.as_deref())
                            .map(|()| format!("Uploaded {}", remote_path));
                    let _ = tx.send(AsyncResult::SftpOpDone {
                        message: res,
                        refresh_path: Some(current_dir),
                    });
                    ctx.request_repaint();
                });
            }
            SshUiAction::SftpMkdir {
                connection,
                password,
                path,
            } => {
                self.ssh_panel.sftp.busy = true;
                let current_dir = self.ssh_panel.sftp.current_path.clone();
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let res = ssh::sftp_mkdir(&connection, &path, password.as_deref())
                        .map(|()| format!("Created {}", path));
                    let _ = tx.send(AsyncResult::SftpOpDone {
                        message: res,
                        refresh_path: Some(current_dir),
                    });
                    ctx.request_repaint();
                });
            }
            SshUiAction::SftpDelete {
                connection,
                password,
                path,
                is_dir,
            } => {
                self.ssh_panel.sftp.busy = true;
                let current_dir = self.ssh_panel.sftp.current_path.clone();
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let res = ssh::sftp_delete(&connection, &path, is_dir, password.as_deref())
                        .map(|()| format!("Deleted {}", path));
                    let _ = tx.send(AsyncResult::SftpOpDone {
                        message: res,
                        refresh_path: Some(current_dir),
                    });
                    ctx.request_repaint();
                });
            }
        }
    }

    fn handle_worktree_action(&mut self, project: &Project, action: WorktreeUiAction) {
        let project_path = project.path.clone();
        match action {
            WorktreeUiAction::Refresh => self.trigger_worktrees_refresh(project_path),
            WorktreeUiAction::Create { name, base_ref } => {
                self.worktree_panel.busy = true;
                let settings = self.settings.clone();
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let from_ref = if base_ref.is_empty() {
                        None
                    } else {
                        Some(base_ref.as_str())
                    };
                    let result = worktree::create(&project_path, &name, from_ref, None, &settings);
                    let _ = tx.send(AsyncResult::WorktreeCreated {
                        project_path,
                        result,
                    });
                    ctx.request_repaint();
                });
            }
            WorktreeUiAction::PreviewDiff(entry) => {
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                let base_ref = self.settings.default_base_ref.clone();
                std::thread::spawn(move || {
                    let result = worktree::preview_diff(&project_path, &entry.path, &base_ref);
                    let _ = tx.send(AsyncResult::WorktreePreviewed {
                        worktree_id: entry.id,
                        result,
                    });
                    ctx.request_repaint();
                });
            }
            WorktreeUiAction::OpenAsProject(entry) => {
                if let Some(existing) = self.projects.iter().find(|p| p.path == entry.path) {
                    let id = existing.id.clone();
                    self.active_project_id = Some(id.clone());
                    self.restore_or_init_project(&id, None);
                } else {
                    let new_proj = Project::new(
                        format!("{} ({})", project.name, entry.name),
                        entry.path,
                        "Worktrees".to_string(),
                        Some("#c084fc".to_string()),
                    );
                    let id = new_proj.id.clone();
                    self.projects = projects::add(&self.paths, new_proj);
                    self.active_project_id = Some(id.clone());
                    self.restore_or_init_project(&id, None);
                }
                self.persist_workspace();
            }
            WorktreeUiAction::ConfirmDelete {
                entry,
                confirm_branch,
            } => {
                self.worktree_panel.busy = true;
                let tx = self.async_tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let result = worktree::delete(&project_path, &entry.path, &confirm_branch);
                    let _ = tx.send(AsyncResult::WorktreeDeleted {
                        project_path,
                        result,
                    });
                    ctx.request_repaint();
                });
            }
        }
    }

    fn handle_global_image_paste(&mut self, ctx: &egui::Context) {
        let (focused, had_text_paste, ctrl_v_released) = ctx.input(|i| {
            let had_paste = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Paste(t) if !t.is_empty()));
            let released = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::V,
                        pressed: false,
                        modifiers,
                        ..
                    } if modifiers.ctrl && !modifiers.alt
                )
            });
            (i.focused, had_paste, released)
        });

        let physical_down = clipboard_image::is_ctrl_v_physically_down();
        if !self
            .image_paste_detector
            .poll(focused, physical_down, had_text_paste, ctrl_v_released)
        {
            return;
        }

        // Do not hijack Ctrl+V while modal dialogs are open
        if self.settings_modal.open || self.add_project_modal.open {
            return;
        }

        // Route 1: Antigravity panel composer focused (or panel open & ready when no other text box focused)
        let agy_ready = self.right_panel == RightPanel::Antigravity
            && self.antigravity_panel.session_id.is_some()
            && self.antigravity_panel.status == AgyConnectionStatus::Ready
            && self.antigravity_panel.pending_permission.is_none();

        if agy_ready && self.antigravity_panel.composer_focused {
            if let Ok(lbl) = self.antigravity_panel.attach_clipboard_image() {
                self.show_toast(format!("Attached image: {}", lbl), false);
            }
            return;
        }

        // Route 2: Active terminal tab is focused (paste saved PNG file path when clipboard holds an image)
        if self.active_terminal_focused {
            if let Some(term_id) = self.active_terminal_id() {
                if let Ok(path) = clipboard_image::save_clipboard_image_to_temp() {
                    let path_str = path.to_string_lossy();
                    let formatted = if path_str.contains(' ') {
                        format!("\"{}\"", path_str)
                    } else {
                        path_str.to_string()
                    };
                    if let Err(e) = self.pty.write(&term_id, formatted.as_bytes()) {
                        self.show_toast(e, true);
                    } else {
                        self.show_toast("Pasted clipboard image path to terminal", false);
                    }
                    return;
                }
            }
        }

        // Route 3: If Antigravity panel is open and ready, accept Ctrl+V screenshot paste
        if agy_ready {
            if let Ok(lbl) = self.antigravity_panel.attach_clipboard_image() {
                self.show_toast(format!("Attached image: {}", lbl), false);
            }
            return;
        }

        // Route 4: Fallback to active terminal if no other text input is focused
        if !ctx.wants_keyboard_input() {
            if let Some(term_id) = self.active_terminal_id() {
                if let Ok(path) = clipboard_image::save_clipboard_image_to_temp() {
                    let path_str = path.to_string_lossy();
                    let formatted = if path_str.contains(' ') {
                        format!("\"{}\"", path_str)
                    } else {
                        path_str.to_string()
                    };
                    if let Err(e) = self.pty.write(&term_id, formatted.as_bytes()) {
                        self.show_toast(e, true);
                    } else {
                        self.show_toast("Pasted clipboard image path to terminal", false);
                    }
                }
            }
        }
    }

    fn active_terminal_id(&self) -> Option<String> {
        let proj = self.active_project()?;
        let active_tid = self.active_tab_ids.get(&proj.id)?;
        let tabs = self.project_tabs.get(&proj.id)?;
        tabs.iter()
            .find(|t| t.id == *active_tid)
            .and_then(|t| match &t.kind {
                TabKind::Terminal { terminal_id, .. }
                | TabKind::SshTerminal { terminal_id, .. } => Some(terminal_id.clone()),
                _ => None,
            })
    }

    fn connect_antigravity(&mut self, cwd: String) {
        self.acp_rx = None;
        if let Some(existing) = self.antigravity_client.take() {
            existing.shutdown();
        }
        let detected = antigravity::detect_cli_binary(&self.settings.antigravity_cli_path);
        self.antigravity_panel.detected_cli =
            detected.as_ref().map(|p| p.to_string_lossy().to_string());

        let Some(binary) = detected else {
            self.antigravity_panel.reset_disconnected(None);
            self.show_toast(
                "Antigravity CLI (agy) not found. Configure path in Settings.",
                true,
            );
            return;
        };

        self.antigravity_panel.clear_for_new_session();
        self.antigravity_panel.status = AgyConnectionStatus::Connecting;
        self.antigravity_pending_cwd = Some(cwd.clone());

        let (acp_tx, acp_rx) = mpsc::channel();
        match AntigravityClient::connect(binary, &cwd, acp_tx, Arc::clone(&self.repaint)) {
            Ok(client) => {
                self.acp_rx = Some(acp_rx);
                self.antigravity_client = Some(client);
            }
            Err(e) => {
                self.antigravity_pending_cwd = None;
                self.antigravity_panel.reset_disconnected(Some(e.clone()));
                self.show_toast(e, true);
            }
        }
    }

    fn disconnect_antigravity(&mut self) {
        self.acp_rx = None;
        if let Some(client) = self.antigravity_client.take() {
            if let Some(sid) = self.antigravity_panel.session_id.as_deref() {
                let _ = client.close_session(sid);
            }
            client.shutdown();
        }
        self.antigravity_pending_cwd = None;
        self.antigravity_panel
            .reset_disconnected(Some("Disconnected from Antigravity ACP.".to_string()));
    }

    fn handle_antigravity_action(&mut self, action: AntigravityUiAction) {
        match action {
            AntigravityUiAction::Connect { cwd } => {
                self.connect_antigravity(cwd);
            }
            AntigravityUiAction::Disconnect => {
                self.disconnect_antigravity();
            }
            AntigravityUiAction::NewSession { cwd } => {
                if let Some(ref client) = self.antigravity_client {
                    if let Some(old_sid) = self.antigravity_panel.session_id.take() {
                        let _ = client.close_session(&old_sid);
                    }
                    self.antigravity_panel.clear_for_new_session();
                    self.antigravity_panel.status = AgyConnectionStatus::Connecting;
                    if let Err(e) = client.new_session(&cwd) {
                        self.show_toast(e, true);
                    }
                } else {
                    self.connect_antigravity(cwd);
                }
            }
            AntigravityUiAction::RefreshSessions { cwd } => {
                if let Some(ref client) = self.antigravity_client {
                    if let Err(e) = client.list_sessions(&cwd) {
                        self.antigravity_panel.loading_history = false;
                        self.show_toast(e, true);
                    }
                }
            }
            AntigravityUiAction::LoadSession { session_id, cwd } => {
                if let Some(ref client) = self.antigravity_client {
                    self.antigravity_panel.clear_for_new_session();
                    self.antigravity_panel.status = AgyConnectionStatus::Connecting;
                    if let Err(e) = client.load_session(&session_id, &cwd) {
                        self.show_toast(e, true);
                    }
                }
            }
            AntigravityUiAction::SendPrompt { text, images } => {
                let Some(sid) = self.antigravity_panel.session_id.clone() else {
                    self.show_toast("Antigravity session not ready yet", true);
                    return;
                };
                if let Some(ref client) = self.antigravity_client {
                    let labels: Vec<String> = images.iter().map(|i| i.label.clone()).collect();
                    self.antigravity_panel.push_user_message(text.clone(), labels);
                    self.antigravity_panel.status = AgyConnectionStatus::Running;
                    if let Err(e) = client.send_prompt_with_images(&sid, &text, &images) {
                        self.antigravity_panel.status = AgyConnectionStatus::Ready;
                        self.show_toast(e, true);
                    }
                }
            }
            AntigravityUiAction::CancelTurn => {
                if let (Some(ref client), Some(sid)) = (
                    &self.antigravity_client,
                    self.antigravity_panel.session_id.as_deref(),
                ) {
                    if let Some(perm) = self.antigravity_panel.pending_permission.take() {
                        let _ = client.respond_permission_cancelled(&perm.rpc_id);
                    }
                    if let Err(e) = client.cancel_turn(sid) {
                        self.show_toast(e, true);
                    }
                }
            }
            AntigravityUiAction::SetConfigOption { config_id, value } => {
                if let (Some(ref client), Some(sid)) = (
                    &self.antigravity_client,
                    self.antigravity_panel.session_id.as_deref(),
                ) {
                    let res = if config_id == "mode" {
                        client.set_mode(sid, &value)
                    } else {
                        client.set_config_option(sid, &config_id, &value)
                    };
                    if let Err(e) = res {
                        self.show_toast(e, true);
                    }
                }
            }
            AntigravityUiAction::RespondPermission { rpc_id, option_id } => {
                self.antigravity_panel.pending_permission = None;
                if let Some(ref client) = self.antigravity_client {
                    let res = match option_id {
                        Some(ref oid) => client.respond_permission_selected(&rpc_id, oid),
                        None => client.respond_permission_cancelled(&rpc_id),
                    };
                    if let Err(e) = res {
                        self.show_toast(e, true);
                    }
                }
            }
            AntigravityUiAction::OpenSettings => {
                self.settings_modal.open = true;
            }
            AntigravityUiAction::RunLoginInTerminal => {
                self.run_command_in_active_terminal("agy login");
            }
        }
    }
}

fn apply_theme(ctx: &egui::Context, theme: &AppTheme) {
    let visuals = theme.to_egui_visuals();
    let egui_theme = if theme.theme_type == "light" {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    };
    ctx.set_theme(egui_theme);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals);
}

fn right_panel_name(panel: RightPanel) -> &'static str {
    match panel {
        RightPanel::None => "Panel",
        RightPanel::Antigravity => "Antigravity",
        RightPanel::Explorer => "Explorer",
        RightPanel::Git => "Git",
        RightPanel::Tasks => "Tasks",
        RightPanel::Ssh => "SSH",
        RightPanel::Worktrees => "Worktrees",
        RightPanel::Notifications => "Notifications",
    }
}

fn toggle_panel_btn(
    ui: &mut egui::Ui,
    current: &mut RightPanel,
    last: &mut RightPanel,
    target: RightPanel,
    label: &str,
) {
    let active = *current == target;
    if ui.selectable_label(active, label).clicked() {
        if active {
            *last = target;
            *current = RightPanel::None;
        } else {
            *last = target;
            *current = target;
        }
    }
}
