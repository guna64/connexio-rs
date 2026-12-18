use crate::core::clipboard_image::ImageAttachment;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const CLIENT_NAME: &str = "connexio-rs";
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Info about a selectable option inside an ACP config option (model, thought_level, mode).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpSelectOption {
    pub value: String,
    pub name: String,
    pub description: Option<String>,
}

/// Server-advertised session config option (`model`, `thought_level`, `mode`, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcpConfigOption {
    pub id: String,
    pub name: String,
    pub category: String,
    pub current_value: String,
    pub options: Vec<AcpSelectOption>,
}

/// Summary of a saved ACP session returned by `session/list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpSessionSummary {
    pub session_id: String,
    pub cwd: String,
    pub title: String,
    pub updated_at: String,
}

/// Slash command advertised by `available_commands_update`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpSlashCommand {
    pub name: String,
    pub description: String,
}

/// Option presented inside a `session/request_permission` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpPermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

/// Pending server-to-client permission request waiting for user approval in UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpPermissionRequest {
    pub rpc_id: Value,
    pub session_id: String,
    pub tool_call_id: String,
    pub title: String,
    pub tool_name: String,
    pub raw_input_preview: String,
    pub options: Vec<AcpPermissionOption>,
}

/// Context window usage snapshot from `usage_update`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcpUsageInfo {
    pub used: u64,
    pub size: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub thought_tokens: u64,
}

/// Events pushed from the ACP background reader thread to the UI thread.
#[derive(Debug, Clone)]
pub enum AcpEvent {
    Initialized {
        agent_name: String,
        agent_version: String,
        can_load_session: bool,
        can_list_sessions: bool,
    },
    SessionReady {
        session_id: String,
        cwd: String,
        config_options: Vec<AcpConfigOption>,
        tier_name: Option<String>,
        is_loaded: bool,
    },
    SessionsListed {
        sessions: Vec<AcpSessionSummary>,
    },
    ConfigOptionsUpdated {
        config_options: Vec<AcpConfigOption>,
    },
    ModeUpdated {
        mode_id: String,
    },
    SessionTitleUpdated {
        title: String,
    },
    CommandsUpdated {
        commands: Vec<AcpSlashCommand>,
    },
    UsageUpdated {
        usage: AcpUsageInfo,
    },
    UserMessageChunk {
        message_id: Option<String>,
        text: String,
    },
    AgentMessageChunk {
        message_id: Option<String>,
        text: String,
    },
    AgentThoughtChunk {
        message_id: Option<String>,
        text: String,
    },
    ToolCallUpdated {
        tool_call_id: String,
        name: String,
        title: String,
        kind: String,
        status: String,
        input_preview: Option<String>,
        output_preview: Option<String>,
    },
    PermissionRequested(AcpPermissionRequest),
    PromptFinished {
        stop_reason: String,
    },
    Error {
        context: String,
        message: String,
        is_auth_error: bool,
    },
    StderrLine(String),
    Disconnected {
        reason: String,
    },
}

#[derive(Debug, Clone)]
enum PendingKind {
    Initialize,
    NewSession { cwd: String },
    LoadSession { session_id: String, cwd: String },
    ListSessions,
    Prompt,
    SetConfigOption,
    SetMode { mode_id: String },
    CloseSession,
}

/// Auto-detect the installed Antigravity CLI (`agy`) binary.
pub fn detect_cli_binary(custom_override: &str) -> Option<PathBuf> {
    let path_env = std::env::var("PATH").unwrap_or_default();
    let mut extras = Vec::new();

    #[cfg(windows)]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            extras.push(PathBuf::from(&local_app_data).join("agy").join("bin").join("agy.exe"));
            extras.push(
                PathBuf::from(&local_app_data)
                    .join("Programs")
                    .join("agy")
                    .join("agy.exe"),
            );
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            extras.push(PathBuf::from(&profile).join(".local").join("bin").join("agy.exe"));
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            extras.push(PathBuf::from(&home).join(".local").join("bin").join("agy"));
            extras.push(PathBuf::from(&home).join(".agy").join("bin").join("agy"));
        }
        extras.push(PathBuf::from("/usr/local/bin/agy"));
        extras.push(PathBuf::from("/opt/homebrew/bin/agy"));
    }

    resolve_cli_binary(custom_override, &path_env, &extras)
}

/// Pure helper for locating `agy` executable across override path, PATH, and standard locations.
pub fn resolve_cli_binary(
    custom_override: &str,
    path_env: &str,
    extra_candidates: &[PathBuf],
) -> Option<PathBuf> {
    let trimmed = custom_override.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
    }

    #[cfg(windows)]
    let names = ["agy.exe", "agy.cmd", "agy.bat"];
    #[cfg(not(windows))]
    let names = ["agy"];

    for dir in std::env::split_paths(path_env) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for name in &names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    for candidate in extra_candidates {
        if candidate.is_file() {
            return Some(candidate.clone());
        }
    }

    None
}

