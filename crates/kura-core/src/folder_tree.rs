use crate::path::{normalize_path, paths_equal};
use std::path::{Component, Path, PathBuf};

/// Lazy-loading state of a directory node in [`FolderTree`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadState {
    Unloaded,
    Loaded,
}

/// Single directory node in the hierarchical folder tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderNode {
    pub path: PathBuf,
    pub label: String,
    pub expanded: bool,
    pub load_state: LoadState,
    pub children: Vec<FolderNode>,
}

impl FolderNode {
    /// Returns `true` when the node has not been read yet or has loaded child directories.
    pub fn can_expand(&self) -> bool {
        self.load_state == LoadState::Unloaded || !self.children.is_empty()
    }
}

/// Flattened, display-ready snapshot of a visible node in [`FolderTree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleFolderNode {
    pub path: PathBuf,
    pub label: String,
    pub depth: usize,
    pub expanded: bool,
    pub can_expand: bool,
    pub is_selected: bool,
}

/// GPUI-independent state manager for the lazily loaded sidebar folder tree.
#[derive(Debug, Clone)]
pub struct FolderTree {
    roots: Vec<FolderNode>,
    selected_path: Option<PathBuf>,
}

impl FolderTree {
    /// Builds a folder tree with normalized, deduplicated root nodes without touching disk.
    pub fn new(roots: Vec<PathBuf>) -> Self {
        let mut unique_roots: Vec<FolderNode> = Vec::new();
        for root in roots {
            let normalized = normalize_path(&root);
            if normalized.as_os_str().is_empty() {
                continue;
            }
            if unique_roots
                .iter()
                .any(|existing| paths_equal(&existing.path, &normalized))
            {
                continue;
            }
            unique_roots.push(FolderNode::new_unloaded(normalized));
        }

        Self {
            roots: unique_roots,
            selected_path: None,
        }
    }

    /// Returns the root nodes in display order.
    pub fn roots(&self) -> &[FolderNode] {
        &self.roots
    }

    /// Returns the currently selected (active) directory path, if any.
    pub fn selected_path(&self) -> Option<&Path> {
        self.selected_path.as_deref()
    }

    /// Returns a depth-first flattened list of currently visible nodes.
    pub fn visible_nodes(&self) -> Vec<VisibleFolderNode> {
        let mut out = Vec::new();
        for root in &self.roots {
            collect_visible(root, 0, self.selected_path.as_deref(), &mut out);
        }
        out
    }

    /// Returns the visible row index of the currently selected path, if visible.
    pub fn selected_visible_index(&self) -> Option<usize> {
        let selected = self.selected_path.as_deref()?;
        let mut index = 0usize;
        for root in &self.roots {
            if let Some(found) = find_visible_index(root, selected, &mut index) {
                return Some(found);
            }
        }
        None
    }

    /// Returns `Some(true)` if the node at `path` is already loaded, `Some(false)` if unloaded,
    /// or `None` if `path` is not currently in the tree.
    pub fn is_node_loaded(&self, path: &Path) -> Option<bool> {
        let normalized = normalize_path(path);
        find_node(&self.roots, &normalized).map(|node| node.load_state == LoadState::Loaded)
    }

    /// Returns `Some(true)` if the node at `path` is currently expanded, `Some(false)` if
    /// collapsed, or `None` if `path` is not currently in the tree.
    pub fn is_node_expanded(&self, path: &Path) -> Option<bool> {
        let normalized = normalize_path(path);
        find_node(&self.roots, &normalized).map(|node| node.expanded)
    }

    /// Updates the selected path highlight without reading disk or changing expansion state.
    pub fn set_selected_path(&mut self, target: Option<&Path>) {
        self.selected_path = target
            .map(normalize_path)
            .filter(|path| !path.as_os_str().is_empty());
    }

