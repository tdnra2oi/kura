use serde::{Deserialize, Serialize};

/// Default relative vertical height ratio for the `Workspaces` sidebar section.
pub const DEFAULT_WORKSPACES_RATIO: f32 = 0.22;
/// Default relative vertical height ratio for the `Bookmarks` sidebar section.
pub const DEFAULT_BOOKMARKS_RATIO: f32 = 0.28;
/// Default relative vertical height ratio for the `Folders` sidebar section.
pub const DEFAULT_FOLDERS_RATIO: f32 = 0.50;

const MIN_PERSISTED_RATIO: f32 = 0.05;
const RATIO_ROUND_SCALE: f32 = 10_000.0;
const RATIO_EPSILON: f32 = 1e-4;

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

/// Upper left-sidebar sections that participate in vertical drag-resizing.
///
/// `Drives` is excluded because it remains anchored as a fixed-height footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResizableSidebarSection {
    Workspaces,
    Bookmarks,
    Folders,
}

impl ResizableSidebarSection {
    /// All resizable upper sections in top-to-bottom display order.
    pub const ALL: [Self; 3] = [Self::Workspaces, Self::Bookmarks, Self::Folders];

    /// Converts this resizable section into its corresponding [`SidebarSection`].
    pub const fn as_sidebar_section(self) -> SidebarSection {
        match self {
            Self::Workspaces => SidebarSection::Workspaces,
            Self::Bookmarks => SidebarSection::Bookmarks,
            Self::Folders => SidebarSection::Folders,
        }
    }
}

/// Persistent relative vertical height weights for the three resizable upper sidebar sections.
///
/// Stored as positive finite values summing to `1.0`. When a subset of sections is hidden,
/// visible sections normalize proportionally using these weights while hidden sections retain
/// their saved shares.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SidebarSectionRatios {
    pub workspaces: f32,
    pub bookmarks: f32,
    pub folders: f32,
}

impl Default for SidebarSectionRatios {
    fn default() -> Self {
        Self {
            workspaces: DEFAULT_WORKSPACES_RATIO,
            bookmarks: DEFAULT_BOOKMARKS_RATIO,
            folders: DEFAULT_FOLDERS_RATIO,
        }
    }
}

impl SidebarSectionRatios {
    /// Returns `true` when all three ratios match their default values.
    pub fn is_default(&self) -> bool {
        (self.workspaces - DEFAULT_WORKSPACES_RATIO).abs() < RATIO_EPSILON
            && (self.bookmarks - DEFAULT_BOOKMARKS_RATIO).abs() < RATIO_EPSILON
            && (self.folders - DEFAULT_FOLDERS_RATIO).abs() < RATIO_EPSILON
    }

    /// Returns the stored weight for `section`.
    pub const fn get(&self, section: ResizableSidebarSection) -> f32 {
        match section {
            ResizableSidebarSection::Workspaces => self.workspaces,
            ResizableSidebarSection::Bookmarks => self.bookmarks,
            ResizableSidebarSection::Folders => self.folders,
        }
    }

    /// Returns `section`'s normalized share among currently visible upper sections (summing to `1.0`).
    ///
    /// Flexbox only distributes the full container height when the sum of `flex_grow` weights is at
    /// least `1.0`, so callers should pass this normalized share to `flex_grow` rather than the raw
    /// stored weight.
    pub fn visible_share(
        &self,
        section: ResizableSidebarSection,
        visibility: SidebarVisibility,
    ) -> f32 {
        if !visibility.is_visible(section.as_sidebar_section()) {
            return 0.0;
        }
        let visible_sum: f32 = ResizableSidebarSection::ALL
            .into_iter()
            .filter(|candidate| visibility.is_visible(candidate.as_sidebar_section()))
            .map(|candidate| self.get(candidate))
            .sum();
        if !visible_sum.is_finite() || visible_sum <= 0.0 {
            return 1.0;
        }
        self.get(section) / visible_sum
    }

