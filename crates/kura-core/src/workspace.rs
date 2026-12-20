use crate::model::{Tab, TabId, WorkspaceId};
use crate::path::{display_name_for_path, normalize_path, paths_equal};
use crate::session::{
    DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData, default_session,
};
use crate::sidebar::SidebarState;
use std::path::{Component, Path, PathBuf};

/// Manages bookmarked folders and open tabs inside a single workspace.
#[derive(Debug, Clone)]
pub struct Workspace {
    id: WorkspaceId,
    name: String,
    bookmarks: Vec<PathBuf>,
    tabs: Vec<Tab>,
    active_tab_id: TabId,
}

impl Workspace {
    /// Returns the runtime identifier of this workspace.
    pub fn id(&self) -> WorkspaceId {
        self.id
    }

    /// Returns the display name of this workspace.
    pub fn name(&self) -> &str {
        &self.name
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

    /// Switches focus to `id` if it exists.
    pub fn select_tab(&mut self, id: TabId) {
        if self.tabs.iter().any(|t| t.id == id) {
            self.active_tab_id = id;
        }
    }

    /// Advances focus to the next tab, wrapping from the last tab to the first.
    ///
    /// Returns `true` when the active tab changed.
    pub fn select_next_tab(&mut self) -> bool {
        if self.tabs.len() <= 1 {
            return false;
        }
        let current = self
            .tabs
            .iter()
            .position(|t| t.id == self.active_tab_id)
            .unwrap_or(0);
        let next = (current + 1) % self.tabs.len();
        self.active_tab_id = self.tabs[next].id;
        true
    }

    /// Moves focus to the previous tab, wrapping from the first tab to the last.
    ///
    /// Returns `true` when the active tab changed.
    pub fn select_prev_tab(&mut self) -> bool {
        if self.tabs.len() <= 1 {
            return false;
        }
        let current = self
            .tabs
            .iter()
            .position(|t| t.id == self.active_tab_id)
            .unwrap_or(0);
        let prev = if current == 0 {
            self.tabs.len() - 1
        } else {
            current - 1
        };
        self.active_tab_id = self.tabs[prev].id;
        true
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

    fn from_persisted(
        id: WorkspaceId,
        persisted: PersistedWorkspace,
        next_tab_id: &mut u64,
    ) -> Option<Self> {
        if persisted.tabs.is_empty() {
            return None;
        }

        let trimmed_name = persisted.name.trim();
        let name = if trimmed_name.is_empty() {
            DEFAULT_WORKSPACE_NAME.to_string()
        } else {
            trimmed_name.to_string()
        };

        let mut bookmarks: Vec<PathBuf> = Vec::with_capacity(persisted.bookmarks.len());
        for path in persisted.bookmarks {
            let normalized = normalize_path(&path);
            if !bookmarks
                .iter()
                .any(|existing| paths_equal(existing, &normalized))
            {
                bookmarks.push(normalized);
            }
        }

        let mut tabs = Vec::with_capacity(persisted.tabs.len());
        for persisted_tab in persisted.tabs {
            let tab_id = allocate_tab_id(next_tab_id);
            let current_path = normalize_path(&persisted_tab.current_path);
            let title = if persisted_tab.title.is_empty() {
                display_name_for_path(&current_path)
            } else {
                persisted_tab.title
            };

            tabs.push(Tab {
                id: tab_id,
                title,
                current_path,
                back_stack: Vec::new(),
                forward_stack: Vec::new(),
            });
        }

        let active_index = persisted.active_index.min(tabs.len().saturating_sub(1));
        let active_tab_id = tabs[active_index].id;

        Some(Self {
            id,
            name,
            bookmarks,
            tabs,
            active_tab_id,
        })
    }

    fn to_persisted(&self) -> PersistedWorkspace {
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

        PersistedWorkspace {
            name: self.name.clone(),
            bookmarks: self.bookmarks.clone(),
            tabs,
            active_index,
        }
    }

    fn open_or_focus_path_with_id(&mut self, path: PathBuf, next_tab_id: &mut u64) -> TabId {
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
        self.open_new_tab_with_id(normalized, next_tab_id)
    }

    fn open_new_tab_with_id(&mut self, path: PathBuf, next_tab_id: &mut u64) -> TabId {
        let id = allocate_tab_id(next_tab_id);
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

    fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let active_id = self.active_tab_id;
        self.tabs.iter_mut().find(|t| t.id == active_id)
    }

    fn active_parent_path(&self) -> Option<PathBuf> {
        let current = &self.active_tab()?.current_path;
        parent_directory(current)
    }
}

/// Manages multiple independent workspaces inside Kura's single window.
///
/// Allocates globally unique `WorkspaceId` and `TabId` values across all workspaces
/// and preserves the invariant that at least one workspace always exists.
#[derive(Debug, Clone)]
pub struct WorkspaceManager {
    workspaces: Vec<Workspace>,
    active_workspace_id: WorkspaceId,
    next_workspace_id: u64,
    next_tab_id: u64,
}

impl WorkspaceManager {
    /// Restores all workspaces from a persisted `SessionData` snapshot.
    ///
    /// All bookmark and tab paths are lexically normalized on entry. If `session`
    /// contains no valid workspaces (with at least one tab), falls back to `default_session()`.
    pub fn from_session(session: SessionData) -> Self {
        let mut next_workspace_id = 1u64;
        let mut next_tab_id = 1u64;

        let mut workspaces = Vec::with_capacity(session.workspaces.len());
        for persisted in session.workspaces {
            let ws_id = allocate_workspace_id(&mut next_workspace_id);
            if let Some(ws) = Workspace::from_persisted(ws_id, persisted, &mut next_tab_id) {
                workspaces.push(ws);
            }
        }

        if workspaces.is_empty() {
            let fallback = default_session();
            next_workspace_id = 1;
            next_tab_id = 1;
            for persisted in fallback.workspaces {
                let ws_id = allocate_workspace_id(&mut next_workspace_id);
                if let Some(ws) = Workspace::from_persisted(ws_id, persisted, &mut next_tab_id) {
                    workspaces.push(ws);
                }
            }
        }

        let active_index = session
            .active_workspace_index
            .min(workspaces.len().saturating_sub(1));
        let active_workspace_id = workspaces[active_index].id;

        Self {
            workspaces,
            active_workspace_id,
            next_workspace_id,
            next_tab_id,
        }
    }

    /// Exports all workspaces and the active workspace index into a `SessionData` snapshot.
    pub fn to_session(&self) -> SessionData {
        let active_workspace_index = self
            .workspaces
            .iter()
            .position(|ws| ws.id == self.active_workspace_id)
            .unwrap_or(0);

        let workspaces = self
            .workspaces
            .iter()
            .map(Workspace::to_persisted)
            .collect();

        SessionData {
            workspaces,
            active_workspace_index,
            sidebar: SidebarState::default(),
        }
    }

    /// Returns all workspaces in display order.
    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    /// Returns total number of workspaces.
    pub fn workspace_count(&self) -> usize {
        self.workspaces.len()
    }

    /// Returns the currently active workspace ID.
    pub fn active_workspace_id(&self) -> WorkspaceId {
        self.active_workspace_id
    }

    /// Returns a reference to the currently active workspace.
    pub fn active_workspace(&self) -> &Workspace {
        self.workspaces
            .iter()
            .find(|ws| ws.id == self.active_workspace_id)
            .unwrap_or(&self.workspaces[0])
    }

    /// Returns a reference to the workspace matching `id`, if it exists.
    pub fn workspace(&self, id: WorkspaceId) -> Option<&Workspace> {
        self.workspaces.iter().find(|ws| ws.id == id)
    }

    /// Switches focus to `id` if it exists and differs from the active workspace.
    ///
    /// Returns `true` when the active workspace changed.
    pub fn select_workspace(&mut self, id: WorkspaceId) -> bool {
        if self.active_workspace_id == id {
            return false;
        }
        if self.workspaces.iter().any(|ws| ws.id == id) {
            self.active_workspace_id = id;
            true
        } else {
            false
        }
    }

    /// Creates a new workspace with empty bookmarks and a single initial tab, then activates it.
    ///
    /// When `name` is `None` or blank, generates the smallest unused `"Workspace N"` name (`N >= 2`).
    pub fn create_workspace(&mut self, name: Option<String>, initial_path: PathBuf) -> WorkspaceId {
        let resolved_name = name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| self.next_default_workspace_name());

        let ws_id = allocate_workspace_id(&mut self.next_workspace_id);
        let tab_id = allocate_tab_id(&mut self.next_tab_id);
        let current_path = normalize_path(&initial_path);

        let workspace = Workspace {
            id: ws_id,
            name: resolved_name,
            bookmarks: Vec::new(),
            tabs: vec![Tab {
                id: tab_id,
                title: display_name_for_path(&current_path),
                current_path,
                back_stack: Vec::new(),
                forward_stack: Vec::new(),
            }],
            active_tab_id: tab_id,
        };

        self.workspaces.push(workspace);
        self.active_workspace_id = ws_id;
        ws_id
    }

    /// Renames `id` to the trimmed `name`.
    ///
    /// Rejects blank names, unknown IDs, and unchanged names.
    pub fn rename_workspace(&mut self, id: WorkspaceId, name: String) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Some(ws) = self.workspaces.iter_mut().find(|ws| ws.id == id) else {
            return false;
        };
        if ws.name == trimmed {
            return false;
        }
        ws.name = trimmed.to_string();
        true
    }

