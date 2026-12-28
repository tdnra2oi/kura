use crate::model::{TabId, WorkspaceId};
use crate::path::{display_name_for_path, paths_equal};
use crate::workspace::WorkspaceManager;
use std::cmp::Reverse;
use std::path::PathBuf;

/// Category of an entry surfaced in the `Ctrl+K` quick switcher palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickSwitcherKind {
    Tab,
    Bookmark,
}

/// Whether a quick switcher candidate belongs to the currently active workspace
/// or another workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickSwitcherScope {
    ActiveWorkspace,
    OtherWorkspace,
}

/// Destination activated when a user confirms a quick switcher candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickSwitcherTarget {
    Tab {
        workspace_id: WorkspaceId,
        tab_id: TabId,
    },
    Bookmark {
        workspace_id: WorkspaceId,
        path: PathBuf,
    },
}

impl QuickSwitcherTarget {
    /// Returns the workspace that owns this target.
    pub fn workspace_id(&self) -> WorkspaceId {
        match self {
            Self::Tab { workspace_id, .. } | Self::Bookmark { workspace_id, .. } => *workspace_id,
        }
    }
}

/// Snapshot of a single tab or bookmark entry searchable from the quick switcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickSwitcherCandidate {
    pub target: QuickSwitcherTarget,
    pub kind: QuickSwitcherKind,
    pub scope: QuickSwitcherScope,
    pub workspace_name: String,
    pub title: String,
    pub path: PathBuf,
    pub path_display: String,
    pub is_active_tab: bool,
    pub is_bookmarked: bool,
}

/// Ranked search result pointing back to a [`QuickSwitcherCandidate`] by index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickSwitcherMatch {
    pub candidate_index: usize,
    pub score: i32,
    pub title_match_indices: Vec<usize>,
    pub path_match_indices: Vec<usize>,
}

/// Collects quick switcher candidates across all workspaces in default display order:
///
/// 1. Active workspace open `Tabs`
/// 2. Active workspace `Bookmarks` not already open as a tab
/// 3. Other workspaces' open `Tabs`
/// 4. Other workspaces' `Bookmarks` not already open as a tab in that workspace
///
/// When a bookmark matches an already-open tab in the same workspace, the tab entry
/// carries `is_bookmarked = true` and the duplicate bookmark row is omitted.
pub fn collect_candidates(workspaces: &WorkspaceManager) -> Vec<QuickSwitcherCandidate> {
    let active_ws_id = workspaces.active_workspace_id();
    let mut candidates = Vec::new();

    if let Some(active_ws) = workspaces.workspace(active_ws_id) {
        push_workspace_tabs(
            active_ws,
            QuickSwitcherScope::ActiveWorkspace,
            &mut candidates,
        );
        push_workspace_unopened_bookmarks(
            active_ws,
            QuickSwitcherScope::ActiveWorkspace,
            &mut candidates,
        );
    }

    for ws in workspaces.workspaces() {
        if ws.id() == active_ws_id {
            continue;
        }
        push_workspace_tabs(ws, QuickSwitcherScope::OtherWorkspace, &mut candidates);
        push_workspace_unopened_bookmarks(ws, QuickSwitcherScope::OtherWorkspace, &mut candidates);
    }

    candidates
}

/// Filters and ranks `candidates` against `query` using case-insensitive Unicode
/// substring and fuzzy subsequence matching across folder title, full path, and workspace name.
///
/// Whitespace-separated terms are evaluated with AND semantics so queries like
/// `"work docs"` narrow by both workspace and folder/path. Empty or whitespace-only
/// queries preserve the original collected candidate order.
pub fn search_candidates(
    candidates: &[QuickSwitcherCandidate],
    query: &str,
) -> Vec<QuickSwitcherMatch> {
    let terms: Vec<Vec<char>> = query
        .split_whitespace()
        .map(|term| term.to_lowercase().chars().collect::<Vec<char>>())
        .filter(|term| !term.is_empty())
        .collect();

    if terms.is_empty() {
        return (0..candidates.len())
            .map(|candidate_index| QuickSwitcherMatch {
                candidate_index,
                score: 0,
                title_match_indices: Vec::new(),
                path_match_indices: Vec::new(),
            })
            .collect();
    }

    let mut matches: Vec<QuickSwitcherMatch> = candidates
        .iter()
        .enumerate()
        .filter_map(|(candidate_index, candidate)| {
            score_candidate(candidate_index, candidate, &terms)
        })
        .collect();

    matches.sort_by_key(|m| (Reverse(m.score), m.candidate_index));
    matches
}