    /// Validates and normalizes ratios to positive finite values summing to `1.0`.
    ///
    /// Any non-finite or non-positive component falls back to [`Self::default`].
    /// Values below `MIN_PERSISTED_RATIO` are lifted to the floor while preserving an exact sum of
    /// `1.0` across all three sections.
    pub fn sanitized(self) -> Self {
        let values = [self.workspaces, self.bookmarks, self.folders];
        if values.iter().any(|v| !v.is_finite() || *v <= 0.0) {
            return Self::default();
        }
        let sum: f32 = values.iter().sum();
        if !sum.is_finite() || sum <= 0.0 {
            return Self::default();
        }

        let normalized = values.map(|v| v / sum);
        let excess = normalized.map(|v| (v - MIN_PERSISTED_RATIO).max(0.0));
        let excess_sum: f32 = excess.iter().sum();
        let remaining_budget = 1.0 - MIN_PERSISTED_RATIO * 3.0;
        let distributed = if excess_sum > 0.0 {
            excess.map(|e| MIN_PERSISTED_RATIO + remaining_budget * (e / excess_sum))
        } else {
            [1.0 / 3.0; 3]
        };

        let workspaces = round_ratio(distributed[0]);
        let bookmarks = round_ratio(distributed[1]);
        let folders = round_ratio(1.0 - workspaces - bookmarks);
        Self {
            workspaces,
            bookmarks,
            folders,
        }
    }

    /// Redistributes height weight between `upper` and `lower` for a vertical drag of `delta_px`.
    ///
    /// Positive `delta_px` expands `upper` and shrinks `lower`; negative `delta_px` moves the
    /// boundary upward. Both sections respect `min_section_height` relative to `container_height`,
    /// and the third section (whether visible or hidden) keeps its weight unchanged.
    pub fn resize_pair(
        &self,
        upper: ResizableSidebarSection,
        lower: ResizableSidebarSection,
        visible: SidebarVisibility,
        delta_px: f32,
        container_height: f32,
        min_section_height: f32,
    ) -> Self {
        if upper == lower
            || !visible.is_visible(upper.as_sidebar_section())
            || !visible.is_visible(lower.as_sidebar_section())
            || !delta_px.is_finite()
            || !container_height.is_finite()
            || container_height <= 0.0
            || !min_section_height.is_finite()
            || min_section_height < 0.0
        {
            return *self;
        }

        let visible_sum: f32 = ResizableSidebarSection::ALL
            .into_iter()
            .filter(|section| visible.is_visible(section.as_sidebar_section()))
            .map(|section| self.get(section))
            .sum();
        if !visible_sum.is_finite() || visible_sum <= 0.0 {
            return *self;
        }

        let pair_sum = self.get(upper) + self.get(lower);
        if !pair_sum.is_finite() || pair_sum <= 0.0 {
            return *self;
        }

        let delta_ratio = (delta_px / container_height) * visible_sum;
        let min_ratio =
            ((min_section_height / container_height) * visible_sum).max(MIN_PERSISTED_RATIO);

        let next_upper = if pair_sum <= min_ratio * 2.0 {
            pair_sum * 0.5
        } else {
            (self.get(upper) + delta_ratio).clamp(min_ratio, pair_sum - min_ratio)
        };
        let next_upper = round_ratio(next_upper);
        let next_lower = round_ratio((pair_sum - next_upper).max(0.0));

        let mut next = *self;
        next.set(upper, next_upper);
        next.set(lower, next_lower);
        next
    }