    /// Deletes `id`. The final remaining workspace is protected from deletion.
    ///
    /// When deleting the active workspace, focus moves to an adjacent workspace.
    pub fn delete_workspace(&mut self, id: WorkspaceId) -> bool {
        if self.workspaces.len() <= 1 {
            return false;
        }
        let Some(pos) = self.workspaces.iter().position(|ws| ws.id == id) else {
            return false;
        };

        let was_active = self.workspaces[pos].id == self.active_workspace_id;
        self.workspaces.remove(pos);

        if was_active {
            let next_pos = pos.min(self.workspaces.len().saturating_sub(1));
            self.active_workspace_id = self.workspaces[next_pos].id;
        }
        true
    }

    /// Returns all bookmarked folder paths in the active workspace.
    pub fn bookmarks(&self) -> &[PathBuf] {
        self.active_workspace().bookmarks()
    }

    /// Returns `true` if `path` is bookmarked in the active workspace.
    pub fn is_bookmarked(&self, path: &Path) -> bool {
        self.active_workspace().is_bookmarked(path)
    }

    /// Returns `true` if the active tab's current folder is bookmarked in the active workspace.
    pub fn is_active_bookmarked(&self) -> bool {
        self.active_workspace().is_active_bookmarked()
    }

    /// Adds `path` to the active workspace's bookmarks if not already present.
    pub fn add_bookmark(&mut self, path: PathBuf) -> bool {
        self.active_workspace_mut().add_bookmark(path)
    }

