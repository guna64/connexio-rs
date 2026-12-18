use crate::core::storage::{read_json_or_default, write_json, AppPaths};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTabState {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "type")]
    pub tab_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceState {
    pub active_project_id: Option<String>,
    pub project_tabs: HashMap<String, Vec<WorkspaceTabState>>,
    pub active_tab_ids: HashMap<String, String>,
}

pub fn load(paths: &AppPaths) -> WorkspaceState {
    read_json_or_default(&paths.file("workspace.json"))
}

pub fn save(paths: &AppPaths, state: &WorkspaceState) -> Result<(), String> {
    write_json(&paths.file("workspace.json"), state)
}
