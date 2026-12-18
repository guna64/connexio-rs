use crate::core::storage::{read_json_or_default, write_json, AppPaths};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const MAX_NOTIFICATIONS: usize = 200;
const DEDUPE_WINDOW_MS: u128 = 3000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnexioNotification {
    pub id: String,
    pub source: String,
    pub provider: Option<String>,
    pub title: String,
    pub body: String,
    pub tab_id: Option<String>,
    pub project_id: Option<String>,
    pub terminal_id: Option<String>,
    pub project_name: Option<String>,
    pub tab_label: Option<String>,
    pub timestamp: u64,
    pub is_read: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IncomingHookPayload {
    pub source: Option<String>,
    pub provider: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub tab_id: Option<String>,
    pub project_id: Option<String>,
    pub terminal_id: Option<String>,
    pub project_name: Option<String>,
    pub tab_label: Option<String>,
}

pub struct NotificationCenter {
    paths: AppPaths,
    notifications: Mutex<Vec<ConnexioNotification>>,
    server_port: Mutex<Option<u16>>,
    dedupe: Mutex<HashMap<String, u128>>,
}

impl NotificationCenter {
    pub fn new(paths: AppPaths) -> Arc<Self> {
        let loaded: Vec<ConnexioNotification> =
            read_json_or_default(&paths.file("notifications.json"));
        Arc::new(Self {
            paths,
            notifications: Mutex::new(loaded),
            server_port: Mutex::new(None),
            dedupe: Mutex::new(HashMap::new()),
        })
    }

    pub fn start_tcp_listener(
        self: &Arc<Self>,
        on_notify: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Option<u16> {
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        if let Ok(mut p) = self.server_port.lock() {
            *p = Some(port);
        }

        let center = Arc::clone(self);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Ok(payload) = serde_json::from_str::<IncomingHookPayload>(trimmed) {
                        center.push_from_payload(payload);
                        if let Some(ref cb) = on_notify {
                            cb();
                        }
                    }
                }
            }
        });

        Some(port)
    }

    pub fn server_port(&self) -> Option<u16> {
        self.server_port.lock().ok().and_then(|g| *g)
    }

    pub fn push_local(&self, title: String, body: String, source: &str) {
        self.push_from_payload(IncomingHookPayload {
            source: Some(source.to_string()),
            provider: None,
            title: Some(title),
            body: Some(body),
            tab_id: None,
            project_id: None,
            terminal_id: None,
            project_name: None,
            tab_label: None,
        });
    }

    fn push_from_payload(&self, payload: IncomingHookPayload) {
        let title = payload.title.unwrap_or_else(|| "Connexio".to_string());
        let body = payload.body.unwrap_or_default();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();

        let dedupe_key = format!("{}|{}", title, body);
        if let Ok(mut dedupe) = self.dedupe.lock() {
            if let Some(&prev) = dedupe.get(&dedupe_key) {
                if now.saturating_sub(prev) < DEDUPE_WINDOW_MS {
                    return;
                }
            }
            dedupe.insert(dedupe_key, now);
        }

        let notif = ConnexioNotification {
            id: Uuid::new_v4().to_string(),
            source: payload.source.unwrap_or_else(|| "hook".to_string()),
            provider: payload.provider,
            title,
            body,
            tab_id: payload.tab_id,
            project_id: payload.project_id,
            terminal_id: payload.terminal_id,
            project_name: payload.project_name,
            tab_label: payload.tab_label,
            timestamp: now as u64,
            is_read: false,
        };

        if let Ok(mut list) = self.notifications.lock() {
            list.insert(0, notif);
            list.truncate(MAX_NOTIFICATIONS);
            let _ = write_json(&self.paths.file("notifications.json"), &*list);
        }
    }

    pub fn list(&self) -> Vec<ConnexioNotification> {
        self.notifications
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn unread_count(&self) -> usize {
        self.notifications
            .lock()
            .map(|g| g.iter().filter(|n| !n.is_read).count())
            .unwrap_or(0)
    }

    pub fn mark_all_read(&self) {
        if let Ok(mut list) = self.notifications.lock() {
            for n in list.iter_mut() {
                n.is_read = true;
            }
            let _ = write_json(&self.paths.file("notifications.json"), &*list);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut list) = self.notifications.lock() {
            list.clear();
            let _ = write_json(&self.paths.file("notifications.json"), &*list);
        }
    }
}