    /// Collects all currently expanded node paths in depth-first order.
    pub fn expanded_paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for root in &self.roots {
            collect_expanded_paths(root, &mut out);
        }
        out
    }

    /// Returns all strict ancestor paths along the root-to-`target` chain, regardless of
    /// current load or expansion state.
    pub fn strict_ancestor_paths(&self, target: &Path) -> Vec<PathBuf> {
        let normalized = normalize_path(target);
        if normalized.as_os_str().is_empty() {
            return Vec::new();
        }
        let target_comps: Vec<Component<'_>> = normalized.components().collect();
        let Some((root_ix, prefix_len)) = find_best_root_index(&self.roots, &target_comps) else {
            return Vec::new();
        };

        let mut ancestors = Vec::with_capacity(target_comps.len().saturating_sub(prefix_len));
        let mut current_path = self.roots[root_ix].path.clone();
        for comp in &target_comps[prefix_len..] {
            ancestors.push(current_path.clone());
            current_path = normalize_path(&current_path.join(comp.as_os_str()));
        }
        ancestors
    }

    /// Returns the strict ancestor paths along the root-to-`target` chain that must be read
    /// from disk before [`Self::reveal_path_with`] can expose `target` without touching disk.
    ///
    /// An empty return value means all required ancestors are already loaded in memory.
    pub fn paths_to_load_for_reveal(&self, target: &Path) -> Vec<PathBuf> {
        let normalized = normalize_path(target);
        if normalized.as_os_str().is_empty() {
            return Vec::new();
        }
        let target_comps: Vec<Component<'_>> = normalized.components().collect();
        let Some((root_ix, prefix_len)) = find_best_root_index(&self.roots, &target_comps) else {
            return Vec::new();
        };

        let mut to_load = Vec::new();
        let mut current_opt: Option<&FolderNode> = Some(&self.roots[root_ix]);
        let mut current_path = self.roots[root_ix].path.clone();

        for comp in &target_comps[prefix_len..] {
            let next_path = normalize_path(&current_path.join(comp.as_os_str()));
            if let Some(node) = current_opt {
                if node.load_state == LoadState::Unloaded {
                    to_load.push(current_path.clone());
                    current_opt = None;
                } else if let Some(child) = node
                    .children
                    .iter()
                    .find(|child| paths_equal(&child.path, &next_path))
                {
                    current_opt = Some(child);
                } else {
                    // Loaded parent does not contain the expected next segment (e.g. externally
                    // created folder); reload this parent and any deeper ancestors.
                    to_load.push(current_path.clone());
                    current_opt = None;
                }
            } else {
                to_load.push(current_path.clone());
            }
            current_path = next_path;
        }

        to_load
    }

    /// Applies an asynchronously fetched subdirectory listing to the node at `path`.
    ///
    /// Returns `true` if visible tree state changed.
    pub fn apply_loaded_children(
        &mut self,
        path: &Path,
        result: Result<Vec<PathBuf>, String>,
        expand_if_non_empty: bool,
    ) -> bool {
        let normalized = normalize_path(path);
        let Some(node) = find_node_mut(&mut self.roots, &normalized) else {
            return false;
        };
        let was_unloaded = node.load_state == LoadState::Unloaded;
        let was_expanded = node.expanded;
        apply_children_result(node, false, result);
        if expand_if_non_empty && !node.children.is_empty() {
            node.expanded = true;
            true
        } else {
            node.expanded = false;
            was_unloaded || was_expanded
        }
    }

    /// Toggles expansion of `path` using a caller-supplied directory reader.
    pub fn toggle_expand_with<F>(&mut self, path: &Path, reader: &mut F) -> bool
    where
        F: FnMut(&Path) -> Result<Vec<PathBuf>, String>,
    {
        let normalized = normalize_path(path);
        let Some(node) = find_node_mut(&mut self.roots, &normalized) else {
            return false;
        };
        if node.expanded {
            node.expanded = false;
            return true;
        }
        expand_node(node, reader)
    }

    /// Expands `path` using a caller-supplied directory reader.
    pub fn expand_with<F>(&mut self, path: &Path, reader: &mut F) -> bool
    where
        F: FnMut(&Path) -> Result<Vec<PathBuf>, String>,
    {
        let normalized = normalize_path(path);
        let Some(node) = find_node_mut(&mut self.roots, &normalized) else {
            return false;
        };
        if node.expanded {
            return false;
        }
        expand_node(node, reader)
    }

    /// Collapses `path` while preserving its loaded children and descendant expansion flags.
    ///
    /// Returns `true` if the node changed from expanded to collapsed.
    pub fn collapse(&mut self, path: &Path) -> bool {
        let normalized = normalize_path(path);
        let Some(node) = find_node_mut(&mut self.roots, &normalized) else {
            return false;
        };
        if !node.expanded {
            return false;
        }
        node.expanded = false;
        true
    }

    /// Clears the active selection highlight without altering expansion state.
    pub fn clear_selection(&mut self) {
        self.selected_path = None;
    }

    /// Selects and reveals `target` using a caller-supplied directory reader.
    pub fn reveal_path_with<F>(&mut self, target: &Path, reader: &mut F) -> bool
    where
        F: FnMut(&Path) -> Result<Vec<PathBuf>, String>,
    {
        let normalized = normalize_path(target);
        if normalized.as_os_str().is_empty() {
            self.selected_path = None;
            return false;
        }
        self.selected_path = Some(normalized.clone());

        let target_comps: Vec<Component<'_>> = normalized.components().collect();
        let Some((root_ix, prefix_len)) = find_best_root_index(&self.roots, &target_comps) else {
            return false;
        };

        let mut current = &mut self.roots[root_ix];
        for comp in &target_comps[prefix_len..] {
            let next_path = normalize_path(&current.path.join(comp.as_os_str()));
            let was_loaded = current.load_state == LoadState::Loaded;
            if !was_loaded {
                load_node_children(current, false, reader);
            }

            let mut child_ix = current
                .children
                .iter()
                .position(|child| paths_equal(&child.path, &next_path));

            if child_ix.is_none() && was_loaded {
                load_node_children(current, true, reader);
                child_ix = current
                    .children
                    .iter()
                    .position(|child| paths_equal(&child.path, &next_path));
            }

            let Some(ix) = child_ix else {
                return false;
            };
            current.expanded = true;
            current = &mut current.children[ix];
        }

        true
    }

    /// Reloads all currently expanded nodes using a caller-supplied directory reader.
    pub fn refresh_expanded_with<F>(&mut self, reader: &mut F)
    where
        F: FnMut(&Path) -> Result<Vec<PathBuf>, String>,
    {
        for root in &mut self.roots {
            refresh_node(root, reader);
        }
    }

    /// Synchronizes an already-loaded node's direct children with a freshly read subdirectory
    /// listing without touching unloaded nodes or discarding descendant expansion state.
    ///
    /// Returns `true` if the node's child list or expansion state changed.
    pub fn sync_loaded_children(&mut self, path: &Path, children: Vec<PathBuf>) -> bool {
        let normalized = normalize_path(path);
        let Some(node) = find_node_mut(&mut self.roots, &normalized) else {
            return false;
        };
        if node.load_state != LoadState::Loaded {
            return false;
        }

        let prev_paths: Vec<PathBuf> = node.children.iter().map(|c| c.path.clone()).collect();
        let prev_expanded = node.expanded;

        apply_children_result(node, true, Ok(children));
        if node.children.is_empty() {
            node.expanded = false;
        }

        let children_unchanged = node.children.len() == prev_paths.len()
            && node
                .children
                .iter()
                .zip(prev_paths.iter())
                .all(|(child, prev)| paths_equal(&child.path, prev));
        !(children_unchanged && node.expanded == prev_expanded)
    }

    /// Synchronizes the tree's root nodes with `roots` (normalized and deduplicated),
    /// preserving loaded/expanded subtrees for unchanged roots without touching disk.
    ///
    /// Returns `true` if the ordered list of root paths changed.
    pub fn sync_roots(&mut self, roots: Vec<PathBuf>) -> bool {
        let mut normalized_roots: Vec<PathBuf> = Vec::new();
        for root in roots {
            let normalized = normalize_path(&root);
            if normalized.as_os_str().is_empty() {
                continue;
            }
            if !normalized_roots
                .iter()
                .any(|existing| paths_equal(existing, &normalized))
            {
                normalized_roots.push(normalized);
            }
        }

        let unchanged = self.roots.len() == normalized_roots.len()
            && self
                .roots
                .iter()
                .zip(normalized_roots.iter())
                .all(|(existing, next)| paths_equal(&existing.path, next));
        if unchanged {
            return false;
        }

        let mut existing = std::mem::take(&mut self.roots);
        let mut next_roots = Vec::with_capacity(normalized_roots.len());
        for path in normalized_roots {
            if let Some(pos) = existing
                .iter()
                .position(|node| paths_equal(&node.path, &path))
            {
                next_roots.push(existing.swap_remove(pos));
            } else {
                next_roots.push(FolderNode::new_unloaded(path));
            }
        }
        self.roots = next_roots;
        true
    }
}

