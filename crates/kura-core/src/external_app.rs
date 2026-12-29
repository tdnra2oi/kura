use crate::model::FileEntry;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Supported external developer tools that Kura can launch for a file or folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalApp {
    Zed,
    Terminal,
    Explorer,
}

impl ExternalApp {
    /// Returns the human-readable application name used in labels and error messages.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Zed => "Zed",
            Self::Terminal => "Terminal",
            Self::Explorer => "Explorer",
        }
    }
}

/// Target file or directory passed to an external application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalAppTarget {
    path: PathBuf,
    is_dir: bool,
}

impl ExternalAppTarget {
    /// Targets a directory directly.
    pub fn directory(path: PathBuf) -> Self {
        Self { path, is_dir: true }
    }

    /// Targets a file directly.
    pub fn file(path: PathBuf) -> Self {
        Self {
            path,
            is_dir: false,
        }
    }

    /// Creates a target from a directory listing entry.
    pub fn from_entry(entry: &FileEntry) -> Self {
        Self {
            path: entry.path.clone(),
            is_dir: entry.is_dir,
        }
    }

    /// Returns the underlying filesystem path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns `true` when the target represents a directory.
    pub fn is_dir(&self) -> bool {
        self.is_dir
    }

    /// Resolves the working directory for launching a terminal.
    ///
    /// Directories open directly; files resolve to their parent directory.
    pub fn terminal_working_dir(&self) -> PathBuf {
        if self.is_dir {
            return self.path.clone();
        }
        self.path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(|| self.path.clone(), Path::to_path_buf)
    }
}

/// Structured failure returned when launching an external application fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalAppError {
    NotFound { app: ExternalApp, detail: String },
    SpawnFailed { app: ExternalApp, message: String },
}

impl ExternalAppError {
    /// Returns `true` when the target application executable could not be found.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound { .. })
    }
}

impl fmt::Display for ExternalAppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound { detail, .. } => write!(f, "{detail}"),
            Self::SpawnFailed { app, message } => {
                write!(f, "Failed to launch {}: {message}", app.display_name())
            }
        }
    }
}

impl std::error::Error for ExternalAppError {}

/// Classification of a resolved terminal executable for argument/window-flag selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    WindowsTerminal,
    ConsoleShell,
}

/// Resolved terminal binary and launch mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLaunchSpec {
    pub program: PathBuf,
    pub kind: TerminalKind,
}

/// Resolves the Zed executable from `PATH` first, then standard Windows install locations.
pub fn resolve_zed_executable<F>(
    path_env: Option<&OsStr>,
    local_app_data: Option<&Path>,
    exists: F,
) -> Option<PathBuf>
where
    F: Fn(&Path) -> bool,
{
    if let Some(found) = find_in_path(path_env, "zed.exe", &exists) {
        return Some(found);
    }

    if let Some(local_data) = local_app_data {
        let install_candidates = [
            local_data
                .join("Programs")
                .join("Zed")
                .join("bin")
                .join("zed.exe"),
            local_data.join("Programs").join("Zed").join("Zed.exe"),
            local_data.join("Programs").join("Zed").join("cli.exe"),
        ];
        for candidate in install_candidates {
            if exists(&candidate) {
                return Some(candidate);
            }
        }
    }

    None
}

/// Resolves available terminal executables in preference order (`wt.exe` → `pwsh.exe` →
/// `powershell.exe` → `cmd.exe`).
pub fn resolve_terminal_candidates<F>(
    path_env: Option<&OsStr>,
    exists: F,
) -> Vec<TerminalLaunchSpec>
where
    F: Fn(&Path) -> bool,
{
    let specs = [
        ("wt.exe", TerminalKind::WindowsTerminal),
        ("pwsh.exe", TerminalKind::ConsoleShell),
        ("powershell.exe", TerminalKind::ConsoleShell),
        ("cmd.exe", TerminalKind::ConsoleShell),
    ];

    let mut resolved = Vec::new();
    for (binary, kind) in specs {
        if let Some(program) = find_in_path(path_env, binary, &exists) {
            resolved.push(TerminalLaunchSpec { program, kind });
        }
    }
    resolved
}

/// Builds the single command-line argument passed to `explorer.exe`.
///
/// Directories are passed directly; files are prefixed with `/select,` as one argument
/// so Windows Explorer opens the containing folder and highlights the file even when
/// the path contains spaces.
pub fn build_explorer_arg(target: &ExternalAppTarget) -> OsString {
    if target.is_dir {
        target.path.as_os_str().to_os_string()
    } else {
        let mut arg = OsString::from("/select,");
        arg.push(&target.path);
        arg
    }
}

/// Launches `app` for `target` without blocking on the spawned process.
pub fn launch_external_app(
    app: ExternalApp,
    target: &ExternalAppTarget,
) -> Result<(), ExternalAppError> {
    match app {
        ExternalApp::Zed => launch_zed(target),
        ExternalApp::Terminal => launch_terminal(target),
        ExternalApp::Explorer => launch_explorer(target),
    }
}