    const fn set(&mut self, section: ResizableSidebarSection, value: f32) {
        match section {
            ResizableSidebarSection::Workspaces => self.workspaces = value,
            ResizableSidebarSection::Bookmarks => self.bookmarks = value,
            ResizableSidebarSection::Folders => self.folders = value,
        }
    }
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

/// Persistent visibility, collapse-all restore state, and section height ratios for Kura's left sidebar.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(from = "RawSidebarState")]
pub struct SidebarState {
    #[serde(flatten)]
    visibility: SidebarVisibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restore_snapshot: Option<NonEmptySidebarVisibility>,
    #[serde(default, skip_serializing_if = "SidebarSectionRatios::is_default")]
    section_ratios: SidebarSectionRatios,
}

impl SidebarState {
    /// Creates a `SidebarState` with explicit section visibility, default ratios, and no restore snapshot.
    pub fn new(visibility: SidebarVisibility) -> Self {
        Self {
            visibility,
            restore_snapshot: None,
            section_ratios: SidebarSectionRatios::default(),
        }
    }

    /// Returns a copy with sanitized `section_ratios`.
    pub fn with_section_ratios(mut self, ratios: SidebarSectionRatios) -> Self {
        self.section_ratios = ratios.sanitized();
        self
    }

    /// Returns the current per-section visibility flags.
    pub const fn visibility(&self) -> SidebarVisibility {
        self.visibility
    }

    /// Returns the current relative vertical height ratios for the upper sidebar sections.
    pub const fn section_ratios(&self) -> SidebarSectionRatios {
        self.section_ratios
    }

    /// Replaces the stored section ratios, returning `true` when the sanitized value changed.
    pub fn set_section_ratios(&mut self, ratios: SidebarSectionRatios) -> bool {
        let next = ratios.sanitized();
        if self.section_ratios == next {
            return false;
        }
        self.section_ratios = next;
        true
    }

    /// Resets the stored section ratios to their defaults, returning `true` if they changed.
    pub fn reset_section_ratios(&mut self) -> bool {
        self.set_section_ratios(SidebarSectionRatios::default())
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
            self.restore_snapshot = NonEmptySidebarVisibility::try_new(self.visibility);
            self.visibility = SidebarVisibility::all_hidden();
        } else {
            self.visibility = self.restore_snapshot.take().map_or_else(
                SidebarVisibility::default,
                NonEmptySidebarVisibility::into_visibility,
            );
        }
    }
}

/// Non-empty visibility configuration guaranteed to have at least one visible section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
struct NonEmptySidebarVisibility(SidebarVisibility);

impl NonEmptySidebarVisibility {
    fn try_new(visibility: SidebarVisibility) -> Option<Self> {
        visibility.is_any_visible().then_some(Self(visibility))
    }

    const fn into_visibility(self) -> SidebarVisibility {
        self.0
    }
}

#[derive(Deserialize)]
struct RawSidebarState {
    #[serde(flatten)]
    visibility: SidebarVisibility,
    #[serde(default)]
    restore_snapshot: Option<SidebarVisibility>,
    #[serde(default)]
    section_ratios: SidebarSectionRatios,
}

impl From<RawSidebarState> for SidebarState {
    fn from(raw: RawSidebarState) -> Self {
        let restore_snapshot = if raw.visibility.is_any_visible() {
            None
        } else {
            raw.restore_snapshot
                .and_then(NonEmptySidebarVisibility::try_new)
        };
        Self {
            visibility: raw.visibility,
            restore_snapshot,
            section_ratios: raw.section_ratios.sanitized(),
        }
    }
}

const fn default_true() -> bool {
    true
}

