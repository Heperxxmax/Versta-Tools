use crate::profiles::{Profile, Variables};
use portable_pty::CommandBuilder;
use std::path::Path;

#[cfg(windows)]
pub type StartupFiles = ();
#[cfg(unix)]
pub type StartupFiles = Option<tempfile::TempDir>;

#[cfg(windows)]
pub fn configure(
    command: &mut CommandBuilder,
    profile: &Profile,
    _environment: &Variables,
    helper: &Path,
) -> std::io::Result<StartupFiles> {
    match profile.id.as_str() {
        "pwsh" | "powershell" => {
            command.env("VERSTA_TERMINAL_HELPER", helper.join("versta.exe"));
            command.args(["-NoExit", "-Command", include_str!("powershell-init.ps1")]);
        }
        "cmd" => command.args(["/K", "versta", "shell-init", "cmd"]),
        _ => {}
    }
    Ok(())
}

#[cfg(unix)]
pub fn configure(
    command: &mut CommandBuilder,
    profile: &Profile,
    environment: &Variables,
    helper: &Path,
) -> std::io::Result<StartupFiles> {
    command.env("VERSTA_TERMINAL_HELPER", helper.join("versta"));
    let shell = profile
        .executable
        .file_name()
        .and_then(std::ffi::OsStr::to_str);
    match shell {
        Some("zsh") => {
            let startup = tempfile::Builder::new().prefix("versta-zsh-").tempdir()?;
            for name in [".zshenv", ".zprofile", ".zshrc", ".zlogin"] {
                let script = include_str!("zsh-startup.zsh").replace("@STARTUP_FILE@", name);
                std::fs::write(startup.path().join(name), script)?;
            }
            if let Some(zdotdir) = crate::profiles::value(environment, "ZDOTDIR") {
                command.env("VERSTA_USER_ZDOTDIR", zdotdir);
            } else {
                command.env_remove("VERSTA_USER_ZDOTDIR");
            }
            command.env("VERSTA_ZSH_STARTUP", startup.path());
            command.env("ZDOTDIR", startup.path());
            Ok(Some(startup))
        }
        Some("bash") => {
            // Bash imports functions before its normal startup files, so user
            // functions and aliases can take precedence without losing login mode.
            for name in ["python", "python3", "node", "go", "cargo"] {
                let variable = format!("BASH_FUNC_{name}%%");
                if crate::profiles::value(environment, &variable).is_none() {
                    command.env(
                        variable,
                        format!(
                            r#"() {{ if [[ $- == *i* && $# -gt 0 && -t 0 && -t 2 ]]; then command "$VERSTA_TERMINAL_HELPER" run {name} "$@"; else command {name} "$@"; fi; }}"#
                        ),
                    );
                }
            }
            Ok(None)
        }
        Some("fish") => {
            command.args([
                "-C",
                "command \"$VERSTA_TERMINAL_HELPER\" shell-init fish | source",
            ]);
            Ok(None)
        }
        _ => Ok(None),
    }
}
