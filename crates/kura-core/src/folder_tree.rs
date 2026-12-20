use crate::model::{normalize_path, paths_equal};
use std::fs;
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

    /// Toggles expansion of `path`, reading its child directories lazily when needed.
    ///
    /// Returns `true` if visible tree state changed.
    pub fn toggle_expand(&mut self, path: &Path) -> bool {
        self.toggle_expand_with(path, &mut read_subdirectories)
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

    /// Expands `path`, reading its child directories lazily when needed.
    ///
    /// Returns `true` if visible tree state changed.
    pub fn expand(&mut self, path: &Path) -> bool {
        self.expand_with(path, &mut read_subdirectories)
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

    /// Selects `target` and lazily expands its strict ancestors so it becomes visible.
    ///
    /// The target node's own expansion state is left unchanged. Returns `true` when `target`
    /// resides under a known root and was located in the tree.
    pub fn reveal_path(&mut self, target: &Path) -> bool {
        self.reveal_path_with(target, &mut read_subdirectories)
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

    /// Reloads all currently expanded nodes and resets collapsed nodes to `Unloaded`.
    pub fn refresh_expanded(&mut self) {
        self.refresh_expanded_with(&mut read_subdirectories);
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
}

/// Reads immediate subdirectories of `path`, excluding files and sorting case-insensitively.
pub fn read_subdirectories(path: &Path) -> Result<Vec<PathBuf>, String> {
    let read_dir = fs::read_dir(path)
        .map_err(|err| format!("Failed to read '{}': {}", path.display(), err))?;

    let mut dirs = Vec::new();
    for item in read_dir {
        let entry = match item {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let entry_path = entry.path();
        let is_dir = match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => true,
            Ok(file_type) if file_type.is_file() => false,
            _ => fs::metadata(&entry_path)
                .map(|m| m.is_dir())
                .unwrap_or(false),
        };
        if is_dir {
            dirs.push(normalize_path(&entry_path));
        }
    }

    dirs.sort_by_cached_key(|dir| folder_node_label(dir).to_lowercase());
    Ok(dirs)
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
    if !node.children.is_empty() {
        node.expanded = true;
        true
    } else {
        node.expanded = false;
        was_unloaded
    }
}

fn load_node_children<F>(node: &mut FolderNode, preserve_existing: bool, reader: &mut F)
where
    F: FnMut(&Path) -> Result<Vec<PathBuf>, String>,
{
    let mut existing = if preserve_existing {
        std::mem::take(&mut node.children)
    } else {
        Vec::new()
    };

    match reader(&node.path) {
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempTestDir(PathBuf);

    impl TempTestDir {
        fn new(name: &str) -> Self {
            let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "kura_folder_tree_test_{}_{}_{}",
                std::process::id(),
                id,
                name
            ));
            if path.exists() {
                fs::remove_dir_all(&path).expect("failed to clean stale temp test dir");
            }
            fs::create_dir_all(&path).expect("failed to create temp test dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempTestDir {
        fn drop(&mut self) {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "best-effort cleanup in test fixture Drop"
            )]
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mock_reader<'a>(
        map: &'a HashMap<PathBuf, Result<Vec<PathBuf>, String>>,
        calls: &'a mut Vec<PathBuf>,
    ) -> impl FnMut(&Path) -> Result<Vec<PathBuf>, String> + 'a {
        move |path: &Path| {
            let normalized = normalize_path(path);
            calls.push(normalized.clone());
            map.iter()
                .find(|(k, _)| paths_equal(k, &normalized))
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| Ok(Vec::new()))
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
    fn read_subdirectories_excludes_files_and_sorts_case_insensitively() {
        let temp = TempTestDir::new("read_subdirs");
        fs::create_dir(temp.path().join("z_dir")).expect("create z_dir");
        fs::create_dir(temp.path().join("B_dir")).expect("create B_dir");
        fs::create_dir(temp.path().join("a_dir")).expect("create a_dir");
        fs::write(temp.path().join("file.txt"), b"ignore me").expect("write file.txt");

        let dirs = read_subdirectories(temp.path()).expect("read_subdirectories should succeed");
        let names: Vec<String> = dirs.iter().map(|p| folder_node_label(p)).collect();
        assert_eq!(names, vec!["a_dir", "B_dir", "z_dir"]);

        let missing = read_subdirectories(&temp.path().join("does_not_exist"));
        assert!(missing.is_err());
    }
}
