use crate::path::{display_name_for_path, paths_equal};
use crate::sidebar::SidebarState;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Default display name assigned to the initial or migrated workspace.
pub const DEFAULT_WORKSPACE_NAME: &str = "Default";

/// Serializable snapshot of an individual tab.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedTab {
    pub title: String,
    pub current_path: PathBuf,
}

/// Serializable snapshot of a single workspace.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedWorkspace {
    pub name: String,
    pub bookmarks: Vec<PathBuf>,
    pub tabs: Vec<PersistedTab>,
    pub active_index: usize,
}

/// Serializable snapshot of the entire multi-workspace session.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(from = "RawSessionData")]
pub struct SessionData {
    pub workspaces: Vec<PersistedWorkspace>,
    pub active_workspace_index: usize,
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

/// Returns the first existing OS standard folder (or platform root fallback).
pub fn default_initial_path() -> PathBuf {
    default_bookmark_paths()
        .into_iter()
        .next()
        .unwrap_or_else(root_fallback_path)
}

/// Builds a useful default session on first launch with existing standard folders
/// registered as bookmarks and a single initial tab inside the default workspace.
pub fn default_session() -> SessionData {
    let candidate_paths = default_bookmark_paths();
    let initial_path = candidate_paths[0].clone();
    let tabs = vec![PersistedTab {
        title: display_name_for_path(&initial_path),
        current_path: initial_path,
    }];

    SessionData {
        workspaces: vec![PersistedWorkspace {
            name: DEFAULT_WORKSPACE_NAME.to_string(),
            bookmarks: candidate_paths,
            tabs,
            active_index: 0,
        }],
        active_workspace_index: 0,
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
struct RawPersistedWorkspace {
    #[serde(default)]
    name: String,
    #[serde(default)]
    bookmarks: Vec<PathBuf>,
    #[serde(default)]
    tabs: Vec<PersistedTab>,
    #[serde(default)]
    active_index: usize,
}

#[derive(Deserialize)]
struct RawSessionData {
    #[serde(default)]
    workspaces: Option<Vec<RawPersistedWorkspace>>,
    #[serde(default)]
    active_workspace_index: usize,
    #[serde(default)]
    bookmarks: Option<Vec<PathBuf>>,
    #[serde(default)]
    tabs: Vec<RawPersistedTab>,
    #[serde(default)]
    active_index: usize,
    #[serde(default)]
    sidebar: SidebarState,
}

impl From<RawSessionData> for SessionData {
    fn from(raw: RawSessionData) -> Self {
        let (workspaces, active_workspace_index) = match raw.workspaces {
            Some(raw_workspaces) => {
                let mut workspaces = Vec::with_capacity(raw_workspaces.len());
                for (ix, ws) in raw_workspaces.into_iter().enumerate() {
                    if ws.tabs.is_empty() {
                        tracing::warn!(
                            workspace_index = ix,
                            workspace_name = %ws.name,
                            "Skipping workspace with no tabs in session"
                        );
                        continue;
                    }
                    let trimmed = ws.name.trim();
                    let name = if trimmed.is_empty() {
                        fallback_workspace_name(workspaces.len())
                    } else {
                        trimmed.to_string()
                    };
                    let active_index = if ws.active_index >= ws.tabs.len() {
                        tracing::warn!(
                            workspace_name = %name,
                            active_index = ws.active_index,
                            tab_count = ws.tabs.len(),
                            "Clamping out-of-bounds active_index in workspace"
                        );
                        0
                    } else {
                        ws.active_index
                    };
                    workspaces.push(PersistedWorkspace {
                        name,
                        bookmarks: deduplicate_paths(ws.bookmarks),
                        tabs: ws.tabs,
                        active_index,
                    });
                }
                (workspaces, raw.active_workspace_index)
            }
            None => {
                if raw.tabs.is_empty() {
                    (Vec::new(), 0)
                } else {
                    let bookmarks = if let Some(bookmarks) = raw.bookmarks {
                        tracing::info!("Migrated single-workspace session to workspaces");
                        deduplicate_paths(bookmarks)
                    } else {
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
                        tracing::info!(
                            migrated_bookmarks = migrated.len(),
                            "Migrated legacy pinned-tab session to default workspace"
                        );
                        migrated
                    };
                    let tabs: Vec<PersistedTab> = raw
                        .tabs
                        .into_iter()
                        .map(|tab| PersistedTab {
                            title: tab.title,
                            current_path: tab.current_path,
                        })
                        .collect();
                    let active_index = if raw.active_index >= tabs.len() {
                        tracing::warn!(
                            active_index = raw.active_index,
                            tab_count = tabs.len(),
                            "Clamping out-of-bounds active_index in migrated session"
                        );
                        0
                    } else {
                        raw.active_index
                    };
                    (
                        vec![PersistedWorkspace {
                            name: DEFAULT_WORKSPACE_NAME.to_string(),
                            bookmarks,
                            tabs,
                            active_index,
                        }],
                        0,
                    )
                }
            }
        };

        Self {
            workspaces,
            active_workspace_index,
            sidebar: raw.sidebar,
        }
    }
}

fn default_bookmark_paths() -> Vec<PathBuf> {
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
        candidate_paths.push(root_fallback_path());
    }
    candidate_paths
}

fn root_fallback_path() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from("C:\\")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/")
    }
}

