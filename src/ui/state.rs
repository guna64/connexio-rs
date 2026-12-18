use crate::core::explorer::{FileEntry, SearchResult};
use crate::core::git::{
    GitActionResult, GitBranchEntry, GitChangedFile, GitCommitEntry, GitDiffResult, GitStashEntry,
    GitStatus,
};
use crate::core::ssh::{SFTPEntry, SSHAuthMethod, SSHConnection, SSHConnectionTestResult};
use crate::core::worktree::{WorktreeDeleteResult, WorktreeDiffSummary, WorktreeEntry};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightPanel {
    None,
    Antigravity,
    Explorer,
    Git,
    Tasks,
    Ssh,
    Worktrees,
    Notifications,
}

#[derive(Debug, Clone)]
pub enum TabKind {
    Terminal {
        terminal_id: String,
        shell: String,
    },
    SshTerminal {
        terminal_id: String,
        connection_name: String,
    },
    Editor {
        file_path: String,
        content: String,
        dirty: bool,
    },
    Diff {
        diff: GitDiffResult,
        staged: bool,
    },
}

#[derive(Debug, Clone)]
pub struct WorkspaceTab {
    pub id: String,
    pub label: String,
    pub kind: TabKind,
    pub renaming: bool,
    pub rename_buf: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectRunStatus {
    /// Total live (non-exited) local + SSH terminal sessions in this project.
    pub live_terminals: usize,
    /// Number of live terminals actively running a child process or producing recent output.
    pub busy_terminals: usize,
    /// Number of live SSH terminal sessions in this project.
    pub ssh_terminals: usize,
    /// Deduplicated names of active child processes detected in this project's terminals.
    pub running_processes: Vec<String>,
}

impl ProjectRunStatus {
    pub fn is_running(&self) -> bool {
        self.live_terminals > 0
    }

    pub fn is_busy(&self) -> bool {
        self.busy_terminals > 0
    }
}

#[derive(Debug, Clone, Default)]
pub struct SidebarState {
    pub filter: String,
    pub running_only: bool,
    pub collapsed_groups: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AddProjectModal {
    pub open: bool,
    pub editing_id: Option<String>,
    pub name: String,
    pub path: String,
    pub group: String,
    pub color: String,
}

#[derive(Debug, Clone, Default)]
pub struct ExplorerState {
    pub loaded_project_path: String,
    pub dir_cache: HashMap<String, Vec<FileEntry>>,
    pub expanded_dirs: HashSet<String>,
    pub search_mode: bool,
    pub search_query: String,
    pub search_case_sensitive: bool,
    pub search_results: Vec<SearchResult>,
    pub searching: bool,
    pub new_entry_name: String,
    pub new_entry_is_dir: bool,
    pub status_msg: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitSubTab {
    #[default]
    Changes,
    Branches,
    History,
    Stashes,
}

#[derive(Debug, Clone, Default)]
pub struct GitPanelState {
    pub loaded_project_path: String,
    pub status: GitStatus,
    pub changed_files: Vec<GitChangedFile>,
    pub branches: Vec<GitBranchEntry>,
    pub history: Vec<GitCommitEntry>,
    pub stashes: Vec<GitStashEntry>,
    pub sub_tab: GitSubTab,
    pub commit_message: String,
    pub new_branch_name: String,
    pub stash_message: String,
    pub busy: bool,
    pub last_message: String,
}

#[derive(Debug, Clone, Default)]
pub struct TasksPanelState {
    pub loaded_project_id: String,
    pub new_pin_label: String,
    pub new_pin_command: String,
}

#[derive(Debug, Clone)]
pub struct SshFormState {
    pub open: bool,
    pub is_global: bool,
    pub editing_id: Option<String>,
    pub name: String,
    pub host: String,
    pub port: String,
    pub username: String,
    pub auth_method: SSHAuthMethod,
    pub private_key_path: String,
    pub password_input: String,
    pub save_password_in_keyring: bool,
}

impl Default for SshFormState {
    fn default() -> Self {
        Self {
            open: false,
            is_global: false,
            editing_id: None,
            name: String::new(),
            host: String::new(),
            port: "22".to_string(),
            username: "root".to_string(),
            auth_method: SSHAuthMethod::Password,
            private_key_path: String::new(),
            password_input: String::new(),
            save_password_in_keyring: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SftpBrowserState {
    pub connection: Option<SSHConnection>,
    pub password: Option<String>,
    pub current_path: String,
    pub entries: Vec<SFTPEntry>,
    pub new_dir_name: String,
    pub busy: bool,
    pub status_msg: String,
}

#[derive(Debug, Clone, Default)]
pub struct SshPanelState {
    pub show_global: bool,
    pub form: SshFormState,
    pub prompt_password_for: Option<(SSHConnection, bool)>, // (conn, open_sftp_instead_of_shell)
    pub prompt_password_buf: String,
    pub last_test: Option<(SSHConnection, SSHConnectionTestResult)>,
    pub testing: bool,
    pub sftp: SftpBrowserState,
}

#[derive(Debug, Clone, Default)]
pub struct WorktreePanelState {
    pub loaded_project_path: String,
    pub entries: Vec<WorktreeEntry>,
    pub new_name: String,
    pub base_ref: String,
    pub previews: HashMap<String, WorktreeDiffSummary>,
    pub delete_target: Option<WorktreeEntry>,
    pub delete_confirm_branch: String,
    pub busy: bool,
    pub status_msg: String,
}

#[derive(Debug, Clone, Default)]
pub struct SettingsModalState {
    pub open: bool,
    pub wol_mac: String,
    pub wol_broadcast: String,
    pub wol_port: String,
    pub wol_status: String,
    pub local_ip: Option<String>,
    pub tailscale_ip: Option<String>,
    pub discord_status: String,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub text: String,
    pub is_error: bool,
    pub created_at: Instant,
}

pub enum AsyncResult {
    GitRefreshed {
        project_path: String,
        status: GitStatus,
        changed_files: Vec<GitChangedFile>,
        branches: Vec<GitBranchEntry>,
        history: Vec<GitCommitEntry>,
        stashes: Vec<GitStashEntry>,
    },
    GitAction {
        project_path: String,
        label: String,
        result: GitActionResult,
    },
    SearchFinished {
        results: Vec<SearchResult>,
    },
    SshTested {
        connection: SSHConnection,
        result: SSHConnectionTestResult,
    },
    SshConnected {
        project_id: String,
        connection_name: String,
        result: Result<String, String>,
    },
    SftpListed {
        path: String,
        result: Result<Vec<SFTPEntry>, String>,
    },
    SftpOpDone {
        message: Result<String, String>,
        refresh_path: Option<String>,
    },
    WorktreesListed {
        project_path: String,
        result: Result<Vec<WorktreeEntry>, String>,
    },
    WorktreeCreated {
        project_path: String,
        result: Result<WorktreeEntry, String>,
    },
    WorktreeDeleted {
        project_path: String,
        result: Result<WorktreeDeleteResult, String>,
    },
    WorktreePreviewed {
        worktree_id: String,
        result: Result<WorktreeDiffSummary, String>,
    },
}
