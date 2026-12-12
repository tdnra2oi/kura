use crate::model::{display_name_for_path, paths_equal};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Serializable snapshot of an individual tab.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedTab {
    pub title: String,
    pub current_path: PathBuf,
    pub home_path: Option<PathBuf>,
    pub pinned: bool,
}

/// Serializable snapshot of the entire workspace session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionData {
    pub tabs: Vec<PersistedTab>,
    pub active_index: usize,
}

const SESSION_PATH_ENV: &str = "KURA_SESSION_PATH";

/// Returns the path where Kura persists tab sessions.
///
/// Uses the `KURA_SESSION_PATH` environment variable when set and non-empty;
/// otherwise falls back to the OS config directory (`%APPDATA%\kura\session.json` on Windows).
pub fn session_file_path() -> PathBuf {
    let override_path = std::env::var(SESSION_PATH_ENV).ok();
    resolve_session_file_path(override_path.as_deref(), dirs::config_dir())
}

/// Builds a useful default session on first launch by pinning existing user folders.
pub fn default_session() -> SessionData {
    let mut candidate_paths: Vec<PathBuf> = Vec::new();
    for dir in [
        dirs::home_dir(),
        dirs::desktop_dir(),
        dirs::download_dir(),
        dirs::document_dir(),
    ]
    .into_iter()
    .flatten()
    {
        if dir.exists() && !candidate_paths.iter().any(|p| paths_equal(p, &dir)) {
            candidate_paths.push(dir);
        }
    }

    if candidate_paths.is_empty() {
        #[cfg(windows)]
        let fallback = PathBuf::from("C:\\");
        #[cfg(not(windows))]
        let fallback = PathBuf::from("/");
        candidate_paths.push(fallback);
    }

    let tabs = candidate_paths
        .into_iter()
        .map(|path| PersistedTab {
            title: display_name_for_path(&path),
            current_path: path.clone(),
            home_path: Some(path),
            pinned: true,
        })
        .collect();

    SessionData {
        tabs,
        active_index: 0,
    }
}

/// Loads the persisted session from disk, falling back cleanly to `default_session()`.
pub fn load_session() -> SessionData {
    load_session_from(&session_file_path())
}

/// Persists the workspace session to disk as formatted JSON.
pub fn save_session(session: &SessionData) -> Result<(), String> {
    save_session_to(&session_file_path(), session)
}

fn resolve_session_file_path(override_path: Option<&str>, config_dir: Option<PathBuf>) -> PathBuf {
    if let Some(custom) = override_path.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(custom);
    }

    config_dir
        .map(|dir| dir.join("kura").join("session.json"))
        .unwrap_or_else(|| PathBuf::from(".kura_session.json"))
}

fn load_session_from(path: &Path) -> SessionData {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!("Session file not found; using default session");
            return default_session();
        }
        Err(err) => {
            tracing::warn!(
                error = %err,
                "Failed to read session file; falling back to default session"
            );
            return default_session();
        }
    };

    match serde_json::from_str::<SessionData>(&contents) {
        Ok(mut data) if !data.tabs.is_empty() => {
            if data.active_index >= data.tabs.len() {
                tracing::warn!(
                    active_index = data.active_index,
                    tab_count = data.tabs.len(),
                    "Clamping out-of-bounds active_index in session"
                );
                data.active_index = 0;
            }
            tracing::debug!(
                tab_count = data.tabs.len(),
                active_index = data.active_index,
                "Loaded session"
            );
            data
        }
        Ok(_) => {
            tracing::warn!("Session file contained no tabs; falling back to default session");
            default_session()
        }
        Err(err) => {
            tracing::warn!(
                error = %err,
                "Failed to parse session JSON; falling back to default session"
            );
            default_session()
        }
    }
}