fn fallback_workspace_name(index: usize) -> String {
    if index == 0 {
        DEFAULT_WORKSPACE_NAME.to_string()
    } else {
        format!("Workspace {}", index + 1)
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

    config_dir.map_or_else(
        || PathBuf::from(".kura_session.json"),
        |dir| dir.join("kura").join("session.json"),
    )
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
        Ok(mut data) if !data.workspaces.is_empty() => {
            if data.active_workspace_index >= data.workspaces.len() {
                tracing::warn!(
                    active_workspace_index = data.active_workspace_index,
                    workspace_count = data.workspaces.len(),
                    "Clamping out-of-bounds active_workspace_index in session"
                );
                data.active_workspace_index = 0;
            }
            for ws in &mut data.workspaces {
                if ws.active_index >= ws.tabs.len() {
                    tracing::warn!(
                        workspace_name = %ws.name,
                        active_index = ws.active_index,
                        tab_count = ws.tabs.len(),
                        "Clamping out-of-bounds active_index in workspace"
                    );
                    ws.active_index = 0;
                }
            }
            tracing::debug!(
                workspace_count = data.workspaces.len(),
                active_workspace_index = data.active_workspace_index,
                "Loaded session"
            );
            data
        }
        Ok(_) => {
            tracing::warn!("Session file contained no valid workspaces; falling back to default");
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

fn session_parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn save_session_to(path: &Path, session: &SessionData) -> Result<(), String> {
    if path.is_dir() {
        return Err("target session path is a directory".to_string());
    }

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|err| format!("create session directory: {err}"))?;
    }

    let json =
        serde_json::to_string_pretty(session).map_err(|err| format!("serialize session: {err}"))?;

    let mut temp_file = tempfile::Builder::new()
        .prefix(".session.")
        .suffix(".tmp")
        .tempfile_in(session_parent_dir(path))
        .map_err(|err| format!("create temporary session file: {err}"))?;
    temp_file
        .write_all(json.as_bytes())
        .map_err(|err| format!("write temporary session file: {err}"))?;
    temp_file
        .as_file()
        .sync_all()
        .map_err(|err| format!("sync temporary session file: {err}"))?;
    temp_file
        .persist(path)
        .map_err(|err| format!("replace session file: {}", err.error))?;

    let total_tabs: usize = session.workspaces.iter().map(|ws| ws.tabs.len()).sum();
    tracing::debug!(
        workspace_count = session.workspaces.len(),
        active_workspace_index = session.active_workspace_index,
        total_tabs,
        "Saved session"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sidebar::{SidebarSection, SidebarSectionRatios, SidebarVisibility};
    use tempfile::TempDir;

    fn single_ws_session(
        bookmarks: Vec<PathBuf>,
        tabs: Vec<PersistedTab>,
        active_index: usize,
        sidebar: SidebarState,
    ) -> SessionData {
        SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks,
                tabs,
                active_index,
            }],
            active_workspace_index: 0,
            sidebar,
        }
    }

    #[test]
    fn default_session_populates_default_workspace_with_bookmarks_and_single_tab() {
        let session = default_session();
        assert_eq!(session.workspaces.len(), 1);
        assert_eq!(session.active_workspace_index, 0);
        let ws = &session.workspaces[0];
        assert_eq!(ws.name, DEFAULT_WORKSPACE_NAME);
        assert_ne!(ws.bookmarks, Vec::<PathBuf>::new());
        assert_eq!(ws.tabs.len(), 1);
        assert_eq!(ws.active_index, 0);
        assert!(paths_equal(&ws.tabs[0].current_path, &ws.bookmarks[0]));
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
    fn save_and_load_multi_workspace_session_round_trip() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session_path = temp.path().join("nested").join("session.json");
        let expected = SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "Dev".to_string(),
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
                },
                PersistedWorkspace {
                    name: "経理・書類".to_string(),
                    bookmarks: vec![PathBuf::from("finance/invoices")],
                    tabs: vec![PersistedTab {
                        title: "invoices".to_string(),
                        current_path: PathBuf::from("finance/invoices"),
                    }],
                    active_index: 0,
                },
            ],
            active_workspace_index: 1,
            sidebar: SidebarState::new(
                SidebarVisibility::default().without(SidebarSection::Bookmarks),
            )
            .with_section_ratios(SidebarSectionRatios {
                workspaces: 0.32,
                bookmarks: 0.24,
                folders: 0.44,
            }),
        };

        save_session_to(&session_path, &expected).expect("save_session_to should succeed");
        let raw_json = fs::read_to_string(&session_path).expect("failed to read saved json");
        assert!(raw_json.contains("\"workspaces\""));
        assert!(raw_json.contains("\"active_workspace_index\""));
        assert!(raw_json.contains("\"section_ratios\""));
        assert!(!raw_json.contains("pinned"));
        assert!(!raw_json.contains("home_path"));

        let loaded = load_session_from(&session_path);
        assert_eq!(loaded, expected);
    }

    #[test]
    fn save_and_load_session_preserves_explicit_empty_bookmarks() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session_path = temp.path().join("session.json");
        let expected = single_ws_session(
            Vec::new(),
            vec![PersistedTab {
                title: "src".to_string(),
                current_path: PathBuf::from("workspace/src"),
            }],
            0,
            SidebarState::default(),
        );

        save_session_to(&session_path, &expected).expect("save_session_to should succeed");
        let loaded = load_session_from(&session_path);
        assert_eq!(loaded, expected);
        assert_eq!(loaded.workspaces[0].bookmarks, Vec::<PathBuf>::new());
    }

    #[test]
    fn load_session_from_migrates_single_workspace_v1_json_to_default_workspace() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session_path = temp.path().join("session.json");
        let v1_json = r#"{
            "bookmarks": ["workspace/docs", "workspace/./docs/", "workspace/assets"],
            "tabs": [
                {
                    "title": "docs",
                    "current_path": "workspace/docs"
                },
                {
                    "title": "assets",
                    "current_path": "workspace/assets"
                }
            ],
            "active_index": 1,
            "sidebar": {
                "bookmarks": true,
                "tabs": false,
                "drives": true
            }
        }"#;
        fs::write(&session_path, v1_json).expect("failed to write v1 session");

        let loaded = load_session_from(&session_path);
        assert_eq!(loaded.workspaces.len(), 1);
        assert_eq!(loaded.active_workspace_index, 0);

        let ws = &loaded.workspaces[0];
        assert_eq!(ws.name, DEFAULT_WORKSPACE_NAME);
        assert_eq!(
            ws.bookmarks,
            vec![
                PathBuf::from("workspace/docs"),
                PathBuf::from("workspace/assets"),
            ]
        );
        assert_eq!(ws.tabs.len(), 2);
        assert_eq!(ws.active_index, 1);

        assert!(loaded.sidebar.is_visible(SidebarSection::Workspaces));
        assert!(loaded.sidebar.is_visible(SidebarSection::Bookmarks));
        assert!(loaded.sidebar.is_visible(SidebarSection::Folders));
        assert!(loaded.sidebar.is_visible(SidebarSection::Drives));

        save_session_to(&session_path, &loaded).expect("re-save migrated v1 session");
        let resaved_json: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(&session_path).expect("read re-saved v1 session"),
        )
        .expect("parse re-saved v1 json");
        assert!(resaved_json["sidebar"].get("tabs").is_none());
    }

    #[test]
    fn load_session_from_migrates_legacy_pinned_tabs_to_default_workspace() {
        let temp = TempDir::new().expect("failed to create temp test dir");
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
        assert_eq!(loaded.workspaces.len(), 1);
        assert_eq!(loaded.active_workspace_index, 0);
        let ws = &loaded.workspaces[0];
        assert_eq!(ws.name, DEFAULT_WORKSPACE_NAME);
        assert_eq!(
            ws.bookmarks,
            vec![
                PathBuf::from("workspace/projects"),
                PathBuf::from("workspace/docs"),
            ]
        );
        assert_eq!(
            ws.tabs,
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
        assert_eq!(ws.active_index, 2);
        assert_eq!(loaded.sidebar, SidebarState::default());
    }

    #[test]
    fn load_session_from_deduplicates_migrated_and_explicit_bookmarks() {
        let temp = TempDir::new().expect("failed to create temp test dir");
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
            migrated.workspaces[0].bookmarks,
            vec![PathBuf::from("workspace/projects")]
        );

        let multi_path = temp.path().join("multi.json");
        let multi_json = r#"{
            "workspaces": [
                {
                    "name": "  ",
                    "bookmarks": ["workspace/docs", "workspace/./docs/", "workspace/assets"],
                    "tabs": [
                        {
                            "title": "docs",
                            "current_path": "workspace/docs"
                        }
                    ],
                    "active_index": 0
                }
            ],
            "active_workspace_index": 0
        }"#;
        fs::write(&multi_path, multi_json).expect("failed to write multi json");

        let loaded = load_session_from(&multi_path);
        assert_eq!(loaded.workspaces[0].name, DEFAULT_WORKSPACE_NAME);
        assert_eq!(
            loaded.workspaces[0].bookmarks,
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
            assert_eq!(
                win_loaded.workspaces[0].bookmarks,
                vec![PathBuf::from("workspace/Docs")]
            );
        }
    }

    #[test]
    fn load_session_from_skips_empty_tab_workspaces_and_sanitizes_blank_names() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session_path = temp.path().join("session.json");
        let json = r#"{
            "workspaces": [
                {
                    "name": "Empty",
                    "bookmarks": ["workspace/empty"],
                    "tabs": [],
                    "active_index": 0
                },
                {
                    "name": "  ",
                    "bookmarks": [],
                    "tabs": [{ "title": "a", "current_path": "workspace/a" }],
                    "active_index": 5
                },
                {
                    "name": "",
                    "bookmarks": [],
                    "tabs": [{ "title": "b", "current_path": "workspace/b" }],
                    "active_index": 0
                }
            ],
            "active_workspace_index": 9
        }"#;
        fs::write(&session_path, json).expect("write session json");

        let loaded = load_session_from(&session_path);
        assert_eq!(loaded.workspaces.len(), 2);
        assert_eq!(loaded.active_workspace_index, 0);
        assert_eq!(loaded.workspaces[0].name, DEFAULT_WORKSPACE_NAME);
        assert_eq!(loaded.workspaces[0].active_index, 0);
        assert_eq!(loaded.workspaces[1].name, "Workspace 2");
    }

    #[test]
    fn load_session_from_legacy_without_pinned_tabs_yields_empty_bookmarks() {
        let temp = TempDir::new().expect("failed to create temp test dir");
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
        assert_eq!(loaded.workspaces[0].bookmarks, Vec::<PathBuf>::new());
        assert_eq!(loaded.workspaces[0].tabs.len(), 1);
    }

    #[test]
    fn load_session_from_clamps_out_of_bounds_active_indices() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session_path = temp.path().join("session.json");
        let session = SessionData {
            workspaces: vec![PersistedWorkspace {
                name: "Work".to_string(),
                bookmarks: vec![PathBuf::from("workspace/docs")],
                tabs: vec![PersistedTab {
                    title: "docs".to_string(),
                    current_path: PathBuf::from("workspace/docs"),
                }],
                active_index: 99,
            }],
            active_workspace_index: 42,
            sidebar: SidebarState::default(),
        };

        save_session_to(&session_path, &session).expect("save_session_to should succeed");
        let loaded = load_session_from(&session_path);
        assert_eq!(loaded.active_workspace_index, 0);
        assert_eq!(loaded.workspaces[0].active_index, 0);
        assert_eq!(loaded.workspaces[0].tabs, session.workspaces[0].tabs);
        assert_eq!(
            loaded.workspaces[0].bookmarks,
            session.workspaces[0].bookmarks
        );
    }

    #[test]
    fn load_session_from_falls_back_on_invalid_json_missing_file_and_empty_workspaces() {
        let temp = TempDir::new().expect("failed to create temp test dir");

        let invalid_path = temp.path().join("invalid.json");
        fs::write(&invalid_path, "{ invalid json").expect("write invalid json");
        let from_invalid = load_session_from(&invalid_path);
        assert_ne!(from_invalid.workspaces, Vec::new());
        assert_ne!(from_invalid.workspaces[0].tabs, Vec::new());

        let missing_path = temp.path().join("does_not_exist.json");
        let from_missing = load_session_from(&missing_path);
        assert_ne!(from_missing.workspaces, Vec::new());
        assert_ne!(from_missing.workspaces[0].tabs, Vec::new());

        let empty_ws_path = temp.path().join("empty_ws.json");
        fs::write(
            &empty_ws_path,
            r#"{"workspaces":[],"active_workspace_index":0}"#,
        )
        .expect("write empty workspaces json");
        let from_empty_ws = load_session_from(&empty_ws_path);
        assert_ne!(from_empty_ws.workspaces, Vec::new());
        assert_ne!(from_empty_ws.workspaces[0].tabs, Vec::new());

        let empty_tabs_path = temp.path().join("empty_tabs.json");
        fs::write(&empty_tabs_path, r#"{"tabs":[],"active_index":0}"#)
            .expect("write empty tabs json");
        let from_empty_tabs = load_session_from(&empty_tabs_path);
        assert_ne!(from_empty_tabs.workspaces, Vec::new());
        assert_ne!(from_empty_tabs.workspaces[0].tabs, Vec::new());
    }

    #[test]
    fn save_session_to_returns_err_when_target_is_a_directory() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session = single_ws_session(
            vec![PathBuf::from("workspace/docs")],
            vec![PersistedTab {
                title: "docs".to_string(),
                current_path: PathBuf::from("workspace/docs"),
            }],
            0,
            SidebarState::default(),
        );

        let result = save_session_to(temp.path(), &session);
        assert!(result.is_err());
    }

    #[test]
    fn session_parent_dir_falls_back_to_current_dir_when_parent_is_empty() {
        assert_eq!(
            session_parent_dir(Path::new("session.json")),
            Path::new(".")
        );
        assert_eq!(
            session_parent_dir(Path::new("nested/session.json")),
            Path::new("nested")
        );
    }

    #[test]
    fn save_session_to_atomically_overwrites_existing_file_without_leaving_temp_files() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session_path = temp.path().join("session.json");

        let first = single_ws_session(
            vec![PathBuf::from("workspace/first")],
            vec![PersistedTab {
                title: "first".to_string(),
                current_path: PathBuf::from("workspace/first"),
            }],
            0,
            SidebarState::default(),
        );
        let second = single_ws_session(
            vec![PathBuf::from("workspace/second")],
            vec![PersistedTab {
                title: "second".to_string(),
                current_path: PathBuf::from("workspace/second"),
            }],
            0,
            SidebarState::new(SidebarVisibility::default().without(SidebarSection::Drives)),
        );

        save_session_to(&session_path, &first).expect("initial save should succeed");
        save_session_to(&session_path, &second).expect("overwrite save should succeed");

        let loaded = load_session_from(&session_path);
        assert_eq!(loaded, second);

        let mut names: Vec<String> = fs::read_dir(temp.path())
            .expect("read temp dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        assert_eq!(names, vec!["session.json"]);
    }

    #[test]
    fn save_session_to_failure_preserves_existing_file_and_leaves_no_temp_files() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session = single_ws_session(
            vec![PathBuf::from("workspace/new")],
            vec![PersistedTab {
                title: "new".to_string(),
                current_path: PathBuf::from("workspace/new"),
            }],
            0,
            SidebarState::default(),
        );

        // Directory target inside an isolated parent must fail without leaving stray temp files.
        let dir_target = temp.path().join("existing_dir");
        fs::create_dir(&dir_target).expect("create target dir");
        assert!(save_session_to(&dir_target, &session).is_err());

        let mut entries_after_dir_err: Vec<String> = fs::read_dir(temp.path())
            .expect("read temp dir")
            .map(|entry| {
                entry
                    .expect("dir entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        entries_after_dir_err.sort();
        assert_eq!(entries_after_dir_err, vec!["existing_dir"]);

        // On Windows, replacing a read-only target fails during `persist`; verify the
        // original file content stays intact and the temp file is cleaned up automatically.
        #[cfg(windows)]
        {
            let ro_dir = TempDir::new().expect("failed to create readonly test dir");
            let ro_path = ro_dir.path().join("session.json");
            let original_json = r#"{"original":true}"#;
            fs::write(&ro_path, original_json).expect("write original file");
            let mut perms = fs::metadata(&ro_path).expect("metadata").permissions();
            perms.set_readonly(true);
            fs::set_permissions(&ro_path, perms).expect("set readonly");

            let result = save_session_to(&ro_path, &session);

            // Restore writable permission before assertions so TempDir cleanup always succeeds.
            let mut writable = fs::metadata(&ro_path).expect("metadata").permissions();
            #[expect(
                clippy::permissions_set_readonly_false,
                reason = "restore writable permission on TempDir fixture so Windows cleanup succeeds"
            )]
            writable.set_readonly(false);
            fs::set_permissions(&ro_path, writable).expect("clear readonly");

            assert!(
                result.is_err(),
                "expected persist over read-only file to fail"
            );
            assert_eq!(
                fs::read_to_string(&ro_path).expect("read preserved file"),
                original_json
            );
            let mut remaining: Vec<String> = fs::read_dir(ro_dir.path())
                .expect("read ro_dir")
                .map(|entry| {
                    entry
                        .expect("dir entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            remaining.sort();
            assert_eq!(remaining, vec!["session.json"]);
        }
    }

    #[test]
    fn save_and_load_session_preserves_custom_and_collapsed_sidebar_state() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session_path = temp.path().join("session.json");

        let mut partial_sidebar = SidebarState::new(
            SidebarVisibility::default()
                .without(SidebarSection::Bookmarks)
                .without(SidebarSection::Drives),
        );
        let expected_partial = single_ws_session(
            vec![PathBuf::from("workspace/docs")],
            vec![PersistedTab {
                title: "docs".to_string(),
                current_path: PathBuf::from("workspace/docs"),
            }],
            0,
            partial_sidebar.clone(),
        );

        save_session_to(&session_path, &expected_partial).expect("save partial sidebar session");
        let raw_partial = fs::read_to_string(&session_path).expect("read partial sidebar json");
        assert!(!raw_partial.contains("restore_snapshot"));
        let loaded_partial = load_session_from(&session_path);
        assert_eq!(loaded_partial, expected_partial);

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
            loaded_collapsed
                .sidebar
                .is_visible(SidebarSection::Workspaces)
        );
        assert!(
            !loaded_collapsed
                .sidebar
                .is_visible(SidebarSection::Bookmarks)
        );
        assert!(loaded_collapsed.sidebar.is_visible(SidebarSection::Folders));
        assert!(!loaded_collapsed.sidebar.is_visible(SidebarSection::Drives));
    }

    #[test]
    fn load_session_from_defaults_missing_and_partial_sidebar_fields() {
        let temp = TempDir::new().expect("failed to create temp test dir");

        let no_sidebar_path = temp.path().join("no_sidebar.json");
        let no_sidebar_json = r#"{
            "workspaces": [
                {
                    "name": "Default",
                    "bookmarks": ["workspace/docs"],
                    "tabs": [
                        {
                            "title": "docs",
                            "current_path": "workspace/docs"
                        }
                    ],
                    "active_index": 0
                }
            ],
            "active_workspace_index": 0
        }"#;
        fs::write(&no_sidebar_path, no_sidebar_json).expect("write no-sidebar json");
        let loaded = load_session_from(&no_sidebar_path);
        assert_eq!(loaded.sidebar, SidebarState::default());

        let partial_path = temp.path().join("partial_sidebar.json");
        let partial_json = r#"{
            "workspaces": [
                {
                    "name": "Default",
                    "bookmarks": [],
                    "tabs": [
                        {
                            "title": "docs",
                            "current_path": "workspace/docs"
                        }
                    ],
                    "active_index": 0
                }
            ],
            "active_workspace_index": 0,
            "sidebar": {
                "drives": false
            }
        }"#;
        fs::write(&partial_path, partial_json).expect("write partial-sidebar json");
        let loaded_partial = load_session_from(&partial_path);
        assert!(
            loaded_partial
                .sidebar
                .is_visible(SidebarSection::Workspaces)
        );
        assert!(loaded_partial.sidebar.is_visible(SidebarSection::Bookmarks));
        assert!(loaded_partial.sidebar.is_visible(SidebarSection::Folders));
        assert!(!loaded_partial.sidebar.is_visible(SidebarSection::Drives));
    }

    #[test]
    fn load_session_from_ignores_legacy_sidebar_tabs_key_in_multi_workspace_session() {
        let temp = TempDir::new().expect("failed to create temp test dir");
        let session_path = temp.path().join("session.json");
        let legacy_json = r#"{
            "workspaces": [
                {
                    "name": "Default",
                    "bookmarks": ["workspace/docs"],
                    "tabs": [
                        {
                            "title": "docs",
                            "current_path": "workspace/docs"
                        }
                    ],
                    "active_index": 0
                }
            ],
            "active_workspace_index": 0,
            "sidebar": {
                "workspaces": true,
                "bookmarks": false,
                "tabs": true,
                "drives": true
            }
        }"#;
        fs::write(&session_path, legacy_json).expect("write legacy multi-workspace json");

        let loaded = load_session_from(&session_path);
        assert!(loaded.sidebar.is_visible(SidebarSection::Workspaces));
        assert!(!loaded.sidebar.is_visible(SidebarSection::Bookmarks));
        assert!(loaded.sidebar.is_visible(SidebarSection::Folders));
        assert!(loaded.sidebar.is_visible(SidebarSection::Drives));

        save_session_to(&session_path, &loaded).expect("re-save session");
        let resaved_json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&session_path).expect("read re-saved json"))
                .expect("parse re-saved json");
        assert!(resaved_json["sidebar"].get("tabs").is_none());
    }
}
