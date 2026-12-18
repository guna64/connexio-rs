use serde::Serialize;
use std::fs;
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub is_repo: bool,
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    pub modified: u32,
    pub staged: u32,
    pub untracked: u32,
    pub conflicted: u32,
    pub stashes: u32,
    pub last_commit: String,
    pub last_commit_time: String,
    pub remote_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub index_status: String,
    pub work_tree_status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffHunk {
    pub header: String,
    pub lines: Vec<GitDiffLine>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffLine {
    #[serde(rename = "type")]
    pub line_type: String,
    pub content: String,
    pub old_line_no: Option<u32>,
    pub new_line_no: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffResult {
    pub file: String,
    pub hunks: Vec<GitDiffHunk>,
    pub is_binary: bool,
    pub language: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitActionResult {
    pub success: bool,
    pub message: String,
    pub output: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitEntry {
    pub short_hash: String,
    pub hash: String,
    pub author: String,
    pub relative_time: String,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranchEntry {
    pub name: String,
    pub current: bool,
    pub remote: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStashEntry {
    pub index: u32,
    pub message: String,
}

pub(crate) fn git_command(cwd: &str) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn run_git(cwd: &str, args: &[&str]) -> Option<String> {
    git_command(cwd)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn run_git_raw(cwd: &str, args: &[&str]) -> Option<String> {
    git_command(cwd)
        .args(args)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
}

fn make_action_result(cwd: &str, args: &[&str]) -> GitActionResult {
    match git_command(cwd).args(args).output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            if output.status.success() {
                GitActionResult {
                    success: true,
                    message: if stdout.trim().is_empty() {
                        stderr.trim().to_string()
                    } else {
                        stdout.trim().to_string()
                    },
                    output: Some(stdout),
                }
            } else {
                GitActionResult {
                    success: false,
                    message: stderr.trim().to_string(),
                    output: Some(stderr),
                }
            }
        }
        Err(e) => GitActionResult {
            success: false,
            message: format!("Failed to run git: {}", e),
            output: None,
        },
    }
}

pub fn status(project_path: &str) -> GitStatus {
    if !Path::new(project_path).join(".git").exists() {
        return GitStatus::default();
    }

    let branch = run_git(project_path, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();

    let (ahead, behind) = run_git(
        project_path,
        &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
    )
    .map(|s| {
        let parts: Vec<&str> = s.split_whitespace().collect();
        let a = parts.first().and_then(|v| v.parse().ok()).unwrap_or(0);
        let b = parts.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        (a, b)
    })
    .unwrap_or((0, 0));

    let status_output = run_git(project_path, &["status", "--porcelain=v1"]).unwrap_or_default();

    let mut modified = 0u32;
    let mut staged = 0u32;
    let mut untracked = 0u32;
    let mut conflicted = 0u32;

    for line in status_output.lines() {
        if line.len() < 2 {
            continue;
        }
        let x = line.chars().next().unwrap_or(' ');
        let y = line.chars().nth(1).unwrap_or(' ');

        if x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D') {
            conflicted += 1;
        } else if x == '?' && y == '?' {
            untracked += 1;
        } else {
            if x != ' ' && x != '?' {
                staged += 1;
            }
            if y != ' ' && y != '?' {
                modified += 1;
            }
        }
    }

    let stashes = run_git(project_path, &["stash", "list"])
        .map(|s| {
            if s.is_empty() {
                0
            } else {
                s.lines().count() as u32
            }
        })
        .unwrap_or(0);

    let last_commit = run_git(project_path, &["log", "-1", "--format=%s"]).unwrap_or_default();
    let last_commit_time =
        run_git(project_path, &["log", "-1", "--format=%cr"]).unwrap_or_default();
    let remote_url = run_git(project_path, &["remote", "get-url", "origin"]).unwrap_or_default();

    GitStatus {
        is_repo: true,
        branch,
        ahead,
        behind,
        modified,
        staged,
        untracked,
        conflicted,
        stashes,
        last_commit,
        last_commit_time,
        remote_url,
    }
}

pub fn changed_files(project_path: &str) -> Vec<GitChangedFile> {
    let output = run_git(project_path, &["status", "--porcelain=v1"]).unwrap_or_default();
    let mut files = Vec::new();

    for line in output.lines() {
        if line.len() < 4 {
            continue;
        }
        let x = &line[0..1];
        let y = &line[1..2];
        let path_part = &line[3..];

        let (path, old_path) = if path_part.contains(" -> ") {
            let parts: Vec<&str> = path_part.splitn(2, " -> ").collect();
            (parts[1].to_string(), Some(parts[0].to_string()))
        } else {
            (path_part.to_string(), None)
        };

        files.push(GitChangedFile {
            path,
            old_path,
            index_status: x.to_string(),
            work_tree_status: y.to_string(),
        });
    }
    files
}

pub fn parse_diff(raw: &str, file: &str) -> GitDiffResult {
    let mut hunks = Vec::new();
    let mut current_hunk: Option<GitDiffHunk> = None;
    let mut old_line: u32 = 0;
    let mut new_line: u32 = 0;

    for line in raw.lines() {
        if line.starts_with("@@") {
            if let Some(hunk) = current_hunk.take() {
                hunks.push(hunk);
            }
            let parts: Vec<&str> = line.splitn(4, ' ').collect();
            if parts.len() >= 3 {
                let new_part = parts[2].trim_start_matches('+');
                let nums: Vec<&str> = new_part.split(',').collect();
                new_line = nums[0].parse().unwrap_or(1);
                let old_part = parts[1].trim_start_matches('-');
                let old_nums: Vec<&str> = old_part.split(',').collect();
                old_line = old_nums[0].parse().unwrap_or(1);
            }
            current_hunk = Some(GitDiffHunk {
                header: line.to_string(),
                lines: Vec::new(),
            });
        } else if let Some(ref mut hunk) = current_hunk {
            if let Some(stripped) = line.strip_prefix('+') {
                hunk.lines.push(GitDiffLine {
                    line_type: "add".to_string(),
                    content: stripped.to_string(),
                    old_line_no: None,
                    new_line_no: Some(new_line),
                });
                new_line += 1;
            } else if let Some(stripped) = line.strip_prefix('-') {
                hunk.lines.push(GitDiffLine {
                    line_type: "remove".to_string(),
                    content: stripped.to_string(),
                    old_line_no: Some(old_line),
                    new_line_no: None,
                });
                old_line += 1;
            } else if line.starts_with(' ') || line.is_empty() {
                let content = if line.is_empty() { "" } else { &line[1..] };
                hunk.lines.push(GitDiffLine {
                    line_type: "context".to_string(),
                    content: content.to_string(),
                    old_line_no: Some(old_line),
                    new_line_no: Some(new_line),
                });
                old_line += 1;
                new_line += 1;
            }
        }
    }
    if let Some(hunk) = current_hunk {
        hunks.push(hunk);
    }

    let is_binary = raw.contains("Binary files") || raw.contains("GIT binary patch");
    let language = detect_language(file);

    GitDiffResult {
        file: file.to_string(),
        hunks,
        is_binary,
        language,
    }
}

pub fn detect_language(file: &str) -> Option<String> {
    let ext = file.rsplit('.').next()?;
    let lang = match ext {
        "ts" | "tsx" => "typescript",
        "js" | "jsx" => "javascript",
        "rs" => "rust",
        "py" => "python",
        "go" => "go",
        "java" => "java",
        "css" => "css",
        "html" => "html",
        "json" => "json",
        "md" => "markdown",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "sh" | "bash" => "bash",
        "sql" => "sql",
        "php" => "php",
        "c" | "h" | "cpp" | "hpp" => "cpp",
        _ => return None,
    };
    Some(lang.to_string())
}

pub fn diff(project_path: &str, file_path: &str, staged: bool) -> GitDiffResult {
    let args = if staged {
        vec!["diff", "--cached", "--", file_path]
    } else {
        vec!["diff", "--", file_path]
    };
    let raw = run_git_raw(project_path, &args).unwrap_or_default();
    parse_diff(&raw, file_path)
}

pub fn diff_untracked(project_path: &str, file_path: &str) -> GitDiffResult {
    let full_path = Path::new(project_path).join(file_path);
    let content = fs::read_to_string(&full_path).unwrap_or_default();
    let mut lines = Vec::new();
    for (i, line) in content.lines().enumerate() {
        lines.push(GitDiffLine {
            line_type: "add".to_string(),
            content: line.to_string(),
            old_line_no: None,
            new_line_no: Some(i as u32 + 1),
        });
    }
    let language = detect_language(file_path);
    GitDiffResult {
        file: file_path.to_string(),
        hunks: vec![GitDiffHunk {
            header: format!("@@ -0,0 +1,{} @@", lines.len()),
            lines,
        }],
        is_binary: false,
        language,
    }
}

pub fn stage(project_path: &str, file_path: &str) -> Result<(), String> {
    run_git(project_path, &["add", file_path])
        .map(|_| ())
        .ok_or_else(|| "Failed to stage file".to_string())
}

pub fn stage_all(project_path: &str) -> Result<(), String> {
    run_git(project_path, &["add", "-A"])
        .map(|_| ())
        .ok_or_else(|| "Failed to stage all".to_string())
}

pub fn unstage(project_path: &str, file_path: &str) -> Result<(), String> {
    run_git(project_path, &["restore", "--staged", file_path])
        .map(|_| ())
        .ok_or_else(|| "Failed to unstage file".to_string())
}

pub fn unstage_all(project_path: &str) -> Result<(), String> {
    run_git(project_path, &["reset", "HEAD"])
        .map(|_| ())
        .ok_or_else(|| "Failed to unstage all".to_string())
}

pub fn discard(project_path: &str, file_path: &str) -> Result<(), String> {
    run_git(project_path, &["checkout", "--", file_path])
        .map(|_| ())
        .ok_or_else(|| "Failed to discard changes".to_string())
}

pub fn commit(project_path: &str, message: &str) -> GitActionResult {
    make_action_result(project_path, &["commit", "-m", message])
}

pub fn push(project_path: &str) -> GitActionResult {
    make_action_result(project_path, &["push"])
}

pub fn pull(project_path: &str) -> GitActionResult {
    make_action_result(project_path, &["pull"])
}

pub fn fetch(project_path: &str) -> GitActionResult {
    make_action_result(project_path, &["fetch"])
}

pub fn history(project_path: &str, limit: u32) -> Vec<GitCommitEntry> {
    let limit_str = format!("-{}", limit);
    let output = run_git(
        project_path,
        &["log", &limit_str, "--format=%h|%H|%an|%cr|%s"],
    )
    .unwrap_or_default();

    output
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.splitn(5, '|').collect();
            if parts.len() == 5 {
                Some(GitCommitEntry {
                    short_hash: parts[0].to_string(),
                    hash: parts[1].to_string(),
                    author: parts[2].to_string(),
                    relative_time: parts[3].to_string(),
                    subject: parts[4].to_string(),
                })
            } else {
                None
            }
        })
        .collect()
}

pub fn branches(project_path: &str) -> Vec<GitBranchEntry> {
    let output = run_git(
        project_path,
        &[
            "branch",
            "-a",
            "--format=%(HEAD)|%(refname:short)|%(refname:rstrip=-3)",
        ],
    )
    .unwrap_or_default();

    output
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.splitn(3, '|').collect();
            if parts.len() >= 2 {
                let current = parts[0] == "*";
                let name = parts[1].to_string();
                let remote = name.starts_with("remotes/") || name.starts_with("origin/");
                Some(GitBranchEntry {
                    name,
                    current,
                    remote,
                })
            } else {
                None
            }
        })
        .collect()
}

pub fn checkout(project_path: &str, branch: &str) -> GitActionResult {
    make_action_result(project_path, &["checkout", branch])
}

pub fn create_branch(project_path: &str, branch_name: &str) -> GitActionResult {
    make_action_result(project_path, &["checkout", "-b", branch_name])
}

pub fn publish_branch(project_path: &str) -> GitActionResult {
    let branch = run_git(project_path, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    make_action_result(project_path, &["push", "-u", "origin", &branch])
}

pub fn stash_list(project_path: &str) -> Vec<GitStashEntry> {
    let output = run_git(project_path, &["stash", "list", "--format=%gd|%gs"]).unwrap_or_default();
    output
        .lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let parts: Vec<&str> = line.splitn(2, '|').collect();
            if parts.len() == 2 {
                Some(GitStashEntry {
                    index: i as u32,
                    message: parts[1].to_string(),
                })
            } else {
                None
            }
        })
        .collect()
}

