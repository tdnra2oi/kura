use serde::{Deserialize, Serialize};

/// Independent sections hosted inside Kura's left sidebar panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarSection {
    Workspaces,
    Bookmarks,
    Folders,
    Drives,
}

impl SidebarSection {
    /// All sidebar sections in top-to-bottom display order.
    pub const ALL: [Self; 4] = [
        Self::Workspaces,
        Self::Bookmarks,
        Self::Folders,
        Self::Drives,
    ];
}

/// Per-section visibility flags for Kura's left sidebar panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidebarVisibility {
    #[serde(default = "default_true")]
    pub workspaces: bool,
    #[serde(default = "default_true")]
    pub bookmarks: bool,
    #[serde(default = "default_true")]
    pub folders: bool,
    #[serde(default = "default_true")]
    pub drives: bool,
}

impl SidebarVisibility {
    /// Returns a visibility configuration with all sections visible.
    pub const fn all_visible() -> Self {
        Self {
            workspaces: true,
            bookmarks: true,
            folders: true,
            drives: true,
        }
    }

    /// Returns a visibility configuration with all sections hidden.
    pub const fn all_hidden() -> Self {
        Self {
            workspaces: false,
            bookmarks: false,
            folders: false,
            drives: false,
        }
    }

    /// Returns a copy with `section` set to `visible`.
    pub const fn with_visible(mut self, section: SidebarSection, visible: bool) -> Self {
        match section {
            SidebarSection::Workspaces => self.workspaces = visible,
            SidebarSection::Bookmarks => self.bookmarks = visible,
            SidebarSection::Folders => self.folders = visible,
            SidebarSection::Drives => self.drives = visible,
        }
        self
    }

    /// Returns a copy with `section` visible.
    pub const fn with(self, section: SidebarSection) -> Self {
        self.with_visible(section, true)
    }

    /// Returns a copy with `section` hidden.
    pub const fn without(self, section: SidebarSection) -> Self {
        self.with_visible(section, false)
    }

    /// Returns whether `section` is currently visible.
    pub const fn is_visible(&self, section: SidebarSection) -> bool {
        match section {
            SidebarSection::Workspaces => self.workspaces,
            SidebarSection::Bookmarks => self.bookmarks,
            SidebarSection::Folders => self.folders,
            SidebarSection::Drives => self.drives,
        }
    }

    /// Returns `true` if at least one sidebar section is visible.
    pub const fn is_any_visible(&self) -> bool {
        self.workspaces || self.bookmarks || self.folders || self.drives
    }

    /// Updates visibility for a single section.
    pub fn set_visible(&mut self, section: SidebarSection, visible: bool) {
        match section {
            SidebarSection::Workspaces => self.workspaces = visible,
            SidebarSection::Bookmarks => self.bookmarks = visible,
            SidebarSection::Folders => self.folders = visible,
            SidebarSection::Drives => self.drives = visible,
        }
    }
}

impl Default for SidebarVisibility {
    fn default() -> Self {
        Self::all_visible()
    }
}

/// Persistent visibility and collapse-all restore state for Kura's left sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "RawSidebarState")]
pub struct SidebarState {
    #[serde(flatten)]
    visibility: SidebarVisibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restore_snapshot: Option<SidebarVisibility>,
}

impl SidebarState {
    /// Creates a `SidebarState` with explicit section visibility and no restore snapshot.
    pub const fn new(visibility: SidebarVisibility) -> Self {
        Self {
            visibility,
            restore_snapshot: None,
        }
    }

    /// Returns the current per-section visibility flags.
    pub const fn visibility(&self) -> SidebarVisibility {
        self.visibility
    }

    /// Returns whether `section` is currently visible.
    pub const fn is_visible(&self, section: SidebarSection) -> bool {
        self.visibility.is_visible(section)
    }

    /// Returns `true` when at least one section is visible and the sidebar panel should be shown.
    pub const fn is_any_visible(&self) -> bool {
        self.visibility.is_any_visible()
    }

    /// Toggles visibility of a single section independently.
    ///
    /// Expanding a section clears any pending collapse-all restore snapshot so a subsequent
    /// collapse-all captures the newly active configuration.
    pub fn toggle_section(&mut self, section: SidebarSection) {
        let next = !self.visibility.is_visible(section);
        self.visibility.set_visible(section, next);
        if next {
            self.restore_snapshot = None;
        }
    }

    /// Minimizes `section`, returning `true` if its visibility changed.
    pub fn minimize_section(&mut self, section: SidebarSection) -> bool {
        if !self.visibility.is_visible(section) {
            return false;
        }
        self.visibility.set_visible(section, false);
        true
    }