fn push_workspace_tabs(
    ws: &crate::workspace::Workspace,
    scope: QuickSwitcherScope,
    out: &mut Vec<QuickSwitcherCandidate>,
) {
    let ws_id = ws.id();
    let ws_name = ws.name();
    let active_tab_id = ws.active_tab_id();

    for tab in ws.tabs() {
        let is_active_tab = scope == QuickSwitcherScope::ActiveWorkspace && tab.id == active_tab_id;
        out.push(QuickSwitcherCandidate {
            target: QuickSwitcherTarget::Tab {
                workspace_id: ws_id,
                tab_id: tab.id,
            },
            kind: QuickSwitcherKind::Tab,
            scope,
            workspace_name: ws_name.to_string(),
            title: tab.title.clone(),
            path: tab.current_path.clone(),
            path_display: tab.current_path.display().to_string(),
            is_active_tab,
            is_bookmarked: ws.is_bookmarked(&tab.current_path),
        });
    }
}

fn push_workspace_unopened_bookmarks(
    ws: &crate::workspace::Workspace,
    scope: QuickSwitcherScope,
    out: &mut Vec<QuickSwitcherCandidate>,
) {
    let ws_id = ws.id();
    let ws_name = ws.name();

    for bookmark_path in ws.bookmarks() {
        let already_open = ws
            .tabs()
            .iter()
            .any(|tab| paths_equal(&tab.current_path, bookmark_path));
        if already_open {
            continue;
        }
        out.push(QuickSwitcherCandidate {
            target: QuickSwitcherTarget::Bookmark {
                workspace_id: ws_id,
                path: bookmark_path.clone(),
            },
            kind: QuickSwitcherKind::Bookmark,
            scope,
            workspace_name: ws_name.to_string(),
            title: display_name_for_path(bookmark_path),
            path: bookmark_path.clone(),
            path_display: bookmark_path.display().to_string(),
            is_active_tab: false,
            is_bookmarked: true,
        });
    }
}

struct LoweredText {
    chars: Vec<char>,
    orig_indices: Vec<usize>,
}

impl LoweredText {
    fn from_str(text: &str) -> Self {
        let mut chars = Vec::with_capacity(text.len());
        let mut orig_indices = Vec::with_capacity(text.len());
        for (orig_ix, ch) in text.chars().enumerate() {
            for lower_ch in ch.to_lowercase() {
                chars.push(lower_ch);
                orig_indices.push(orig_ix);
            }
        }
        Self {
            chars,
            orig_indices,
        }
    }

    fn map_indices(&self, lowered_positions: &[usize]) -> Vec<usize> {
        let mut mapped = Vec::with_capacity(lowered_positions.len());
        for &pos in lowered_positions {
            if let Some(&orig_ix) = self.orig_indices.get(pos)
                && mapped.last().copied() != Some(orig_ix)
            {
                mapped.push(orig_ix);
            }
        }
        mapped
    }
}