/// Live client connected to a single `agy acp --stdio` child process.
pub struct AntigravityClient {
    binary_path: PathBuf,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    child: Mutex<Option<Child>>,
    next_id: Mutex<u64>,
    pending: Arc<Mutex<HashMap<u64, PendingKind>>>,
}

impl AntigravityClient {
    /// Spawn `agy acp --stdio`, start reader threads, and immediately send `initialize`.
    pub fn connect(
        binary_path: PathBuf,
        working_dir: &str,
        event_tx: Sender<AcpEvent>,
        repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        if !binary_path.is_file() {
            return Err(format!(
                "Antigravity CLI not found at '{}'",
                binary_path.display()
            ));
        }

        let mut cmd = Command::new(&binary_path);
        cmd.arg("acp")
            .arg("--stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if Path::new(working_dir).is_dir() {
            cmd.current_dir(working_dir);
        }

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().map_err(|e| {
            format!(
                "Failed to spawn '{} acp --stdio': {}",
                binary_path.display(),
                e
            )
        })?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to acquire stdin pipe for agy acp".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to acquire stdout pipe for agy acp".to_string())?;
        let stderr = child.stderr.take();

        let stdin_arc = Arc::new(Mutex::new(Some(stdin)));
        let pending: Arc<Mutex<HashMap<u64, PendingKind>>> = Arc::new(Mutex::new(HashMap::new()));

