use super::icons::{IconName, ui_icon};
use gpui_kit::base::{Tree, TreeEvent, TreeItem, TreeState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Colorize as _, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    BackgroundExecutor, Context, Entity, EventEmitter, IntoElement, MouseButton, Render,
    ScrollStrategy, SharedString, StyleRefinement, Subscription, Task, TestSupportExt as _,
    WeakEntity, Window, div, px,
};
use kura_core::folder_tree::{FolderNode, FolderTree, VisibleFolderNode};
use kura_core::fs::read_subdirectories;
use kura_core::path::{normalize_path, paths_equal};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

pub(super) type SubdirReadFuture =
    Pin<Box<dyn Future<Output = Result<Vec<PathBuf>, String>> + Send>>;

pub(super) type SubdirReader =
    Arc<dyn Fn(PathBuf, BackgroundExecutor) -> SubdirReadFuture + Send + Sync>;

fn default_subdir_reader() -> SubdirReader {
    Arc::new(|path, executor| Box::pin(executor.spawn(async move { read_subdirectories(&path) })))
}

pub(super) const TREE_ROW_HEIGHT: f32 = 26.0;
const TREE_INDENT_PX: f32 = 12.0;
const CHEVRON_SIZE_PX: f32 = 18.0;

/// Event emitted by [`FolderTreePanel`] when the user activates a folder row.
#[derive(Debug, Clone)]
pub(super) enum FolderTreeEvent {
    Navigate(PathBuf),
}

/// Self-contained left-sidebar folder tree view backed by `kura-core`'s lazy [`FolderTree`]
/// and `gpui-kit`'s virtualized [`TreeState`].
pub(super) struct FolderTreePanel {
    model: FolderTree,
    tree_state: Entity<TreeState>,
    visible_nodes: Rc<Vec<VisibleFolderNode>>,
    item_paths: HashMap<SharedString, PathBuf>,
    subdir_reader: SubdirReader,
    sync_generation: u64,
    sync_task: Option<Task<()>>,
    pending_expand_tasks: HashMap<PathBuf, Task<()>>,
    _tree_subscription: Subscription,
}

impl EventEmitter<FolderTreeEvent> for FolderTreePanel {}

impl FolderTreePanel {
    /// Creates a folder tree panel rooted at `roots` without scanning subdirectories eagerly.
    pub(super) fn new(roots: Vec<PathBuf>, cx: &mut Context<Self>) -> Self {
        let tree_state = cx.new(|cx| TreeState::new(cx));
        let tree_subscription = cx.subscribe(&tree_state, Self::on_tree_event);

        let mut panel = Self {
            model: FolderTree::new(roots),
            tree_state,
            visible_nodes: Rc::new(Vec::new()),
            item_paths: HashMap::new(),
            subdir_reader: default_subdir_reader(),
            sync_generation: 0,
            sync_task: None,
            pending_expand_tasks: HashMap::new(),
            _tree_subscription: tree_subscription,
        };
        panel.sync_tree_state(false, cx);
        panel
    }

    /// Expands strict ancestors of `path` asynchronously and highlights it without altering its
    /// own expansion state. When all required ancestors are already loaded, updates immediately
    /// without touching disk.
    pub(super) fn reveal_active_path(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        self.sync_generation = self.sync_generation.wrapping_add(1);
        self.sync_task = None;

        let Some(target) = path else {
            self.model.clear_selection();
            self.sync_tree_state(true, cx);
            return;
        };

        let to_load = self.model.paths_to_load_for_reveal(target);
        if to_load.is_empty() {
            self.model.reveal_path_with(target, &mut |_| Ok(Vec::new()));
            self.sync_tree_state(true, cx);
            return;
        }

        self.model.set_selected_path(Some(target));
        self.sync_tree_state(false, cx);

        let generation = self.sync_generation;
        let target_owned = normalize_path(target);
        let reader = Arc::clone(&self.subdir_reader);
        let executor = cx.background_executor().clone();

        let task = cx.spawn(async move |this, cx| {
            let mut preloaded = Vec::with_capacity(to_load.len());
            for ancestor in to_load {
                let result = (reader)(ancestor.clone(), executor.clone()).await;
                preloaded.push((ancestor, result));
            }
            if let Err(err) = this.update(cx, |panel, cx| {
                if panel.sync_generation != generation {
                    return;
                }
                panel.sync_task = None;
                let mut lookup = preloaded_lookup(&preloaded);
                panel.model.reveal_path_with(&target_owned, &mut lookup);
                panel.sync_tree_state(true, cx);
            }) {
                tracing::trace!(error = %err, "FolderTreePanel dropped before async reveal completed");
            }
        });
        self.sync_task = Some(task);
    }