    /// Removes the bookmark matching `path` from the active workspace without closing tabs.
    pub fn remove_bookmark(&mut self, path: &Path) -> bool {
        self.active_workspace_mut().remove_bookmark(path)
    }

    /// Toggles bookmark status for `path` in the active workspace.
    pub fn toggle_bookmark(&mut self, path: PathBuf) -> bool {
        self.active_workspace_mut().toggle_bookmark(path)
    }

    /// Toggles bookmark status for the active tab's current folder in the active workspace.
    pub fn toggle_active_bookmark(&mut self) -> Option<bool> {
        self.active_workspace_mut().toggle_active_bookmark()
    }

    /// Returns all open tabs in the active workspace.
    pub fn tabs(&self) -> &[Tab] {
        self.active_workspace().tabs()
    }

    /// Returns the currently active tab ID in the active workspace.
    pub fn active_tab_id(&self) -> TabId {
        self.active_workspace().active_tab_id()
    }

    /// Returns a reference to the active tab in the active workspace.
    pub fn active_tab(&self) -> Option<&Tab> {
        self.active_workspace().active_tab()
    }

    /// Returns total number of open tabs in the active workspace.
    pub fn tab_count(&self) -> usize {
        self.active_workspace().tab_count()
    }

    /// Focuses an existing tab matching `path` in the active workspace, or opens a new tab.
    pub fn open_or_focus_path(&mut self, path: PathBuf) -> TabId {
        let active_id = self.active_workspace_id;
        let next_tab_id = &mut self.next_tab_id;
        let ws = active_workspace_mut_in(&mut self.workspaces, active_id);
        ws.open_or_focus_path_with_id(path, next_tab_id)
    }

