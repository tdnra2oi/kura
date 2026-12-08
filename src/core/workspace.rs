use crate::core::model::{display_name_for_path, paths_equal, Tab, TabId};
use crate::core::session::{default_session, PersistedTab, SessionData};
use std::path::PathBuf;

/// Manages all open tabs (pinned & regular) inside Kura's single window.
#[derive(Debug, Clone)]
pub struct Workspace {
    tabs: Vec<Tab>,
    active_tab_id: TabId,
    next_id: u64,
}

impl Workspace {
    /// Restores a workspace from a persisted `SessionData` snapshot.
    pub fn from_session(session: SessionData) -> Self {
        let session = if session.tabs.is_empty() {
            default_session()
        } else {
            session
        };

        let mut next_id = 1u64;
        let mut tabs = Vec::with_capacity(session.tabs.len());
        for persisted in session.tabs {
            let id = TabId(next_id);
            next_id += 1;

            let title = if persisted.title.is_empty() {
                display_name_for_path(&persisted.current_path)
            } else {
                persisted.title
            };
            let home_path = if persisted.pinned {
                Some(
                    persisted
                        .home_path
                        .unwrap_or_else(|| persisted.current_path.clone()),
                )
            } else {
                None
            };

            tabs.push(Tab {
                id,
                title,
                current_path: persisted.current_path,
                home_path,
                pinned: persisted.pinned,
                back_stack: Vec::new(),
                forward_stack: Vec::new(),
            });
        }

        let active_index = session.active_index.min(tabs.len().saturating_sub(1));
        let active_tab_id = tabs[active_index].id;

        Self {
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
                home_path: t.home_path.clone(),
                pinned: t.pinned,
            })
            .collect();

