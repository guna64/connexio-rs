use crate::core::shell;
use crate::core::ssh::{connect_session, SSHConnection};
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use ssh2::Channel;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone)]
pub struct TerminalContext {
    pub project_id: String,
    pub project_name: String,
    pub tab_id: String,
    pub tab_label: String,
}

#[derive(Debug, Clone)]
pub enum PtyEvent {
    Output { terminal_id: String, bytes: Vec<u8> },
    Exited { terminal_id: String },
}

struct LocalPtySession {
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    cols: u16,
    rows: u16,
}

struct SshPtySession {
    channel: Arc<Mutex<Channel>>,
    cols: u16,
    rows: u16,
}

enum TerminalSession {
    Local(LocalPtySession),
    Ssh(SshPtySession),
}

pub struct PtyManager {
    sessions: Mutex<HashMap<String, TerminalSession>>,
    counter: Mutex<u32>,
    event_tx: Sender<PtyEvent>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    notification_port: Mutex<Option<u16>>,
}

impl PtyManager {
    pub fn new(event_tx: Sender<PtyEvent>, repaint: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            counter: Mutex::new(0),
            event_tx,
            repaint,
            notification_port: Mutex::new(None),
        }
    }

    pub fn set_notification_port(&self, port: Option<u16>) {
        if let Ok(mut g) = self.notification_port.lock() {
            *g = port;
        }
    }

    fn next_id(&self) -> String {
        let mut c = self.counter.lock().unwrap();
        *c += 1;
        format!("term-{}", *c)
    }

    pub fn create_local(
        &self,
        project_path: &str,
        shell_override: Option<&str>,
        cols: u16,
        rows: u16,
        context: Option<TerminalContext>,
        startup_command: Option<&str>,
    ) -> Result<String, String> {
        let id = self.next_id();
        let cols = cols.max(20);
        let rows = rows.max(5);

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("Failed to open PTY: {}", e))?;

        let shell_path = shell_override
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(shell::default_shell);

        let shell_lower = shell_path.replace('\\', "/").to_lowercase();
        let startup_clean = startup_command.map(str::trim).filter(|s| !s.is_empty());
        let (shell_args, needs_post_spawn_write) =
            build_shell_startup_args(&shell_path, startup_clean);

        let mut cmd = CommandBuilder::new(&shell_path);
        if shell_lower.contains("fish") {
            if std::env::var("XDG_DATA_DIRS").is_err() {
                cmd.env("XDG_DATA_DIRS", "/usr/local/share:/usr/share");
            }
            cmd.env("fish_greeting", "");
        }
        for arg in &shell_args {
            cmd.arg(arg);
        }

        let cwd = if std::path::Path::new(project_path).is_dir() {
            project_path.to_string()
        } else {
            dirs::home_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| ".".to_string())
        };
        cmd.cwd(&cwd);

        for (k, v) in std::env::vars() {
            cmd.env(k, v);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "Connexio");
        cmd.env("CONNEXIO_TERMINAL", "1");

        if let Some(port) = self.notification_port.lock().ok().and_then(|g| *g) {
            cmd.env("CONNEXIO_NOTIFICATION_PORT", port.to_string());
        }
        if let Some(ref ctx) = context {
            cmd.env("CONNEXIO_PROJECT_ID", &ctx.project_id);
            cmd.env("CONNEXIO_PROJECT_NAME", &ctx.project_name);
            cmd.env("CONNEXIO_TAB_ID", &ctx.tab_id);
            cmd.env("CONNEXIO_TAB_LABEL", &ctx.tab_label);
            cmd.env("CONNEXIO_TERMINAL_ID", &id);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Failed to spawn shell '{}': {}", shell_path, e))?;
        drop(pair.slave);

        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("Failed to get PTY writer: {}", e))?;
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("Failed to get PTY reader: {}", e))?;

        let mut writer = writer;
        if needs_post_spawn_write {
            if let Some(cmd_text) = startup_clean {
                let line = format!("{}\r", cmd_text);
                let _ = writer.write_all(line.as_bytes()).and_then(|_| writer.flush());
            }
        }

        {
            let mut sessions = self.sessions.lock().unwrap();
            sessions.insert(
                id.clone(),
                TerminalSession::Local(LocalPtySession {
                    writer,
                    master: pair.master,
                    child,
                    cols,
                    rows,
                }),
            );
        }

        let term_id = id.clone();
        let tx = self.event_tx.clone();
        let repaint = Arc::clone(&self.repaint);
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let _ = tx.send(PtyEvent::Output {
                            terminal_id: term_id.clone(),
                            bytes: buf[..n].to_vec(),
                        });
                        repaint();
                    }
                    Err(_) => break,
                }
            }
            let _ = tx.send(PtyEvent::Exited {
                terminal_id: term_id,
            });
            repaint();
        });

        Ok(id)
    }

    pub fn create_ssh(
        &self,
        connection: &SSHConnection,
        password: Option<&str>,
        cols: u16,
        rows: u16,
    ) -> Result<String, String> {
        let id = self.next_id();
        let cols = cols.max(20);
        let rows = rows.max(5);

        let session = connect_session(connection, password)?;
        let mut channel = session
            .channel_session()
            .map_err(|e| format!("Failed to open SSH channel: {}", e))?;
        channel
            .request_pty(
                "xterm-256color",
                None,
                Some((cols as u32, rows as u32, 0, 0)),
            )
            .map_err(|e| format!("Failed to request SSH PTY: {}", e))?;
        channel
            .shell()
            .map_err(|e| format!("Failed to start SSH shell: {}", e))?;
        session.set_blocking(false);

        let channel = Arc::new(Mutex::new(channel));
        {
            let mut sessions = self.sessions.lock().unwrap();
            sessions.insert(
                id.clone(),
                TerminalSession::Ssh(SshPtySession {
                    channel: Arc::clone(&channel),
                    cols,
                    rows,
                }),
            );
        }

        let term_id = id.clone();
        let tx = self.event_tx.clone();
        let repaint = Arc::clone(&self.repaint);
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                let res = {
                    let Ok(mut ch) = channel.lock() else {
                        break;
                    };
                    ch.read(&mut buf)
                };
                match res {
                    Ok(0) => break,
                    Ok(n) => {
                        let _ = tx.send(PtyEvent::Output {
                            terminal_id: term_id.clone(),
                            bytes: buf[..n].to_vec(),
                        });
                        repaint();
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(16));
                    }
                    Err(_) => break,
                }
            }
            let _ = tx.send(PtyEvent::Exited {
                terminal_id: term_id,
            });
            repaint();
        });

        Ok(id)
    }

    pub fn write(&self, id: &str, bytes: &[u8]) -> Result<(), String> {
        let mut sessions = self.sessions.lock().unwrap();
        let Some(session) = sessions.get_mut(id) else {
            return Ok(());
        };
        match session {
            TerminalSession::Local(local) => local
                .writer
                .write_all(bytes)
                .and_then(|_| local.writer.flush())
                .map_err(|e| format!("PTY write error: {}", e)),
            TerminalSession::Ssh(ssh) => {
                let mut ch = ssh
                    .channel
                    .lock()
                    .map_err(|_| "SSH channel lock poisoned".to_string())?;
                ch.write_all(bytes)
                    .and_then(|_| ch.flush())
                    .map_err(|e| format!("SSH write error: {}", e))
            }
        }
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        if cols < 2 || rows < 2 {
            return Ok(());
        }
        let mut sessions = self.sessions.lock().unwrap();
        let Some(session) = sessions.get_mut(id) else {
            return Ok(());
        };
        match session {
            TerminalSession::Local(local) => {
                if local.cols == cols && local.rows == rows {
                    return Ok(());
                }
                local
                    .master
                    .resize(PtySize {
                        rows,
                        cols,
                        pixel_width: 0,
                        pixel_height: 0,
                    })
                    .map_err(|e| format!("PTY resize error: {}", e))?;
                local.cols = cols;
                local.rows = rows;
            }
            TerminalSession::Ssh(ssh) => {
                if ssh.cols == cols && ssh.rows == rows {
                    return Ok(());
                }
                let mut ch = ssh
                    .channel
                    .lock()
                    .map_err(|_| "SSH channel lock poisoned".to_string())?;
                ch.request_pty_size(cols as u32, rows as u32, None, None)
                    .map_err(|e| format!("SSH resize error: {}", e))?;
                ssh.cols = cols;
                ssh.rows = rows;
            }
        }
        Ok(())
    }

    pub fn local_session_pids(&self) -> HashMap<String, u32> {
        let Ok(sessions) = self.sessions.lock() else {
            return HashMap::new();
        };
        let mut out = HashMap::new();
        for (id, session) in sessions.iter() {
            if let TerminalSession::Local(local) = session {
                if let Some(pid) = local.child.process_id() {
                    out.insert(id.clone(), pid);
                }
            }
        }
        out
    }

    pub fn close(&self, id: &str) {
        let mut sessions = self.sessions.lock().unwrap();
        if let Some(session) = sessions.remove(id) {
            terminate_session(session);
        }
    }

    pub fn kill_all(&self) {
        let mut sessions = self.sessions.lock().unwrap();
        for (_, session) in sessions.drain() {
            terminate_session(session);
        }
    }
}

