use crate::core::storage::{write_json, AppPaths};
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTab {
    pub id: String,
    pub tab_config_id: String,
    pub scrollback: Option<String>,
    pub cwd: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub project_id: String,
    pub tabs: Vec<SessionTab>,
    pub saved_at: u64,
}

pub fn save(paths: &AppPaths, session: &Session) -> Result<(), String> {
    write_json(
        &paths.subdir_file("sessions", &format!("{}.json", session.id)),
        session,
    )
}

pub fn load(paths: &AppPaths, id: &str) -> Option<Session> {
    let path = paths.subdir_file("sessions", &format!("{}.json", id));
    fs::read_to_string(&path)
        .ok()
        .and_then(|c| serde_json::from_str(&c).ok())
}

pub fn list(paths: &AppPaths) -> Vec<Session> {
    let dir = paths.file("sessions");
    if !dir.exists() {
        return vec![];
    }
    let mut sessions = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            if entry.path().extension().map(|e| e == "json").unwrap_or(false) {
                if let Ok(content) = fs::read_to_string(entry.path()) {
                    if let Ok(session) = serde_json::from_str::<Session>(&content) {
                        sessions.push(session);
                    }
                }
            }
        }
    }
    sessions
}

pub fn delete(paths: &AppPaths, id: &str) {
    let path = paths.subdir_file("sessions", &format!("{}.json", id));
    let _ = fs::remove_file(path);
}
