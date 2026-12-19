use crate::model::{Tab, TabId, display_name_for_path, normalize_path, paths_equal};
use crate::session::{PersistedTab, SessionData, default_session};
use crate::sidebar::SidebarState;
use std::path::{Component, Path, PathBuf};

/// Manages bookmarked folders and open tabs inside Kura's single window.
#[derive(Debug, Clone)]
pub struct Workspace {
    bookmarks: Vec<PathBuf>,
    tabs: Vec<Tab>,
    active_tab_id: TabId,
    next_id: u64,
}

impl Workspace {
    /// Restores a workspace from a persisted `SessionData` snapshot.
    ///
    /// All bookmark and tab paths are lexically normalized on entry.
    pub fn from_session(session: SessionData) -> Self {
        let session = if session.tabs.is_empty() {
            default_session()
        } else {
            session
        };

        let mut bookmarks: Vec<PathBuf> = Vec::with_capacity(session.bookmarks.len());
        for path in session.bookmarks {
            let normalized = normalize_path(&path);
            if !bookmarks
                .iter()
                .any(|existing| paths_equal(existing, &normalized))
            {
                bookmarks.push(normalized);
            }
        }

        let mut next_id = 1u64;
        let mut tabs = Vec::with_capacity(session.tabs.len());
        for persisted in session.tabs {
            let id = TabId(next_id);
            next_id += 1;

            let current_path = normalize_path(&persisted.current_path);
            let title = if persisted.title.is_empty() {
                display_name_for_path(&current_path)
            } else {
                persisted.title
            };

            tabs.push(Tab {
                id,
                title,
                current_path,
                back_stack: Vec::new(),
                forward_stack: Vec::new(),
            });
        }

        let active_index = session.active_index.min(tabs.len().saturating_sub(1));
        let active_tab_id = tabs[active_index].id;

        Self {
            bookmarks,
            tabs,
            active_tab_id,
            next_id,
        }
    }

    /// Exports the current workspace state into a serializable `SessionData` snapshot.
    pub fn to_session(&self) -> SessionData {
        let active_index = self
            .tabs
            .iter()
            .position(|t| t.id == self.active_tab_id)
            .unwrap_or(0);

        let tabs = self
            .tabs
            .iter()
            .map(|t| PersistedTab {
                title: t.title.clone(),
                current_path: t.current_path.clone(),
            })
            .collect();

        SessionData {
            bookmarks: self.bookmarks.clone(),
            tabs,
            active_index,
            sidebar: SidebarState::default(),
        }
    }

    /// Returns all bookmarked folder paths in display order.
    pub fn bookmarks(&self) -> &[PathBuf] {
        &self.bookmarks
    }

    /// Returns `true` if `path` matches an existing bookmark.
    pub fn is_bookmarked(&self, path: &Path) -> bool {
        self.bookmarks.iter().any(|b| paths_equal(b, path))
    }

    /// Returns `true` if the active tab's current folder is bookmarked.
    pub fn is_active_bookmarked(&self) -> bool {
        self.active_tab()
            .is_some_and(|tab| self.is_bookmarked(&tab.current_path))
    }

    /// Adds `path` to bookmarks if not already present, returning `true` when inserted.
    pub fn add_bookmark(&mut self, path: PathBuf) -> bool {
        let normalized = normalize_path(&path);
        if self.is_bookmarked(&normalized) {
            return false;
        }
        self.bookmarks.push(normalized);
        true
    }

    /// Removes the bookmark matching `path` without closing any open tabs.
    ///
    /// Returns `true` if a matching bookmark was removed.
    pub fn remove_bookmark(&mut self, path: &Path) -> bool {
        let Some(pos) = self.bookmarks.iter().position(|b| paths_equal(b, path)) else {
            return false;
        };
        self.bookmarks.remove(pos);
        true
    }