struct FieldMatch {
    score: i32,
    positions: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FuzzyMode {
    /// Allows fuzzy subsequence matching at any character position (used for short folder names).
    AnyChar,
    /// Requires the first match and every non-consecutive jump to land on a word/path boundary
    /// so unrelated letters scattered inside long paths (e.g. `Us[e]r[s]\ta[d]a` for `ESD`)
    /// do not produce false positives.
    WordBoundaryOnly,
}

fn score_candidate(
    candidate_index: usize,
    candidate: &QuickSwitcherCandidate,
    terms: &[Vec<char>],
) -> Option<QuickSwitcherMatch> {
    let title = LoweredText::from_str(&candidate.title);
    let path = LoweredText::from_str(&candidate.path_display);
    let workspace = LoweredText::from_str(&candidate.workspace_name);

    let mut total_score = scope_kind_bonus(candidate.scope, candidate.kind);
    let mut title_match_indices = Vec::new();
    let mut path_match_indices = Vec::new();

    for term in terms {
        let title_hit = match_field(&title.chars, term, FuzzyMode::AnyChar);
        let path_hit = match_field(&path.chars, term, FuzzyMode::WordBoundaryOnly);
        let ws_hit = match_field(&workspace.chars, term, FuzzyMode::WordBoundaryOnly);

        let title_weighted = title_hit.as_ref().map(|hit| hit.score * 3);
        let path_weighted = path_hit.as_ref().map(|hit| hit.score);
        let ws_weighted = ws_hit.as_ref().map(|hit| hit.score / 2);

        let best = [title_weighted, path_weighted, ws_weighted]
            .into_iter()
            .flatten()
            .max()?;

        total_score += best;

        if let Some(hit) = title_hit {
            merge_sorted_indices(&mut title_match_indices, &title.map_indices(&hit.positions));
        } else if let Some(hit) = path_hit {
            merge_sorted_indices(&mut path_match_indices, &path.map_indices(&hit.positions));
        }
    }

    Some(QuickSwitcherMatch {
        candidate_index,
        score: total_score,
        title_match_indices,
        path_match_indices,
    })
}

fn scope_kind_bonus(scope: QuickSwitcherScope, kind: QuickSwitcherKind) -> i32 {
    match (scope, kind) {
        (QuickSwitcherScope::ActiveWorkspace, QuickSwitcherKind::Tab) => 30,
        (QuickSwitcherScope::ActiveWorkspace, QuickSwitcherKind::Bookmark) => 15,
        (QuickSwitcherScope::OtherWorkspace, QuickSwitcherKind::Tab) => 5,
        (QuickSwitcherScope::OtherWorkspace, QuickSwitcherKind::Bookmark) => 0,
    }
}

fn match_field(haystack: &[char], needle: &[char], fuzzy_mode: FuzzyMode) -> Option<FieldMatch> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }

    // 1. Exact match
    if haystack == needle {
        return Some(FieldMatch {
            score: 1000,
            positions: (0..haystack.len()).collect(),
        });
    }

    let length_penalty = (haystack.len().saturating_sub(needle.len())).min(120) as i32;

    // 2. Prefix match
    if haystack.starts_with(needle) {
        return Some(FieldMatch {
            score: 850 - length_penalty,
            positions: (0..needle.len()).collect(),
        });
    }

    // 3. Contiguous substring match (preferring word/path boundary starts)
    if let Some((start, at_boundary)) = find_best_substring(haystack, needle) {
        let base = if at_boundary { 700 } else { 550 };
        let position_penalty = start.min(60) as i32;
        return Some(FieldMatch {
            score: base - length_penalty - position_penalty,
            positions: (start..start + needle.len()).collect(),
        });
    }

    // 4. Fuzzy subsequence match
    find_best_fuzzy(haystack, needle, fuzzy_mode)
}

fn find_best_substring(haystack: &[char], needle: &[char]) -> Option<(usize, bool)> {
    let mut best: Option<(usize, bool)> = None;
    let last_start = haystack.len().checked_sub(needle.len())?;

    for start in 0..=last_start {
        if &haystack[start..start + needle.len()] == needle {
            let at_boundary = is_word_boundary(haystack, start);
            match best {
                None => best = Some((start, at_boundary)),
                Some((_, false)) if at_boundary => {
                    best = Some((start, true));
                    break;
                }
                _ => {}
            }
            if at_boundary {
                break;
            }
        }
    }

    best
}

fn find_best_fuzzy(
    haystack: &[char],
    needle: &[char],
    fuzzy_mode: FuzzyMode,
) -> Option<FieldMatch> {
    let mut best: Option<FieldMatch> = None;

    for start in 0..haystack.len() {
        if haystack[start] != needle[0] {
            continue;
        }
        if fuzzy_mode == FuzzyMode::WordBoundaryOnly && !is_word_boundary(haystack, start) {
            continue;
        }
        let mut positions = Vec::with_capacity(needle.len());
        positions.push(start);

        let mut score = 300;
        if start == 0 {
            score += 25;
        } else if is_word_boundary(haystack, start) {
            score += 20;
        }

        let mut prev = start;
        let mut search_from = start + 1;
        let mut matched_all = true;
        for &target_ch in &needle[1..] {
            let found_pos = match fuzzy_mode {
                FuzzyMode::AnyChar => haystack[search_from..]
                    .iter()
                    .position(|&c| c == target_ch)
                    .map(|rel| search_from + rel),
                FuzzyMode::WordBoundaryOnly => {
                    if search_from < haystack.len() && haystack[search_from] == target_ch {
                        Some(search_from)
                    } else {
                        haystack[search_from..]
                            .iter()
                            .enumerate()
                            .find_map(|(rel, &c)| {
                                let pos = search_from + rel;
                                (c == target_ch && is_word_boundary(haystack, pos)).then_some(pos)
                            })
                    }
                }
            };

            if let Some(pos) = found_pos {
                if pos == prev + 1 {
                    score += 30;
                } else {
                    if is_word_boundary(haystack, pos) {
                        score += 20;
                    }
                    let gap = (pos - prev - 1).min(20) as i32;
                    score -= gap * 3;
                }
                positions.push(pos);
                prev = pos;
                search_from = pos + 1;
            } else {
                matched_all = false;
                break;
            }
        }

        if !matched_all {
            if fuzzy_mode == FuzzyMode::AnyChar {
                break;
            }
            continue;
        }

        score -= (haystack.len().min(200) as i32) / 4;
        if best.as_ref().is_none_or(|current| score > current.score) {
            best = Some(FieldMatch { score, positions });
        }
    }

    best
}

