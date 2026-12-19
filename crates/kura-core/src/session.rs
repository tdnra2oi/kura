use crate::model::{display_name_for_path, paths_equal};
use crate::sidebar::SidebarState;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Serializable snapshot of an individual tab.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedTab {
    pub title: String,
    pub current_path: PathBuf,
}

/// Serializable snapshot of the entire workspace session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "RawSessionData")]
pub struct SessionData {
    pub bookmarks: Vec<PathBuf>,
    pub tabs: Vec<PersistedTab>,
    pub active_index: usize,
    #[serde(default)]
    pub sidebar: SidebarState,
}

const SESSION_PATH_ENV: &str = "KURA_SESSION_PATH";

/// Returns the path where Kura persists workspace sessions.
///
/// Uses the `KURA_SESSION_PATH` environment variable when set and non-empty;
/// otherwise falls back to the OS config directory (`%APPDATA%\kura\session.json` on Windows).
pub fn session_file_path() -> PathBuf {
    let override_path = std::env::var(SESSION_PATH_ENV).ok();
    resolve_session_file_path(override_path.as_deref(), dirs::config_dir())
}

/// Builds a useful default session on first launch with existing standard folders
/// registered as bookmarks and a single initial tab.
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

    let initial_path = candidate_paths[0].clone();
    let tabs = vec![PersistedTab {
        title: display_name_for_path(&initial_path),
        current_path: initial_path,
    }];

    SessionData {
        bookmarks: candidate_paths,
        tabs,
        active_index: 0,
        sidebar: SidebarState::default(),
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

#[derive(Deserialize)]
struct RawPersistedTab {
    title: String,
    current_path: PathBuf,
    #[serde(default)]
    home_path: Option<PathBuf>,
    #[serde(default)]
    pinned: bool,
}

#[derive(Deserialize)]
struct RawSessionData {
    #[serde(default)]
    bookmarks: Option<Vec<PathBuf>>,
    tabs: Vec<RawPersistedTab>,
    active_index: usize,
    #[serde(default)]
    sidebar: SidebarState,
}

impl From<RawSessionData> for SessionData {
    fn from(raw: RawSessionData) -> Self {
        let bookmarks = match raw.bookmarks {
            Some(bookmarks) => deduplicate_paths(bookmarks),
            None => {
                let migrated = deduplicate_paths(raw.tabs.iter().filter_map(|tab| {
                    if tab.pinned {
                        Some(
                            tab.home_path
                                .clone()
                                .unwrap_or_else(|| tab.current_path.clone()),
                        )
                    } else {
                        None
                    }
                }));
                if !migrated.is_empty() {
                    tracing::info!(
                        migrated_bookmarks = migrated.len(),
                        "Migrated legacy pinned tabs to bookmarks"
                    );
                }
                migrated
            }
        };

        let tabs = raw
            .tabs
            .into_iter()
            .map(|tab| PersistedTab {
                title: tab.title,
                current_path: tab.current_path,
            })
            .collect();

        Self {
            bookmarks,
            tabs,
            active_index: raw.active_index,
            sidebar: raw.sidebar,
        }
    }
}

fn deduplicate_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut unique: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !unique.iter().any(|existing| paths_equal(existing, &path)) {
            unique.push(path);
        }
    }
    unique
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
                bookmark_count = data.bookmarks.len(),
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
    tracing::debug!(
        bookmark_count = session.bookmarks.len(),
        tab_count = session.tabs.len(),
        "Saved session"
    );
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
    fn default_session_populates_bookmarks_and_single_initial_tab() {
        let session = default_session();
        assert!(!session.bookmarks.is_empty());
        assert_eq!(session.tabs.len(), 1);
        assert_eq!(session.active_index, 0);
        assert!(paths_equal(
            &session.tabs[0].current_path,
            &session.bookmarks[0]
        ));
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
            bookmarks: vec![
                PathBuf::from("workspace/docs"),
                PathBuf::from("workspace/assets"),
            ],
            tabs: vec![
                PersistedTab {
                    title: "docs".to_string(),
                    current_path: PathBuf::from("workspace/docs"),
                },
                PersistedTab {
                    title: "src".to_string(),
                    current_path: PathBuf::from("workspace/src"),
                },
            ],
            active_index: 1,
            sidebar: SidebarState::default(),
        };

        save_session_to(&session_path, &expected).expect("save_session_to should succeed");
        let raw_json = fs::read_to_string(&session_path).expect("failed to read saved json");
        assert!(!raw_json.contains("pinned"));
        assert!(!raw_json.contains("home_path"));

        let loaded = load_session_from(&session_path);
        assert_eq!(loaded, expected);
    }

    #[test]
    fn save_and_load_session_preserves_explicit_empty_bookmarks() {
        let temp = TempTestDir::new("empty_bookmarks");
        let session_path = temp.path().join("session.json");
        let expected = SessionData {
            bookmarks: Vec::new(),
            tabs: vec![PersistedTab {
                title: "src".to_string(),
                current_path: PathBuf::from("workspace/src"),
            }],
            active_index: 0,
            sidebar: SidebarState::default(),
        };

        save_session_to(&session_path, &expected).expect("save_session_to should succeed");
        let loaded = load_session_from(&session_path);
        assert_eq!(loaded, expected);
        assert!(loaded.bookmarks.is_empty());
    }

    #[test]
    fn load_session_from_migrates_legacy_pinned_tabs_to_bookmarks() {
        let temp = TempTestDir::new("legacy_migration");
        let session_path = temp.path().join("session.json");
        let legacy_json = r#"{
            "tabs": [
                {
                    "title": "src",
                    "current_path": "workspace/projects/src",
                    "home_path": "workspace/projects",
                    "pinned": true
                },
                {
                    "title": "docs",
                    "current_path": "workspace/docs",
                    "home_path": null,
                    "pinned": true
                },
                {
                    "title": "temp",
                    "current_path": "workspace/temp",
                    "home_path": null,
                    "pinned": false
                }
            ],
            "active_index": 2
        }"#;
        fs::write(&session_path, legacy_json).expect("failed to write legacy session");

        let loaded = load_session_from(&session_path);
        assert_eq!(
            loaded.bookmarks,
            vec![
                PathBuf::from("workspace/projects"),
                PathBuf::from("workspace/docs"),
            ]
        );
        assert_eq!(
            loaded.tabs,
            vec![
                PersistedTab {
                    title: "src".to_string(),
                    current_path: PathBuf::from("workspace/projects/src"),
                },
                PersistedTab {
                    title: "docs".to_string(),
                    current_path: PathBuf::from("workspace/docs"),
                },
                PersistedTab {
                    title: "temp".to_string(),
                    current_path: PathBuf::from("workspace/temp"),
                },
            ]
        );
        assert_eq!(loaded.active_index, 2);
        assert_eq!(loaded.sidebar, SidebarState::default());
    }

    #[test]
    fn load_session_from_deduplicates_migrated_and_explicit_bookmarks() {
        let temp = TempTestDir::new("dedup_bookmarks");
        let legacy_path = temp.path().join("legacy.json");
        let legacy_json = r#"{
            "tabs": [
                {
                    "title": "projects",
                    "current_path": "workspace/projects",
                    "home_path": "workspace/projects",
                    "pinned": true
                },
                {
                    "title": "projects-dup",
                    "current_path": "workspace/./projects/",
                    "home_path": "workspace/./projects/",
                    "pinned": true
                }
            ],
            "active_index": 0
        }"#;
        fs::write(&legacy_path, legacy_json).expect("failed to write legacy json");

        let migrated = load_session_from(&legacy_path);
        assert_eq!(
            migrated.bookmarks,
            vec![PathBuf::from("workspace/projects")]
        );

        let explicit_path = temp.path().join("explicit.json");
        let explicit_json = r#"{
            "bookmarks": ["workspace/docs", "workspace/./docs/", "workspace/assets"],
            "tabs": [
                {
                    "title": "docs",
                    "current_path": "workspace/docs"
                }
            ],
            "active_index": 0
        }"#;
        fs::write(&explicit_path, explicit_json).expect("failed to write explicit json");

        let loaded = load_session_from(&explicit_path);
        assert_eq!(
            loaded.bookmarks,
            vec![
                PathBuf::from("workspace/docs"),
                PathBuf::from("workspace/assets"),
            ]
        );

        #[cfg(windows)]
        {
            let win_path = temp.path().join("win_case.json");
            let win_json = r#"{
                "bookmarks": ["workspace/Docs", "workspace/docs"],
                "tabs": [
                    {
                        "title": "Docs",
                        "current_path": "workspace/Docs"
                    }
                ],
                "active_index": 0
            }"#;
            fs::write(&win_path, win_json).expect("failed to write win case json");
            let win_loaded = load_session_from(&win_path);
            assert_eq!(win_loaded.bookmarks, vec![PathBuf::from("workspace/Docs")]);
        }
    }

    #[test]
    fn load_session_from_legacy_without_pinned_tabs_yields_empty_bookmarks() {
        let temp = TempTestDir::new("legacy_no_pinned");
        let session_path = temp.path().join("session.json");
        let legacy_json = r#"{
            "tabs": [
                {
                    "title": "temp",
                    "current_path": "workspace/temp",
                    "home_path": null,
                    "pinned": false
                }
            ],
            "active_index": 0
        }"#;
        fs::write(&session_path, legacy_json).expect("failed to write legacy json");

        let loaded = load_session_from(&session_path);
        assert!(loaded.bookmarks.is_empty());
        assert_eq!(loaded.tabs.len(), 1);
    }

    #[test]
    fn load_session_from_clamps_out_of_bounds_active_index() {
        let temp = TempTestDir::new("clamp_index");
        let session_path = temp.path().join("session.json");
        let session = SessionData {
            bookmarks: vec![PathBuf::from("workspace/docs")],
            tabs: vec![PersistedTab {
                title: "docs".to_string(),
                current_path: PathBuf::from("workspace/docs"),
            }],
            active_index: 99,
            sidebar: SidebarState::default(),
        };

        save_session_to(&session_path, &session).expect("save_session_to should succeed");
        let loaded = load_session_from(&session_path);
        assert_eq!(loaded.active_index, 0);
        assert_eq!(loaded.tabs, session.tabs);
        assert_eq!(loaded.bookmarks, session.bookmarks);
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
            bookmarks: vec![PathBuf::from("workspace/docs")],
            tabs: vec![PersistedTab {
                title: "docs".to_string(),
                current_path: PathBuf::from("workspace/docs"),
            }],
            active_index: 0,
            sidebar: SidebarState::default(),
        };

        let result = save_session_to(temp.path(), &session);
        assert!(result.is_err());
    }

    #[test]
    fn save_and_load_session_preserves_custom_and_collapsed_sidebar_state() {
        use crate::sidebar::{SidebarSection, SidebarVisibility};

        let temp = TempTestDir::new("sidebar_round_trip");
        let session_path = temp.path().join("session.json");

        // Partially minimized sidebar state
        let mut partial_sidebar = SidebarState::new(SidebarVisibility {
            bookmarks: false,
            tabs: true,
            drives: false,
        });
        let expected_partial = SessionData {
            bookmarks: vec![PathBuf::from("workspace/docs")],
            tabs: vec![PersistedTab {
                title: "docs".to_string(),
                current_path: PathBuf::from("workspace/docs"),
            }],
            active_index: 0,
            sidebar: partial_sidebar.clone(),
        };

        save_session_to(&session_path, &expected_partial).expect("save partial sidebar session");
        let raw_partial = fs::read_to_string(&session_path).expect("read partial sidebar json");
        assert!(!raw_partial.contains("restore_snapshot"));
        let loaded_partial = load_session_from(&session_path);
        assert_eq!(loaded_partial, expected_partial);

        // Collapse-all state preserves restore_snapshot across restart
        partial_sidebar.toggle_all();
        let expected_collapsed = SessionData {
            sidebar: partial_sidebar,
            ..expected_partial
        };
        save_session_to(&session_path, &expected_collapsed)
            .expect("save collapsed sidebar session");
        let mut loaded_collapsed = load_session_from(&session_path);
        assert_eq!(loaded_collapsed, expected_collapsed);
        assert!(!loaded_collapsed.sidebar.is_any_visible());

        loaded_collapsed.sidebar.toggle_all();
        assert!(
            !loaded_collapsed
                .sidebar
                .is_visible(SidebarSection::Bookmarks)
        );
        assert!(loaded_collapsed.sidebar.is_visible(SidebarSection::Tabs));
        assert!(!loaded_collapsed.sidebar.is_visible(SidebarSection::Drives));
    }

    #[test]
    fn load_session_from_defaults_missing_and_partial_sidebar_fields() {
        use crate::sidebar::SidebarSection;

        let temp = TempTestDir::new("sidebar_compat");

        // Existing session.json without "sidebar" key
        let no_sidebar_path = temp.path().join("no_sidebar.json");
        let no_sidebar_json = r#"{
            "bookmarks": ["workspace/docs"],
            "tabs": [
                {
                    "title": "docs",
                    "current_path": "workspace/docs"
                }
            ],
            "active_index": 0
        }"#;
        fs::write(&no_sidebar_path, no_sidebar_json).expect("write no-sidebar json");
        let loaded = load_session_from(&no_sidebar_path);
        assert_eq!(loaded.sidebar, SidebarState::default());

        // Partial "sidebar" object defaults omitted keys to true
        let partial_path = temp.path().join("partial_sidebar.json");
        let partial_json = r#"{
            "bookmarks": [],
            "tabs": [
                {
                    "title": "docs",
                    "current_path": "workspace/docs"
                }
            ],
            "active_index": 0,
            "sidebar": {
                "drives": false
            }
        }"#;
        fs::write(&partial_path, partial_json).expect("write partial-sidebar json");
        let loaded_partial = load_session_from(&partial_path);
        assert!(loaded_partial.sidebar.is_visible(SidebarSection::Bookmarks));
        assert!(loaded_partial.sidebar.is_visible(SidebarSection::Tabs));
        assert!(!loaded_partial.sidebar.is_visible(SidebarSection::Drives));
    }
}
