use crate::core::storage::{read_json_or_default, write_json, AppPaths};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabConfig {
    pub id: String,
    pub label: String,
    pub shell: Option<String>,
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub path: String,
    pub group: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub tabs: Vec<TabConfig>,
    pub created_at: u64,
    pub last_opened_at: u64,
}

impl Project {
    pub fn new(name: String, path: String, group: String, color: Option<String>) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            path,
            group: if group.trim().is_empty() {
                "General".to_string()
            } else {
                group
            },
            icon: None,
            color,
            tabs: vec![],
            created_at: now,
            last_opened_at: now,
        }
    }
}

pub fn list(paths: &AppPaths) -> Vec<Project> {
    read_json_or_default(&paths.file("projects.json"))
}

pub fn save(paths: &AppPaths, projects: &[Project]) -> Result<(), String> {
    write_json(&paths.file("projects.json"), &projects)
}

pub fn add(paths: &AppPaths, project: Project) -> Vec<Project> {
    let mut projects = list(paths);
    projects.push(project);
    let _ = save(paths, &projects);
    projects
}

pub fn update(paths: &AppPaths, project: Project) -> Vec<Project> {
    let mut projects = list(paths);
    if let Some(existing) = projects.iter_mut().find(|p| p.id == project.id) {
        *existing = project;
    }
    let _ = save(paths, &projects);
    projects
}

pub fn reorder(paths: &AppPaths, ids: &[String]) -> Vec<Project> {
    let projects = list(paths);
    let mut reordered = Vec::with_capacity(projects.len());
    for id in ids {
        if let Some(p) = projects.iter().find(|p| p.id == *id) {
            reordered.push(p.clone());
        }
    }
    for p in &projects {
        if !ids.contains(&p.id) {
            reordered.push(p.clone());
        }
    }
    let _ = save(paths, &reordered);
    reordered
}

pub fn delete(paths: &AppPaths, id: &str) -> Vec<Project> {
    let mut projects = list(paths);
    projects.retain(|p| p.id != id);
    let _ = save(paths, &projects);
    projects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crud_and_reorder_projects() {
        let dir = std::env::temp_dir().join(format!("connexio-rs-proj-{}", Uuid::new_v4()));
        let paths = AppPaths::from_root(&dir);

        let p1 = Project::new("Alpha".into(), "C:/alpha".into(), "Work".into(), None);
        let p2 = Project::new("Beta".into(), "C:/beta".into(), "Personal".into(), None);
        let id1 = p1.id.clone();
        let id2 = p2.id.clone();

        add(&paths, p1);
        let all = add(&paths, p2);
        assert_eq!(all.len(), 2);

        let reordered = reorder(&paths, &[id2.clone(), id1.clone()]);
        assert_eq!(reordered[0].id, id2);
        assert_eq!(reordered[1].id, id1);

        let remaining = delete(&paths, &id2);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, id1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