    /// Reloads currently expanded branches asynchronously and keeps `active_path` revealed when
    /// provided.
    pub(super) fn refresh(&mut self, active_path: Option<&Path>, cx: &mut Context<Self>) {
        self.sync_generation = self.sync_generation.wrapping_add(1);
        self.sync_task = None;
        self.pending_expand_tasks.clear();

        let mut paths_to_load = self.model.expanded_paths();
        if let Some(target) = active_path {
            for ancestor in self.model.strict_ancestor_paths(target) {
                if !paths_to_load.iter().any(|p| paths_equal(p, &ancestor)) {
                    paths_to_load.push(ancestor);
                }
            }
        }

        let generation = self.sync_generation;
        let active_owned = active_path.map(normalize_path);
        let reader = Arc::clone(&self.subdir_reader);
        let executor = cx.background_executor().clone();

        let task = cx.spawn(async move |this, cx| {
            let mut preloaded = Vec::with_capacity(paths_to_load.len());
            for dir in paths_to_load {
                let result = (reader)(dir.clone(), executor.clone()).await;
                preloaded.push((dir, result));
            }
            if let Err(err) = this.update(cx, |panel, cx| {
                if panel.sync_generation != generation {
                    return;
                }
                panel.sync_task = None;
                let mut lookup = preloaded_lookup(&preloaded);
                panel.model.refresh_expanded_with(&mut lookup);
                if let Some(target) = active_owned.as_deref() {
                    panel.model.reveal_path_with(target, &mut lookup);
                } else {
                    panel.model.clear_selection();
                }
                panel.sync_tree_state(true, cx);
            }) {
                tracing::trace!(error = %err, "FolderTreePanel dropped before async refresh completed");
            }
        });
        self.sync_task = Some(task);
    }

    /// Synchronizes an already-loaded folder node's direct children from a freshly read active
    /// directory listing without performing extra disk I/O.
    pub(super) fn sync_loaded_children(
        &mut self,
        path: &Path,
        children: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.model.sync_loaded_children(path, children) {
            self.sync_tree_state(false, cx);
        }
    }

    /// Synchronizes the tree's root drives with `roots` without touching disk, preserving
    /// loaded/expanded subtrees for surviving roots and dropping pending expand tasks for
    /// detached roots.
    ///
    /// Returns `true` if the root list changed.
    pub(super) fn sync_roots(&mut self, roots: Vec<PathBuf>, cx: &mut Context<Self>) -> bool {
        if !self.model.sync_roots(roots) {
            return false;
        }
        self.pending_expand_tasks
            .retain(|path, _| self.model.is_node_loaded(path).is_some());
        self.sync_tree_state(false, cx);
        true
    }

    #[cfg(test)]
    pub(super) fn visible_nodes(&self) -> &[VisibleFolderNode] {
        self.visible_nodes.as_slice()
    }

    #[cfg(test)]
    pub(super) fn set_subdir_reader_for_test(&mut self, reader: SubdirReader) {
        self.subdir_reader = reader;
    }

    fn toggle_expand(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.model.is_node_expanded(path) == Some(true) {
            if self.model.collapse(path) {
                self.sync_tree_state(false, cx);
            }
            return;
        }
        self.expand_async(path, cx);
    }

    fn expand_async(&mut self, path: &Path, cx: &mut Context<Self>) {
        let normalized = normalize_path(path);
        let Some(is_loaded) = self.model.is_node_loaded(&normalized) else {
            return;
        };
        if self.model.is_node_expanded(&normalized) == Some(true) {
            return;
        }
        if is_loaded {
            if self.model.expand_with(&normalized, &mut |_| Ok(Vec::new())) {
                self.sync_tree_state(false, cx);
            }
            return;
        }
        if self.pending_expand_tasks.contains_key(&normalized) {
            return;
        }

        let target = normalized.clone();
        let reader = Arc::clone(&self.subdir_reader);
        let executor = cx.background_executor().clone();
        let task = cx.spawn(async move |this, cx| {
            let result = (reader)(target.clone(), executor).await;
            if let Err(err) = this.update(cx, |panel, cx| {
                panel.pending_expand_tasks.remove(&target);
                if panel.model.apply_loaded_children(&target, result, true) {
                    panel.sync_tree_state(false, cx);
                }
            }) {
                tracing::trace!(error = %err, "FolderTreePanel dropped before async expand completed");
            }
        });
        self.pending_expand_tasks.insert(normalized, task);
    }

    fn select_folder(path: PathBuf, cx: &mut Context<Self>) {
        cx.emit(FolderTreeEvent::Navigate(path));
    }