        // Stdout JSON-RPC reader thread
        {
            let tx = event_tx.clone();
            let repaint_cb = Arc::clone(&repaint);
            let pending_map = Arc::clone(&pending);
            let stdin_for_reply = Arc::clone(&stdin_arc);
            thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line_res in reader.lines() {
                    let Ok(line) = line_res else {
                        break;
                    };
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                        continue;
                    };

                    // Dispatch JSON-RPC message
                    let has_method = msg.get("method").and_then(Value::as_str).is_some();
                    let has_id = msg.get("id").is_some() && !msg["id"].is_null();

                    if has_method && has_id {
                        // Server -> Client request
                        handle_server_request(&msg, &tx, &stdin_for_reply);
                        repaint_cb();
                    } else if has_id {
                        // Response to one of our requests
                        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                            let kind = pending_map.lock().ok().and_then(|mut m| m.remove(&id));
                            if let Some(kind) = kind {
                                for ev in parse_rpc_response(&kind, &msg) {
                                    let _ = tx.send(ev);
                                }
                                repaint_cb();
                            }
                        }
                    } else if has_method {
                        // Server -> Client notification
                        for ev in parse_server_notification(&msg) {
                            let _ = tx.send(ev);
                        }
                        repaint_cb();
                    }
                }
                let _ = tx.send(AcpEvent::Disconnected {
                    reason: "Antigravity ACP process exited".to_string(),
                });
                repaint_cb();
            });
        }

        // Stderr reader thread (prevents pipe buffer stalls + surfaces diagnostics)
        if let Some(stderr) = stderr {
            let tx = event_tx;
            let repaint_cb = repaint;
            thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line_res in reader.lines() {
                    let Ok(line) = line_res else {
                        break;
                    };
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let _ = tx.send(AcpEvent::StderrLine(trimmed.to_string()));
                        repaint_cb();
                    }
                }
            });
        }

        let client = Self {
            binary_path,
            stdin: stdin_arc,
            child: Mutex::new(Some(child)),
            next_id: Mutex::new(0),
            pending,
        };

        client.send_initialize()?;
        Ok(client)
    }

    pub fn binary_path(&self) -> &Path {
        &self.binary_path
    }

    fn alloc_id(&self) -> u64 {
        let mut id = self.next_id.lock().unwrap();
        *id += 1;
        *id
    }

    fn send_json(&self, value: &Value) -> Result<(), String> {
        write_json_line(&self.stdin, value)
    }

    fn send_request(
        &self,
        method: &str,
        params: Value,
        kind: PendingKind,
    ) -> Result<u64, String> {
        let id = self.alloc_id();
        if let Ok(mut map) = self.pending.lock() {
            map.insert(id, kind);
        }
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if let Err(e) = self.send_json(&req) {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&id);
            }
            return Err(e);
        }
        Ok(id)
    }

    fn send_initialize(&self) -> Result<(), String> {
        self.send_request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": {
                        "readTextFile": false,
                        "writeTextFile": false
                    },
                    "terminal": false
                },
                "clientInfo": {
                    "name": CLIENT_NAME,
                    "version": CLIENT_VERSION
                }
            }),
            PendingKind::Initialize,
        )?;
        Ok(())
    }

    pub fn new_session(&self, cwd: &str) -> Result<(), String> {
        self.send_request(
            "session/new",
            json!({
                "cwd": cwd,
                "mcpServers": []
            }),
            PendingKind::NewSession {
                cwd: cwd.to_string(),
            },
        )?;
        Ok(())
    }

    pub fn load_session(&self, session_id: &str, cwd: &str) -> Result<(), String> {
        self.send_request(
            "session/load",
            json!({
                "sessionId": session_id,
                "cwd": cwd,
                "mcpServers": []
            }),
            PendingKind::LoadSession {
                session_id: session_id.to_string(),
                cwd: cwd.to_string(),
            },
        )?;
        Ok(())
    }

    pub fn list_sessions(&self, cwd: &str) -> Result<(), String> {
        self.send_request(
            "session/list",
            json!({ "cwd": cwd }),
            PendingKind::ListSessions,
        )?;
        Ok(())
    }

    pub fn send_prompt(&self, session_id: &str, text: &str) -> Result<(), String> {
        self.send_prompt_with_images(session_id, text, &[])
    }

    pub fn send_prompt_with_images(
        &self,
        session_id: &str,
        text: &str,
        images: &[ImageAttachment],
    ) -> Result<(), String> {
        let blocks = build_prompt_blocks(text, images);
        if blocks.is_empty() {
            return Err("Prompt cannot be empty".to_string());
        }
        self.send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": blocks
            }),
            PendingKind::Prompt,
        )?;
        Ok(())
    }

    pub fn cancel_turn(&self, session_id: &str) -> Result<(), String> {
        let notif = json!({
            "jsonrpc": "2.0",
            "method": "session/cancel",
            "params": {
                "sessionId": session_id
            }
        });
        self.send_json(&notif)
    }

    pub fn set_config_option(
        &self,
        session_id: &str,
        config_id: &str,
        value: &str,
    ) -> Result<(), String> {
        self.send_request(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": config_id,
                "value": value
            }),
            PendingKind::SetConfigOption,
        )?;
        Ok(())
    }

    pub fn set_mode(&self, session_id: &str, mode_id: &str) -> Result<(), String> {
        self.send_request(
            "session/set_mode",
            json!({
                "sessionId": session_id,
                "modeId": mode_id
            }),
            PendingKind::SetMode {
                mode_id: mode_id.to_string(),
            },
        )?;
        Ok(())
    }

    pub fn close_session(&self, session_id: &str) -> Result<(), String> {
        self.send_request(
            "session/close",
            json!({ "sessionId": session_id }),
            PendingKind::CloseSession,
        )?;
        Ok(())
    }

    pub fn respond_permission_selected(
        &self,
        rpc_id: &Value,
        option_id: &str,
    ) -> Result<(), String> {
        let resp = build_permission_selected_response(rpc_id, option_id);
        self.send_json(&resp)
    }

    pub fn respond_permission_cancelled(&self, rpc_id: &Value) -> Result<(), String> {
        let resp = build_permission_cancelled_response(rpc_id);
        self.send_json(&resp)
    }

    /// Gracefully close stdin and terminate the child process so no zombie remains.
    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.stdin.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl Drop for AntigravityClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn write_json_line(stdin: &Arc<Mutex<Option<ChildStdin>>>, value: &Value) -> Result<(), String> {
    let serialized =
        serde_json::to_string(value).map_err(|e| format!("Failed to serialize ACP JSON: {}", e))?;
    let mut guard = stdin
        .lock()
        .map_err(|_| "ACP stdin lock poisoned".to_string())?;
    let Some(ref mut pipe) = *guard else {
        return Err("ACP process is not connected".to_string());
    };
    pipe.write_all(serialized.as_bytes())
        .and_then(|_| pipe.write_all(b"\n"))
        .and_then(|_| pipe.flush())
        .map_err(|e| format!("Failed to write to agy acp stdin: {}", e))
}

pub fn build_prompt_blocks(text: &str, images: &[ImageAttachment]) -> Vec<Value> {
    let mut blocks = Vec::with_capacity(images.len() + 1);
    for img in images {
        blocks.push(json!({
            "type": "image",
            "mimeType": img.mime_type,
            "data": img.base64_data,
        }));
    }
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        blocks.push(json!({
            "type": "text",
            "text": trimmed
        }));
    } else if !images.is_empty() {
        blocks.push(json!({
            "type": "text",
            "text": "Please inspect the attached image(s)."
        }));
    }
    blocks
}

pub fn build_permission_selected_response(rpc_id: &Value, option_id: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "result": {
            "outcome": {
                "outcome": "selected",
                "optionId": option_id
            }
        }
    })
}

pub fn build_permission_cancelled_response(rpc_id: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "result": {
            "outcome": {
                "outcome": "cancelled"
            }
        }
    })
}

fn handle_server_request(
    msg: &Value,
    tx: &Sender<AcpEvent>,
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
) {
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let rpc_id = msg.get("id").cloned().unwrap_or(Value::Null);

    if method == "session/request_permission" {
        if let Some(req) = parse_permission_request(&rpc_id, msg.get("params")) {
            let _ = tx.send(AcpEvent::PermissionRequested(req));
            return;
        }
    }

    // Never leave the ACP agent hanging on an unsupported client method.
    let err_resp = json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "error": {
            "code": -32601,
            "message": format!("Method '{}' not supported by connexio-rs client", method)
        }
    });
    let _ = write_json_line(stdin, &err_resp);
}

