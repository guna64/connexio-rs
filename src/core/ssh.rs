use crate::core::storage::{read_json_or_default, write_json, AppPaths};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use ssh2::Session;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const KEYRING_SERVICE: &str = "connexio.ssh";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHConnection {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_method: SSHAuthMethod,
    pub private_key_path: Option<String>,
    pub color: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub startup_commands: Vec<String>,
    #[serde(default)]
    pub keep_alive_secs: Option<u16>,
}

impl SSHConnection {
    pub fn new(name: String, host: String, port: u16, username: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            host,
            port,
            username,
            auth_method: SSHAuthMethod::Password,
            private_key_path: None,
            color: None,
            folder: None,
            tags: vec![],
            notes: None,
            startup_commands: vec![],
            keep_alive_secs: Some(30),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SSHAuthMethod {
    Password,
    Key,
    Agent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHConnectionTestResult {
    pub success: bool,
    pub message: String,
    pub fingerprint_sha256: Option<String>,
    pub authenticated: bool,
    pub host_trust: SSHHostTrustStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SSHKnownHost {
    pub host: String,
    pub port: u16,
    pub fingerprint_sha256: String,
    pub trusted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SSHHostTrustStatus {
    Unknown,
    Trusted,
    Changed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SFTPEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub modified_time: Option<u64>,
}

// ─── Storage ─────────────────────────────────────────────────────────────────

pub fn list_project(paths: &AppPaths, project_id: &str) -> Vec<SSHConnection> {
    read_json_or_default(&paths.subdir_file("ssh", &format!("{}.json", project_id)))
}

pub fn save_project(
    paths: &AppPaths,
    project_id: &str,
    connections: &[SSHConnection],
) -> Result<(), String> {
    write_json(
        &paths.subdir_file("ssh", &format!("{}.json", project_id)),
        &connections,
    )
}

pub fn list_global(paths: &AppPaths) -> Vec<SSHConnection> {
    read_json_or_default(&paths.file("ssh_global.json"))
}

pub fn save_global(paths: &AppPaths, connections: &[SSHConnection]) -> Result<(), String> {
    write_json(&paths.file("ssh_global.json"), &connections)
}

pub fn load_known_hosts(paths: &AppPaths) -> Vec<SSHKnownHost> {
    read_json_or_default(&paths.file("ssh_known_hosts.json"))
}

pub fn save_known_hosts(paths: &AppPaths, hosts: &[SSHKnownHost]) -> Result<(), String> {
    write_json(&paths.file("ssh_known_hosts.json"), &hosts)
}

pub fn trust_host(
    paths: &AppPaths,
    host: String,
    port: u16,
    fingerprint_sha256: String,
) -> Result<(), String> {
    let mut known_hosts = load_known_hosts(paths);
    known_hosts.retain(|entry| !(entry.host == host && entry.port == port));
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string();
    known_hosts.push(SSHKnownHost {
        host,
        port,
        fingerprint_sha256,
        trusted_at: ts,
    });
    save_known_hosts(paths, &known_hosts)
}

pub fn forget_host(paths: &AppPaths, host: &str, port: u16) -> Result<(), String> {
    let mut known_hosts = load_known_hosts(paths);
    known_hosts.retain(|entry| !(entry.host == host && entry.port == port));
    save_known_hosts(paths, &known_hosts)
}

// ─── Keyring Secrets ─────────────────────────────────────────────────────────

pub fn secret_set(key: &str, value: &str) -> Result<(), String> {
    Entry::new(KEYRING_SERVICE, key)
        .map_err(|err| format!("Failed to open keychain entry: {}", err))?
        .set_password(value)
        .map_err(|err| format!("Failed to save secret: {}", err))
}

pub fn secret_get(key: &str) -> Result<Option<String>, String> {
    match Entry::new(KEYRING_SERVICE, key)
        .map_err(|err| format!("Failed to open keychain entry: {}", err))?
        .get_password()
    {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(format!("Failed to read secret: {}", err)),
    }
}

pub fn secret_delete(key: &str) -> Result<(), String> {
    match Entry::new(KEYRING_SERVICE, key)
        .map_err(|err| format!("Failed to open keychain entry: {}", err))?
        .delete_credential()
    {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(format!("Failed to delete secret: {}", err)),
    }
}

// ─── Command Builder ─────────────────────────────────────────────────────────

fn shell_quote(value: &str) -> String {
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ':' | '@' | '\\'))
    {
        return value.to_string();
    }
    #[cfg(target_os = "windows")]
    {
        format!("\"{}\"", value.replace('"', "\\\""))
    }
    #[cfg(not(target_os = "windows"))]
    {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

pub fn build_command(connection: &SSHConnection) -> String {
    let mut parts = vec!["ssh".to_string()];
    if connection.port != 22 {
        parts.push("-p".to_string());
        parts.push(connection.port.to_string());
    }
    if connection.auth_method == SSHAuthMethod::Key {
        if let Some(ref key_path) = connection.private_key_path {
            parts.push("-i".to_string());
            parts.push(shell_quote(key_path));
        }
    }
    if let Some(keep_alive_secs) = connection.keep_alive_secs {
        parts.push("-o".to_string());
        parts.push(format!("ServerAliveInterval={}", keep_alive_secs));
    }
    parts.push(format!(
        "{}@{}",
        shell_quote(&connection.username),
        shell_quote(&connection.host)
    ));
    let mut command = parts.join(" ");
    for startup in connection
        .startup_commands
        .iter()
        .filter(|c| !c.trim().is_empty())
    {
        command.push_str(" && ");
        command.push_str(startup.trim());
    }
    command
}

// ─── Session & Testing ───────────────────────────────────────────────────────

fn host_fingerprint(session: &Session) -> Option<String> {
    let (hash, _) = session.host_key()?;
    Some(
        hash.iter()
            .map(|b| format!("{:02x}", b))
            .collect::<Vec<_>>()
            .join(":"),
    )
}

fn host_trust_status(
    paths: &AppPaths,
    host: &str,
    port: u16,
    fingerprint: Option<&str>,
) -> SSHHostTrustStatus {
    let Some(fingerprint) = fingerprint else {
        return SSHHostTrustStatus::Unknown;
    };
    let known = load_known_hosts(paths);
    match known.iter().find(|e| e.host == host && e.port == port) {
        Some(e) if e.fingerprint_sha256 == fingerprint => SSHHostTrustStatus::Trusted,
        Some(_) => SSHHostTrustStatus::Changed,
        None => SSHHostTrustStatus::Unknown,
    }
}

pub fn connect_session(
    connection: &SSHConnection,
    password: Option<&str>,
) -> Result<Session, String> {
    let address = format!("{}:{}", connection.host, connection.port);
    let socket_addr = address
        .to_socket_addrs()
        .map_err(|e| format!("Failed to resolve {}: {}", address, e))?
        .next()
        .ok_or_else(|| format!("No addresses found for {}", address))?;

    let tcp = TcpStream::connect_timeout(&socket_addr, Duration::from_secs(10))
        .map_err(|e| format!("Failed to connect to {}: {}", address, e))?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(15)));

    let mut session = Session::new().map_err(|e| format!("Failed to create SSH session: {}", e))?;
    session.set_timeout(15_000);
    session.set_tcp_stream(tcp);
    session
        .handshake()
        .map_err(|e| format!("SSH handshake failed: {}", e))?;

    authenticate(&session, connection, password)?;
    if !session.authenticated() {
        return Err("Authentication did not complete".to_string());
    }
    Ok(session)
}

fn authenticate(
    session: &Session,
    connection: &SSHConnection,
    password: Option<&str>,
) -> Result<(), String> {
    match connection.auth_method {
        SSHAuthMethod::Password => {
            let pw = password
                .filter(|p| !p.is_empty())
                .ok_or_else(|| "Password is required".to_string())?;
            session
                .userauth_password(&connection.username, pw)
                .map_err(|e| format!("Password authentication failed: {}", e))
        }
        SSHAuthMethod::Key => {
            let key_path = connection
                .private_key_path
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .ok_or_else(|| "Private key path is required".to_string())?;
            session
                .userauth_pubkey_file(&connection.username, None, Path::new(key_path), password)
                .map_err(|e| format!("Private key authentication failed: {}", e))
        }
        SSHAuthMethod::Agent => {
            let mut agent = session
                .agent()
                .map_err(|e| format!("Failed to open SSH agent: {}", e))?;
            agent
                .connect()
                .map_err(|e| format!("Failed to connect to SSH agent: {}", e))?;
            agent
                .list_identities()
                .map_err(|e| format!("Failed to list SSH agent identities: {}", e))?;
            let identities = agent
                .identities()
                .map_err(|e| format!("Failed to read SSH agent identities: {}", e))?;
            let mut last_err = None;
            for identity in identities {
                match agent.userauth(&connection.username, &identity) {
                    Ok(()) if session.authenticated() => return Ok(()),
                    Ok(()) => {}
                    Err(e) => last_err = Some(e),
                }
            }
            Err(match last_err {
                Some(e) => format!("SSH agent authentication failed: {}", e),
                None => "SSH agent authentication failed: no usable identities".to_string(),
            })
        }
    }
}

pub fn test_connection(
    paths: &AppPaths,
    connection: &SSHConnection,
    password: Option<&str>,
) -> SSHConnectionTestResult {
    let address = format!("{}:{}", connection.host, connection.port);
    let socket_addr = match address.to_socket_addrs().ok().and_then(|mut it| it.next()) {
        Some(a) => a,
        None => {
            return SSHConnectionTestResult {
                success: false,
                message: format!("Failed to resolve {}", address),
                fingerprint_sha256: None,
                authenticated: false,
                host_trust: SSHHostTrustStatus::Unknown,
            };
        }
    };
    let tcp = match TcpStream::connect_timeout(&socket_addr, Duration::from_secs(10)) {
        Ok(t) => t,
        Err(e) => {
            return SSHConnectionTestResult {
                success: false,
                message: format!("Failed to connect to {}: {}", address, e),
                fingerprint_sha256: None,
                authenticated: false,
                host_trust: SSHHostTrustStatus::Unknown,
            };
        }
    };
    let mut session = match Session::new() {
        Ok(s) => s,
        Err(e) => {
            return SSHConnectionTestResult {
                success: false,
                message: format!("Failed to create SSH session: {}", e),
                fingerprint_sha256: None,
                authenticated: false,
                host_trust: SSHHostTrustStatus::Unknown,
            };
        }
    };
    session.set_timeout(15_000);
    session.set_tcp_stream(tcp);
    if let Err(e) = session.handshake() {
        return SSHConnectionTestResult {
            success: false,
            message: format!("SSH handshake failed: {}", e),
            fingerprint_sha256: host_fingerprint(&session),
            authenticated: false,
            host_trust: SSHHostTrustStatus::Unknown,
        };
    }

    let fp = host_fingerprint(&session);
    let trust = host_trust_status(paths, &connection.host, connection.port, fp.as_deref());
    match authenticate(&session, connection, password) {
        Ok(()) if session.authenticated() => SSHConnectionTestResult {
            success: true,
            message: "Connection successful".to_string(),
            fingerprint_sha256: fp,
            authenticated: true,
            host_trust: trust,
        },
        Ok(()) => SSHConnectionTestResult {
            success: false,
            message: "Authentication did not complete".to_string(),
            fingerprint_sha256: fp,
            authenticated: false,
            host_trust: trust,
        },
        Err(msg) => SSHConnectionTestResult {
            success: false,
            message: msg,
            fingerprint_sha256: fp,
            authenticated: false,
            host_trust: trust,
        },
    }
}

// ─── SFTP Operations ─────────────────────────────────────────────────────────

pub fn sftp_list(
    connection: &SSHConnection,
    path: &str,
    password: Option<&str>,
) -> Result<Vec<SFTPEntry>, String> {
    let session = connect_session(connection, password)?;
    let sftp = session
        .sftp()
        .map_err(|e| format!("Failed to open SFTP session: {}", e))?;
    let entries = sftp
        .readdir(Path::new(path))
        .map_err(|e| format!("Failed to list remote directory: {}", e))?;

    let mut result = entries
        .into_iter()
        .filter_map(|(entry_path, stat)| {
            let name = entry_path.file_name()?.to_string_lossy().to_string();
            if name == "." || name == ".." {
                return None;
            }
            let full_path = if path.ends_with('/') {
                format!("{}{}", path, name)
            } else {
                format!("{}/{}", path, name)
            };
            Some(SFTPEntry {
                name,
                path: full_path,
                is_dir: stat.is_dir(),
                size: stat.size,
                modified_time: stat.mtime,
            })
        })
        .collect::<Vec<_>>();
    result.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(result)
}

pub fn sftp_read(
    connection: &SSHConnection,
    path: &str,
    password: Option<&str>,
) -> Result<String, String> {
    let session = connect_session(connection, password)?;
    let sftp = session
        .sftp()
        .map_err(|e| format!("Failed to open SFTP session: {}", e))?;
    let mut file = sftp
        .open(Path::new(path))
        .map_err(|e| format!("Failed to open remote file: {}", e))?;
    let mut content = String::new();
    file.read_to_string(&mut content)
        .map_err(|e| format!("Failed to read remote file as UTF-8: {}", e))?;
    Ok(content)
}

pub fn sftp_write(
    connection: &SSHConnection,
    path: &str,
    content: &str,
    password: Option<&str>,
) -> Result<(), String> {
    let session = connect_session(connection, password)?;
    let sftp = session
        .sftp()
        .map_err(|e| format!("Failed to open SFTP session: {}", e))?;
    let mut file = sftp
        .create(Path::new(path))
        .map_err(|e| format!("Failed to create remote file: {}", e))?;
    file.write_all(content.as_bytes())
        .map_err(|e| format!("Failed to write remote file: {}", e))
}

pub fn sftp_download(
    connection: &SSHConnection,
    remote_path: &str,
    local_path: &PathBuf,
    password: Option<&str>,
) -> Result<(), String> {
    let session = connect_session(connection, password)?;
    let sftp = session
        .sftp()
        .map_err(|e| format!("Failed to open SFTP session: {}", e))?;
    let mut remote = sftp
        .open(Path::new(remote_path))
        .map_err(|e| format!("Failed to open remote file: {}", e))?;
    let mut local = fs::File::create(local_path)
        .map_err(|e| format!("Failed to create local file: {}", e))?;
    std::io::copy(&mut remote, &mut local)
        .map_err(|e| format!("Failed to download file: {}", e))?;
    Ok(())
}

pub fn sftp_upload(
    connection: &SSHConnection,
    local_path: &PathBuf,
    remote_path: &str,
    password: Option<&str>,
) -> Result<(), String> {
    const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;
    let metadata =
        fs::metadata(local_path).map_err(|e| format!("Failed to read local file info: {}", e))?;
    if metadata.len() > MAX_UPLOAD_BYTES {
        return Err("File too large (max 100 MB)".to_string());
    }
    let session = connect_session(connection, password)?;
    let sftp = session
        .sftp()
        .map_err(|e| format!("Failed to open SFTP session: {}", e))?;
    let mut local =
        fs::File::open(local_path).map_err(|e| format!("Failed to open local file: {}", e))?;
    let mut remote = sftp
        .create(Path::new(remote_path))
        .map_err(|e| format!("Failed to create remote file: {}", e))?;
    std::io::copy(&mut local, &mut remote)
        .map_err(|e| format!("Failed to upload file: {}", e))?;
    Ok(())
}

pub fn sftp_mkdir(
    connection: &SSHConnection,
    path: &str,
    password: Option<&str>,
) -> Result<(), String> {
    let session = connect_session(connection, password)?;
    let sftp = session
        .sftp()
        .map_err(|e| format!("Failed to open SFTP session: {}", e))?;
    sftp.mkdir(Path::new(path), 0o755)
        .map_err(|e| format!("Failed to create remote directory: {}", e))
}

pub fn sftp_delete(
    connection: &SSHConnection,
    path: &str,
    is_dir: bool,
    password: Option<&str>,
) -> Result<(), String> {
    let session = connect_session(connection, password)?;
    let sftp = session
        .sftp()
        .map_err(|e| format!("Failed to open SFTP session: {}", e))?;
    if is_dir {
        sftp.rmdir(Path::new(path))
            .map_err(|e| format!("Failed to remove remote directory: {}", e))
    } else {
        sftp.unlink(Path::new(path))
            .map_err(|e| format!("Failed to remove remote file: {}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_ssh_command_with_port_key_and_startup() {
        let mut conn = SSHConnection::new("Prod".into(), "10.0.0.5".into(), 2222, "root".into());
        conn.auth_method = SSHAuthMethod::Key;
        conn.private_key_path = Some("/keys/id_ed25519".into());
        conn.startup_commands = vec!["tmux attach".into()];
        let cmd = build_command(&conn);
        assert_eq!(
            cmd,
            "ssh -p 2222 -i /keys/id_ed25519 -o ServerAliveInterval=30 root@10.0.0.5 && tmux attach"
        );
    }
}