fn is_word_boundary(chars: &[char], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    matches!(chars[index - 1], '\\' | '/' | '-' | '_' | '.' | ' ' | ':')
}

fn merge_sorted_indices(dest: &mut Vec<usize>, incoming: &[usize]) {
    dest.extend_from_slice(incoming);
    dest.sort_unstable();
    dest.dedup();
}

#[cfg(test)]
mod tests {
    use super::{
        QuickSwitcherKind, QuickSwitcherScope, QuickSwitcherTarget, collect_candidates,
        search_candidates,
    };
    use crate::path::display_name_for_path;
    use crate::session::{PersistedTab, PersistedWorkspace, SessionData};
    use crate::sidebar::SidebarState;
    use crate::workspace::WorkspaceManager;
    use std::path::PathBuf;

    fn tab(path: &str) -> PersistedTab {
        let path_buf = PathBuf::from(path);
        PersistedTab {
            title: display_name_for_path(&path_buf),
            current_path: path_buf,
        }
    }

    fn multi_workspace_manager() -> WorkspaceManager {
        WorkspaceManager::from_session(SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "Dev".to_string(),
                    bookmarks: vec![
                        PathBuf::from("projects/kura"),
                        PathBuf::from("projects/archive_docs"),
                    ],
                    tabs: vec![tab("projects/kura"), tab("projects/kura/crates/kura-core")],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Finance".to_string(),
                    bookmarks: vec![
                        PathBuf::from("office/2026/invoices"),
                        PathBuf::from("office/2026/receipts"),
                    ],
                    tabs: vec![tab("office/2026/invoices"), tab("office/議事録_2026")],
                    active_index: 0,
                },
            ],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        })
    }

    #[test]
    fn collect_candidates_orders_active_then_other_and_deduplicates_open_bookmarks() {
        let mgr = multi_workspace_manager();
        let candidates = collect_candidates(&mgr);

        // Dev tabs (2) + Dev unopened bookmarks (1: archive_docs)
        // + Finance tabs (2) + Finance unopened bookmarks (1: receipts) = 6
        assert_eq!(candidates.len(), 6);

        // Active workspace tabs
        assert_eq!(candidates[0].title, "kura");
        assert_eq!(candidates[0].scope, QuickSwitcherScope::ActiveWorkspace);
        assert_eq!(candidates[0].kind, QuickSwitcherKind::Tab);
        assert!(candidates[0].is_active_tab);
        assert!(candidates[0].is_bookmarked);

        assert_eq!(candidates[1].title, "kura-core");
        assert_eq!(candidates[1].scope, QuickSwitcherScope::ActiveWorkspace);
        assert_eq!(candidates[1].kind, QuickSwitcherKind::Tab);
        assert!(!candidates[1].is_active_tab);
        assert!(!candidates[1].is_bookmarked);

        // Active workspace unopened bookmark (`projects/kura` was deduplicated)
        assert_eq!(candidates[2].title, "archive_docs");
        assert_eq!(candidates[2].scope, QuickSwitcherScope::ActiveWorkspace);
        assert_eq!(candidates[2].kind, QuickSwitcherKind::Bookmark);
        assert!(candidates[2].is_bookmarked);
        assert!(matches!(
            candidates[2].target,
            QuickSwitcherTarget::Bookmark { .. }
        ));

        // Other workspace tabs
        assert_eq!(candidates[3].title, "invoices");
        assert_eq!(candidates[3].scope, QuickSwitcherScope::OtherWorkspace);
        assert_eq!(candidates[3].kind, QuickSwitcherKind::Tab);
        assert_eq!(candidates[3].workspace_name, "Finance");
        assert!(!candidates[3].is_active_tab);
        assert!(candidates[3].is_bookmarked);

        assert_eq!(candidates[4].title, "議事録_2026");
        assert_eq!(candidates[4].scope, QuickSwitcherScope::OtherWorkspace);
        assert_eq!(candidates[4].kind, QuickSwitcherKind::Tab);

        // Other workspace unopened bookmark (`invoices` was deduplicated)
        assert_eq!(candidates[5].title, "receipts");
        assert_eq!(candidates[5].scope, QuickSwitcherScope::OtherWorkspace);
        assert_eq!(candidates[5].kind, QuickSwitcherKind::Bookmark);
        assert_eq!(candidates[5].workspace_name, "Finance");
    }

    #[test]
    fn empty_or_whitespace_query_preserves_collected_order() {
        let mgr = multi_workspace_manager();
        let candidates = collect_candidates(&mgr);

        let empty_matches = search_candidates(&candidates, "");
        let space_matches = search_candidates(&candidates, "   \t ");

        let expected: Vec<usize> = (0..candidates.len()).collect();
        assert_eq!(
            empty_matches
                .iter()
                .map(|m| m.candidate_index)
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            space_matches
                .iter()
                .map(|m| m.candidate_index)
                .collect::<Vec<_>>(),
            expected
        );
    }

    #[test]
    fn matches_folder_name_substring_fuzzy_path_unicode_and_workspace_terms() {
        let mgr = multi_workspace_manager();
        let candidates = collect_candidates(&mgr);

        // Exact folder name ranks ahead of prefix match (`kura` before `kura-core`).
        let kura = search_candidates(&candidates, "KURA");
        assert_eq!(candidates[kura[0].candidate_index].title, "kura");
        assert_eq!(candidates[kura[1].candidate_index].title, "kura-core");
        assert_eq!(kura[0].title_match_indices, vec![0, 1, 2, 3]);

        // Fuzzy subsequence on folder name (`kcr` -> `kura-core`).
        let fuzzy = search_candidates(&candidates, "kcr");
        assert_eq!(fuzzy.len(), 1);
        assert_eq!(candidates[fuzzy[0].candidate_index].title, "kura-core");
        assert_eq!(fuzzy[0].title_match_indices, vec![0, 5, 7]);

        // Full path substring (`crates/kura` or `2026`).
        let by_path = search_candidates(&candidates, "crates");
        assert_eq!(by_path.len(), 1);
        assert_eq!(candidates[by_path[0].candidate_index].title, "kura-core");
        assert_ne!(by_path[0].path_match_indices, Vec::<usize>::new());

        // Unicode / Japanese folder name.
        let jp = search_candidates(&candidates, "議事録");
        assert_eq!(jp.len(), 1);
        assert_eq!(candidates[jp[0].candidate_index].title, "議事録_2026");

        // Multi-term AND query combining workspace name and folder name.
        let ws_and_folder = search_candidates(&candidates, "finance rec");
        assert_eq!(ws_and_folder.len(), 1);
        assert_eq!(
            candidates[ws_and_folder[0].candidate_index].title,
            "receipts"
        );

        // Non-matching query returns empty.
        assert_eq!(
            search_candidates(&candidates, "nonexistent_xyz"),
            Vec::new()
        );
    }

    #[test]
    fn active_workspace_tab_wins_tie_against_other_workspace_with_same_folder_name() {
        let mgr = WorkspaceManager::from_session(SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "Work".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![tab("work/docs")],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Personal".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![tab("home/docs")],
                    active_index: 0,
                },
            ],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        });

        let candidates = collect_candidates(&mgr);
        let matches = search_candidates(&candidates, "docs");

        assert_eq!(matches.len(), 2);
        assert_eq!(
            candidates[matches[0].candidate_index].scope,
            QuickSwitcherScope::ActiveWorkspace
        );
        assert_eq!(
            candidates[matches[1].candidate_index].scope,
            QuickSwitcherScope::OtherWorkspace
        );
    }

    #[test]
    fn full_path_fuzzy_ignores_mid_word_scatter_but_matches_segment_boundaries() {
        let mgr = WorkspaceManager::from_session(SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "Default".to_string(),
                    bookmarks: vec![
                        PathBuf::from("Users/alice/Desktop"),
                        PathBuf::from("Users/alice/Documents"),
                    ],
                    tabs: vec![tab("Users/alice")],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Workspace 2".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![tab("ESD")],
                    active_index: 0,
                },
            ],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        });

        let candidates = collect_candidates(&mgr);

        // `ESD` must NOT match `Users/alice/Desktop` via mid-word `Us[e]r[s]/alice/[D]esktop`.
        let esd = search_candidates(&candidates, "ESD");
        assert_eq!(esd.len(), 1);
        assert_eq!(candidates[esd[0].candidate_index].title, "ESD");

        // Boundary-aligned path fuzzy (`uad` -> `Users/alice/Desktop` and `Users/alice/Documents`)
        // still matches cleanly.
        let boundary = search_candidates(&candidates, "uad");
        assert_eq!(boundary.len(), 2);
        assert_eq!(candidates[boundary[0].candidate_index].title, "Desktop");
        assert_eq!(candidates[boundary[1].candidate_index].title, "Documents");
        assert_ne!(boundary[0].path_match_indices, Vec::<usize>::new());
    }
}