    /// Opens a new tab pointing at `path` in the active workspace and focuses it.
    pub fn open_new_tab(&mut self, path: PathBuf) -> TabId {
        let active_id = self.active_workspace_id;
        let next_tab_id = &mut self.next_tab_id;
        let ws = active_workspace_mut_in(&mut self.workspaces, active_id);
        ws.open_new_tab_with_id(path, next_tab_id)
    }

    /// Switches focus to `id` inside the active workspace if it exists.
    pub fn select_tab(&mut self, id: TabId) {
        self.active_workspace_mut().select_tab(id);
    }

    /// Advances focus to the next tab in the active workspace, wrapping around.
    pub fn select_next_tab(&mut self) -> bool {
        self.active_workspace_mut().select_next_tab()
    }

    /// Moves focus to the previous tab in the active workspace, wrapping around.
    pub fn select_prev_tab(&mut self) -> bool {
        self.active_workspace_mut().select_prev_tab()
    }

    /// Closes `id` inside the active workspace. The final remaining tab is protected.
    pub fn close_tab(&mut self, id: TabId) -> bool {
        self.active_workspace_mut().close_tab(id)
    }

    /// Navigates the active tab in the active workspace to `path`.
    pub fn navigate_active(&mut self, path: PathBuf) -> bool {
        self.active_workspace_mut().navigate_active(path)
    }

    /// Navigates the active tab in the active workspace backward in its history stack.
    pub fn go_back(&mut self) -> bool {
        self.active_workspace_mut().go_back()
    }

    /// Navigates the active tab in the active workspace forward in its history stack.
    pub fn go_forward(&mut self) -> bool {
        self.active_workspace_mut().go_forward()
    }

    /// Returns `true` if the active tab in the active workspace has a parent directory.
    pub fn can_go_up(&self) -> bool {
        self.active_workspace().can_go_up()
    }

    /// Navigates the active tab in the active workspace to its parent directory if one exists.
    pub fn go_up(&mut self) -> bool {
        self.active_workspace_mut().go_up()
    }

    fn active_workspace_mut(&mut self) -> &mut Workspace {
        let active_id = self.active_workspace_id;
        active_workspace_mut_in(&mut self.workspaces, active_id)
    }

    fn next_default_workspace_name(&self) -> String {
        let mut n = 2usize;
        loop {
            let candidate = format!("Workspace {n}");
            if !self.workspaces.iter().any(|ws| ws.name == candidate) {
                return candidate;
            }
            n += 1;
        }
    }
}

fn allocate_workspace_id(next_id: &mut u64) -> WorkspaceId {
    let id = WorkspaceId(*next_id);
    *next_id += 1;
    id
}

fn allocate_tab_id(next_id: &mut u64) -> TabId {
    let id = TabId(*next_id);
    *next_id += 1;
    id
}