    fn on_tree_event(
        &mut self,
        _tree: Entity<TreeState>,
        event: &TreeEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            TreeEvent::Expanded(id) => {
                if let Some(path) = self.item_paths.get(id).cloned() {
                    self.expand_async(&path, cx);
                }
            }
            TreeEvent::Collapsed(id) => {
                if let Some(path) = self.item_paths.get(id).cloned()
                    && self.model.collapse(&path)
                {
                    self.sync_tree_state(false, cx);
                }
            }
        }
    }

    fn sync_tree_state(&mut self, scroll_to_selected: bool, cx: &mut Context<Self>) {
        let visible = self.model.visible_nodes();
        let selected_ix = visible.iter().position(|node| node.is_selected);
        self.visible_nodes = Rc::new(visible);

        let mut next_id = 0usize;
        let mut item_paths = HashMap::new();
        let items: Vec<TreeItem> = self
            .model
            .roots()
            .iter()
            .map(|node| build_tree_item(node, &mut next_id, &mut item_paths))
            .collect();
        self.item_paths = item_paths;

        self.tree_state.update(cx, |state, cx| {
            state.set_items(items, cx);
            state.set_selected_index(selected_ix, cx);
            if scroll_to_selected && let Some(ix) = selected_ix {
                state.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
        });
        cx.notify();
    }
}

impl Render for FolderTreePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        if self.visible_nodes.is_empty() {
            return div()
                .id("folder-tree-empty")
                .test_support()
                .px_3()
                .py_2()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("No folders")
                .into_any_element();
        }

        let scroll_handle = self.tree_state.read(cx).scroll_handle().clone();
        let visible_nodes = Rc::clone(&self.visible_nodes);
        let panel_weak = cx.weak_entity();

        div()
            .id("folder-tree")
            .test_support()
            .relative()
            .size_full()
            .min_h_0()
            // Right padding of 12px keeps folder row highlights clear of the overlay scrollbar thumb.
            .pl_1()
            .pr_3()
            .py_1()
            .child(
                Tree::new(&self.tree_state)
                    .size_full()
                    .list_style(StyleRefinement::default().flex_grow_1().size_full())
                    .item(move |ix, _entry, entry_state, _window, cx| {
                        let Some(node) = visible_nodes.get(ix) else {
                            return div().h(px(TREE_ROW_HEIGHT)).into_any_element();
                        };
                        render_folder_row(
                            ix,
                            node,
                            entry_state.is_selected(),
                            panel_weak.clone(),
                            cx,
                        )
                    }),
            )
            .vertical_scrollbar(&scroll_handle)
            .into_any_element()
    }
}

fn preloaded_lookup(
    preloaded: &[(PathBuf, Result<Vec<PathBuf>, String>)],
) -> impl FnMut(&Path) -> Result<Vec<PathBuf>, String> + '_ {
    move |path: &Path| {
        let normalized = normalize_path(path);
        preloaded
            .iter()
            .find(|(p, _)| paths_equal(p, &normalized))
            .map_or_else(|| Ok(Vec::new()), |(_, res)| res.clone())
    }
}

fn build_tree_item(
    node: &FolderNode,
    next_id: &mut usize,
    item_paths: &mut HashMap<SharedString, PathBuf>,
) -> TreeItem {
    let id: SharedString = format!("folder-node-{}", *next_id).into();
    *next_id += 1;
    item_paths.insert(id.clone(), node.path.clone());

    let item = TreeItem::new(id.clone(), node.label.clone()).expanded(node.expanded);
    if node.expanded {
        let children: Vec<TreeItem> = node
            .children
            .iter()
            .map(|child| build_tree_item(child, next_id, item_paths))
            .collect();
        item.children(children)
    } else if node.can_expand() {
        // Attach an unexpanded sentinel child so `TreeState` recognizes the folder role
        // (`aria_expanded(false)` and keyboard expand) without flattening placeholders.
        item.child(TreeItem::new(format!("{id}::__lazy__"), ""))
    } else {
        item
    }
}

