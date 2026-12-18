use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const DISCORD_APP_ID: &str = "1506868392668168232";

pub struct DiscordPresenceState {
    client: Mutex<Option<DiscordIpcClient>>,
    enabled: Mutex<bool>,
    start_time: Mutex<i64>,
}

impl Default for DiscordPresenceState {
    fn default() -> Self {
        Self::new()
    }
}

impl DiscordPresenceState {
    pub fn new() -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        Self {
            client: Mutex::new(None),
            enabled: Mutex::new(false),
            start_time: Mutex::new(now),
        }
    }

    pub fn connect(&self) -> Result<bool, String> {
        let mut client_lock = self.client.lock().map_err(|e| e.to_string())?;
        let mut enabled_lock = self.enabled.lock().map_err(|e| e.to_string())?;
        if client_lock.is_some() && *enabled_lock {
            return Ok(true);
        }
        let mut client = DiscordIpcClient::new(DISCORD_APP_ID);
        match client.connect() {
            Ok(_) => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64;
                *self.start_time.lock().map_err(|e| e.to_string())? = now;
                *client_lock = Some(client);
                *enabled_lock = true;
                Ok(true)
            }
            Err(e) => Err(format!(
                "Failed to connect to Discord: {}. Is Discord running?",
                e
            )),
        }
    }

    pub fn disconnect(&self) -> Result<bool, String> {
        let mut client_lock = self.client.lock().map_err(|e| e.to_string())?;
        let mut enabled_lock = self.enabled.lock().map_err(|e| e.to_string())?;
        if let Some(ref mut client) = *client_lock {
            let _ = client.close();
        }
        *client_lock = None;
        *enabled_lock = false;
        Ok(true)
    }

    pub fn update(&self, details: &str, status: Option<&str>) -> Result<bool, String> {
        let mut client_lock = self.client.lock().map_err(|e| e.to_string())?;
        let enabled = *self.enabled.lock().map_err(|e| e.to_string())?;
        if !enabled {
            return Ok(false);
        }
        let Some(client) = client_lock.as_mut() else {
            return Ok(false);
        };
        let start_time = *self.start_time.lock().map_err(|e| e.to_string())?;
        let timestamps = activity::Timestamps::new().start(start_time);
        let mut act = activity::Activity::new()
            .details(details)
            .timestamps(timestamps);
        if let Some(s) = status {
            act = act.state(s);
        }
        match client.set_activity(act) {
            Ok(_) => Ok(true),
            Err(e) => {
                let _ = client.close();
                *client_lock = None;
                *self.enabled.lock().map_err(|e| e.to_string())? = false;
                Err(format!("Discord connection lost: {}", e))
            }
        }
    }

    pub fn is_connected(&self) -> bool {
        self.enabled.lock().map(|g| *g).unwrap_or(false)
    }
}