fn terminate_session(session: TerminalSession) {
    match session {
        TerminalSession::Local(mut local) => {
            let pid = local.child.process_id();
            let _ = local.child.kill();
            drop(local.master);
            if let Some(pid) = pid {
                terminate_process_tree_async(pid);
            }
        }
        TerminalSession::Ssh(ssh) => {
            if let Ok(mut ch) = ssh.channel.try_lock() {
                let _ = ch.close();
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn terminate_process_tree_async(pid: u32) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    thread::spawn(move || {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    });
}

#[cfg(not(target_os = "windows"))]
fn terminate_process_tree_async(_pid: u32) {}

/// Build shell startup arguments for UTF-8 initialization and an optional startup command.
/// Returns `(args, needs_post_spawn_write)` where `needs_post_spawn_write` is true for shells
/// that receive the startup command over stdin instead of CLI flags.
pub fn build_shell_startup_args(
    shell_path: &str,
    startup_command: Option<&str>,
) -> (Vec<String>, bool) {
    let shell_lower = shell_path.replace('\\', "/").to_lowercase();
    let is_powershell = shell_lower.contains("pwsh") || shell_lower.contains("powershell");
    let is_cmd = shell_lower.ends_with("/cmd.exe")
        || shell_lower == "cmd.exe"
        || shell_lower == "cmd";
    let clean_cmd = startup_command.map(str::trim).filter(|s| !s.is_empty());

    if is_powershell {
        let mut init = "[Console]::InputEncoding = [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); $global:OutputEncoding = [System.Text.UTF8Encoding]::new($false)".to_string();
        if let Some(cmd) = clean_cmd {
            init.push_str("; ");
            init.push_str(cmd);
        }
        return (
            vec![
                "-NoLogo".to_string(),
                "-NoExit".to_string(),
                "-Command".to_string(),
                init,
            ],
            false,
        );
    }

    if is_cmd {
        if let Some(cmd) = clean_cmd {
            return (vec!["/K".to_string(), cmd.to_string()], false);
        }
        return (Vec::new(), false);
    }

    (Vec::new(), clean_cmd.is_some())
}

/// Pure helper that maps each terminal session's shell PID to the names of active
/// child/descendant processes running inside it, ignoring ConPTY console hosts.
pub fn detect_child_processes(
    shell_pids: &HashMap<String, u32>,
    processes: &[(u32, Option<u32>, String)],
) -> HashMap<String, Vec<String>> {
    if shell_pids.is_empty() || processes.is_empty() {
        return HashMap::new();
    }

    let mut children_by_parent: HashMap<u32, Vec<(u32, &str)>> = HashMap::new();
    for (pid, parent, name) in processes {
        if let Some(ppid) = parent {
            if *ppid != *pid {
                children_by_parent
                    .entry(*ppid)
                    .or_default()
                    .push((*pid, name.as_str()));
            }
        }
    }

    let mut result = HashMap::new();
    for (term_id, &root_pid) in shell_pids {
        let mut found: Vec<String> = Vec::new();
        let mut seen_names: HashSet<String> = HashSet::new();
        let mut visited_pids: HashSet<u32> = HashSet::new();
        let mut queue: VecDeque<u32> = VecDeque::new();

        visited_pids.insert(root_pid);
        queue.push_back(root_pid);

        // Bound traversal so pathological process graphs cannot stall the UI thread.
        let mut steps = 0usize;
        while let Some(cur) = queue.pop_front() {
            if steps >= 256 {
                break;
            }
            steps += 1;

            if let Some(kids) = children_by_parent.get(&cur) {
                for &(child_pid, name) in kids {
                    if !visited_pids.insert(child_pid) {
                        continue;
                    }
                    queue.push_back(child_pid);

                    let trimmed = name.trim();
                    if trimmed.is_empty() || is_console_host_helper(trimmed) {
                        continue;
                    }
                    let key = trimmed.to_ascii_lowercase();
                    if seen_names.insert(key) {
                        found.push(trimmed.to_string());
                    }
                }
            }
        }

        if !found.is_empty() {
            result.insert(term_id.clone(), found);
        }
    }

    result
}

fn is_console_host_helper(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "conhost.exe" | "openconsole.exe"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_descendant_processes_and_filters_conhost() {
        let mut shells = HashMap::new();
        shells.insert("term-1".to_string(), 100);
        shells.insert("term-2".to_string(), 200);

        let procs = vec![
            (100, Some(1), "pwsh.exe".to_string()),
            (101, Some(100), "conhost.exe".to_string()),
            (102, Some(100), "npm.cmd".to_string()),
            (103, Some(102), "node.exe".to_string()),
            (104, Some(103), "node.exe".to_string()),
            (200, Some(1), "pwsh.exe".to_string()),
            (201, Some(200), "OpenConsole.exe".to_string()),
        ];

        let map = detect_child_processes(&shells, &procs);
        assert_eq!(
            map.get("term-1"),
            Some(&vec!["npm.cmd".to_string(), "node.exe".to_string()])
        );
        assert!(!map.contains_key("term-2"));
    }

    #[test]
    fn builds_powershell_and_cmd_startup_args() {
        let (ps_args, ps_post) = build_shell_startup_args(
            "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
            Some("agy"),
        );
        assert!(!ps_post);
        assert_eq!(ps_args.len(), 4);
        assert_eq!(ps_args[1], "-NoExit");
        assert!(ps_args[3].ends_with("; agy"));

        let (cmd_args, cmd_post) = build_shell_startup_args("C:\\Windows\\System32\\cmd.exe", Some("agy"));
        assert!(!cmd_post);
        assert_eq!(cmd_args, vec!["/K", "agy"]);

        let (bash_args, bash_post) = build_shell_startup_args("/bin/bash", Some("agy"));
        assert!(bash_args.is_empty());
        assert!(bash_post);
    }
}