fn active_workspace_mut_in(workspaces: &mut [Workspace], active_id: WorkspaceId) -> &mut Workspace {
    let pos = workspaces
        .iter()
        .position(|ws| ws.id == active_id)
        .unwrap_or(0);
    &mut workspaces[pos]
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

    fn single_ws_session(
        bookmarks: Vec<PathBuf>,
        tabs: Vec<PersistedTab>,
        active_index: usize,
    ) -> SessionData {
        SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks,
                tabs,
                active_index,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        }
    }

    fn sample_session() -> SessionData {
        single_ws_session(
            vec![PathBuf::from("projects"), PathBuf::from("archive")],
            vec![
                PersistedTab {
                    title: "projects".into(),
                    current_path: PathBuf::from("projects"),
                },
                PersistedTab {
                    title: "Temp".into(),
                    current_path: PathBuf::from("temp"),
                },
            ],
            0,
        )
    }

    #[test]
    fn duplicate_path_focuses_existing_tab_instead_of_opening_new() {
        let mut ws = WorkspaceManager::from_session(sample_session());
        assert_eq!(ws.tab_count(), 2);

        let focused = ws.open_or_focus_path(PathBuf::from("temp"));
        assert_eq!(ws.tab_count(), 2);
        assert_eq!(ws.active_tab_id(), focused);
        assert_eq!(ws.active_tab().unwrap().title, "Temp");

        let created = ws.open_or_focus_path(PathBuf::from("archive"));
        assert_eq!(ws.tab_count(), 3);
        assert_eq!(ws.active_tab_id(), created);
        assert_eq!(ws.tabs()[0].current_path, PathBuf::from("projects"));
        assert_eq!(ws.tabs()[1].current_path, PathBuf::from("temp"));
    }

    #[test]
    fn all_tabs_can_be_closed_except_final_remaining_tab() {
        let mut ws = WorkspaceManager::from_session(sample_session());
        let first_id = ws.tabs()[0].id;
        let second_id = ws.tabs()[1].id;

        assert!(ws.close_tab(first_id));
        assert_eq!(ws.tab_count(), 1);
        assert_eq!(ws.active_tab_id(), second_id);
        assert!(ws.is_bookmarked(Path::new("projects")));

        assert!(!ws.close_tab(second_id));
        assert_eq!(ws.tab_count(), 1);
    }

    #[test]
    fn bookmark_operations_stay_independent_of_open_tabs() {
        let mut ws = WorkspaceManager::from_session(sample_session());
        assert!(ws.is_active_bookmarked());

        assert!(!ws.add_bookmark(PathBuf::from("projects/.")));
        assert_eq!(ws.bookmarks().len(), 2);

        #[cfg(windows)]
        {
            assert!(!ws.add_bookmark(PathBuf::from("PROJECTS")));
            assert_eq!(ws.bookmarks().len(), 2);
        }

        assert!(ws.remove_bookmark(Path::new("projects/")));
        assert!(!ws.is_bookmarked(Path::new("projects")));
        assert!(!ws.is_active_bookmarked());
        assert_eq!(ws.tab_count(), 2);
        assert_eq!(
            ws.active_tab().unwrap().current_path,
            PathBuf::from("projects")
        );

        assert!(!ws.remove_bookmark(Path::new("missing")));

        let active_id_before = ws.active_tab_id();
        assert_eq!(ws.toggle_active_bookmark(), Some(true));
        assert!(ws.is_active_bookmarked());
        assert_eq!(ws.active_tab_id(), active_id_before);
        assert_eq!(ws.tab_count(), 2);

        assert_eq!(ws.toggle_active_bookmark(), Some(false));
        assert!(!ws.is_active_bookmarked());
        assert_eq!(ws.active_tab_id(), active_id_before);
        assert_eq!(ws.tab_count(), 2);

        assert!(ws.add_bookmark(PathBuf::from("notes")));
        assert_eq!(
            ws.bookmarks(),
            &[PathBuf::from("archive"), PathBuf::from("notes")]
        );
    }

    #[test]
    fn from_session_deduplicates_bookmarks() {
        let ws = WorkspaceManager::from_session(single_ws_session(
            vec![
                PathBuf::from("projects"),
                PathBuf::from("projects/."),
                PathBuf::from("docs"),
            ],
            vec![PersistedTab {
                title: "projects".into(),
                current_path: PathBuf::from("projects"),
            }],
            0,
        ));

        assert_eq!(
            ws.bookmarks(),
            &[PathBuf::from("projects"), PathBuf::from("docs")]
        );
    }

    #[test]
    fn navigation_history_back_and_forward_works() {
        let mut ws = WorkspaceManager::from_session(sample_session());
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
        let mut ws = WorkspaceManager::from_session(sample_session());
        let second_id = ws.tabs()[1].id;
        ws.select_tab(second_id);

        let exported = ws.to_session();
        let restored = WorkspaceManager::from_session(exported);
        assert_eq!(restored.tab_count(), 2);
        assert_eq!(restored.active_tab().unwrap().title, "Temp");
        assert_eq!(
            restored.bookmarks(),
            &[PathBuf::from("projects"), PathBuf::from("archive")]
        );
    }

    #[test]
    fn from_session_normalizes_tabs_and_deduplicated_bookmarks() {
        let ws = WorkspaceManager::from_session(single_ws_session(
            vec![
                PathBuf::from("projects/kura/.."),
                PathBuf::from("projects"),
                PathBuf::from("docs/./"),
                PathBuf::from("a/b/../.."),
            ],
            vec![
                PersistedTab {
                    title: String::new(),
                    current_path: PathBuf::from("projects/./kura/.."),
                },
                PersistedTab {
                    title: "Custom".into(),
                    current_path: PathBuf::from("projects/kura/src/.."),
                },
            ],
            0,
        ));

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
            let win_ws = WorkspaceManager::from_session(single_ws_session(
                vec![
                    PathBuf::from("projects/Kura/."),
                    PathBuf::from(r"projects\kura"),
                ],
                vec![PersistedTab {
                    title: String::new(),
                    current_path: PathBuf::from("projects/Kura/.."),
                }],
                0,
            ));
            assert_eq!(win_ws.bookmarks(), &[PathBuf::from(r"projects\Kura")]);
        }
    }

    #[test]
    fn open_new_tab_open_or_focus_and_bookmarks_store_normalized_paths() {
        let mut ws = WorkspaceManager::from_session(sample_session());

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
        let mut ws = WorkspaceManager::from_session(single_ws_session(
            Vec::new(),
            vec![PersistedTab {
                title: String::new(),
                current_path: PathBuf::from("projects/kura/.."),
            }],
            0,
        ));

        let expected_kura = PathBuf::from("projects").join("kura");
        assert!(ws.navigate_active(PathBuf::from("projects/./kura/src/..")));
        assert_eq!(ws.active_tab().unwrap().current_path, expected_kura);
        assert_eq!(ws.active_tab().unwrap().title, "kura");
        assert_eq!(
            ws.active_tab().unwrap().back_stack,
            vec![PathBuf::from("projects")]
        );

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
        let mut ws = WorkspaceManager::from_session(single_ws_session(
            Vec::new(),
            vec![PersistedTab {
                title: String::new(),
                current_path: PathBuf::from("projects/kura/src/.."),
            }],
            0,
        ));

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

    #[test]
    fn create_workspace_auto_numbers_skips_collisions_and_starts_empty_bookmarks() {
        let mut mgr = WorkspaceManager::from_session(sample_session());
        assert_eq!(mgr.workspace_count(), 1);

        let ws2_id = mgr.create_workspace(None, PathBuf::from("finance/./invoices/"));
        assert_eq!(mgr.workspace_count(), 2);
        assert_eq!(mgr.active_workspace_id(), ws2_id);
        let ws2 = mgr.active_workspace();
        assert_eq!(ws2.name(), "Workspace 2");
        assert!(ws2.bookmarks().is_empty());
        assert_eq!(ws2.tab_count(), 1);
        assert_eq!(
            ws2.active_tab().unwrap().current_path,
            PathBuf::from("finance").join("invoices")
        );

        let ws3_id = mgr.create_workspace(Some("  Workspace 3  ".into()), PathBuf::from("notes"));
        assert_eq!(mgr.workspace(ws3_id).unwrap().name(), "Workspace 3");

        // Auto-numbering skips existing "Workspace 2" and "Workspace 3"
        let ws4_id = mgr.create_workspace(None, PathBuf::from("personal"));
        assert_eq!(mgr.workspace(ws4_id).unwrap().name(), "Workspace 4");

        // Blank explicit name falls back to auto-numbering
        let ws5_id = mgr.create_workspace(Some("   ".into()), PathBuf::from("sandbox"));
        assert_eq!(mgr.workspace(ws5_id).unwrap().name(), "Workspace 5");
    }

    #[test]
    fn switching_workspaces_isolates_bookmarks_tabs_history_and_assigns_unique_tab_ids() {
        let mut mgr = WorkspaceManager::from_session(sample_session());
        let ws1_id = mgr.active_workspace_id();
        assert!(mgr.navigate_active(PathBuf::from("projects/kura")));
        assert!(mgr.navigate_active(PathBuf::from("projects/kura/src")));
        assert!(mgr.go_back());
        let ws1_tab_ids: Vec<TabId> = mgr.tabs().iter().map(|t| t.id).collect();

        let ws2_id = mgr.create_workspace(Some("経理・書類".into()), PathBuf::from("invoices"));
        assert!(mgr.add_bookmark(PathBuf::from("contracts")));
        let ws2_extra_tab = mgr.open_new_tab(PathBuf::from("receipts"));
        let ws2_tab_ids: Vec<TabId> = mgr.tabs().iter().map(|t| t.id).collect();

        // Tab IDs are globally unique across workspaces
        for id in &ws2_tab_ids {
            assert!(!ws1_tab_ids.contains(id));
        }
        assert_eq!(mgr.bookmarks(), &[PathBuf::from("contracts")]);
        assert_eq!(mgr.active_tab_id(), ws2_extra_tab);

        // Selecting active workspace is a no-op
        assert!(!mgr.select_workspace(ws2_id));
        assert!(!mgr.select_workspace(WorkspaceId(999)));

        // Switching back restores Workspace 1 bookmarks, tabs, and history stacks intact
        assert!(mgr.select_workspace(ws1_id));
        assert_eq!(
            mgr.bookmarks(),
            &[PathBuf::from("projects"), PathBuf::from("archive")]
        );
        assert_eq!(mgr.tab_count(), 2);
        let ws1_active = mgr.active_tab().unwrap();
        assert_eq!(
            ws1_active.current_path,
            PathBuf::from("projects").join("kura")
        );
        assert_eq!(ws1_active.back_stack, vec![PathBuf::from("projects")]);
        assert_eq!(
            ws1_active.forward_stack,
            vec![PathBuf::from("projects").join("kura").join("src")]
        );

        // Round-trip preserves both workspaces and active selection
        let exported = mgr.to_session();
        assert_eq!(exported.workspaces.len(), 2);
        assert_eq!(exported.active_workspace_index, 0);
        assert_eq!(exported.workspaces[1].name, "経理・書類");
        assert_eq!(exported.workspaces[1].active_index, 1);

        let restored = WorkspaceManager::from_session(exported);
        assert_eq!(restored.workspace_count(), 2);
        assert_eq!(restored.workspaces()[0].name(), DEFAULT_WORKSPACE_NAME);
        assert_eq!(restored.workspaces()[1].name(), "経理・書類");
        assert_eq!(
            restored.workspaces()[1].active_tab().unwrap().current_path,
            PathBuf::from("receipts")
        );
    }

    #[test]
    fn rename_workspace_trims_and_rejects_blank_unchanged_or_unknown() {
        let mut mgr = WorkspaceManager::from_session(sample_session());
        let ws1_id = mgr.active_workspace_id();

        assert!(!mgr.rename_workspace(ws1_id, String::new()));
        assert!(!mgr.rename_workspace(ws1_id, "   ".to_string()));
        assert!(!mgr.rename_workspace(ws1_id, DEFAULT_WORKSPACE_NAME.to_string()));
        assert!(!mgr.rename_workspace(WorkspaceId(999), "Valid".to_string()));

        assert!(mgr.rename_workspace(ws1_id, "  案件A（開発）  ".to_string()));
        assert_eq!(mgr.active_workspace().name(), "案件A（開発）");
        assert!(!mgr.rename_workspace(ws1_id, "案件A（開発）".to_string()));
    }

    #[test]
    fn delete_workspace_handles_inactive_active_and_protects_last_remaining() {
        let mut mgr = WorkspaceManager::from_session(sample_session());
        let ws1_id = mgr.active_workspace_id();
        let ws2_id = mgr.create_workspace(Some("Two".into()), PathBuf::from("two"));
        let ws3_id = mgr.create_workspace(Some("Three".into()), PathBuf::from("three"));

        assert!(!mgr.delete_workspace(WorkspaceId(999)));

        // Delete inactive workspace (ws1) -> stays on ws3
        assert!(mgr.delete_workspace(ws1_id));
        assert_eq!(mgr.workspace_count(), 2);
        assert_eq!(mgr.active_workspace_id(), ws3_id);

        // Delete active workspace (ws3) -> falls back to adjacent ws2
        assert!(mgr.delete_workspace(ws3_id));
        assert_eq!(mgr.workspace_count(), 1);
        assert_eq!(mgr.active_workspace_id(), ws2_id);

        // Final remaining workspace cannot be deleted
        assert!(!mgr.delete_workspace(ws2_id));
        assert_eq!(mgr.workspace_count(), 1);
        assert_eq!(mgr.active_workspace_id(), ws2_id);
    }

    #[test]
    fn select_next_and_prev_tab_wrap_around_and_noop_with_single_tab() {
        let mut mgr = WorkspaceManager::from_session(single_ws_session(
            Vec::new(),
            vec![PersistedTab {
                title: "only".into(),
                current_path: PathBuf::from("only"),
            }],
            0,
        ));
        let only_id = mgr.active_tab_id();
        assert!(!mgr.select_next_tab());
        assert!(!mgr.select_prev_tab());
        assert_eq!(mgr.active_tab_id(), only_id);

        let second_id = mgr.open_new_tab(PathBuf::from("second"));
        let third_id = mgr.open_new_tab(PathBuf::from("third"));
        assert_eq!(mgr.active_tab_id(), third_id);

        // Next wraps from last -> first -> second -> third
        assert!(mgr.select_next_tab());
        assert_eq!(mgr.active_tab_id(), only_id);
        assert!(mgr.select_next_tab());
        assert_eq!(mgr.active_tab_id(), second_id);
        assert!(mgr.select_next_tab());
        assert_eq!(mgr.active_tab_id(), third_id);

        // Prev wraps from first -> last
        assert!(mgr.select_prev_tab());
        assert_eq!(mgr.active_tab_id(), second_id);
        assert!(mgr.select_prev_tab());
        assert_eq!(mgr.active_tab_id(), only_id);
        assert!(mgr.select_prev_tab());
        assert_eq!(mgr.active_tab_id(), third_id);
    }

    #[test]
    fn select_next_and_prev_tab_only_affect_active_workspace() {
        let mut mgr = WorkspaceManager::from_session(sample_session());
        let ws1_id = mgr.active_workspace_id();
        let ws1_initial_tab = mgr.active_tab_id();

        let ws2_id = mgr.create_workspace(Some("Second".into()), PathBuf::from("alpha"));
        let ws2_first = mgr.active_tab_id();
        let ws2_second = mgr.open_new_tab(PathBuf::from("beta"));
        assert_eq!(mgr.active_tab_id(), ws2_second);

        assert!(mgr.select_prev_tab());
        assert_eq!(mgr.active_tab_id(), ws2_first);

        assert!(mgr.select_workspace(ws1_id));
        assert_eq!(mgr.active_tab_id(), ws1_initial_tab);

        assert!(mgr.select_workspace(ws2_id));
        assert_eq!(mgr.active_tab_id(), ws2_first);
    }
}