fn render_folder_row(
    ix: usize,
    node: &VisibleFolderNode,
    is_selected: bool,
    panel_weak: WeakEntity<FolderTreePanel>,
    cx: &gpui_kit::App,
) -> gpui_kit::AnyElement {
    let theme = cx.theme();
    let row_bg = if is_selected {
        theme.list_active
    } else {
        theme.transparent
    };
    let hover_bg = theme.sidebar_accent;
    let label_color = if is_selected {
        theme.sidebar_foreground
    } else {
        theme.muted_foreground
    };
    let chevron_color = theme.muted_foreground;
    let chevron_hover_fg = theme.sidebar_foreground;
    let chevron_hover_bg = if theme.is_dark() {
        hover_bg.lighten(0.35)
    } else {
        hover_bg.darken(0.07)
    };
    let node_icon = if node.depth == 0 {
        IconName::HardDrive
    } else if node.expanded {
        IconName::FolderOpen
    } else {
        IconName::Folder
    };
    let node_icon_color = if is_selected {
        theme.blue
    } else {
        theme.muted_foreground
    };
    let indent = 4.0 + (node.depth as f32) * TREE_INDENT_PX;
    let row_path = node.path.clone();

    let chevron = if node.can_expand {
        let toggle_path = node.path.clone();
        let panel_for_toggle = panel_weak.clone();
        let aria_label = if node.expanded {
            format!("Collapse {}", node.label)
        } else {
            format!("Expand {}", node.label)
        };
        let chevron_icon = if node.expanded {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        div()
            .id(("folder-tree-toggle", ix))
            .aria_label(aria_label)
            .test_support()
            .w(px(CHEVRON_SIZE_PX))
            .h(px(CHEVRON_SIZE_PX))
            .rounded_sm()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(chevron_color)
            .hover(move |s| s.bg(chevron_hover_bg).text_color(chevron_hover_fg))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                cx.stop_propagation();
            })
            .on_click(move |_ev, _win, cx| {
                cx.stop_propagation();
                if let Some(panel) = panel_for_toggle.upgrade() {
                    panel.update(cx, |panel, cx| {
                        panel.toggle_expand(&toggle_path, cx);
                    });
                }
            })
            .child(ui_icon(chevron_icon, Size::XSmall))
            .into_any_element()
    } else {
        div()
            .w(px(CHEVRON_SIZE_PX))
            .h(px(CHEVRON_SIZE_PX))
            .flex_shrink_0()
            .into_any_element()
    };

    // Do not set `.aria_label(...)` here; `gpui_base::TreeState` already wraps this row
    // with `Role::TreeItem` and the node label. Stopping click propagation prevents
    // `TreeState::on_entry_click` from toggling expansion on folder-name clicks.
    div()
        .id(("folder-tree-row", ix))
        .test_support()
        .w_full()
        .h(px(TREE_ROW_HEIGHT))
        .pl(px(indent))
        .pr_2()
        .rounded_md()
        .bg(row_bg)
        .hover(move |s| s.bg(hover_bg))
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_1()
        .on_click(move |_ev, _win, cx| {
            cx.stop_propagation();
            if let Some(panel) = panel_weak.upgrade() {
                panel.update(cx, |_panel, cx| {
                    FolderTreePanel::select_folder(row_path.clone(), cx);
                });
            }
        })
        .child(chevron)
        .child(ui_icon(node_icon, Size::Small).text_color(node_icon_color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(label_color)
                .child(node.label.clone()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::SubdirReader;
    use crate::ui::dir_loader::test_utils::ManualGate;
    use crate::ui::test_helpers::{flush_async, open_test_app_with_session, temp_fixture_dir};
    use gpui_kit::base::Root;
    use gpui_kit::component::{Theme, ThemeMode};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext, px, size};
    use kura_core::path::{display_name_for_path, paths_equal};
    use kura_core::session::{
        DEFAULT_WORKSPACE_NAME, PersistedTab, PersistedWorkspace, SessionData,
    };
    use kura_core::sidebar::{SidebarSection, SidebarState};
    use std::collections::VecDeque;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    fn persisted_tab(path: &Path) -> PersistedTab {
        PersistedTab {
            title: display_name_for_path(path),
            current_path: path.to_path_buf(),
        }
    }

    fn single_ws_session(bookmarks: &[&Path], tabs: &[&Path], active_index: usize) -> SessionData {
        SessionData {
            workspaces: vec![PersistedWorkspace {
                name: DEFAULT_WORKSPACE_NAME.to_string(),
                bookmarks: bookmarks.iter().map(|p| p.to_path_buf()).collect(),
                tabs: tabs.iter().map(|p| persisted_tab(p)).collect(),
                active_index,
            }],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        }
    }

    fn visible_labels(
        app: &gpui_kit::Entity<crate::ui::app::KuraApp>,
        cx: &gpui_kit::App,
    ) -> Vec<(String, usize, bool, bool)> {
        app.read(cx)
            .folder_tree
            .read(cx)
            .visible_nodes()
            .iter()
            .map(|n| (n.label.clone(), n.depth, n.expanded, n.is_selected))
            .collect()
    }

    fn index_of_label(
        app: &gpui_kit::Entity<crate::ui::app::KuraApp>,
        cx: &gpui_kit::App,
        label: &str,
    ) -> usize {
        app.read(cx)
            .folder_tree
            .read(cx)
            .visible_nodes()
            .iter()
            .position(|n| n.label == label)
            .unwrap_or_else(|| panic!("missing folder node '{label}'"))
    }

    #[gpui_kit::test]
    fn toggle_chevron_only_expands_or_collapses_without_navigating_or_saving(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("ft_toggle");
        let alpha = root.path().join("alpha");
        let leaf = root.path().join("leaf");
        let child = alpha.join("child");
        fs::create_dir_all(&child).expect("create alpha/child");
        fs::create_dir(&leaf).expect("create leaf");
        fs::write(root.path().join("ignored.txt"), b"x").expect("write ignored.txt");

        let root_label = display_name_for_path(root.path());
        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            single_ws_session(&[], &[root.path()], 0),
            vec![root.path().to_path_buf()],
        );

        // Initial render reveals root as selected without auto-expanding it.
        vcx.update(|window, cx| {
            let nodes = visible_labels(&app, cx);
            assert_eq!(nodes, vec![(root_label.clone(), 0, false, true)]);
            assert!(window.find(("folder-tree-toggle", 0usize)).visible());

            // Expand root via chevron -> children appear, active tab stays at root.
            window.click(("folder-tree-toggle", 0usize), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            let nodes = visible_labels(&app, cx);
            assert_eq!(
                nodes,
                vec![
                    (root_label.clone(), 0, true, true),
                    ("alpha".to_string(), 1, false, false),
                    ("leaf".to_string(), 1, false, false),
                ]
            );
            let active = app.read(cx).workspaces().active_tab().expect("active tab");
            assert!(paths_equal(&active.current_path, root.path()));
            assert_eq!(active.back_stack, Vec::<PathBuf>::new());
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());

            // Expand empty `leaf` -> toggle disappears cleanly, active path unchanged.
            let leaf_ix = index_of_label(&app, cx, "leaf");
            window.click(("folder-tree-toggle", leaf_ix), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            let leaf_ix = index_of_label(&app, cx, "leaf");
            assert!(!app.read(cx).folder_tree.read(cx).visible_nodes()[leaf_ix].can_expand);
            assert!(window.try_find(("folder-tree-toggle", leaf_ix)).is_none());

            // Collapse root via chevron -> back to single row, still no navigation or save.
            window.click(("folder-tree-toggle", 0usize), cx);
            window.render_frame(cx);
        });
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert_eq!(nodes, vec![(root_label, 0, false, true)]);
            assert!(paths_equal(
                &app.read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                root.path()
            ));
            assert!(saved_sessions.borrow().is_empty());
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn clicking_folder_row_navigates_active_tab_without_collapsing_expanded_node(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("ft_nav");
        let docs = root.path().join("docs");
        let notes = docs.join("notes");
        fs::create_dir_all(&notes).expect("create docs/notes");
        fs::write(docs.join("readme.md"), b"hello").expect("write readme.md");

        let (app, saved_sessions, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            single_ws_session(&[], &[root.path()], 0),
            vec![root.path().to_path_buf()],
        );

        // Expand root and `docs`, then click `docs` row label.
        vcx.update(|window, cx| {
            window.click(("folder-tree-toggle", 0usize), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            let docs_ix = index_of_label(&app, cx, "docs");
            window.click(("folder-tree-toggle", docs_ix), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            let docs_ix = index_of_label(&app, cx, "docs");
            window.click(("folder-tree-row", docs_ix), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let app_ref = app.read(cx);
            let active = app_ref.workspaces().active_tab().expect("active tab");
            assert!(paths_equal(&active.current_path, &docs));
            assert_eq!(active.back_stack.len(), 1);
            assert_eq!(app_ref.file_table.read(cx).delegate().entries_len(), 2);
            assert_eq!(saved_sessions.borrow().len(), 1);
            assert!(opened_files.borrow().is_empty());

            // Clicking the expanded `docs` row must NOT collapse its `notes` child.
            let nodes = visible_labels(&app, cx);
            let docs_node = nodes
                .iter()
                .find(|(label, _, _, _)| label == "docs")
                .expect("docs node");
            assert!(docs_node.2, "docs should stay expanded after row click");
            assert!(docs_node.3, "docs should be highlighted as active");
            assert!(nodes.iter().any(|(label, _, _, _)| label == "notes"));
        });
    }

    #[gpui_kit::test]
    fn tree_auto_reveals_on_tab_breadcrumb_filelist_bookmark_drive_and_workspace_changes(
        cx: &mut TestAppContext,
    ) {
        let drive_a = temp_fixture_dir("ft_sync_a");
        let drive_b = temp_fixture_dir("ft_sync_b");
        let a_projects = drive_a.path().join("projects");
        let a_deep = a_projects.join("kura");
        let a_bookmark = drive_a.path().join("bookmarks_dir");
        let b_work = drive_b.path().join("work");
        fs::create_dir_all(&a_deep).expect("create a/projects/kura");
        fs::create_dir(&a_bookmark).expect("create a/bookmarks_dir");
        fs::create_dir(&b_work).expect("create b/work");

        let session = SessionData {
            workspaces: vec![
                PersistedWorkspace {
                    name: "Alpha".to_string(),
                    bookmarks: vec![a_bookmark.clone()],
                    tabs: vec![persisted_tab(drive_a.path()), persisted_tab(&a_deep)],
                    active_index: 0,
                },
                PersistedWorkspace {
                    name: "Beta".to_string(),
                    bookmarks: Vec::new(),
                    tabs: vec![persisted_tab(&b_work)],
                    active_index: 0,
                },
            ],
            active_workspace_index: 0,
            sidebar: SidebarState::default(),
        };
        cx.update(gpui_kit::init);
        let opened_files = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let opened_files_for_closure = std::rc::Rc::clone(&opened_files);
        let app_slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let app_slot_for_closure = std::rc::Rc::clone(&app_slot);
        let drives = vec![drive_a.path().to_path_buf(), drive_b.path().to_path_buf()];
        let window = cx.open_window(size(px(1180.0), px(760.0)), move |window, cx| {
            let view = cx.new(|cx| {
                crate::ui::app::KuraApp::new_for_test_with_session(
                    session,
                    drives,
                    Box::new(|_| Ok(())),
                    Box::new(move |path| {
                        opened_files_for_closure
                            .borrow_mut()
                            .push(path.to_path_buf());
                        Ok(())
                    }),
                    window,
                    cx,
                )
            });
            *app_slot_for_closure.borrow_mut() = Some(view.clone());
            Root::new(view, window, cx)
        });
        let app = app_slot.borrow_mut().take().expect("missing KuraApp view");
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        flush_async(&mut vcx);

        let (tab_deep_id, ws_alpha_id, ws_beta_id) = vcx.update(|_window, cx| {
            let app_ref = app.read(cx);
            (
                app_ref.workspaces().tabs()[1].id,
                app_ref.workspaces().workspaces()[0].id(),
                app_ref.workspaces().workspaces()[1].id(),
            )
        });

        // 1. Tab switch to deep tab -> reveals ancestors and selects `kura`.
        vcx.update(|window, cx| {
            window.click(("tab-item", tab_deep_id.0), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(
                nodes
                    .iter()
                    .any(|(l, d, _, s)| l == "kura" && *d == 2 && *s)
            );
            assert!(nodes.iter().any(|(l, _, e, _)| l == "projects" && *e));
        });

        // 2. Breadcrumb click up to `projects` -> highlights `projects`.
        vcx.update(|window, cx| {
            let crumb_count = kura_core::path::path_breadcrumbs(&a_deep).len();
            window.click(("crumb", crumb_count - 2), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(nodes.iter().any(|(l, _, _, s)| l == "projects" && *s));
        });

        // 3. Double-click `kura` in file list -> highlights `kura` again.
        vcx.update(|window, cx| {
            window.double_click(("file-row", 0usize), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(nodes.iter().any(|(l, _, _, s)| l == "kura" && *s));
        });

        // 4. Bookmark click -> highlights `bookmarks_dir`.
        vcx.update(|window, cx| {
            window.click(("bookmark-item", 0usize), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(nodes.iter().any(|(l, _, _, s)| l == "bookmarks_dir" && *s));
        });

        // 5. Drive chip click (`drive_b`) -> highlights `drive_b` root.
        let drive_b_label = display_name_for_path(drive_b.path());
        vcx.update(|window, cx| {
            window.click(("drive-chip", 1usize), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(
                nodes
                    .iter()
                    .any(|(l, d, _, s)| l == &drive_b_label && *d == 0 && *s)
            );
        });

        // 6. Workspace switch to Beta -> reveals `work` under `drive_b`.
        vcx.update(|window, cx| {
            window.click(("workspace-item", ws_beta_id.0), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(
                nodes
                    .iter()
                    .any(|(l, d, _, s)| l == "work" && *d == 1 && *s)
            );

            // Switch back to Alpha -> follows Alpha's active tab (`drive_b`).
            window.click(("workspace-item", ws_alpha_id.0), cx);
        });
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(
                nodes
                    .iter()
                    .any(|(l, d, _, s)| l == &drive_b_label && *d == 0 && *s)
            );
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn folders_section_persists_visibility_and_resyncs_when_reexpanded(cx: &mut TestAppContext) {
        let root = temp_fixture_dir("ft_vis");
        let target = root.path().join("target");
        fs::create_dir(&target).expect("create target");

        let (app1, saved1, opened1, mut vcx1) = open_test_app_with_session(
            cx,
            single_ws_session(&[], &[root.path()], 0),
            vec![root.path().to_path_buf()],
        );

        // Hide Folders, navigate into `target` while hidden, then check session persistence.
        vcx1.update(|window, cx| {
            assert!(window.find("sidebar-folders-section").visible());
            window.click("rail-toggle-folders", cx);
            window.render_frame(cx);
            assert!(!app1.read(cx).sidebar.is_visible(SidebarSection::Folders));
            assert!(window.try_find("sidebar-folders-section").is_none());

            window.double_click(("file-row", 0usize), cx);
        });
        vcx1.update(|window, cx| {
            window.render_frame(cx);
            assert!(paths_equal(
                &app1
                    .read(cx)
                    .workspaces()
                    .active_tab()
                    .expect("active tab")
                    .current_path,
                &target
            ));
            // While hidden, tree did not eagerly expand root to reveal `target`.
            assert!(
                !visible_labels(&app1, cx)
                    .iter()
                    .any(|(l, _, _, _)| l == "target")
            );
        });

        let saved_hidden = saved1.borrow().last().expect("saved session").clone();
        assert!(!saved_hidden.sidebar.is_visible(SidebarSection::Folders));
        assert!(opened1.borrow().is_empty());

        // Re-expanding Folders immediately syncs and reveals `target`.
        vcx1.update(|window, cx| {
            window.click("rail-toggle-folders", cx);
        });
        flush_async(&mut vcx1);
        vcx1.update(|window, cx| {
            assert!(window.find("sidebar-folders-section").visible());
            assert!(
                visible_labels(&app1, cx)
                    .iter()
                    .any(|(l, d, _, s)| l == "target" && *d == 1 && *s)
            );
        });

        // Restart with hidden Folders state -> stays hidden on startup.
        let (app2, _saved2, opened2, mut vcx2) =
            open_test_app_with_session(cx, saved_hidden, vec![root.path().to_path_buf()]);
        vcx2.update(|window, cx| {
            assert!(!app2.read(cx).sidebar.is_visible(SidebarSection::Folders));
            assert!(window.try_find("sidebar-folders-section").is_none());
            assert!(opened2.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn toolbar_refresh_updates_expanded_folder_tree_and_renders_in_light_and_dark_themes(
        cx: &mut TestAppContext,
    ) {
        let root = temp_fixture_dir("ft_refresh");
        let existing = root.path().join("existing");
        fs::create_dir(&existing).expect("create existing");

        let (app, _saved, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            single_ws_session(&[], &[root.path()], 0),
            vec![root.path().to_path_buf()],
        );

        vcx.update(|window, cx| {
            window.click(("folder-tree-toggle", 0usize), cx);
        });
        flush_async(&mut vcx);

        let created = root.path().join("newly_added");
        fs::create_dir(&created).expect("create newly_added");

        vcx.update(|window, cx| {
            window.click("toolbar-refresh", cx);
        });
        flush_async(&mut vcx);
        vcx.update(|window, cx| {
            assert!(
                visible_labels(&app, cx)
                    .iter()
                    .any(|(l, _, _, _)| l == "newly_added")
            );

            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, Some(window), cx);
                window.render_frame(cx);
                assert!(window.find("folder-tree").visible());
            }
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn async_reveal_generation_ignores_stale_ancestor_response_after_tab_switch(
        cx: &mut TestAppContext,
    ) {
        type PendingSubdir = (PathBuf, ManualGate<Result<Vec<PathBuf>, String>>);

        let root = temp_fixture_dir("ft_async_gen");
        let old_dir = root.path().join("old_dir");
        let new_dir = root.path().join("new_dir");
        fs::create_dir(&old_dir).expect("create old_dir");
        fs::create_dir(&new_dir).expect("create new_dir");

        let (app, _saved, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            single_ws_session(&[], &[root.path()], 0),
            vec![root.path().to_path_buf()],
        );

        let pending: Arc<Mutex<VecDeque<PendingSubdir>>> = Arc::new(Mutex::new(VecDeque::new()));
        let pending_for_reader = Arc::clone(&pending);
        let reader: SubdirReader = Arc::new(move |path, _executor| {
            let (gate, fut) = ManualGate::new();
            pending_for_reader
                .lock()
                .expect("pending subdir reads lock")
                .push_back((path, gate));
            Box::pin(fut)
        });

        vcx.update(|_window, cx| {
            let tree = app.read(cx).folder_tree.clone();
            tree.update(cx, |panel, cx| {
                panel.set_subdir_reader_for_test(reader);
                // First reveal request for `old_dir` stays pending.
                panel.reveal_active_path(Some(&old_dir), cx);
            });
        });
        vcx.run_until_parked();
        let (_p1, stale_gate) = pending
            .lock()
            .expect("pending lock")
            .pop_front()
            .expect("first reveal gate");

        // Second reveal request for `new_dir` supersedes the first.
        vcx.update(|_window, cx| {
            let tree = app.read(cx).folder_tree.clone();
            tree.update(cx, |panel, cx| {
                panel.reveal_active_path(Some(&new_dir), cx);
            });
        });
        vcx.run_until_parked();
        let (_p2, fresh_gate) = pending
            .lock()
            .expect("pending lock")
            .pop_front()
            .expect("second reveal gate");

        // Resolve fresh request first -> `new_dir` is revealed and selected.
        fresh_gate.resolve(Ok(vec![new_dir.clone()]));
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(
                nodes
                    .iter()
                    .any(|(l, d, _, s)| l == "new_dir" && *d == 1 && *s)
            );
        });

        // Stale response arriving late must not overwrite the tree or selection.
        stale_gate.resolve(Ok(vec![old_dir.clone()]));
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(
                nodes
                    .iter()
                    .any(|(l, d, _, s)| l == "new_dir" && *d == 1 && *s)
            );
            assert!(!nodes.iter().any(|(l, _, _, _)| l == "old_dir"));
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn refresh_reexpands_collapsed_loaded_ancestor_of_active_path(cx: &mut TestAppContext) {
        let root = temp_fixture_dir("ft_refresh_collapsed");
        let sub = root.path().join("sub");
        fs::create_dir(&sub).expect("create sub");

        let (app, _saved, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            single_ws_session(&[], &[&sub], 0),
            vec![root.path().to_path_buf()],
        );

        // Startup revealed `sub` under expanded `root`. Collapse `root` manually, then Refresh.
        vcx.update(|window, cx| {
            assert!(
                visible_labels(&app, cx)
                    .iter()
                    .any(|(l, d, _, s)| l == "sub" && *d == 1 && *s)
            );
            window.click(("folder-tree-toggle", 0usize), cx);
            window.render_frame(cx);
            assert_eq!(visible_labels(&app, cx).len(), 1);

            window.click("toolbar-refresh", cx);
        });
        flush_async(&mut vcx);

        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(
                nodes
                    .iter()
                    .any(|(l, d, _, s)| l == "sub" && *d == 1 && *s),
                "expected active `sub` to be re-revealed after refresh from collapsed ancestor, got {nodes:?}"
            );
            assert!(opened_files.borrow().is_empty());
        });
    }

    #[gpui_kit::test]
    fn reveal_active_path_cancels_in_flight_refresh_task(cx: &mut TestAppContext) {
        type PendingSubdir = (PathBuf, ManualGate<Result<Vec<PathBuf>, String>>);

        let root = temp_fixture_dir("ft_reveal_cancels_refresh");
        let old_dir = root.path().join("old_dir");
        let new_dir = root.path().join("new_dir");
        fs::create_dir(&old_dir).expect("create old_dir");
        fs::create_dir(&new_dir).expect("create new_dir");

        let (app, _saved, opened_files, mut vcx) = open_test_app_with_session(
            cx,
            single_ws_session(&[], &[&old_dir], 0),
            vec![root.path().to_path_buf()],
        );

        let pending: Arc<Mutex<VecDeque<PendingSubdir>>> = Arc::new(Mutex::new(VecDeque::new()));
        let pending_for_reader = Arc::clone(&pending);
        let reader: SubdirReader = Arc::new(move |path, _executor| {
            let (gate, fut) = ManualGate::new();
            pending_for_reader
                .lock()
                .expect("pending subdir reads lock")
                .push_back((path, gate));
            Box::pin(fut)
        });

        // Start a slow refresh targeting `old_dir`.
        vcx.update(|_window, cx| {
            let tree = app.read(cx).folder_tree.clone();
            tree.update(cx, |panel, cx| {
                panel.set_subdir_reader_for_test(reader);
                panel.refresh(Some(&old_dir), cx);
            });
        });
        vcx.run_until_parked();
        let (_p1, stale_refresh_gate) = pending
            .lock()
            .expect("pending lock")
            .pop_front()
            .expect("refresh gate");

        // Switch active path to `new_dir` while refresh is still in flight.
        vcx.update(|_window, cx| {
            let tree = app.read(cx).folder_tree.clone();
            tree.update(cx, |panel, cx| {
                panel.reveal_active_path(Some(&new_dir), cx);
            });
        });
        flush_async(&mut vcx);

        // Stale refresh completes late with only `old_dir` -> must be ignored.
        stale_refresh_gate.resolve(Ok(vec![old_dir.clone()]));
        flush_async(&mut vcx);
        vcx.update(|_window, cx| {
            let nodes = visible_labels(&app, cx);
            assert!(
                nodes
                    .iter()
                    .any(|(l, d, _, s)| l == "new_dir" && *d == 1 && *s),
                "expected `new_dir` to remain selected after stale refresh, got {nodes:?}"
            );
            assert!(opened_files.borrow().is_empty());
        });
    }
}