impl FolderNode {
    fn new_unloaded(path: PathBuf) -> Self {
        let label = folder_node_label(&path);
        Self {
            path,
            label,
            expanded: false,
            load_state: LoadState::Unloaded,
            children: Vec::new(),
        }
    }
}

fn folder_node_label(normalized: &Path) -> String {
    if let Some(name) = normalized.file_name() {
        let name = name.to_string_lossy();
        if !name.is_empty() {
            return name.into_owned();
        }
    }
    normalized.to_string_lossy().into_owned()
}

fn collect_visible(
    node: &FolderNode,
    depth: usize,
    selected: Option<&Path>,
    out: &mut Vec<VisibleFolderNode>,
) {
    let is_selected = selected.is_some_and(|sel| paths_equal(&node.path, sel));
    out.push(VisibleFolderNode {
        path: node.path.clone(),
        label: node.label.clone(),
        depth,
        expanded: node.expanded,
        can_expand: node.can_expand(),
        is_selected,
    });
    if node.expanded {
        for child in &node.children {
            collect_visible(child, depth + 1, selected, out);
        }
    }
}

fn find_visible_index(node: &FolderNode, selected: &Path, cursor: &mut usize) -> Option<usize> {
    if paths_equal(&node.path, selected) {
        return Some(*cursor);
    }
    *cursor += 1;
    if node.expanded {
        for child in &node.children {
            if let Some(found) = find_visible_index(child, selected, cursor) {
                return Some(found);
            }
        }
    }
    None
}

