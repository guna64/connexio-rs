# connexio-rs

Pure Rust native desktop rewrite of [Connexio](https://github.com/yandanp/Connexio) — zero Node.js, zero TypeScript, zero WebView/Tauri. Built with `eframe`/`egui`, `portable-pty`, `vt100`, and `ssh2`.

## Features Ported to Native Rust

- **Project Workspaces**: Grouped projects, search filter, add/edit/delete/reorder, persistent workspace tabs (`projects.json`, `workspace.json`).
- **Native Multi-Tab Terminal Emulator**: `portable-pty` + `vt100` ANSI/256-color/TrueColor renderer, scrollback, inline find (`Ctrl+Shift+F`), copy (`Ctrl+Shift+C`), paste, dynamic resize, shell auto-detection (PowerShell 7, Windows PowerShell, CMD, Git Bash, WSL, Bash/Zsh/Fish).
- **File Explorer & Built-in Code Editor**: Expandable file tree, create/delete files & folders, project-wide search in files, line-numbered code editor with `Ctrl+S` save.
- **Git Integration**: Live status, staged/unstaged/untracked lists, inline stage/unstage/discard, colored unified diff viewer tab, commit/push/pull/fetch, branches, history, and stashes.
- **Git Worktree Manager**: List, create, preview diff stats, open worktree as project, and branch-confirmed safe delete.
- **SSH & SFTP Manager**: Project & global SSH hosts, Windows Credential Manager secrets (`keyring`), connection testing with host fingerprint trust, native SSH PTY terminal tabs (`ssh2`), and SFTP file browser (browse/upload/download/mkdir/delete).
- **Task Runner & Pinned Commands**: Auto-detect scripts from `package.json`, `Cargo.toml`, `Makefile`, `pyproject.toml` + per-project pinned commands.
- **Notifications, Themes, Discord RPC & Network Tools**: Local TCP hook listener (`CONNEXIO_NOTIFICATION_PORT`), 3 built-in themes (Connexio Dark, Connexio Light, Midnight Ocean), Discord Rich Presence, Tailscale IP detection, and Wake-on-LAN sender.

## Build & Run

```powershell
cd D:\CODING\Connex\connexio-rs
# If using the x86_64-pc-windows-gnu toolchain without MinGW in PATH:
$env:PATH = "C:\msys64\mingw64\bin;$env:PATH"
cargo test
cargo build --release
.\target\release\connexio-rs.exe
```

Or run the included helper script:

```powershell
.\build.ps1
```
