use serde::Serialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub extension: Option<String>,
    pub size: Option<u64>,
    pub children: Option<Vec<FileEntry>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub file_path: String,
    pub line_number: usize,
    pub line_content: String,
}

const IGNORED: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    "build",
    ".next",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    ".mypy_cache",
    ".DS_Store",
    "Thumbs.db",
    ".idea",
    ".vscode",
];

const MAX_SEARCH_FILE_SIZE: u64 = 1024 * 1024;
const MAX_EDIT_FILE_SIZE: u64 = 5 * 1024 * 1024;

const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "ico", "svg", "webp", "mp3", "mp4", "wav", "avi", "mkv",
    "mov", "zip", "tar", "gz", "rar", "7z", "exe", "dll", "so", "dylib", "bin", "pdf", "doc",
    "docx", "xls", "xlsx", "woff", "woff2", "ttf", "otf", "eot", "lock", "map",
];

fn should_ignore(name: &str) -> bool {
    IGNORED.contains(&name)
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

fn is_binary_file(name: &str) -> bool {
    if let Some(ext) = name.rsplit('.').next() {
        BINARY_EXTENSIONS.contains(&ext.to_lowercase().as_str())
    } else {
        false
    }
}

pub fn list_dir(dir_path: &str) -> Result<Vec<FileEntry>, String> {
    let path = Path::new(dir_path);
    if !path.is_dir() {
        return Err(format!("Not a directory: {}", dir_path));
    }

    let mut entries = Vec::new();
    let read_dir = fs::read_dir(path).map_err(|e| format!("Failed to read dir: {}", e))?;

    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if should_ignore(&name) {
            continue;
        }
        let entry_path = entry.path();
        let metadata = entry.metadata().ok();
        let is_dir = metadata.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = if !is_dir {
            metadata.as_ref().map(|m| m.len())
        } else {
            None
        };
        let extension = if !is_dir {
            entry_path
                .extension()
                .map(|e| e.to_string_lossy().to_string())
        } else {
            None
        };

        entries.push(FileEntry {
            name: name.clone(),
            path: entry_path.to_string_lossy().to_string(),
            is_dir,
            is_hidden: is_hidden(&name),
            extension,
            size,
            children: None,
        });
    }

    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });

    Ok(entries)
}

pub fn read_file(file_path: &str) -> Result<String, String> {
    let path = Path::new(file_path);
    if !path.is_file() {
        return Err(format!("Not a file: {}", file_path));
    }
    let metadata = fs::metadata(path).map_err(|e| format!("Cannot read metadata: {}", e))?;
    if metadata.len() > MAX_EDIT_FILE_SIZE {
        return Err("File too large (>5MB)".to_string());
    }
    fs::read_to_string(path).map_err(|e| format!("Failed to read file: {}", e))
}

pub fn write_file(file_path: &str, content: &str) -> Result<(), String> {
    fs::write(file_path, content).map_err(|e| format!("Failed to write file: {}", e))
}

pub fn rename(old_path: &str, new_path: &str) -> Result<(), String> {
    fs::rename(old_path, new_path).map_err(|e| format!("Failed to rename: {}", e))
}

pub fn delete(target_path: &str) -> Result<(), String> {
    let path = Path::new(target_path);
    if path.is_dir() {
        fs::remove_dir_all(path).map_err(|e| format!("Failed to delete directory: {}", e))
    } else {
        fs::remove_file(path).map_err(|e| format!("Failed to delete file: {}", e))
    }
}

pub fn new_file(file_path: &str) -> Result<(), String> {
    let path = Path::new(file_path);
    if path.exists() {
        return Err("File already exists".to_string());
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(path, "").map_err(|e| format!("Failed to create file: {}", e))
}

pub fn new_folder(dir_path: &str) -> Result<(), String> {
    let path = Path::new(dir_path);
    if path.exists() {
        return Err("Directory already exists".to_string());
    }
    fs::create_dir_all(path).map_err(|e| format!("Failed to create directory: {}", e))
}

pub fn open_path(target_path: &str) -> Result<(), String> {
    opener::open(target_path).map_err(|e| format!("Failed to open path: {}", e))
}

pub fn search_in_files(
    project_path: &str,
    query: &str,
    case_sensitive: bool,
    max_results: usize,
) -> Vec<SearchResult> {
    if query.is_empty() {
        return vec![];
    }
    let query_lower = if !case_sensitive {
        query.to_lowercase()
    } else {
        String::new()
    };
    let mut results = Vec::new();
    search_dir(
        Path::new(project_path),
        query,
        &query_lower,
        case_sensitive,
        max_results,
        &mut results,
    );
    results
}

fn search_dir(
    dir: &Path,
    query: &str,
    query_lower: &str,
    case_sensitive: bool,
    max_results: usize,
    results: &mut Vec<SearchResult>,
) {
    if results.len() >= max_results {
        return;
    }

    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };

    for entry in entries.flatten() {
        if results.len() >= max_results {
            return;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if should_ignore(&name) || is_hidden(&name) {
            continue;
        }

        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };

        if file_type.is_dir() {
            search_dir(
                &path,
                query,
                query_lower,
                case_sensitive,
                max_results,
                results,
            );
        } else if file_type.is_file() && !is_binary_file(&name) {
            if entry.metadata().map(|m| m.len()).unwrap_or(0) > MAX_SEARCH_FILE_SIZE {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path) {
                for (idx, line) in content.lines().enumerate() {
                    if results.len() >= max_results {
                        return;
                    }
                    let matches = if case_sensitive {
                        line.contains(query)
                    } else {
                        line.to_lowercase().contains(query_lower)
                    };
                    if matches {
                        results.push(SearchResult {
                            file_path: path.to_string_lossy().to_string(),
                            line_number: idx + 1,
                            line_content: line.chars().take(300).collect(),
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn search_skips_ignored_and_finds_matches() {
        let dir = std::env::temp_dir().join(format!("connexio-rs-exp-{}", Uuid::new_v4()));
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        fs::write(dir.join("node_modules/skip.js"), "needle").unwrap();
        fs::write(dir.join("main.rs"), "fn main() {\n    // needle here\n}\n").unwrap();

        let hits = search_in_files(dir.to_str().unwrap(), "NEEDLE", false, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line_number, 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