fn save_session_to(path: &Path, session: &SessionData) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create session dir: {}", err))?;
    }

    let json = serde_json::to_string_pretty(session)
        .map_err(|err| format!("Failed to serialize session: {}", err))?;
    fs::write(path, json).map_err(|err| format!("Failed to write session: {}", err))?;
    tracing::debug!(tab_count = session.tabs.len(), "Saved session");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(name: &str) -> Self {
            let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "kura_session_test_{}_{}_{}",
                std::process::id(),
                id,
                name
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("failed to create temp test dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn uses_override_path_when_set_and_non_empty() {
        let resolved = resolve_session_file_path(
            Some("  fixtures/custom_session.json  "),
            Some(PathBuf::from("config_root")),
        );
        assert_eq!(resolved, PathBuf::from("fixtures/custom_session.json"));
    }

    #[test]
    fn falls_back_to_config_dir_when_override_is_unset_or_blank() {
        let config_dir = Some(PathBuf::from("config_root"));
        let expected = PathBuf::from("config_root")
            .join("kura")
            .join("session.json");

        assert_eq!(
            resolve_session_file_path(None, config_dir.clone()),
            expected
        );
        assert_eq!(
            resolve_session_file_path(Some(""), config_dir.clone()),
            expected
        );
        assert_eq!(resolve_session_file_path(Some("   "), config_dir), expected);
    }

    #[test]
    fn falls_back_to_local_file_when_config_dir_is_unavailable() {
        let resolved = resolve_session_file_path(None, None);
        assert_eq!(resolved, PathBuf::from(".kura_session.json"));
    }

    #[test]
    fn save_and_load_session_round_trip() {
        let temp = TempTestDir::new("round_trip");
        let session_path = temp.path().join("nested").join("session.json");
        let expected = SessionData {
            tabs: vec![
                PersistedTab {
                    title: "docs".to_string(),
                    current_path: PathBuf::from("workspace/docs"),
                    home_path: Some(PathBuf::from("workspace/docs")),
                    pinned: true,
                },
                PersistedTab {
                    title: "src".to_string(),
                    current_path: PathBuf::from("workspace/src"),
                    home_path: None,
                    pinned: false,
                },
            ],
            active_index: 1,
        };

        save_session_to(&session_path, &expected).expect("save_session_to should succeed");
        let loaded = load_session_from(&session_path);
        assert_eq!(loaded, expected);
    }

    #[test]
    fn load_session_from_clamps_out_of_bounds_active_index() {
        let temp = TempTestDir::new("clamp_index");
        let session_path = temp.path().join("session.json");
        let session = SessionData {
            tabs: vec![PersistedTab {
                title: "docs".to_string(),
                current_path: PathBuf::from("workspace/docs"),
                home_path: Some(PathBuf::from("workspace/docs")),
                pinned: true,
            }],
            active_index: 99,
        };

        save_session_to(&session_path, &session).expect("save_session_to should succeed");
        let loaded = load_session_from(&session_path);
        assert_eq!(loaded.active_index, 0);
        assert_eq!(loaded.tabs, session.tabs);
    }

    #[test]
    fn load_session_from_falls_back_on_invalid_json() {
        let temp = TempTestDir::new("invalid_json");
        let session_path = temp.path().join("session.json");
        fs::write(&session_path, "{ invalid json").expect("failed to write corrupt json");

        let loaded = load_session_from(&session_path);
        assert!(!loaded.tabs.is_empty());
        assert!(loaded.active_index < loaded.tabs.len());
    }

    #[test]
    fn load_session_from_falls_back_when_file_is_missing() {
        let temp = TempTestDir::new("missing_file");
        let missing_path = temp.path().join("does_not_exist.json");

        let loaded = load_session_from(&missing_path);
        assert!(!loaded.tabs.is_empty());
        assert!(loaded.active_index < loaded.tabs.len());
    }

    #[test]
    fn load_session_from_falls_back_when_tabs_are_empty() {
        let temp = TempTestDir::new("empty_tabs");
        let session_path = temp.path().join("session.json");
        fs::write(&session_path, r#"{"tabs":[],"active_index":0}"#)
            .expect("failed to write empty tabs json");

        let loaded = load_session_from(&session_path);
        assert!(!loaded.tabs.is_empty());
        assert!(loaded.active_index < loaded.tabs.len());
    }

    #[test]
    fn save_session_to_returns_err_when_target_is_a_directory() {
        let temp = TempTestDir::new("target_is_dir");
        let session = SessionData {
            tabs: vec![PersistedTab {
                title: "docs".to_string(),
                current_path: PathBuf::from("workspace/docs"),
                home_path: Some(PathBuf::from("workspace/docs")),
                pinned: true,
            }],
            active_index: 0,
        };

        let result = save_session_to(temp.path(), &session);
        assert!(result.is_err());
    }
}