fn round_ratio(value: f32) -> f32 {
    (value * RATIO_ROUND_SCALE).round() / RATIO_ROUND_SCALE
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
        let reserialized = serde_json::to_string(&state).expect("reserialize sidebar state");
        assert!(!reserialized.contains("restore_snapshot"));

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

    #[test]
    fn default_section_ratios_sum_to_one_and_are_omitted_on_serialization() {
        let state = SidebarState::default();
        let ratios = state.section_ratios();
        assert!(ratios.is_default());
        assert!(((ratios.workspaces + ratios.bookmarks + ratios.folders) - 1.0).abs() < 1e-4);

        let json = serde_json::to_string(&state).expect("serialize default sidebar");
        assert!(
            !json.contains("section_ratios"),
            "default ratios should be omitted from JSON: {json}"
        );

        let no_folders = SidebarVisibility::all_visible().without(SidebarSection::Folders);
        let ws_share = ratios.visible_share(ResizableSidebarSection::Workspaces, no_folders);
        let bm_share = ratios.visible_share(ResizableSidebarSection::Bookmarks, no_folders);
        let ft_share = ratios.visible_share(ResizableSidebarSection::Folders, no_folders);
        assert!((ws_share - 0.44).abs() < 1e-4);
        assert!((bm_share - 0.56).abs() < 1e-4);
        assert!(ft_share.abs() < 1e-6);
        assert!(((ws_share + bm_share) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn resize_pair_redistributes_only_adjacent_sections_and_clamps_to_min_height() {
        let start = SidebarSectionRatios::default();
        let all_visible = SidebarVisibility::all_visible();

        // Drag Workspaces | Bookmarks down by 60px in a 600px container (+0.10 to Workspaces).
        let expanded_ws = start.resize_pair(
            ResizableSidebarSection::Workspaces,
            ResizableSidebarSection::Bookmarks,
            all_visible,
            60.0,
            600.0,
            68.0,
        );
        assert!((expanded_ws.workspaces - 0.32).abs() < 1e-4);
        assert!((expanded_ws.bookmarks - 0.18).abs() < 1e-4);
        assert!((expanded_ws.folders - start.folders).abs() < 1e-4);

        // Extreme downward drag clamps Bookmarks at min_height / container_height (68 / 600).
        let clamped_down = start.resize_pair(
            ResizableSidebarSection::Workspaces,
            ResizableSidebarSection::Bookmarks,
            all_visible,
            500.0,
            600.0,
            68.0,
        );
        let min_ratio = 68.0 / 600.0;
        assert!((clamped_down.bookmarks - min_ratio).abs() < 1e-3);
        assert!((clamped_down.workspaces - (0.50 - min_ratio)).abs() < 1e-3);
        assert!((clamped_down.folders - start.folders).abs() < 1e-4);

        // Extreme upward drag clamps Workspaces at min_height / container_height.
        let clamped_up = start.resize_pair(
            ResizableSidebarSection::Workspaces,
            ResizableSidebarSection::Bookmarks,
            all_visible,
            -500.0,
            600.0,
            68.0,
        );
        assert!((clamped_up.workspaces - min_ratio).abs() < 1e-3);
        assert!((clamped_up.bookmarks - (0.50 - min_ratio)).abs() < 1e-3);
        assert!((clamped_up.folders - start.folders).abs() < 1e-4);
    }

    #[test]
    fn resize_pair_preserves_hidden_section_ratio_when_dragging_visible_siblings() {
        let start = SidebarSectionRatios::default();
        let no_bookmarks = SidebarVisibility::all_visible().without(SidebarSection::Bookmarks);

        // Visible sum = 0.22 + 0.50 = 0.72. Dragging +100px in a 720px container shifts
        // (100 / 720) * 0.72 = 0.10 from Folders to Workspaces while Bookmarks stays 0.28.
        let resized = start.resize_pair(
            ResizableSidebarSection::Workspaces,
            ResizableSidebarSection::Folders,
            no_bookmarks,
            100.0,
            720.0,
            68.0,
        );
        assert!((resized.workspaces - 0.32).abs() < 1e-4);
        assert!((resized.folders - 0.40).abs() < 1e-4);
        assert!((resized.bookmarks - start.bookmarks).abs() < 1e-4);
        assert!(((resized.workspaces + resized.bookmarks + resized.folders) - 1.0).abs() < 1e-4);

        // Attempting to resize involving a hidden section is a no-op.
        let ignored = start.resize_pair(
            ResizableSidebarSection::Workspaces,
            ResizableSidebarSection::Bookmarks,
            no_bookmarks,
            50.0,
            600.0,
            68.0,
        );
        assert_eq!(ignored, start);
    }

    #[test]
    fn resize_pair_handles_tiny_or_invalid_containers_safely() {
        let start = SidebarSectionRatios::default();
        let all_visible = SidebarVisibility::all_visible();

        assert_eq!(
            start.resize_pair(
                ResizableSidebarSection::Workspaces,
                ResizableSidebarSection::Bookmarks,
                all_visible,
                40.0,
                0.0,
                68.0,
            ),
            start
        );
        assert_eq!(
            start.resize_pair(
                ResizableSidebarSection::Workspaces,
                ResizableSidebarSection::Bookmarks,
                all_visible,
                f32::NAN,
                600.0,
                68.0,
            ),
            start
        );

        // Container smaller than 2 * min_height splits the pair evenly without panicking.
        let tiny = start.resize_pair(
            ResizableSidebarSection::Workspaces,
            ResizableSidebarSection::Bookmarks,
            all_visible,
            200.0,
            100.0,
            68.0,
        );
        assert!((tiny.workspaces - 0.25).abs() < 1e-4);
        assert!((tiny.bookmarks - 0.25).abs() < 1e-4);
        assert!((tiny.folders - start.folders).abs() < 1e-4);
    }

    #[test]
    fn section_ratios_round_trip_and_sanitize_corrupt_json() {
        let mut state = SidebarState::default();
        assert!(state.set_section_ratios(SidebarSectionRatios {
            workspaces: 0.30,
            bookmarks: 0.25,
            folders: 0.45,
        }));
        assert!(!state.set_section_ratios(SidebarSectionRatios {
            workspaces: 0.30,
            bookmarks: 0.25,
            folders: 0.45,
        }));

        let json = serde_json::to_string(&state).expect("serialize custom ratios");
        assert!(json.contains("section_ratios"));
        let parsed: SidebarState = serde_json::from_str(&json).expect("deserialize custom ratios");
        assert_eq!(parsed.section_ratios(), state.section_ratios());

        assert!(state.reset_section_ratios());
        assert!(!state.reset_section_ratios());
        assert!(state.section_ratios().is_default());

        // Negative or zero values fall back to defaults.
        let invalid_json = r#"{
            "workspaces": true,
            "bookmarks": true,
            "folders": true,
            "drives": true,
            "section_ratios": {
                "workspaces": -0.2,
                "bookmarks": 0.5,
                "folders": 0.7
            }
        }"#;
        let fallback: SidebarState =
            serde_json::from_str(invalid_json).expect("parse invalid ratio json");
        assert_eq!(fallback.section_ratios(), SidebarSectionRatios::default());

        // Unnormalized extreme positive values are lifted to the floor and sum exactly to 1.0.
        for extreme_json in [
            r#"{"section_ratios": {"workspaces": 0.001, "bookmarks": 2.0, "folders": 2.0}}"#,
            r#"{"section_ratios": {"workspaces": 100.0, "bookmarks": 100.0, "folders": 0.001}}"#,
            r#"{"section_ratios": {"workspaces": 0.001, "bookmarks": 0.001, "folders": 100.0}}"#,
        ] {
            let normalized: SidebarState =
                serde_json::from_str(extreme_json).expect("parse extreme ratio json");
            let r = normalized.section_ratios();
            assert!(
                r.workspaces >= MIN_PERSISTED_RATIO - 1e-4
                    && r.bookmarks >= MIN_PERSISTED_RATIO - 1e-4
                    && r.folders >= MIN_PERSISTED_RATIO - 1e-4,
                "expected all components >= {MIN_PERSISTED_RATIO}, got {r:?}"
            );
            assert!(
                ((r.workspaces + r.bookmarks + r.folders) - 1.0).abs() < 1e-4,
                "expected exact sum 1.0, got {r:?}"
            );
        }
    }
}
