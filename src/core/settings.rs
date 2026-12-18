use crate::core::shell;
use crate::core::storage::{read_json_or_default, write_json, AppPaths};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub default_shell: String,
    pub font_size: u32,
    pub font_family: String,
    pub cursor_style: String,
    pub cursor_blink: bool,
    pub scrollback: u32,
    pub copy_on_select: bool,
    pub webgl_renderer: bool,
    #[serde(default = "default_ui_font_size")]
    pub ui_font_size: String,
    #[serde(default)]
    pub panel_dock_mode: bool,
    #[serde(default = "default_worktree_dir")]
    pub worktree_dir: String,
    #[serde(default = "default_branch_prefix")]
    pub branch_prefix: String,
    #[serde(default = "default_base_ref")]
    pub default_base_ref: String,
    #[serde(default)]
    pub antigravity_cli_path: String,
    #[serde(default = "default_auto_run_terminal_command")]
    pub auto_run_terminal_command: bool,
    #[serde(default = "default_terminal_startup_command")]
    pub terminal_startup_command: String,
}

fn default_auto_run_terminal_command() -> bool {
    true
}

fn default_terminal_startup_command() -> String {
    "agy".to_string()
}

fn default_branch_prefix() -> String {
    "connexio".to_string()
}

fn default_base_ref() -> String {
    "HEAD".to_string()
}

fn default_ui_font_size() -> String {
    "default".to_string()
}

pub fn default_worktree_dir() -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    if home.is_empty() {
        ".connexio/worktrees".to_string()
    } else {
        format!(
            "{}{}.connexio{}worktrees",
            home,
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR
        )
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            default_shell: String::new(),
            font_size: 14,
            font_family: "Monospace".to_string(),
            cursor_style: "bar".to_string(),
            cursor_blink: true,
            scrollback: 2000,
            copy_on_select: false,
            webgl_renderer: true,
            ui_font_size: "default".to_string(),
            panel_dock_mode: false,
            worktree_dir: default_worktree_dir(),
            branch_prefix: "connexio".to_string(),
            default_base_ref: "HEAD".to_string(),
            antigravity_cli_path: String::new(),
            auto_run_terminal_command: default_auto_run_terminal_command(),
            terminal_startup_command: default_terminal_startup_command(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellInfo {
    pub id: String,
    pub name: String,
    pub path: String,
}

pub fn get(paths: &AppPaths) -> AppSettings {
    read_json_or_default(&paths.file("settings.json"))
}

pub fn set(paths: &AppPaths, settings: &AppSettings) -> Result<(), String> {
    write_json(&paths.file("settings.json"), settings)
}

pub fn effective_default_shell(settings: &AppSettings) -> String {
    if !settings.default_shell.trim().is_empty() {
        settings.default_shell.clone()
    } else {
        shell::default_shell()
    }
}

pub fn effective_startup_command(settings: &AppSettings) -> Option<&str> {
    if !settings.auto_run_terminal_command {
        return None;
    }
    let cmd = settings.terminal_startup_command.trim();
    if cmd.is_empty() {
        None
    } else {
        Some(cmd)
    }
}

pub fn detect_shells() -> Vec<ShellInfo> {
    let mut shells = Vec::new();

    #[cfg(target_os = "windows")]
    {
        let pwsh7_paths = [
            "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
            "C:\\Program Files (x86)\\PowerShell\\7\\pwsh.exe",
        ];
        for p in &pwsh7_paths {
            if Path::new(p).exists() {
                shells.push(ShellInfo {
                    id: "pwsh7".to_string(),
                    name: "PowerShell 7".to_string(),
                    path: (*p).to_string(),
                });
                break;
            }
        }

        let system_root =
            std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let wpsh = format!(
            "{}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
            system_root
        );
        if Path::new(&wpsh).exists() {
            shells.push(ShellInfo {
                id: "powershell".to_string(),
                name: "Windows PowerShell".to_string(),
                path: wpsh,
            });
        }

        let cmd = format!("{}\\System32\\cmd.exe", system_root);
        if Path::new(&cmd).exists() {
            shells.push(ShellInfo {
                id: "cmd".to_string(),
                name: "Command Prompt".to_string(),
                path: cmd,
            });
        }

        let git_bash_paths = [
            "C:\\Program Files\\Git\\bin\\bash.exe",
            "C:\\Program Files (x86)\\Git\\bin\\bash.exe",
        ];
        for p in &git_bash_paths {
            if Path::new(p).exists() {
                shells.push(ShellInfo {
                    id: "gitbash".to_string(),
                    name: "Git Bash".to_string(),
                    path: (*p).to_string(),
                });
                break;
            }
        }

        let wsl = format!("{}\\System32\\wsl.exe", system_root);
        if Path::new(&wsl).exists() {
            shells.push(ShellInfo {
                id: "wsl".to_string(),
                name: "WSL".to_string(),
                path: wsl,
            });
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let unix_shells = [
            ("bash", "Bash", &["/bin/bash", "/usr/bin/bash"][..]),
            ("zsh", "Zsh", &["/bin/zsh", "/usr/bin/zsh"][..]),
            (
                "fish",
                "Fish",
                &[
                    "/usr/bin/fish",
                    "/usr/local/bin/fish",
                    "/opt/homebrew/bin/fish",
                ][..],
            ),
        ];

        for (id, name, paths) in &unix_shells {
            for p in *paths {
                if Path::new(p).exists() {
                    shells.push(ShellInfo {
                        id: (*id).to_string(),
                        name: (*name).to_string(),
                        path: (*p).to_string(),
                    });
                    break;
                }
            }
        }
    }

    shells
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_command_defaults_to_agy_and_respects_toggle() {
        let mut s = AppSettings::default();
        assert_eq!(effective_startup_command(&s), Some("agy"));

        s.auto_run_terminal_command = false;
        assert_eq!(effective_startup_command(&s), None);

        s.auto_run_terminal_command = true;
        s.terminal_startup_command = "   ".to_string();
        assert_eq!(effective_startup_command(&s), None);

        // Legacy settings JSON without new fields must still default to auto-run agy
        let legacy: AppSettings = serde_json::from_str(
            r#"{"defaultShell":"","fontSize":14,"fontFamily":"Monospace","cursorStyle":"bar","cursorBlink":true,"scrollback":2000,"copyOnSelect":false,"webglRenderer":true}"#,
        )
        .unwrap();
        assert_eq!(effective_startup_command(&legacy), Some("agy"));
    }
}