    /// Toggles bookmark status for `path`, returning `true` if now bookmarked or `false` if removed.
    pub fn toggle_bookmark(&mut self, path: PathBuf) -> bool {
        let normalized = normalize_path(&path);
        if self.remove_bookmark(&normalized) {
            false
        } else {
            self.bookmarks.push(normalized);
            true
        }
    }

    /// Toggles bookmark status for the active tab's current folder.
    ///
    /// Returns `Some(true)` if added, `Some(false)` if removed, or `None` if there is no active tab.
    pub fn toggle_active_bookmark(&mut self) -> Option<bool> {
        let current_path = self.active_tab()?.current_path.clone();
        Some(self.toggle_bookmark(current_path))
    }

    /// Returns all open tabs in display order.
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// Returns the currently active tab ID.
    pub fn active_tab_id(&self) -> TabId {
        self.active_tab_id
    }

    /// Returns a reference to the active tab.
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == self.active_tab_id)
    }

    /// Returns total number of open tabs.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// Focuses an existing tab whose current path matches `path`, or opens a new tab.
    pub fn open_or_focus_path(&mut self, path: PathBuf) -> TabId {
        let normalized = normalize_path(&path);
        if let Some(existing) = self
            .tabs
            .iter()
            .find(|t| paths_equal(&t.current_path, &normalized))
        {
            let id = existing.id;
            self.active_tab_id = id;
            return id;
        }
        self.open_new_tab(normalized)
    }

    /// Opens a new tab pointing at `path` and focuses it.
    pub fn open_new_tab(&mut self, path: PathBuf) -> TabId {
        let id = TabId(self.next_id);
        self.next_id += 1;

        let current_path = normalize_path(&path);
        let tab = Tab {
            id,
            title: display_name_for_path(&current_path),
            current_path,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
        };

        self.tabs.push(tab);
        self.active_tab_id = id;
        id
    }

    /// Switches focus to `id` if it exists.
    pub fn select_tab(&mut self, id: TabId) {
        if self.tabs.iter().any(|t| t.id == id) {
            self.active_tab_id = id;
        }
    }

    /// Closes `id`. The final remaining tab is protected from closing.
    pub fn close_tab(&mut self, id: TabId) -> bool {
        if self.tabs.len() <= 1 {
            return false;
        }

        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return false;
        };

        let was_active = self.tabs[pos].id == self.active_tab_id;
        self.tabs.remove(pos);

        if was_active {
            let next_pos = pos.min(self.tabs.len().saturating_sub(1));
            self.active_tab_id = self.tabs[next_pos].id;
        }
        true
    }

    /// Navigates the active tab to `path`, pushing the previous path onto `back_stack`.
    pub fn navigate_active(&mut self, path: PathBuf) -> bool {
        let normalized = normalize_path(&path);
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        if paths_equal(&tab.current_path, &normalized) {
            return false;
        }

        let previous = std::mem::replace(&mut tab.current_path, normalized);
        tab.back_stack.push(previous);
        tab.forward_stack.clear();
        tab.title = display_name_for_path(&tab.current_path);
        true
    }

    /// Navigates the active tab backward in its history stack.
    pub fn go_back(&mut self) -> bool {
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        let Some(prev) = tab.back_stack.pop() else {
            return false;
        };

        let current = std::mem::replace(&mut tab.current_path, prev.clone());
        tab.forward_stack.push(current);
        tab.title = display_name_for_path(&prev);
        true
    }

    /// Navigates the active tab forward in its history stack.
    pub fn go_forward(&mut self) -> bool {
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        let Some(next) = tab.forward_stack.pop() else {
            return false;
        };

        let current = std::mem::replace(&mut tab.current_path, next.clone());
        tab.back_stack.push(current);
        tab.title = display_name_for_path(&next);
        true
    }

    /// Returns `true` if the active tab has a parent directory it can navigate up to.
    pub fn can_go_up(&self) -> bool {
        self.active_parent_path().is_some()
    }

    /// Navigates the active tab to the parent directory if one exists.
    pub fn go_up(&mut self) -> bool {
        let Some(parent) = self.active_parent_path() else {
            return false;
        };
        self.navigate_active(parent)
    }

    fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let active_id = self.active_tab_id;
        self.tabs.iter_mut().find(|t| t.id == active_id)
    }

    fn active_parent_path(&self) -> Option<PathBuf> {
        let current = &self.active_tab()?.current_path;
        parent_directory(current)
    }
}

