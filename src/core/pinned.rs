use crate::core::storage::{read_json_or_default, write_json, AppPaths};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinnedCommand {
    pub id: String,
    pub label: String,
    pub command: String,
    pub color: Option<String>,
}

impl PinnedCommand {
    pub fn new(label: String, command: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            label,
            command,
            color: None,
        }
    }
}

pub fn list(paths: &AppPaths, project_id: &str) -> Vec<PinnedCommand> {
    read_json_or_default(&paths.subdir_file("pinned", &format!("{}.json", project_id)))
}

pub fn save(paths: &AppPaths, project_id: &str, commands: &[PinnedCommand]) -> Result<(), String> {
    write_json(
        &paths.subdir_file("pinned", &format!("{}.json", project_id)),
        &commands,
    )
}
