/// Detect the preferred default shell on the current platform.
pub fn default_shell() -> String {
    #[cfg(target_os = "windows")]
    {
        let pwsh7 = "C:\\Program Files\\PowerShell\\7\\pwsh.exe";
        if std::path::Path::new(pwsh7).exists() {
            return pwsh7.to_string();
        }
        let system_root =
            std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let wpsh = format!(
            "{}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
            system_root
        );
        if std::path::Path::new(&wpsh).exists() {
            return wpsh;
        }
        "powershell.exe".to_string()
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string())
    }
}