fn find_node<'a>(nodes: &'a [FolderNode], target: &Path) -> Option<&'a FolderNode> {
    for node in nodes {
        if paths_equal(&node.path, target) {
            return Some(node);
        }
        if let Some(found) = find_node(&node.children, target) {
            return Some(found);
        }
    }
    None
}

fn find_node_mut<'a>(nodes: &'a mut [FolderNode], target: &Path) -> Option<&'a mut FolderNode> {
    for node in nodes {
        if paths_equal(&node.path, target) {
            return Some(node);
        }
        if let Some(found) = find_node_mut(&mut node.children, target) {
            return Some(found);
        }
    }
    None
}

fn collect_expanded_paths(node: &FolderNode, out: &mut Vec<PathBuf>) {
    if node.expanded {
        out.push(node.path.clone());
        for child in &node.children {
            collect_expanded_paths(child, out);
        }
    }
}

fn find_best_root_index(
    roots: &[FolderNode],
    target_comps: &[Component<'_>],
) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for (ix, root) in roots.iter().enumerate() {
        let root_comps: Vec<Component<'_>> = root.path.components().collect();
        if target_comps.len() < root_comps.len() {
            continue;
        }
        let target_prefix: PathBuf = target_comps[..root_comps.len()].iter().collect();
        if paths_equal(&root.path, &target_prefix)
            && best.is_none_or(|(_, best_len)| root_comps.len() > best_len)
        {
            best = Some((ix, root_comps.len()));
        }
    }
    best
}

fn expand_node<F>(node: &mut FolderNode, reader: &mut F) -> bool
where
    F: FnMut(&Path) -> Result<Vec<PathBuf>, String>,
{
    let was_unloaded = node.load_state == LoadState::Unloaded;
    if was_unloaded {
        load_node_children(node, false, reader);
    }
    if node.children.is_empty() {
        node.expanded = false;
        was_unloaded
    } else {
        node.expanded = true;
        true
    }
}

