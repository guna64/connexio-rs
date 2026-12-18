use crate::core::git::git_command;
use crate::core::settings::AppSettings;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeEntry {
    pub id: String,
    pub name: String,
    pub branch: String,
    pub base_ref: String,
    pub path: String,
    pub created_at: u64,
    pub is_dirty: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDiffSummary {
    pub changed_files: u32,
    pub ahead: u32,
    pub behind: u32,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeDeleteResult {
    pub preserved_branch: Option<String>,
    pub leftover_dir: Option<String>,
}

fn run_git(cwd: &str, args: &[&str]) -> Result<String, String> {
    let output = git_command(cwd)
        .args(args)
        .output()
        .map_err(|e| format!("Failed to run git: {}", e))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn worktree_id(path: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    let basename = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    format!("{:x}-{}", hasher.finish(), basename)
}

pub fn slugify(name: &str) -> String {
    let mut slug: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "worktree".to_string()
    } else {
        trimmed
    }
}

pub fn resolve_worktree_dir(project_path: &str, central_dir: Option<&str>) -> PathBuf {
    let normalized = project_path.replace('\\', "/");
    let repo_name = Path::new(&normalized)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .map(|n| slugify(&n))
        .unwrap_or_else(|| "repo".to_string());
    match central_dir {
        Some(dir) if !dir.trim().is_empty() => Path::new(dir).join(repo_name),
        _ => Path::new(project_path).join(".worktrees"),
    }
}

pub fn parse_worktree_list(porcelain: &str, base_ref: &str) -> Vec<WorktreeEntry> {
    let mut entries = Vec::new();
    let mut first = true;
    for record in porcelain.split("\n\n") {
        let mut path = String::new();
        let mut branch = String::new();
        for line in record.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                path = p.to_string();
            } else if let Some(b) = line.strip_prefix("branch ") {
                branch = b.trim_start_matches("refs/heads/").to_string();
            }
        }
        if path.is_empty() {
            continue;
        }
        if first {
            first = false;
            continue;
        }
        if branch.is_empty() {
            continue;
        }
        let path = path.replace('/', std::path::MAIN_SEPARATOR_STR);
        let name = branch.split('/').next_back().unwrap_or(&branch).to_string();
        let is_dirty = run_git(&path, &["status", "--porcelain=v1"])
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        entries.push(WorktreeEntry {
            id: worktree_id(&path),
            name,
            branch,
            base_ref: base_ref.to_string(),
            path,
            created_at: 0,
            is_dirty,
        });
    }
    entries
}

pub fn list(project_path: &str) -> Result<Vec<WorktreeEntry>, String> {
    let porcelain = run_git(project_path, &["worktree", "list", "--porcelain"])?;
    Ok(parse_worktree_list(&porcelain, "HEAD"))
}

pub fn create(
    project_path: &str,
    name: &str,
    from_ref: Option<&str>,
    branch_override: Option<&str>,
    settings: &AppSettings,
) -> Result<WorktreeEntry, String> {
    let prefix = if settings.branch_prefix.trim().is_empty() {
        "connexio"
    } else {
        settings.branch_prefix.trim()
    };
    let default_base = if settings.default_base_ref.trim().is_empty() {
        "HEAD"
    } else {
        settings.default_base_ref.trim()
    };
    let branch = branch_override
        .filter(|b| !b.trim().is_empty())
        .map(|b| b.to_string())
        .unwrap_or_else(|| format!("{}/{}", prefix, slugify(name)));
    let base = from_ref
        .filter(|r| !r.trim().is_empty())
        .unwrap_or(default_base)
        .to_string();

    let central = if settings.worktree_dir.trim().is_empty() {
        crate::core::settings::default_worktree_dir()
    } else {
        settings.worktree_dir.trim().to_string()
    };
    let parent = resolve_worktree_dir(project_path, Some(&central));
    let _ = std::fs::create_dir_all(&parent);
    let dir = parent.join(slugify(name));

    if dir.exists() {
        return Err(format!(
            "A worktree already exists at {}",
            dir.to_string_lossy()
        ));
    }

    let dir_str = dir.to_string_lossy().into_owned();
    run_git(
        project_path,
        &["worktree", "add", "-b", &branch, &dir_str, &base],
    )?;

    Ok(WorktreeEntry {
        id: worktree_id(&dir_str),
        name: name.to_string(),
        branch,
        base_ref: base,
        path: dir_str,
        created_at: now_secs(),
        is_dirty: false,
    })
}

pub fn preview_diff(
    project_path: &str,
    worktree_path: &str,
    base_ref: &str,
) -> Result<WorktreeDiffSummary, String> {
    let branch = run_git(worktree_path, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let diff_output =
        run_git(project_path, &["diff", "--name-only", base_ref, &branch]).unwrap_or_default();
    let changed_files = diff_output.lines().filter(|l| !l.is_empty()).count() as u32;
    let range = format!("{}...{}", base_ref, branch);
    let counts = run_git(project_path, &["rev-list", "--left-right", "--count", &range])
        .unwrap_or_else(|_| "0\t0".to_string());
    let mut parts = counts.split_whitespace();
    let behind = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let ahead = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Ok(WorktreeDiffSummary {
        changed_files,
        ahead,
        behind,
    })
}

pub fn delete(
    project_path: &str,
    worktree_path: &str,
    confirm_branch: &str,
) -> Result<WorktreeDeleteResult, String> {
    let checked = run_git(worktree_path, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if checked != confirm_branch {
        return Err(format!(
            "Branch mismatch: worktree is on '{}', confirmed '{}'",
            checked, confirm_branch
        ));
    }

    let mut leftover_dir: Option<String> = None;
    let mut attempts = 0u8;
    const MAX_ATTEMPTS: u8 = 5;
    loop {
        match run_git(project_path, &["worktree", "remove", "--force", worktree_path]) {
            Ok(_) => break,
            Err(e) if e.contains("is not a working tree") => {
                let _ = run_git(project_path, &["worktree", "prune"]);
                if std::fs::remove_dir_all(worktree_path).is_err() {
                    leftover_dir = Some(worktree_path.to_string());
                }
                break;
            }
            Err(e) if e.contains("Directory not found") || e.contains("not a valid") => {
                return Err(format!("Worktree path invalid: {}", e));
            }
            Err(_) if attempts < MAX_ATTEMPTS - 1 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(300 * attempts as u64));
            }
            Err(_) => {
                let _ = run_git(project_path, &["worktree", "prune"]);
                leftover_dir = Some(worktree_path.to_string());
                break;
            }
        }
    }

    let preserved = if run_git(project_path, &["branch", "-d", &checked]).is_err() {
        Some(checked)
    } else {
        None
    };

    Ok(WorktreeDeleteResult {
        preserved_branch: preserved,
        leftover_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugifies_names_cleanly() {
        assert_eq!(slugify("Feat: Add Login!"), "feat-add-login");
        assert_eq!(slugify("   "), "worktree");
    }

    #[test]
    fn parses_porcelain_skipping_main_and_detached() {
        let porcelain = "\
worktree /repo
HEAD 1111
branch refs/heads/main

worktree /wt/feat-a
HEAD 2222
branch refs/heads/connexio/feat-a

worktree /wt/detached
HEAD 3333
detached
";
        let entries = parse_worktree_list(porcelain, "main");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].branch, "connexio/feat-a");
        assert_eq!(entries[0].name, "feat-a");
    }
}