/// Returns the normalized parent directory for an already-normalized path when moving up is valid.
///
/// Only paths ending in a normal component with a non-empty parent can move up, preventing
/// navigation to an empty path (`"projects".parent() == Some("")`) or downward movement on
/// relative `..` stacks (`"../..".parent() == Some("..")`).
fn parent_directory(normalized: &Path) -> Option<PathBuf> {
    if !matches!(
        normalized.components().next_back(),
        Some(Component::Normal(_))
    ) {
        return None;
    }
    normalized
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(normalize_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session() -> SessionData {
        SessionData {
            bookmarks: vec![PathBuf::from("projects"), PathBuf::from("archive")],
            tabs: vec![
                PersistedTab {
                    title: "projects".into(),
                    current_path: PathBuf::from("projects"),
                },
                PersistedTab {
                    title: "Temp".into(),
                    current_path: PathBuf::from("temp"),
                },
            ],
            active_index: 0,
            sidebar: SidebarState::default(),
        }
    }

    #[test]
    fn duplicate_path_focuses_existing_tab_instead_of_opening_new() {
        let mut ws = Workspace::from_session(sample_session());
        assert_eq!(ws.tab_count(), 2);

        let focused = ws.open_or_focus_path(PathBuf::from("temp"));
        assert_eq!(ws.tab_count(), 2);
        assert_eq!(ws.active_tab_id(), focused);
        assert_eq!(ws.active_tab().unwrap().title, "Temp");

        // Opening an unopen bookmark path creates a new tab without overwriting existing tabs
        let created = ws.open_or_focus_path(PathBuf::from("archive"));
        assert_eq!(ws.tab_count(), 3);
        assert_eq!(ws.active_tab_id(), created);
        assert_eq!(ws.tabs()[0].current_path, PathBuf::from("projects"));
        assert_eq!(ws.tabs()[1].current_path, PathBuf::from("temp"));
    }

    #[test]
    fn all_tabs_can_be_closed_except_final_remaining_tab() {
        let mut ws = Workspace::from_session(sample_session());
        let first_id = ws.tabs()[0].id;
        let second_id = ws.tabs()[1].id;

        // Tab pointing to a bookmarked folder can still be closed and keeps the bookmark intact
        assert!(ws.close_tab(first_id));
        assert_eq!(ws.tab_count(), 1);
        assert_eq!(ws.active_tab_id(), second_id);
        assert!(ws.is_bookmarked(Path::new("projects")));

        // Final remaining tab is protected
        assert!(!ws.close_tab(second_id));
        assert_eq!(ws.tab_count(), 1);
    }

    #[test]
    fn bookmark_operations_stay_independent_of_open_tabs() {
        let mut ws = Workspace::from_session(sample_session());
        assert!(ws.is_active_bookmarked());

        // Adding a normalized/case equivalent duplicate does not duplicate
        assert!(!ws.add_bookmark(PathBuf::from("projects/.")));
        assert_eq!(ws.bookmarks().len(), 2);

        #[cfg(windows)]
        {
            assert!(!ws.add_bookmark(PathBuf::from("PROJECTS")));
            assert_eq!(ws.bookmarks().len(), 2);
        }

        // Removing a bookmark does not close or switch the open tab at that path
        assert!(ws.remove_bookmark(Path::new("projects/")));
        assert!(!ws.is_bookmarked(Path::new("projects")));
        assert!(!ws.is_active_bookmarked());
        assert_eq!(ws.tab_count(), 2);
        assert_eq!(
            ws.active_tab().unwrap().current_path,
            PathBuf::from("projects")
        );

        // Removing a non-existent bookmark returns false
        assert!(!ws.remove_bookmark(Path::new("missing")));

        // Toggling active bookmark adds and removes without modifying tabs
        let active_id_before = ws.active_tab_id();
        assert_eq!(ws.toggle_active_bookmark(), Some(true));
        assert!(ws.is_active_bookmarked());
        assert_eq!(ws.active_tab_id(), active_id_before);
        assert_eq!(ws.tab_count(), 2);

        assert_eq!(ws.toggle_active_bookmark(), Some(false));
        assert!(!ws.is_active_bookmarked());
        assert_eq!(ws.active_tab_id(), active_id_before);
        assert_eq!(ws.tab_count(), 2);

        // Adding a new bookmark path appends in order
        assert!(ws.add_bookmark(PathBuf::from("notes")));
        assert_eq!(
            ws.bookmarks(),
            &[PathBuf::from("archive"), PathBuf::from("notes")]
        );
    }

    #[test]
    fn from_session_deduplicates_bookmarks() {
        let ws = Workspace::from_session(SessionData {
            bookmarks: vec![
                PathBuf::from("projects"),
                PathBuf::from("projects/."),
                PathBuf::from("docs"),
            ],
            tabs: vec![PersistedTab {
                title: "projects".into(),
                current_path: PathBuf::from("projects"),
            }],
            active_index: 0,
            sidebar: SidebarState::default(),
        });

        assert_eq!(
            ws.bookmarks(),
            &[PathBuf::from("projects"), PathBuf::from("docs")]
        );
    }

    #[test]
    fn navigation_history_back_and_forward_works() {
        let mut ws = Workspace::from_session(sample_session());
        assert!(ws.navigate_active(PathBuf::from("projects/kura")));
        assert!(ws.navigate_active(PathBuf::from("projects/kura/src")));
        assert!(!ws.is_active_bookmarked());

        assert!(ws.go_back());
        assert_eq!(ws.active_tab().unwrap().title, "kura");

        assert!(ws.go_back());
        assert_eq!(ws.active_tab().unwrap().title, "projects");
        assert!(ws.is_active_bookmarked());
        assert!(!ws.go_back());

        assert!(ws.go_forward());
        assert_eq!(ws.active_tab().unwrap().title, "kura");
    }

    #[test]
    fn session_round_trip_preserves_bookmarks_tabs_and_active_index() {
        let mut ws = Workspace::from_session(sample_session());
        let second_id = ws.tabs()[1].id;
        ws.select_tab(second_id);

        let exported = ws.to_session();
        let restored = Workspace::from_session(exported);
        assert_eq!(restored.tab_count(), 2);
        assert_eq!(restored.active_tab().unwrap().title, "Temp");
        assert_eq!(
            restored.bookmarks(),
            &[PathBuf::from("projects"), PathBuf::from("archive")]
        );
    }

    #[test]
    fn from_session_normalizes_tabs_and_deduplicated_bookmarks() {
        let ws = Workspace::from_session(SessionData {
            bookmarks: vec![
                PathBuf::from("projects/kura/.."),
                PathBuf::from("projects"),
                PathBuf::from("docs/./"),
                PathBuf::from("a/b/../.."),
            ],
            tabs: vec![
                PersistedTab {
                    title: String::new(),
                    current_path: PathBuf::from("projects/./kura/.."),
                },
                PersistedTab {
                    title: "Custom".into(),
                    current_path: PathBuf::from("projects/kura/src/.."),
                },
            ],
            active_index: 0,
            sidebar: SidebarState::default(),
        });

        assert_eq!(
            ws.bookmarks(),
            &[
                PathBuf::from("projects"),
                PathBuf::from("docs"),
                PathBuf::from("."),
            ]
        );
        assert_eq!(ws.tabs()[0].current_path, PathBuf::from("projects"));
        assert_eq!(ws.tabs()[0].title, "projects");
        assert_eq!(
            ws.tabs()[1].current_path,
            PathBuf::from("projects").join("kura")
        );
        assert_eq!(ws.tabs()[1].title, "Custom");

        #[cfg(windows)]
        {
            let win_ws = Workspace::from_session(SessionData {
                bookmarks: vec![
                    PathBuf::from("projects/Kura/."),
                    PathBuf::from(r"projects\kura"),
                ],
                tabs: vec![PersistedTab {
                    title: String::new(),
                    current_path: PathBuf::from("projects/Kura/.."),
                }],
                active_index: 0,
                sidebar: SidebarState::default(),
            });
            assert_eq!(win_ws.bookmarks(), &[PathBuf::from(r"projects\Kura")]);
        }
    }

    #[test]
    fn open_new_tab_open_or_focus_and_bookmarks_store_normalized_paths() {
        let mut ws = Workspace::from_session(sample_session());

        let created = ws.open_new_tab(PathBuf::from("projects/./kura/../docs/"));
        let expected_docs = PathBuf::from("projects").join("docs");
        assert_eq!(ws.active_tab_id(), created);
        assert_eq!(ws.active_tab().unwrap().current_path, expected_docs);
        assert_eq!(ws.active_tab().unwrap().title, "docs");

        let tab_count_before = ws.tab_count();
        let focused = ws.open_or_focus_path(PathBuf::from("projects/docs/sub/.."));
        assert_eq!(focused, created);
        assert_eq!(ws.tab_count(), tab_count_before);

        assert!(ws.add_bookmark(PathBuf::from("workspace/sub/..")));
        assert_eq!(ws.bookmarks().last(), Some(&PathBuf::from("workspace")));

        assert!(ws.toggle_bookmark(PathBuf::from("notes/./sub/..")));
        assert_eq!(ws.bookmarks().last(), Some(&PathBuf::from("notes")));
        assert!(!ws.toggle_bookmark(PathBuf::from("notes/sub/..")));
        assert!(!ws.is_bookmarked(Path::new("notes")));
    }

    #[test]
    fn navigate_active_normalizes_current_path_and_history_stacks() {
        let mut ws = Workspace::from_session(SessionData {
            bookmarks: Vec::new(),
            tabs: vec![PersistedTab {
                title: String::new(),
                current_path: PathBuf::from("projects/kura/.."),
            }],
            active_index: 0,
            sidebar: SidebarState::default(),
        });

        let expected_kura = PathBuf::from("projects").join("kura");
        assert!(ws.navigate_active(PathBuf::from("projects/./kura/src/..")));
        assert_eq!(ws.active_tab().unwrap().current_path, expected_kura);
        assert_eq!(ws.active_tab().unwrap().title, "kura");
        assert_eq!(
            ws.active_tab().unwrap().back_stack,
            vec![PathBuf::from("projects")]
        );

        // Equivalent unnormalized path is treated as a no-op.
        assert!(!ws.navigate_active(PathBuf::from("projects/kura/.")));
        assert_eq!(ws.active_tab().unwrap().back_stack.len(), 1);

        assert!(ws.go_back());
        assert_eq!(
            ws.active_tab().unwrap().current_path,
            PathBuf::from("projects")
        );
        assert_eq!(
            ws.active_tab().unwrap().forward_stack,
            vec![expected_kura.clone()]
        );

        assert!(ws.go_forward());
        assert_eq!(ws.active_tab().unwrap().current_path, expected_kura);
        assert_eq!(
            ws.active_tab().unwrap().back_stack,
            vec![PathBuf::from("projects")]
        );
    }

    #[test]
    fn go_up_and_can_go_up_handle_unnormalized_and_edge_paths() {
        let mut ws = Workspace::from_session(SessionData {
            bookmarks: Vec::new(),
            tabs: vec![PersistedTab {
                title: String::new(),
                current_path: PathBuf::from("projects/kura/src/.."),
            }],
            active_index: 0,
            sidebar: SidebarState::default(),
        });

        assert_eq!(
            ws.active_tab().unwrap().current_path,
            PathBuf::from("projects").join("kura")
        );
        assert!(ws.can_go_up());
        assert!(ws.go_up());
        assert_eq!(
            ws.active_tab().unwrap().current_path,
            PathBuf::from("projects")
        );
        assert_eq!(ws.active_tab().unwrap().title, "projects");

        // Single-segment relative path cannot move up to an empty path.
        assert!(!ws.can_go_up());
        assert!(!ws.go_up());
        assert_eq!(
            ws.active_tab().unwrap().current_path,
            PathBuf::from("projects")
        );

        for terminal in ["a/..", ".", "..", "../..", ""] {
            ws.open_new_tab(PathBuf::from(terminal));
            let expected = normalize_path(Path::new(terminal));
            assert!(
                !ws.can_go_up(),
                "expected can_go_up == false for '{terminal}'"
            );
            assert!(!ws.go_up(), "expected go_up == false for '{terminal}'");
            assert_eq!(ws.active_tab().unwrap().current_path, expected);
        }

        ws.open_new_tab(PathBuf::from("../../a"));
        assert!(ws.can_go_up());
        assert!(ws.go_up());
        assert_eq!(
            ws.active_tab().unwrap().current_path,
            PathBuf::from("..").join("..")
        );
        assert!(!ws.can_go_up());
        assert!(!ws.go_up());

        #[cfg(windows)]
        {
            ws.open_new_tab(PathBuf::from(r"C:\projects\.."));
            assert_eq!(ws.active_tab().unwrap().current_path, PathBuf::from(r"C:\"));
            assert!(!ws.can_go_up());
            assert!(!ws.go_up());

            ws.open_new_tab(PathBuf::from(r"C:\projects\kura\.."));
            assert_eq!(
                ws.active_tab().unwrap().current_path,
                PathBuf::from(r"C:\projects")
            );
            assert!(ws.can_go_up());
            assert!(ws.go_up());
            assert_eq!(ws.active_tab().unwrap().current_path, PathBuf::from(r"C:\"));
            assert!(!ws.can_go_up());

            ws.open_new_tab(PathBuf::from(r"\\server\share\docs"));
            assert!(ws.can_go_up());
            assert!(ws.go_up());
            assert_eq!(
                ws.active_tab().unwrap().current_path,
                PathBuf::from(r"\\server\share\")
            );
            assert!(!ws.can_go_up());
            assert!(!ws.go_up());

            ws.open_new_tab(PathBuf::from(r"\\server\share\docs\.."));
            assert_eq!(
                ws.active_tab().unwrap().current_path,
                PathBuf::from(r"\\server\share\")
            );
            assert!(!ws.can_go_up());
            assert!(!ws.go_up());

            ws.open_new_tab(PathBuf::from(r"C:..\a"));
            assert!(ws.can_go_up());
            assert!(ws.go_up());
            assert_eq!(ws.active_tab().unwrap().current_path, PathBuf::from("C:.."));
            assert!(!ws.can_go_up());
            assert!(!ws.go_up());

            ws.open_new_tab(PathBuf::from(r"C:a\.."));
            assert_eq!(ws.active_tab().unwrap().current_path, PathBuf::from("C:"));
            assert!(!ws.can_go_up());
            assert!(!ws.go_up());
        }

        #[cfg(not(windows))]
        {
            ws.open_new_tab(PathBuf::from("/projects/.."));
            assert_eq!(ws.active_tab().unwrap().current_path, PathBuf::from("/"));
            assert!(!ws.can_go_up());
            assert!(!ws.go_up());

            ws.open_new_tab(PathBuf::from("/projects/kura/.."));
            assert!(ws.can_go_up());
            assert!(ws.go_up());
            assert_eq!(ws.active_tab().unwrap().current_path, PathBuf::from("/"));
            assert!(!ws.can_go_up());
        }
    }
}