fn load_node_children<F>(node: &mut FolderNode, preserve_existing: bool, reader: &mut F)
where
    F: FnMut(&Path) -> Result<Vec<PathBuf>, String>,
{
    let result = reader(&node.path);
    apply_children_result(node, preserve_existing, result);
}

fn apply_children_result(
    node: &mut FolderNode,
    preserve_existing: bool,
    result: Result<Vec<PathBuf>, String>,
) {
    let mut existing = if preserve_existing {
        std::mem::take(&mut node.children)
    } else {
        Vec::new()
    };

    match result {
        Ok(raw_paths) => {
            let mut normalized_paths: Vec<PathBuf> = Vec::new();
            for raw in raw_paths {
                let norm = normalize_path(&raw);
                if !normalized_paths.iter().any(|p| paths_equal(p, &norm)) {
                    normalized_paths.push(norm);
                }
            }
            normalized_paths.sort_by_cached_key(|dir| folder_node_label(dir).to_lowercase());

            let mut next_children = Vec::with_capacity(normalized_paths.len());
            for path in normalized_paths {
                if let Some(pos) = existing
                    .iter()
                    .position(|old| paths_equal(&old.path, &path))
                {
                    next_children.push(existing.swap_remove(pos));
                } else {
                    next_children.push(FolderNode::new_unloaded(path));
                }
            }
            node.children = next_children;
        }
        Err(err) => {
            tracing::warn!(
                path = %node.path.display(),
                error = %err,
                "Failed to read subdirectories for folder tree"
            );
            node.children.clear();
        }
    }
    node.load_state = LoadState::Loaded;
}