pub fn parse_permission_request(rpc_id: &Value, params: Option<&Value>) -> Option<AcpPermissionRequest> {
    let params = params?;
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tc = params.get("toolCall");
    let tool_call_id = tc
        .and_then(|t| t.get("toolCallId"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tool_name = tc
        .and_then(|t| t.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("tool")
        .to_string();
    let title = tc
        .and_then(|t| t.get("title"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tool_name)
        .to_string();

    let raw_input_preview = tc
        .and_then(|t| t.get("rawInput").or_else(|| t.get("args")))
        .map(compact_json_preview)
        .unwrap_or_default();

    let options = params
        .get("options")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let option_id = item.get("optionId").and_then(Value::as_str)?.to_string();
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or(&option_id)
                        .to_string();
                    let kind = item
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    Some(AcpPermissionOption {
                        option_id,
                        name,
                        kind,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Some(AcpPermissionRequest {
        rpc_id: rpc_id.clone(),
        session_id,
        tool_call_id,
        title,
        tool_name,
        raw_input_preview,
        options,
    })
}

fn parse_rpc_response(kind: &PendingKind, msg: &Value) -> Vec<AcpEvent> {
    if let Some(err) = msg.get("error") {
        let code = err.get("code").and_then(Value::as_i64).unwrap_or(0);
        let message = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Unknown ACP error")
            .to_string();
        let lower = message.to_ascii_lowercase();
        let is_auth_error = code == -32000
            || lower.contains("auth")
            || lower.contains("login")
            || lower.contains("sign in")
            || lower.contains("unauthenticated");
        let context = match kind {
            PendingKind::Initialize => "initialize",
            PendingKind::NewSession { .. } => "session/new",
            PendingKind::LoadSession { .. } => "session/load",
            PendingKind::ListSessions => "session/list",
            PendingKind::Prompt => "session/prompt",
            PendingKind::SetConfigOption => "session/set_config_option",
            PendingKind::SetMode { .. } => "session/set_mode",
            PendingKind::CloseSession => "session/close",
        };
        let mut out = vec![AcpEvent::Error {
            context: context.to_string(),
            message,
            is_auth_error,
        }];
        if matches!(kind, PendingKind::Prompt) {
            out.push(AcpEvent::PromptFinished {
                stop_reason: "error".to_string(),
            });
        }
        return out;
    }

    let Some(result) = msg.get("result") else {
        return vec![];
    };

    match kind {
        PendingKind::Initialize => {
            let agent_name = result
                .pointer("/agentInfo/name")
                .and_then(Value::as_str)
                .unwrap_or("Antigravity ACP")
                .to_string();
            let agent_version = result
                .pointer("/agentInfo/version")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let can_load_session = result
                .pointer("/agentCapabilities/loadSession")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let can_list_sessions = result
                .pointer("/agentCapabilities/sessionCapabilities/list")
                .is_some();
            vec![AcpEvent::Initialized {
                agent_name,
                agent_version,
                can_load_session,
                can_list_sessions,
            }]
        }
        PendingKind::NewSession { cwd } => {
            let session_id = result
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if session_id.is_empty() {
                return vec![AcpEvent::Error {
                    context: "session/new".to_string(),
                    message: "Server returned empty sessionId".to_string(),
                    is_auth_error: false,
                }];
            }
            let config_options = parse_config_options(result);
            let tier_name = result
                .pointer("/_meta/antigravity/tier/name")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            vec![AcpEvent::SessionReady {
                session_id,
                cwd: cwd.clone(),
                config_options,
                tier_name,
                is_loaded: false,
            }]
        }
        PendingKind::LoadSession { session_id, cwd } => {
            let config_options = parse_config_options(result);
            let tier_name = result
                .pointer("/_meta/antigravity/tier/name")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            vec![AcpEvent::SessionReady {
                session_id: session_id.clone(),
                cwd: cwd.clone(),
                config_options,
                tier_name,
                is_loaded: true,
            }]
        }
        PendingKind::ListSessions => {
            let sessions = result
                .get("sessions")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|s| {
                            let session_id = s.get("sessionId").and_then(Value::as_str)?.to_string();
                            let cwd = s
                                .get("cwd")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let title = s
                                .get("title")
                                .and_then(Value::as_str)
                                .filter(|t| !t.trim().is_empty())
                                .unwrap_or("(untitled)")
                                .to_string();
                            let updated_at = s
                                .get("updatedAt")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            Some(AcpSessionSummary {
                                session_id,
                                cwd,
                                title,
                                updated_at,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            vec![AcpEvent::SessionsListed { sessions }]
        }
        PendingKind::Prompt => {
            let stop_reason = result
                .get("stopReason")
                .and_then(Value::as_str)
                .unwrap_or("end_turn")
                .to_string();
            vec![AcpEvent::PromptFinished { stop_reason }]
        }
        PendingKind::SetConfigOption => {
            let config_options = parse_config_options(result);
            if config_options.is_empty() {
                vec![]
            } else {
                vec![AcpEvent::ConfigOptionsUpdated { config_options }]
            }
        }
        PendingKind::SetMode { mode_id } => {
            vec![AcpEvent::ModeUpdated {
                mode_id: mode_id.clone(),
            }]
        }
        PendingKind::CloseSession => vec![],
    }
}

pub fn parse_server_notification(msg: &Value) -> Vec<AcpEvent> {
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    if method != "session/update" {
        return vec![];
    }
    let Some(update) = msg.pointer("/params/update") else {
        return vec![];
    };
    let kind = update
        .get("sessionUpdate")
        .and_then(Value::as_str)
        .unwrap_or("");

    match kind {
        "user_message_chunk" => {
            if let Some(text) = extract_chunk_text(update) {
                let message_id = update
                    .get("messageId")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                return vec![AcpEvent::UserMessageChunk { message_id, text }];
            }
        }
        "agent_message_chunk" => {
            if let Some(text) = extract_chunk_text(update) {
                let message_id = update
                    .get("messageId")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                return vec![AcpEvent::AgentMessageChunk { message_id, text }];
            }
        }
        "agent_thought_chunk" => {
            if let Some(text) = extract_chunk_text(update) {
                let message_id = update
                    .get("messageId")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                return vec![AcpEvent::AgentThoughtChunk { message_id, text }];
            }
        }
        "tool_call" | "tool_call_update" => {
            let tool_call_id = update
                .get("toolCallId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if tool_call_id.is_empty() {
                return vec![];
            }
            let name = update
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&name)
                .to_string();
            let call_kind = update
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let status = update
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("in_progress")
                .to_string();
            let input_preview = update
                .get("rawInput")
                .or_else(|| update.get("args"))
                .map(compact_json_preview);
            let output_preview = update
                .get("rawOutput")
                .map(extract_tool_output_preview)
                .or_else(|| update.get("content").map(extract_tool_output_preview));
            return vec![AcpEvent::ToolCallUpdated {
                tool_call_id,
                name,
                title,
                kind: call_kind,
                status,
                input_preview,
                output_preview,
            }];
        }
        "config_option_update" => {
            let config_options = parse_config_options(update);
            if !config_options.is_empty() {
                return vec![AcpEvent::ConfigOptionsUpdated { config_options }];
            }
        }
        "current_mode_update" => {
            if let Some(mode_id) = update
                .get("currentModeId")
                .or_else(|| update.get("modeId"))
                .and_then(Value::as_str)
            {
                return vec![AcpEvent::ModeUpdated {
                    mode_id: mode_id.to_string(),
                }];
            }
        }
        "session_info_update" => {
            if let Some(title) = update.get("title").and_then(Value::as_str) {
                if !title.trim().is_empty() {
                    return vec![AcpEvent::SessionTitleUpdated {
                        title: title.to_string(),
                    }];
                }
            }
        }
        "available_commands_update" => {
            let commands = update
                .get("availableCommands")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| {
                            let name = c.get("name").and_then(Value::as_str)?.to_string();
                            let description = c
                                .get("description")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            Some(AcpSlashCommand { name, description })
                        })
                        .collect()
                })
                .unwrap_or_default();
            return vec![AcpEvent::CommandsUpdated { commands }];
        }
        "usage_update" => {
            let used = update.get("used").and_then(Value::as_u64).unwrap_or(0);
            let size = update.get("size").and_then(Value::as_u64).unwrap_or(0);
            let turn = update.pointer("/_meta/antigravity/turnUsage");
            let input_tokens = turn
                .and_then(|t| t.get("inputTokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output_tokens = turn
                .and_then(|t| t.get("outputTokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let thought_tokens = turn
                .and_then(|t| t.get("thoughtTokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            return vec![AcpEvent::UsageUpdated {
                usage: AcpUsageInfo {
                    used,
                    size,
                    input_tokens,
                    output_tokens,
                    thought_tokens,
                },
            }];
        }
        _ => {}
    }

    vec![]
}

fn extract_chunk_text(update: &Value) -> Option<String> {
    let content = update.get("content")?;
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return Some(text.to_string());
    }
    if let Some(arr) = content.as_array() {
        let mut combined = String::new();
        for item in arr {
            if let Some(t) = item.get("text").and_then(Value::as_str) {
                combined.push_str(t);
            }
        }
        if !combined.is_empty() {
            return Some(combined);
        }
    }
    None
}

pub fn parse_config_options(container: &Value) -> Vec<AcpConfigOption> {
    let mut out = Vec::new();
    if let Some(arr) = container.get("configOptions").and_then(Value::as_array) {
        for item in arr {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string();
            let category = item
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string();
            let current_value = item
                .get("currentValue")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let options = item
                .get("options")
                .and_then(Value::as_array)
                .map(|opts| {
                    opts.iter()
                        .filter_map(|o| {
                            let value = o.get("value").and_then(Value::as_str)?.to_string();
                            let name = o
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or(&value)
                                .to_string();
                            let description = o
                                .get("description")
                                .and_then(Value::as_str)
                                .map(ToString::to_string);
                            Some(AcpSelectOption {
                                value,
                                name,
                                description,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            out.push(AcpConfigOption {
                id: id.to_string(),
                name,
                category,
                current_value,
                options,
            });
        }
    }

    // Fallback to legacy `models` / `modes` blocks if `configOptions` wasn't populated
    if out.is_empty() {
        if let Some(models) = container.get("models") {
            let current = models
                .get("currentModelId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if let Some(arr) = models.get("availableModels").and_then(Value::as_array) {
                let options: Vec<AcpSelectOption> = arr
                    .iter()
                    .filter_map(|m| {
                        let value = m.get("modelId").and_then(Value::as_str)?.to_string();
                        let name = m
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(&value)
                            .to_string();
                        Some(AcpSelectOption {
                            value,
                            name,
                            description: None,
                        })
                    })
                    .collect();
                if !options.is_empty() {
                    out.push(AcpConfigOption {
                        id: "model".to_string(),
                        name: "Model".to_string(),
                        category: "model".to_string(),
                        current_value: current,
                        options,
                    });
                }
            }
        }
        if let Some(modes) = container.get("modes") {
            let current = modes
                .get("currentModeId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if let Some(arr) = modes.get("availableModes").and_then(Value::as_array) {
                let options: Vec<AcpSelectOption> = arr
                    .iter()
                    .filter_map(|m| {
                        let value = m.get("id").and_then(Value::as_str)?.to_string();
                        let name = m
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(&value)
                            .to_string();
                        let description = m
                            .get("description")
                            .and_then(Value::as_str)
                            .map(ToString::to_string);
                        Some(AcpSelectOption {
                            value,
                            name,
                            description,
                        })
                    })
                    .collect();
                if !options.is_empty() {
                    out.push(AcpConfigOption {
                        id: "mode".to_string(),
                        name: "Mode".to_string(),
                        category: "mode".to_string(),
                        current_value: current,
                        options,
                    });
                }
            }
        }
    }

    out
}

fn compact_json_preview(val: &Value) -> String {
    let raw = match val {
        Value::String(s) => s.clone(),
        _ => serde_json::to_string_pretty(val).unwrap_or_else(|_| val.to_string()),
    };
    truncate_chars(&raw, 1200)
}

fn extract_tool_output_preview(val: &Value) -> String {
    if let Some(s) = val.get("output").and_then(Value::as_str) {
        return truncate_chars(s.trim(), 1600);
    }
    if let Some(s) = val.as_str() {
        return truncate_chars(s.trim(), 1600);
    }
    if let Some(arr) = val.as_array() {
        let mut parts = Vec::new();
        for item in arr {
            if let Some(t) = item
                .pointer("/content/text")
                .or_else(|| item.get("text"))
                .and_then(Value::as_str)
            {
                parts.push(t);
            }
        }
        if !parts.is_empty() {
            return truncate_chars(parts.join("\n").trim(), 1600);
        }
    }
    compact_json_preview(val)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut iter = s.chars();
    let head: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{}...\n[truncated]", head)
    } else {
        head
    }
}

/// Split markdown-like assistant output into prose and fenced code segments for clean native rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageSegment {
    Text(String),
    CodeBlock { lang: String, code: String },
}

pub fn split_markdown_segments(text: &str) -> Vec<MessageSegment> {
    let mut segments = Vec::new();
    let mut text_buf = String::new();
    let mut code_buf = String::new();
    let mut in_code = false;
    let mut code_lang = String::new();

    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            if !in_code {
                if !text_buf.is_empty() {
                    segments.push(MessageSegment::Text(std::mem::take(&mut text_buf)));
                }
                code_lang = trimmed.trim_start_matches('`').trim().to_string();
                in_code = true;
            } else {
                segments.push(MessageSegment::CodeBlock {
                    lang: std::mem::take(&mut code_lang),
                    code: std::mem::take(&mut code_buf).trim_end_matches('\n').to_string(),
                });
                in_code = false;
            }
        } else if in_code {
            code_buf.push_str(line);
        } else {
            text_buf.push_str(line);
        }
    }

    if in_code {
        // Streaming code block still open
        segments.push(MessageSegment::CodeBlock {
            lang: code_lang,
            code: code_buf.trim_end_matches('\n').to_string(),
        });
    } else if !text_buf.is_empty() {
        segments.push(MessageSegment::Text(text_buf));
    }

    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_agy_initialize_and_session_new_responses() {
        let init_json: Value = serde_json::from_str(
            r#"{
                "jsonrpc": "2.0",
                "id": 1,
                "result": {
                    "protocolVersion": 1,
                    "agentCapabilities": {
                        "loadSession": true,
                        "sessionCapabilities": { "list": {}, "load": {}, "close": {} }
                    },
                    "agentInfo": { "name": "Antigravity ACP Server", "version": "1.6.0" }
                }
            }"#,
        )
        .unwrap();

        let events = parse_rpc_response(&PendingKind::Initialize, &init_json);
        assert_eq!(events.len(), 1);
        match &events[0] {
            AcpEvent::Initialized {
                agent_name,
                agent_version,
                can_load_session,
                can_list_sessions,
            } => {
                assert_eq!(agent_name, "Antigravity ACP Server");
                assert_eq!(agent_version, "1.6.0");
                assert!(*can_load_session);
                assert!(*can_list_sessions);
            }
            other => panic!("unexpected event: {:?}", other),
        }

        let new_sess_json: Value = serde_json::from_str(
            r#"{
                "jsonrpc": "2.0",
                "id": 2,
                "result": {
                    "sessionId": "abc-123",
                    "configOptions": [
                        {
                            "id": "model",
                            "name": "Model",
                            "category": "model",
                            "currentValue": "gemini-4-neon",
                            "options": [
                                { "value": "gemini-4-neon", "name": "Gemini 4 Neon" }
                            ]
                        },
                        {
                            "id": "mode",
                            "name": "Mode",
                            "category": "mode",
                            "currentValue": "default",
                            "options": [
                                { "value": "default", "name": "Default" },
                                { "value": "auto", "name": "Auto" }
                            ]
                        }
                    ],
                    "_meta": { "antigravity": { "tier": { "name": "Google AI Pro" } } }
                }
            }"#,
        )
        .unwrap();

        let evs = parse_rpc_response(
            &PendingKind::NewSession {
                cwd: "D:\\proj".to_string(),
            },
            &new_sess_json,
        );
        assert_eq!(evs.len(), 1);
        match &evs[0] {
            AcpEvent::SessionReady {
                session_id,
                config_options,
                tier_name,
                is_loaded,
                ..
            } => {
                assert_eq!(session_id, "abc-123");
                assert_eq!(config_options.len(), 2);
                assert_eq!(tier_name.as_deref(), Some("Google AI Pro"));
                assert!(!is_loaded);
            }
            other => panic!("unexpected event: {:?}", other),
        }
    }

    #[test]
    fn parses_streaming_chunks_tool_calls_and_usage_updates() {
        let chunk: Value = serde_json::from_str(
            r#"{
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": "s1",
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "content": { "type": "text", "text": "hello world" },
                        "messageId": "step-2"
                    }
                }
            }"#,
        )
        .unwrap();
        let evs = parse_server_notification(&chunk);
        assert!(matches!(
            &evs[0],
            AcpEvent::AgentMessageChunk { message_id: Some(id), text }
            if id == "step-2" && text == "hello world"
        ));

        let tool: Value = serde_json::from_str(
            r#"{
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": "s1",
                    "update": {
                        "sessionUpdate": "tool_call_update",
                        "toolCallId": "call_1",
                        "name": "run_command",
                        "status": "completed",
                        "kind": "execute",
                        "title": "echo hello",
                        "rawInput": { "CommandLine": "echo hello" },
                        "rawOutput": { "output": "hello\n", "exit_code": 0 }
                    }
                }
            }"#,
        )
        .unwrap();
        let evs = parse_server_notification(&tool);
        match &evs[0] {
            AcpEvent::ToolCallUpdated {
                tool_call_id,
                status,
                output_preview,
                ..
            } => {
                assert_eq!(tool_call_id, "call_1");
                assert_eq!(status, "completed");
                assert_eq!(output_preview.as_deref(), Some("hello"));
            }
            other => panic!("unexpected event: {:?}", other),
        }

        let usage: Value = serde_json::from_str(
            r#"{
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": "s1",
                    "update": {
                        "sessionUpdate": "usage_update",
                        "used": 18922,
                        "size": 1048576,
                        "_meta": { "antigravity": { "turnUsage": { "inputTokens": 21121, "outputTokens": 109, "thoughtTokens": 45 } } }
                    }
                }
            }"#,
        )
        .unwrap();
        let evs = parse_server_notification(&usage);
        match &evs[0] {
            AcpEvent::UsageUpdated { usage } => {
                assert_eq!(usage.used, 18922);
                assert_eq!(usage.size, 1048576);
                assert_eq!(usage.thought_tokens, 45);
            }
            other => panic!("unexpected event: {:?}", other),
        }
    }

    #[test]
    fn parses_permission_request_and_builds_valid_outcomes() {
        let params: Value = serde_json::from_str(
            r#"{
                "sessionId": "s1",
                "toolCall": {
                    "toolCallId": "tc-9",
                    "name": "run_command",
                    "title": "cargo build",
                    "rawInput": { "CommandLine": "cargo build" }
                },
                "options": [
                    { "optionId": "allow_once", "name": "Allow once", "kind": "allow_once" },
                    { "optionId": "reject_once", "name": "Reject", "kind": "reject_once" }
                ]
            }"#,
        )
        .unwrap();
        let req = parse_permission_request(&json!(77), Some(&params)).unwrap();
        assert_eq!(req.title, "cargo build");
        assert_eq!(req.options.len(), 2);
        assert_eq!(req.options[0].option_id, "allow_once");

        let selected = build_permission_selected_response(&req.rpc_id, "allow_once");
        assert_eq!(selected["id"], json!(77));
        assert_eq!(selected["result"]["outcome"]["outcome"], json!("selected"));
        assert_eq!(selected["result"]["outcome"]["optionId"], json!("allow_once"));

        let cancelled = build_permission_cancelled_response(&req.rpc_id);
        assert_eq!(cancelled["result"]["outcome"]["outcome"], json!("cancelled"));
    }

    #[test]
    fn splits_fenced_code_blocks_cleanly() {
        let md = "Intro line\n```rust\nfn main() {}\n```\nOutro\n```bash\necho hi";
        let segs = split_markdown_segments(md);
        assert_eq!(
            segs,
            vec![
                MessageSegment::Text("Intro line\n".to_string()),
                MessageSegment::CodeBlock {
                    lang: "rust".to_string(),
                    code: "fn main() {}".to_string()
                },
                MessageSegment::Text("Outro\n".to_string()),
                MessageSegment::CodeBlock {
                    lang: "bash".to_string(),
                    code: "echo hi".to_string()
                },
            ]
        );
    }

    #[test]
    fn resolves_cli_binary_from_override_or_candidates() {
        let tmp = std::env::temp_dir().join(format!("connexio_agy_test_{}.exe", std::process::id()));
        std::fs::write(&tmp, b"stub").unwrap();

        let from_override = resolve_cli_binary(tmp.to_str().unwrap(), "", &[]);
        assert_eq!(from_override.as_deref(), Some(tmp.as_path()));

        let from_extra = resolve_cli_binary("", "", std::slice::from_ref(&tmp));
        assert_eq!(from_extra.as_deref(), Some(tmp.as_path()));

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn builds_multimodal_prompt_blocks_with_images_and_text() {
        let img = ImageAttachment {
            label: "Clipboard 2x1".to_string(),
            mime_type: "image/png".to_string(),
            base64_data: "AAAA".to_string(),
            byte_len: 3,
            dimensions: Some((2, 1)),
        };
        let blocks = build_prompt_blocks("explain this", std::slice::from_ref(&img));
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["type"], json!("image"));
        assert_eq!(blocks[0]["mimeType"], json!("image/png"));
        assert_eq!(blocks[0]["data"], json!("AAAA"));
        assert_eq!(blocks[1]["type"], json!("text"));
        assert_eq!(blocks[1]["text"], json!("explain this"));

        let img_only = build_prompt_blocks("   ", &[img]);
        assert_eq!(img_only.len(), 2);
        assert_eq!(img_only[0]["type"], json!("image"));
        assert_eq!(img_only[1]["type"], json!("text"));
    }

    #[test]
    #[ignore = "Live integration test against locally installed agy.exe acp --stdio"]
    fn live_acp_handshake_session_and_clean_shutdown() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        let bin = detect_cli_binary("").expect("agy CLI must be installed for live ACP test");
        let cwd = std::env::current_dir()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let (tx, rx) = mpsc::channel();
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});

        let client = AntigravityClient::connect(bin, &cwd, tx, repaint).unwrap();

        let deadline = Instant::now() + Duration::from_secs(20);
        let mut initialized = false;
        let mut session_id: Option<String> = None;
        let mut got_config = false;

        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(AcpEvent::Initialized { agent_name, .. }) => {
                    assert!(!agent_name.is_empty());
                    initialized = true;
                    client.new_session(&cwd).unwrap();
                }
                Ok(AcpEvent::SessionReady {
                    session_id: sid,
                    config_options,
                    ..
                }) => {
                    assert!(!sid.is_empty());
                    got_config = !config_options.is_empty();
                    session_id = Some(sid);
                    break;
                }
                Ok(AcpEvent::Error { context, message, .. }) => {
                    panic!("ACP error during {}: {}", context, message);
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        assert!(initialized, "expected ACP Initialized event");
        let sid = session_id.expect("expected ACP SessionReady event");
        assert!(got_config, "expected non-empty configOptions");

        // Verify session/list works
        client.list_sessions(&cwd).unwrap();
        let list_deadline = Instant::now() + Duration::from_secs(10);
        let mut listed = false;
        while Instant::now() < list_deadline {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(AcpEvent::SessionsListed { .. }) => {
                    listed = true;
                    break;
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        assert!(listed, "expected SessionsListed event");

        // Close session and shut down cleanly
        let _ = client.close_session(&sid);
        client.shutdown();
    }
}
