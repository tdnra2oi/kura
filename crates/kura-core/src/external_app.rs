use crate::model::FileEntry;
use std::ffi::OsString;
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

/// Classification of a terminal executable for argument/window-flag selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    WindowsTerminal,
    ConsoleShell,
}

/// Terminal binary and launch mode in preference order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalLaunchSpec {
    pub program: &'static str,
    pub kind: TerminalKind,
}

/// Classification of a Zed executable for CLI flag support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZedBinaryKind {
    Cli,
    Gui,
}

/// Zed binary and CLI capability in launch preference order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZedLaunchSpec {
    pub program: PathBuf,
    pub kind: ZedBinaryKind,
}

/// Returns Zed executable candidates in launch preference order:
/// `zed.exe` via OS `PATH` first, then standard Windows installer locations
/// (CLI shims before the GUI binary so folder opens can pass `-n`).
pub fn zed_candidate_specs(local_app_data: Option<&Path>) -> Vec<ZedLaunchSpec> {
    let mut candidates = vec![ZedLaunchSpec {
        program: PathBuf::from("zed.exe"),
        kind: ZedBinaryKind::Cli,
    }];
    if let Some(local_data) = local_app_data {
        let zed_dir = local_data.join("Programs").join("Zed");
        candidates.push(ZedLaunchSpec {
            program: zed_dir.join("bin").join("zed.exe"),
            kind: ZedBinaryKind::Cli,
        });
        candidates.push(ZedLaunchSpec {
            program: zed_dir.join("cli.exe"),
            kind: ZedBinaryKind::Cli,
        });
        candidates.push(ZedLaunchSpec {
            program: zed_dir.join("Zed.exe"),
            kind: ZedBinaryKind::Gui,
        });
    }
    candidates
}

/// Builds command-line arguments for launching Zed.
///
/// Folders pass `-n` (`--new`) to CLI binaries so opening a folder while Zed is already
/// running creates a new workspace window, while files open in the existing Zed window.
pub fn build_zed_args(kind: ZedBinaryKind, target: &ExternalAppTarget) -> Vec<OsString> {
    if kind == ZedBinaryKind::Cli && target.is_dir {
        vec![OsString::from("-n"), target.path.as_os_str().to_os_string()]
    } else {
        vec![target.path.as_os_str().to_os_string()]
    }
}

/// Returns terminal executables in launch preference order (`wt.exe` → `pwsh.exe` →
/// `powershell.exe` → `cmd.exe`).
pub fn terminal_candidate_specs() -> &'static [TerminalLaunchSpec] {
    &[
        TerminalLaunchSpec {
            program: "wt.exe",
            kind: TerminalKind::WindowsTerminal,
        },
        TerminalLaunchSpec {
            program: "pwsh.exe",
            kind: TerminalKind::ConsoleShell,
        },
        TerminalLaunchSpec {
            program: "powershell.exe",
            kind: TerminalKind::ConsoleShell,
        },
        TerminalLaunchSpec {
            program: "cmd.exe",
            kind: TerminalKind::ConsoleShell,
        },
    ]
}

/// Builds the raw `/select,"<path>"` argument passed to `explorer.exe` when revealing a file.
///
/// Quoting only the path segment after `/select,` ensures Windows Explorer handles both
/// spaces and commas (`,`) inside filenames reliably.
pub fn build_explorer_select_raw_arg(path: &Path) -> OsString {
    let mut arg = OsString::from("/select,\"");
    arg.push(path);
    arg.push("\"");
    arg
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

fn launch_zed(target: &ExternalAppTarget) -> Result<(), ExternalAppError> {
    let local_app_data = dirs::data_local_dir();
    for spec in zed_candidate_specs(local_app_data.as_deref()) {
        let mut command = Command::new(&spec.program);
        command.args(build_zed_args(spec.kind, target));
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);

        match command.spawn() {
            Ok(_) => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(map_spawn_error(ExternalApp::Zed, &err)),
        }
    }

    Err(ExternalAppError::NotFound {
        app: ExternalApp::Zed,
        detail: "Zed was not found. Make sure Zed is installed or available in PATH.".to_string(),
    })
}

fn launch_terminal(target: &ExternalAppTarget) -> Result<(), ExternalAppError> {
    let working_dir = target.terminal_working_dir();

    for spec in terminal_candidate_specs() {
        let mut command = Command::new(spec.program);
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
    let mut command = Command::new("explorer.exe");
    if target.is_dir {
        command.arg(&target.path);
    } else {
        let select_arg = build_explorer_select_raw_arg(&target.path);
        #[cfg(windows)]
        command.raw_arg(select_arg);
        #[cfg(not(windows))]
        command.arg(select_arg);
    }

    command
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
    fn zed_candidates_try_path_first_then_local_app_data_locations() {
        let local_data = Path::new("user/local");
        let candidates = zed_candidate_specs(Some(local_data));
        assert_eq!(
            candidates,
            vec![
                ZedLaunchSpec {
                    program: PathBuf::from("zed.exe"),
                    kind: ZedBinaryKind::Cli,
                },
                ZedLaunchSpec {
                    program: local_data
                        .join("Programs")
                        .join("Zed")
                        .join("bin")
                        .join("zed.exe"),
                    kind: ZedBinaryKind::Cli,
                },
                ZedLaunchSpec {
                    program: local_data.join("Programs").join("Zed").join("cli.exe"),
                    kind: ZedBinaryKind::Cli,
                },
                ZedLaunchSpec {
                    program: local_data.join("Programs").join("Zed").join("Zed.exe"),
                    kind: ZedBinaryKind::Gui,
                },
            ]
        );

        assert_eq!(
            zed_candidate_specs(None),
            vec![ZedLaunchSpec {
                program: PathBuf::from("zed.exe"),
                kind: ZedBinaryKind::Cli,
            }]
        );
    }

    #[test]
    fn build_zed_args_passes_new_window_flag_only_for_cli_directories() {
        let dir_target = ExternalAppTarget::directory(PathBuf::from("workspace/project"));
        let file_target = ExternalAppTarget::file(PathBuf::from("workspace/project/main.rs"));

        assert_eq!(
            build_zed_args(ZedBinaryKind::Cli, &dir_target),
            vec![OsString::from("-n"), OsString::from("workspace/project")]
        );
        assert_eq!(
            build_zed_args(ZedBinaryKind::Cli, &file_target),
            vec![OsString::from("workspace/project/main.rs")]
        );
        assert_eq!(
            build_zed_args(ZedBinaryKind::Gui, &dir_target),
            vec![OsString::from("workspace/project")]
        );
    }

    #[test]
    fn terminal_candidates_order_windows_terminal_before_console_shells() {
        assert_eq!(
            terminal_candidate_specs(),
            &[
                TerminalLaunchSpec {
                    program: "wt.exe",
                    kind: TerminalKind::WindowsTerminal,
                },
                TerminalLaunchSpec {
                    program: "pwsh.exe",
                    kind: TerminalKind::ConsoleShell,
                },
                TerminalLaunchSpec {
                    program: "powershell.exe",
                    kind: TerminalKind::ConsoleShell,
                },
                TerminalLaunchSpec {
                    program: "cmd.exe",
                    kind: TerminalKind::ConsoleShell,
                },
            ]
        );
    }

    #[test]
    fn build_explorer_select_raw_arg_quotes_path_for_spaces_and_commas() {
        let path = Path::new("work/my folder/a,b.txt");
        assert_eq!(
            build_explorer_select_raw_arg(path),
            OsString::from("/select,\"work/my folder/a,b.txt\"")
        );
    }
}