fn find_in_path<F>(path_env: Option<&OsStr>, binary: &str, exists: &F) -> Option<PathBuf>
where
    F: Fn(&Path) -> bool,
{
    let path_env = path_env?;
    for dir in std::env::split_paths(path_env) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(binary);
        if exists(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn launch_zed(target: &ExternalAppTarget) -> Result<(), ExternalAppError> {
    let path_env = std::env::var_os("PATH");
    let local_app_data = dirs::data_local_dir();
    let Some(executable) = resolve_zed_executable(
        path_env.as_deref(),
        local_app_data.as_deref(),
        Path::is_file,
    ) else {
        return Err(ExternalAppError::NotFound {
            app: ExternalApp::Zed,
            detail: "Zed was not found. Make sure Zed is installed or available in PATH."
                .to_string(),
        });
    };

    let mut command = Command::new(&executable);
    command.arg(&target.path);
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);

    command
        .spawn()
        .map(|_| ())
        .map_err(|err| map_spawn_error(ExternalApp::Zed, &err))
}

fn launch_terminal(target: &ExternalAppTarget) -> Result<(), ExternalAppError> {
    let working_dir = target.terminal_working_dir();
    let path_env = std::env::var_os("PATH");
    let candidates = resolve_terminal_candidates(path_env.as_deref(), Path::is_file);
    if candidates.is_empty() {
        return Err(ExternalAppError::NotFound {
            app: ExternalApp::Terminal,
            detail: "No supported terminal was found in PATH.".to_string(),
        });
    }

    for spec in candidates {
        let mut command = Command::new(&spec.program);
        match spec.kind {
            TerminalKind::WindowsTerminal => {
                command.arg("-d").arg(&working_dir);
            }
            TerminalKind::ConsoleShell => {
                command.current_dir(&working_dir);
                #[cfg(windows)]
                command.creation_flags(CREATE_NEW_CONSOLE);
            }
        }

        match command.spawn() {
            Ok(_) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(map_spawn_error(ExternalApp::Terminal, &err)),
        }
    }

    Err(ExternalAppError::NotFound {
        app: ExternalApp::Terminal,
        detail: "No supported terminal was found in PATH.".to_string(),
    })
}

fn launch_explorer(target: &ExternalAppTarget) -> Result<(), ExternalAppError> {
    let arg = build_explorer_arg(target);
    Command::new("explorer.exe")
        .arg(arg)
        .spawn()
        .map(|_| ())
        .map_err(|err| map_spawn_error(ExternalApp::Explorer, &err))
}

fn map_spawn_error(app: ExternalApp, err: &io::Error) -> ExternalAppError {
    if err.kind() == io::ErrorKind::NotFound {
        ExternalAppError::NotFound {
            app,
            detail: format!("{} was not found.", app.display_name()),
        }
    } else {
        ExternalAppError::SpawnFailed {
            app,
            message: err.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join_path_env(dirs: &[&Path]) -> OsString {
        std::env::join_paths(dirs).expect("join paths")
    }

    #[test]
    fn terminal_working_dir_uses_directory_directly_and_parent_for_files() {
        let dir_target = ExternalAppTarget::directory(PathBuf::from("workspace/project"));
        assert_eq!(
            dir_target.terminal_working_dir(),
            PathBuf::from("workspace/project")
        );

        let file_target = ExternalAppTarget::file(PathBuf::from("workspace/project/main.rs"));
        assert_eq!(
            file_target.terminal_working_dir(),
            PathBuf::from("workspace/project")
        );
    }

    #[test]
    fn resolve_zed_prefers_path_over_local_app_data() {
        let bin_dir = Path::new("tools/bin");
        let local_data = Path::new("user/local");
        let path_env = join_path_env(&[bin_dir]);
        let path_zed = bin_dir.join("zed.exe");
        let install_zed = local_data
            .join("Programs")
            .join("Zed")
            .join("bin")
            .join("zed.exe");

        let resolved = resolve_zed_executable(Some(&path_env), Some(local_data), |candidate| {
            candidate == path_zed || candidate == install_zed
        });
        assert_eq!(resolved, Some(path_zed));
    }

    #[test]
    fn resolve_zed_falls_back_to_standard_local_app_data_locations() {
        let local_data = Path::new("user/local");
        let gui_zed = local_data.join("Programs").join("Zed").join("Zed.exe");

        let resolved =
            resolve_zed_executable(None, Some(local_data), |candidate| candidate == gui_zed);
        assert_eq!(resolved, Some(gui_zed));

        let missing = resolve_zed_executable(None, Some(local_data), |_| false);
        assert_eq!(missing, None);
    }

    #[test]
    fn resolve_terminal_candidates_orders_windows_terminal_before_console_shells() {
        let apps_dir = Path::new("user/windows_apps");
        let system_dir = Path::new("os/system32");
        let path_env = join_path_env(&[apps_dir, system_dir]);
        let wt = apps_dir.join("wt.exe");
        let powershell = system_dir.join("powershell.exe");
        let cmd = system_dir.join("cmd.exe");

        let resolved = resolve_terminal_candidates(Some(&path_env), |candidate| {
            candidate == wt || candidate == powershell || candidate == cmd
        });

        assert_eq!(
            resolved,
            vec![
                TerminalLaunchSpec {
                    program: wt,
                    kind: TerminalKind::WindowsTerminal,
                },
                TerminalLaunchSpec {
                    program: powershell,
                    kind: TerminalKind::ConsoleShell,
                },
                TerminalLaunchSpec {
                    program: cmd,
                    kind: TerminalKind::ConsoleShell,
                },
            ]
        );
    }

    #[test]
    fn build_explorer_arg_formats_directory_and_file_select_argument() {
        let dir_target = ExternalAppTarget::directory(PathBuf::from("work/my folder"));
        assert_eq!(
            build_explorer_arg(&dir_target),
            OsString::from("work/my folder")
        );

        let file_target = ExternalAppTarget::file(PathBuf::from("work/my folder/notes.txt"));
        assert_eq!(
            build_explorer_arg(&file_target),
            OsString::from("/select,work/my folder/notes.txt")
        );
    }
}