        SessionData { tabs, active_index }
    }

    /// Returns the currently active tab ID.
    pub fn active_tab_id(&self) -> TabId {
        self.active_tab_id
    }

    /// Returns a reference to the active tab.
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == self.active_tab_id)
    }

    /// Returns a mutable reference to the active tab.
    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let active_id = self.active_tab_id;
        self.tabs.iter_mut().find(|t| t.id == active_id)
    }

    /// Iterates over all pinned tabs in order.
    pub fn pinned_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().filter(|t| t.pinned)
    }

    /// Iterates over all regular (unpinned) tabs in order.
    pub fn regular_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().filter(|t| !t.pinned)
    }

    /// Returns total number of open tabs.
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// Focuses an existing tab whose current path matches `path`, or opens a new regular tab.
    pub fn open_or_focus_path(&mut self, path: PathBuf) -> TabId {
        if let Some(existing) = self
            .tabs
            .iter()
            .find(|t| paths_equal(&t.current_path, &path))
        {
            let id = existing.id;
            self.active_tab_id = id;
            return id;
        }
        self.open_new_tab(path)
    }

    /// Opens a new regular tab pointing at `path` and focuses it.
    pub fn open_new_tab(&mut self, path: PathBuf) -> TabId {
        let id = TabId(self.next_id);
        self.next_id += 1;

        let tab = Tab {
            id,
            title: display_name_for_path(&path),
            current_path: path,
            home_path: None,
            pinned: false,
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

    /// Toggles pinned status for `id`. Pinning sets `home_path` to the tab's current folder.
    pub fn toggle_pin(&mut self, id: TabId) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };

        tab.pinned = !tab.pinned;
        if tab.pinned {
            tab.home_path = Some(tab.current_path.clone());
        } else {
            tab.home_path = None;
        }
        true
    }

    /// Closes a regular tab. Pinned tabs and the final remaining tab are protected from closing.
    pub fn close_tab(&mut self, id: TabId) -> bool {
        if self.tabs.len() <= 1 {
            return false;
        }

        let Some(pos) = self.tabs.iter().position(|t| t.id == id) else {
            return false;
        };

        if self.tabs[pos].pinned {
            return false;
        }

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
        let Some(tab) = self.active_tab_mut() else {
            return false;
        };
        if paths_equal(&tab.current_path, &path) {
            return false;
        }

        let previous = std::mem::replace(&mut tab.current_path, path.clone());
        tab.back_stack.push(previous);
        tab.forward_stack.clear();
        tab.title = display_name_for_path(&path);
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

    /// Navigates the active tab to the parent directory if one exists.
    pub fn go_up(&mut self) -> bool {
        let Some(parent) = self
            .active_tab()
            .and_then(|t| t.current_path.parent())
            .map(|p| p.to_path_buf())
        else {
            return false;
        };
        self.navigate_active(parent)
    }

    /// Returns a pinned tab to its fixed `home_path`.
    pub fn return_tab_home(&mut self, id: TabId) -> bool {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        let Some(home) = tab.home_path.clone() else {
            return false;
        };
        if !tab.pinned || paths_equal(&tab.current_path, &home) {
            return false;
        }

        let previous = std::mem::replace(&mut tab.current_path, home.clone());
        tab.back_stack.push(previous);
        tab.forward_stack.clear();
        tab.title = display_name_for_path(&home);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session() -> SessionData {
        SessionData {
            tabs: vec![
                PersistedTab {
                    title: "projects".into(),
                    current_path: PathBuf::from("projects"),
                    home_path: Some(PathBuf::from("projects")),
                    pinned: true,
                },
                PersistedTab {
                    title: "Temp".into(),
                    current_path: PathBuf::from("temp"),
                    home_path: None,
                    pinned: false,
                },
            ],
            active_index: 0,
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

        // Opening a brand-new path creates a new tab
        let created = ws.open_or_focus_path(PathBuf::from("archive"));
        assert_eq!(ws.tab_count(), 3);
        assert_eq!(ws.active_tab_id(), created);
    }

    #[test]
    fn pinned_tab_cannot_be_closed_until_unpinned() {
        let mut ws = Workspace::from_session(sample_session());
        let pinned_id = ws.pinned_tabs().next().unwrap().id;
        let regular_id = ws.regular_tabs().next().unwrap().id;

        // Pinned tab is protected
        assert!(!ws.close_tab(pinned_id));
        assert_eq!(ws.tab_count(), 2);

        // Regular tab can be closed
        assert!(ws.close_tab(regular_id));
        assert_eq!(ws.tab_count(), 1);

        // Last remaining tab cannot be closed even if unpinned
        assert!(ws.toggle_pin(pinned_id));
        assert!(!ws.close_tab(pinned_id));
        assert_eq!(ws.tab_count(), 1);
    }

    #[test]
    fn pinned_tab_remembers_home_and_returns_home() {
        let mut ws = Workspace::from_session(sample_session());
        let pinned_id = ws.pinned_tabs().next().unwrap().id;
        ws.select_tab(pinned_id);

        assert!(!ws.active_tab().unwrap().is_away_from_home());

        assert!(ws.navigate_active(PathBuf::from("projects/kura/src")));
        assert!(ws.active_tab().unwrap().is_away_from_home());
        assert_eq!(ws.active_tab().unwrap().title, "src");

        assert!(ws.return_tab_home(pinned_id));
        assert!(!ws.active_tab().unwrap().is_away_from_home());
        assert_eq!(ws.active_tab().unwrap().title, "projects");
    }

    #[test]
    fn navigation_history_back_and_forward_works() {
        let mut ws = Workspace::from_session(sample_session());
        assert!(ws.navigate_active(PathBuf::from("projects/kura")));
        assert!(ws.navigate_active(PathBuf::from("projects/kura/src")));

        assert!(ws.go_back());
        assert_eq!(ws.active_tab().unwrap().title, "kura");

        assert!(ws.go_back());
        assert_eq!(ws.active_tab().unwrap().title, "projects");
        assert!(!ws.go_back());

        assert!(ws.go_forward());
        assert_eq!(ws.active_tab().unwrap().title, "kura");
    }

    #[test]
    fn session_round_trip_preserves_tabs_and_active_index() {
        let mut ws = Workspace::from_session(sample_session());
        let regular_id = ws.regular_tabs().next().unwrap().id;
        ws.select_tab(regular_id);

        let exported = ws.to_session();
        let restored = Workspace::from_session(exported);
        assert_eq!(restored.tab_count(), 2);
        assert_eq!(restored.active_tab().unwrap().title, "Temp");
        assert_eq!(restored.pinned_tabs().count(), 1);
    }
}