fn refresh_node<F>(node: &mut FolderNode, reader: &mut F)
where
    F: FnMut(&Path) -> Result<Vec<PathBuf>, String>,
{
    if node.expanded {
        load_node_children(node, true, reader);
        if node.children.is_empty() {
            node.expanded = false;
            return;
        }
        for child in &mut node.children {
            refresh_node(child, reader);
        }
    } else {
        node.load_state = LoadState::Unloaded;
        node.children.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn mock_reader<'a>(
        map: &'a HashMap<PathBuf, Result<Vec<PathBuf>, String>>,
        calls: &'a mut Vec<PathBuf>,
    ) -> impl FnMut(&Path) -> Result<Vec<PathBuf>, String> + 'a {
        move |path: &Path| {
            let normalized = normalize_path(path);
            calls.push(normalized.clone());
            map.iter()
                .find(|(k, _)| paths_equal(k, &normalized))
                .map_or_else(|| Ok(Vec::new()), |(_, v)| v.clone())
        }
    }

    #[test]
    fn new_normalizes_deduplicates_and_formats_root_labels_without_reading_disk() {
        let roots = vec![
            PathBuf::from("drives/c"),
            PathBuf::from("drives/./c/"),
            PathBuf::from("drives/d"),
            PathBuf::from(""),
        ];
        let tree = FolderTree::new(roots);
        let visible = tree.visible_nodes();

        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].path, PathBuf::from("drives").join("c"));
        assert_eq!(visible[0].label, "c");
        assert!(visible[0].can_expand);
        assert!(!visible[0].expanded);
        assert_eq!(visible[1].label, "d");
        assert_eq!(tree.selected_path(), None);

        #[cfg(windows)]
        {
            let win_tree = FolderTree::new(vec![
                PathBuf::from(r"C:\"),
                PathBuf::from("c:/"),
                PathBuf::from(r"D:\"),
            ]);
            let win_visible = win_tree.visible_nodes();
            assert_eq!(win_visible.len(), 2);
            assert_eq!(win_visible[0].label, r"C:\");
            assert_eq!(win_visible[1].label, r"D:\");
        }
    }

    #[test]
    fn lazy_loads_only_expanded_nodes_and_preserves_descendants_on_collapse() {
        let root = PathBuf::from("root");
        let alpha = root.join("alpha");
        let beta = root.join("beta");
        let nested = alpha.join("nested");

        let mut fs_map = HashMap::new();
        fs_map.insert(root.clone(), Ok(vec![beta.clone(), alpha.clone()]));
        fs_map.insert(alpha.clone(), Ok(vec![nested.clone()]));
        fs_map.insert(beta.clone(), Ok(Vec::new()));

        let mut tree = FolderTree::new(vec![root.clone()]);
        let mut calls = Vec::new();
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.toggle_expand_with(&root, &mut reader));
        }
        assert_eq!(calls, vec![root.clone()]);

        // Children are sorted case-insensitively and still unloaded.
        let visible = tree.visible_nodes();
        assert_eq!(
            visible.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(),
            vec!["root", "alpha", "beta"]
        );
        assert!(visible[1].can_expand);
        assert!(visible[2].can_expand);

        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.toggle_expand_with(&alpha, &mut reader));
        }
        assert_eq!(calls, vec![root.clone(), alpha.clone()]);
        assert_eq!(tree.visible_nodes().len(), 4);

        // Collapse and re-expand root: no extra disk read, nested state stays intact.
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.toggle_expand_with(&root, &mut reader));
        }
        assert_eq!(tree.visible_nodes().len(), 1);

        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.toggle_expand_with(&root, &mut reader));
        }
        assert_eq!(calls, vec![root, alpha]);
        assert_eq!(
            tree.visible_nodes()
                .iter()
                .map(|n| (n.label.as_str(), n.depth))
                .collect::<Vec<_>>(),
            vec![("root", 0), ("alpha", 1), ("nested", 2), ("beta", 1)]
        );
    }

    #[test]
    fn access_denied_directory_becomes_empty_loaded_leaf_without_panicking() {
        let root = PathBuf::from("root");
        let restricted = root.join("system");

        let mut fs_map = HashMap::new();
        fs_map.insert(root.clone(), Ok(vec![restricted.clone()]));
        fs_map.insert(
            restricted.clone(),
            Err("Access is denied (os error 5)".to_string()),
        );

        let mut tree = FolderTree::new(vec![root.clone()]);
        let mut calls = Vec::new();
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.toggle_expand_with(&root, &mut reader));
            assert!(tree.toggle_expand_with(&restricted, &mut reader));
            // Subsequent toggle on now-loaded empty node is a no-op.
            assert!(!tree.toggle_expand_with(&restricted, &mut reader));
        }

        let visible = tree.visible_nodes();
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[1].label, "system");
        assert!(!visible[1].expanded);
        assert!(!visible[1].can_expand);
        assert_eq!(calls, vec![root, restricted]);
    }

    #[test]
    fn reveal_path_expands_strict_ancestors_preserves_target_and_reloads_stale_parent() {
        let root = PathBuf::from("root");
        let users = root.join("Users");
        let docs = users.join("Docs");
        let reports = docs.join("Reports");
        let newly_created = docs.join("Invoices");

        let mut fs_map = HashMap::new();
        fs_map.insert(root.clone(), Ok(vec![users.clone()]));
        fs_map.insert(users.clone(), Ok(vec![docs.clone()]));
        fs_map.insert(docs.clone(), Ok(vec![reports.clone()]));

        let mut tree = FolderTree::new(vec![root.clone()]);
        let mut calls = Vec::new();
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.reveal_path_with(&docs, &mut reader));
        }

        // Strict ancestors expanded; target `docs` itself stays collapsed.
        let visible = tree.visible_nodes();
        assert_eq!(
            visible
                .iter()
                .map(|n| (n.label.as_str(), n.expanded, n.is_selected))
                .collect::<Vec<_>>(),
            vec![
                ("root", true, false),
                ("Users", true, false),
                ("Docs", false, true),
            ]
        );
        assert_eq!(tree.selected_visible_index(), Some(2));

        // Load `docs` children, then simulate an externally created folder `Invoices`
        // and confirm reveal reloads the stale loaded parent once.
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.expand_with(&docs, &mut reader));
        }
        fs_map.insert(docs.clone(), Ok(vec![reports, newly_created.clone()]));
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.reveal_path_with(&newly_created, &mut reader));
        }
        assert!(
            tree.visible_nodes()
                .iter()
                .any(|n| n.is_selected && n.label == "Invoices")
        );

        // Unrooted path clears any visible selection highlight and returns false.
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(!tree.reveal_path_with(Path::new("outside/place"), &mut reader));
        }
        assert!(tree.visible_nodes().iter().all(|n| !n.is_selected));
        assert_eq!(tree.selected_visible_index(), None);
    }

    #[cfg(windows)]
    #[test]
    fn reveal_path_matches_windows_case_and_separator_differences() {
        let root = PathBuf::from(r"C:\");
        let projects = root.join("Projects");
        let kura = projects.join("Kura");

        let mut fs_map = HashMap::new();
        fs_map.insert(root.clone(), Ok(vec![projects.clone()]));
        fs_map.insert(projects, Ok(vec![kura]));

        let mut tree = FolderTree::new(vec![root]);
        let mut calls = Vec::new();
        let mut reader = mock_reader(&fs_map, &mut calls);

        assert!(tree.reveal_path_with(Path::new("c:/projects/kura/"), &mut reader));
        let selected = tree
            .visible_nodes()
            .into_iter()
            .find(|n| n.is_selected)
            .expect("selected node");
        assert_eq!(selected.label, "Kura");
        assert_eq!(selected.depth, 2);
    }

    #[test]
    fn refresh_expanded_reloads_open_branches_and_resets_collapsed_nodes() {
        let root = PathBuf::from("root");
        let keep = root.join("keep");
        let removed = root.join("removed");
        let added = root.join("added");
        let keep_child = keep.join("child");

        let mut fs_map = HashMap::new();
        fs_map.insert(root.clone(), Ok(vec![keep.clone(), removed.clone()]));
        fs_map.insert(keep.clone(), Ok(vec![keep_child.clone()]));
        fs_map.insert(removed.clone(), Ok(vec![removed.join("old")]));

        let mut tree = FolderTree::new(vec![root.clone()]);
        let mut calls = Vec::new();
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            assert!(tree.expand_with(&root, &mut reader));
            assert!(tree.expand_with(&keep, &mut reader));
            assert!(tree.expand_with(&removed, &mut reader));
            assert!(tree.collapse(&removed));
        }

        fs_map.insert(root, Ok(vec![keep.clone(), added]));
        fs_map.insert(keep, Ok(vec![keep_child]));
        calls.clear();
        {
            let mut reader = mock_reader(&fs_map, &mut calls);
            tree.refresh_expanded_with(&mut reader);
        }

        let labels: Vec<String> = tree.visible_nodes().into_iter().map(|n| n.label).collect();
        assert_eq!(labels, vec!["root", "added", "keep", "child"]);
        assert_eq!(tree.roots()[0].children[0].load_state, LoadState::Unloaded);
    }

    #[test]
    fn pure_async_helpers_plan_reveal_ancestors_and_apply_loaded_children() {
        let root = PathBuf::from("root");
        let a = root.join("a");
        let b = a.join("b");
        let c = b.join("c");

        let mut tree = FolderTree::new(vec![root.clone()]);
        assert_eq!(tree.is_node_loaded(&root), Some(false));
        assert_eq!(tree.is_node_expanded(&root), Some(false));
        assert_eq!(tree.is_node_loaded(&a), None);

        // Unloaded root -> needs `root`, `root/a`, `root/a/b` to reveal `root/a/b/c`.
        assert_eq!(
            tree.paths_to_load_for_reveal(&c),
            vec![root.clone(), a.clone(), b.clone()]
        );

        // Apply loaded children asynchronously for `root` and `a`.
        assert!(tree.apply_loaded_children(&root, Ok(vec![a.clone()]), true));
        assert_eq!(tree.is_node_loaded(&root), Some(true));
        assert_eq!(tree.is_node_expanded(&root), Some(true));
        assert_eq!(tree.expanded_paths(), vec![root.clone()]);

        // Now `root` is loaded and contains `a`, so only `a` and `b` need loading.
        assert_eq!(
            tree.paths_to_load_for_reveal(&c),
            vec![a.clone(), b.clone()]
        );

        // Apply loaded children for `a` and `b` -> `paths_to_load_for_reveal(&c)` becomes empty,
        // while `strict_ancestor_paths(&c)` still lists all strict ancestors (needed across refresh).
        assert!(tree.apply_loaded_children(&a, Ok(vec![b.clone()]), true));
        assert!(tree.apply_loaded_children(&b, Ok(vec![c.clone()]), false));
        assert_eq!(tree.paths_to_load_for_reveal(&c), Vec::<PathBuf>::new());
        assert_eq!(tree.strict_ancestor_paths(&c), vec![root, a, b.clone()]);

        // Externally added sibling under loaded `b` still marks `b` for reload.
        let newly_created = b.join("new_dir");
        assert_eq!(tree.paths_to_load_for_reveal(&newly_created), vec![b]);

        // Unrooted path needs no loads.
        assert_eq!(
            tree.paths_to_load_for_reveal(Path::new("other/dir")),
            Vec::<PathBuf>::new()
        );
    }

    #[test]
    fn sync_loaded_children_updates_loaded_node_and_preserves_descendants() {
        let root = PathBuf::from("root");
        let a = root.join("a");
        let a_child = a.join("nested");
        let b = root.join("b");
        let c = root.join("c");

        let mut tree = FolderTree::new(vec![root.clone()]);

        // Unloaded nodes are left untouched so lazy loading is never bypassed.
        assert!(!tree.sync_loaded_children(&root, vec![a.clone()]));
        assert_eq!(tree.is_node_loaded(&root), Some(false));

        // Load and expand `root` and `root/a`.
        assert!(tree.apply_loaded_children(&root, Ok(vec![a.clone(), b.clone()]), true));
        assert!(tree.apply_loaded_children(&a, Ok(vec![a_child.clone()]), true));
        assert_eq!(tree.is_node_expanded(&a), Some(true));

        // Identical child list reports no change.
        assert!(!tree.sync_loaded_children(&root, vec![b.clone(), a.clone()]));

        // Adding `c` and removing `b` reports a change while preserving `a`'s expanded subtree.
        assert!(tree.sync_loaded_children(&root, vec![a.clone(), c.clone()]));
        assert_eq!(tree.is_node_expanded(&a), Some(true));
        let visible_paths: Vec<PathBuf> =
            tree.visible_nodes().into_iter().map(|n| n.path).collect();
        assert_eq!(visible_paths, vec![root.clone(), a, a_child, c]);

        // Clearing all children collapses the node and reports a change.
        assert!(tree.sync_loaded_children(&root, Vec::new()));
        assert_eq!(tree.is_node_expanded(&root), Some(false));
        assert!(!tree.sync_loaded_children(&root, Vec::new()));
    }

    #[test]
    fn sync_roots_adds_and_removes_drives_while_preserving_existing_expanded_subtrees() {
        let drive_c = PathBuf::from("drives/c");
        let drive_d = PathBuf::from("drives/d");
        let drive_e = PathBuf::from("drives/e");
        let c_projects = drive_c.join("projects");
        let d_media = drive_d.join("media");

        let mut tree = FolderTree::new(vec![drive_c.clone(), drive_d.clone()]);
        assert!(tree.apply_loaded_children(&drive_c, Ok(vec![c_projects.clone()]), true));
        assert!(tree.apply_loaded_children(&drive_d, Ok(vec![d_media]), true));

        // Identical root set (including unnormalized duplicates and empty paths) is a no-op.
        assert!(!tree.sync_roots(vec![
            PathBuf::from("drives/./c/"),
            PathBuf::from(""),
            drive_c.clone(),
            drive_d.clone(),
        ]));
        assert_eq!(tree.is_node_expanded(&drive_c), Some(true));
        assert_eq!(tree.is_node_expanded(&drive_d), Some(true));

        // Attach `drive_e` and detach `drive_d` -> `drive_c` keeps its expanded subtree,
        // `drive_d` disappears, and `drive_e` starts unloaded.
        assert!(tree.sync_roots(vec![drive_c.clone(), drive_e.clone()]));
        assert_eq!(tree.is_node_expanded(&drive_c), Some(true));
        assert_eq!(tree.is_node_loaded(&drive_d), None);
        assert_eq!(tree.is_node_loaded(&drive_e), Some(false));

        let visible_paths: Vec<PathBuf> =
            tree.visible_nodes().into_iter().map(|n| n.path).collect();
        assert_eq!(visible_paths, vec![drive_c, c_projects, drive_e]);
    }
}