pub fn stash_save(project_path: &str, message: Option<&str>) -> GitActionResult {
    match message {
        Some(msg) if !msg.trim().is_empty() => {
            make_action_result(project_path, &["stash", "push", "-m", msg])
        }
        _ => make_action_result(project_path, &["stash", "push"]),
    }
}

pub fn stash_pop(project_path: &str, index: u32) -> GitActionResult {
    let stash_ref = format!("stash@{{{}}}", index);
    make_action_result(project_path, &["stash", "pop", &stash_ref])
}

pub fn stash_apply(project_path: &str, index: u32) -> GitActionResult {
    let stash_ref = format!("stash@{{{}}}", index);
    make_action_result(project_path, &["stash", "apply", &stash_ref])
}

pub fn stash_drop(project_path: &str, index: u32) -> GitActionResult {
    let stash_ref = format!("stash@{{{}}}", index);
    make_action_result(project_path, &["stash", "drop", &stash_ref])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unified_diff_hunks() {
        let raw = "\
diff --git a/foo.rs b/foo.rs
--- a/foo.rs
+++ b/foo.rs
@@ -1,3 +1,3 @@
 fn main() {
-    println!(\"old\");
+    println!(\"new\");
 }
";
        let diff = parse_diff(raw, "foo.rs");
        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.hunks[0].lines.len(), 4);
        assert_eq!(diff.hunks[0].lines[1].line_type, "remove");
        assert_eq!(diff.hunks[0].lines[2].line_type, "add");
        assert_eq!(diff.language.as_deref(), Some("rust"));
    }
}