    /// Collapses all sections when any are visible, or restores the prior configuration when all
    /// sections are hidden.
    ///
    /// If no non-empty snapshot was recorded (for example, all sections were minimized manually
    /// one by one, or a hand-edited snapshot had all sections hidden), restoring expands all
    /// sections safely.
    pub fn toggle_all(&mut self) {
        if self.is_any_visible() {
            self.restore_snapshot = Some(self.visibility);
            self.visibility = SidebarVisibility::all_hidden();
        } else {
            self.visibility = self
                .restore_snapshot
                .take()
                .filter(SidebarVisibility::is_any_visible)
                .unwrap_or_default();
        }
    }
}

#[derive(Deserialize)]
struct RawSidebarState {
    #[serde(flatten)]
    visibility: SidebarVisibility,
    #[serde(default)]
    restore_snapshot: Option<SidebarVisibility>,
}

impl From<RawSidebarState> for SidebarState {
    fn from(raw: RawSidebarState) -> Self {
        let restore_snapshot = if raw.visibility.is_any_visible() {
            None
        } else {
            raw.restore_snapshot
                .filter(SidebarVisibility::is_any_visible)
        };
        Self {
            visibility: raw.visibility,
            restore_snapshot,
        }
    }
}

const fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_shows_all_sections() {
        let state = SidebarState::default();
        assert!(state.is_any_visible());
        for section in SidebarSection::ALL {
            assert!(state.is_visible(section));
        }
    }

    #[test]
    fn visibility_builders_configure_sections_independently() {
        assert_eq!(
            SidebarVisibility::all_visible(),
            SidebarVisibility::default()
        );

        let hidden_two = SidebarVisibility::default()
            .without(SidebarSection::Bookmarks)
            .without(SidebarSection::Drives);
        assert!(hidden_two.is_visible(SidebarSection::Workspaces));
        assert!(!hidden_two.is_visible(SidebarSection::Bookmarks));
        assert!(hidden_two.is_visible(SidebarSection::Folders));
        assert!(!hidden_two.is_visible(SidebarSection::Drives));

        let shown_one = SidebarVisibility::all_hidden().with(SidebarSection::Folders);
        assert!(!shown_one.is_visible(SidebarSection::Workspaces));
        assert!(!shown_one.is_visible(SidebarSection::Bookmarks));
        assert!(shown_one.is_visible(SidebarSection::Folders));
        assert!(!shown_one.is_visible(SidebarSection::Drives));

        let toggled = SidebarVisibility::all_visible()
            .with_visible(SidebarSection::Workspaces, false)
            .with_visible(SidebarSection::Workspaces, true)
            .with_visible(SidebarSection::Folders, false);
        assert!(toggled.is_visible(SidebarSection::Workspaces));
        assert!(!toggled.is_visible(SidebarSection::Folders));
        assert!(toggled.is_visible(SidebarSection::Bookmarks));
        assert!(toggled.is_visible(SidebarSection::Drives));
    }

    #[test]
    fn toggle_and_minimize_sections_independently() {
        let mut state = SidebarState::default();

        assert!(state.minimize_section(SidebarSection::Bookmarks));
        assert!(!state.minimize_section(SidebarSection::Bookmarks));
        assert!(!state.is_visible(SidebarSection::Bookmarks));
        assert!(state.is_visible(SidebarSection::Workspaces));
        assert!(state.is_visible(SidebarSection::Drives));
        assert!(state.is_any_visible());

        state.toggle_section(SidebarSection::Drives);
        assert!(!state.is_visible(SidebarSection::Drives));
        assert!(state.is_visible(SidebarSection::Workspaces));

        state.toggle_section(SidebarSection::Bookmarks);
        assert!(state.is_visible(SidebarSection::Bookmarks));
        assert!(state.is_visible(SidebarSection::Workspaces));
        assert!(!state.is_visible(SidebarSection::Drives));
    }

    #[test]
    fn toggle_all_collapses_and_restores_previous_subset() {
        let mut state = SidebarState::default();
        assert!(state.minimize_section(SidebarSection::Drives));
        let before_collapse = state.visibility();

        state.toggle_all();
        assert!(!state.is_any_visible());
        assert_eq!(state.visibility(), SidebarVisibility::all_hidden());

        state.toggle_all();
        assert_eq!(state.visibility(), before_collapse);
        assert!(state.is_visible(SidebarSection::Workspaces));
        assert!(state.is_visible(SidebarSection::Bookmarks));
        assert!(!state.is_visible(SidebarSection::Drives));
    }

    #[test]
    fn toggle_all_after_manual_individual_minimize_expands_all() {
        let mut state = SidebarState::default();
        for section in SidebarSection::ALL {
            assert!(state.minimize_section(section));
        }
        assert!(!state.is_any_visible());

        state.toggle_all();
        assert_eq!(state.visibility(), SidebarVisibility::default());
    }

    #[test]
    fn reexpanding_single_section_after_collapse_all_replaces_old_snapshot() {
        let mut state = SidebarState::default();
        state.minimize_section(SidebarSection::Drives);

        // Collapse all: remembers (Workspaces, Bookmarks)
        state.toggle_all();
        assert!(!state.is_any_visible());

        // Manually open only Workspaces: clears stale (Workspaces, Bookmarks) snapshot
        state.toggle_section(SidebarSection::Workspaces);
        assert!(state.is_visible(SidebarSection::Workspaces));
        assert!(!state.is_visible(SidebarSection::Bookmarks));
        assert!(!state.is_visible(SidebarSection::Drives));

        // Collapse all and restore again: restores only Workspaces
        state.toggle_all();
        assert!(!state.is_any_visible());
        state.toggle_all();
        assert!(state.is_visible(SidebarSection::Workspaces));
        assert!(!state.is_visible(SidebarSection::Bookmarks));
        assert!(!state.is_visible(SidebarSection::Drives));
    }

    #[test]
    fn hand_edited_all_false_restore_snapshot_falls_back_to_all_visible() {
        let json = r#"{
            "workspaces": false,
            "bookmarks": false,
            "folders": false,
            "drives": false,
            "restore_snapshot": {
                "workspaces": false,
                "bookmarks": false,
                "folders": false,
                "drives": false
            }
        }"#;
        let mut state: SidebarState =
            serde_json::from_str(json).expect("hand-edited sidebar json should deserialize");
        assert!(!state.is_any_visible());
        assert_eq!(state.restore_snapshot, None);

        // Also test defense-in-depth directly inside toggle_all
        state.restore_snapshot = Some(SidebarVisibility::all_hidden());
        state.toggle_all();
        assert_eq!(state.visibility(), SidebarVisibility::default());
    }

    #[test]
    fn serializing_expanded_state_omits_restore_snapshot() {
        let mut state = SidebarState::default();
        state.minimize_section(SidebarSection::Drives);

        let json = serde_json::to_string(&state).expect("serialize sidebar state");
        assert!(!json.contains("restore_snapshot"));

        // Stale snapshot in hand-edited JSON while visible is dropped on load
        let with_stale = r#"{
            "bookmarks": true,
            "drives": false,
            "restore_snapshot": {
                "bookmarks": true,
                "drives": false
            }
        }"#;
        let parsed: SidebarState =
            serde_json::from_str(with_stale).expect("parse sidebar with stale snapshot");
        assert_eq!(parsed.restore_snapshot, None);
    }

    #[test]
    fn partial_json_defaults_omitted_sections_to_visible() {
        let empty: SidebarState = serde_json::from_str("{}").expect("parse empty sidebar json");
        assert_eq!(empty, SidebarState::default());

        let parsed: SidebarState =
            serde_json::from_str(r#"{"drives": false}"#).expect("parse partial sidebar json");
        assert!(parsed.is_visible(SidebarSection::Workspaces));
        assert!(parsed.is_visible(SidebarSection::Bookmarks));
        assert!(parsed.is_visible(SidebarSection::Folders));
        assert!(!parsed.is_visible(SidebarSection::Drives));
    }

    #[test]
    fn legacy_sidebar_json_without_folders_defaults_folders_to_visible() {
        let legacy = r#"{
            "workspaces": true,
            "bookmarks": false,
            "drives": true
        }"#;
        let parsed: SidebarState = serde_json::from_str(legacy).expect("parse legacy sidebar json");
        assert!(parsed.is_visible(SidebarSection::Workspaces));
        assert!(!parsed.is_visible(SidebarSection::Bookmarks));
        assert!(parsed.is_visible(SidebarSection::Folders));
        assert!(parsed.is_visible(SidebarSection::Drives));

        let legacy_collapsed = r#"{
            "workspaces": false,
            "bookmarks": false,
            "drives": false,
            "restore_snapshot": {
                "workspaces": true,
                "bookmarks": false,
                "drives": false
            }
        }"#;
        let parsed_collapsed: SidebarState =
            serde_json::from_str(legacy_collapsed).expect("parse legacy collapsed sidebar json");
        assert!(parsed_collapsed.is_visible(SidebarSection::Folders));
        assert!(parsed_collapsed.is_any_visible());
        assert_eq!(parsed_collapsed.restore_snapshot, None);
    }

    #[test]
    fn legacy_sidebar_json_without_workspaces_defaults_workspaces_to_visible() {
        let legacy = r#"{
            "bookmarks": true,
            "tabs": false,
            "drives": true
        }"#;
        let parsed: SidebarState = serde_json::from_str(legacy).expect("parse legacy sidebar json");
        assert!(parsed.is_visible(SidebarSection::Workspaces));
        assert!(parsed.is_visible(SidebarSection::Bookmarks));
        assert!(parsed.is_visible(SidebarSection::Folders));
        assert!(parsed.is_visible(SidebarSection::Drives));

        let serialized = serde_json::to_string(&parsed).expect("serialize migrated sidebar");
        assert!(!serialized.contains("tabs"));

        let legacy_collapsed = r#"{
            "bookmarks": false,
            "tabs": false,
            "drives": false,
            "restore_snapshot": {
                "bookmarks": false,
                "tabs": true,
                "drives": false
            }
        }"#;
        let mut parsed_collapsed: SidebarState =
            serde_json::from_str(legacy_collapsed).expect("parse legacy collapsed sidebar json");
        assert!(parsed_collapsed.is_visible(SidebarSection::Workspaces));
        assert!(parsed_collapsed.is_visible(SidebarSection::Folders));
        assert!(parsed_collapsed.is_any_visible());
        assert_eq!(parsed_collapsed.restore_snapshot, None);

        parsed_collapsed.minimize_section(SidebarSection::Workspaces);
        parsed_collapsed.minimize_section(SidebarSection::Folders);
        assert!(!parsed_collapsed.is_any_visible());
        parsed_collapsed.toggle_all();
        assert_eq!(parsed_collapsed.visibility(), SidebarVisibility::default());
    }

    #[test]
    fn legacy_sidebar_json_with_tabs_ignores_tabs_and_clears_tabs_only_snapshot() {
        let legacy_partial = r#"{
            "workspaces": true,
            "bookmarks": false,
            "tabs": true,
            "drives": false
        }"#;
        let parsed: SidebarState =
            serde_json::from_str(legacy_partial).expect("parse legacy partial sidebar json");
        assert!(parsed.is_visible(SidebarSection::Workspaces));
        assert!(!parsed.is_visible(SidebarSection::Bookmarks));
        assert!(parsed.is_visible(SidebarSection::Folders));
        assert!(!parsed.is_visible(SidebarSection::Drives));

        let reserialized = serde_json::to_string(&parsed).expect("serialize sidebar state");
        assert!(!reserialized.contains("tabs"));

        // Collapsed state whose snapshot only had legacy `tabs: true` falls back to default on toggle_all.
        let legacy_tabs_only_snapshot = r#"{
            "workspaces": false,
            "bookmarks": false,
            "folders": false,
            "tabs": false,
            "drives": false,
            "restore_snapshot": {
                "workspaces": false,
                "bookmarks": false,
                "folders": false,
                "tabs": true,
                "drives": false
            }
        }"#;
        let mut collapsed: SidebarState = serde_json::from_str(legacy_tabs_only_snapshot)
            .expect("parse legacy tabs-only snapshot");
        assert!(!collapsed.is_any_visible());
        assert_eq!(collapsed.restore_snapshot, None);
        collapsed.toggle_all();
        assert_eq!(collapsed.visibility(), SidebarVisibility::default());

        // Collapsed state whose snapshot still has a valid section preserves that subset without `tabs`.
        let legacy_mixed_snapshot = r#"{
            "workspaces": false,
            "bookmarks": false,
            "folders": false,
            "tabs": false,
            "drives": false,
            "restore_snapshot": {
                "workspaces": false,
                "bookmarks": true,
                "folders": false,
                "tabs": true,
                "drives": false
            }
        }"#;
        let mut mixed: SidebarState =
            serde_json::from_str(legacy_mixed_snapshot).expect("parse legacy mixed snapshot");
        assert!(!mixed.is_any_visible());
        let mixed_json = serde_json::to_string(&mixed).expect("serialize mixed snapshot");
        assert!(!mixed_json.contains("tabs"));
        mixed.toggle_all();
        assert!(!mixed.is_visible(SidebarSection::Workspaces));
        assert!(mixed.is_visible(SidebarSection::Bookmarks));
        assert!(!mixed.is_visible(SidebarSection::Folders));
        assert!(!mixed.is_visible(SidebarSection::Drives));
    }
}
