use crate::settings::{AppSettings, update_last_folder};
use gpui_kit::{
    App, AppContext, AsyncApp, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement,
    ParentElement, Render, Styled, WeakEntity, Window,
    base::dock::Panel as BasePanel,
    component::{
        IconName,
        dock::Panel as DockPanel,
        h_flex,
        list::ListItem,
        tree::{TreeItem, TreeState, tree},
    },
    div, px,
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq)]
pub struct OpenFileEvent {
    pub path: PathBuf,
}

#[derive(Clone)]
pub struct FilesPanel {
    tree_state: Entity<TreeState>,
    loaded_paths: HashSet<String>,
    pub roots: Vec<TreeItem>,
}

impl FilesPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let default_project_root = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Documents").join("TypForge"))
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|h| PathBuf::from(h).join("Documents").join("TypForge"))
            })
            .unwrap_or_else(|| PathBuf::from("./documents"));

        eprintln!(
            "FilesPanel: Attempting to use project root: {:?}",
            &default_project_root
        );

        // Ensure the default project root exists, create if not
        if !default_project_root.exists() {
            if let Err(e) = fs::create_dir_all(&default_project_root) {
                eprintln!(
                    "FilesPanel: FAILED to create default project root {:?}: {}",
                    &default_project_root, e
                );
            } else {
                eprintln!(
                    "FilesPanel: Successfully created default project root: {:?}",
                    &default_project_root
                );
            }
        }

        let settings = cx.global::<AppSettings>();
        let root_path = settings
            .last_folder_open
            .clone()
            .map(PathBuf::from)
            .unwrap_or_else(|| default_project_root);

        let initial_items = build_file_items(&root_path);
        eprintln!(
            "FilesPanel: Number of initial tree items found: {}",
            initial_items.len()
        );

        let tree_state = cx.new(|cx| TreeState::new(cx).items(initial_items.clone()));

        cx.observe(&tree_state, |this, tree_handle, cx| {
            // Get the currently selected entry from the tree
            if let Some(entry) = tree_handle.read(cx).selected_entry() {
                // If it's a folder and it's expanded...
                if entry.is_folder() && entry.is_expanded() {
                    let id = entry.item().id.to_string();
                    // Trigger the lazy load!
                    this.on_item_expanded(id, cx);
                }
            }
        })
        .detach();

        Self {
            tree_state,
            loaded_paths: HashSet::new(),
            roots: initial_items,
        }
    }

    pub fn set_project_root(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // If a file was selected, use its parent folder as the root
        let dir_path = if path.is_file() {
            path.parent().map(|p| p.to_path_buf()).unwrap_or(path)
        } else {
            path
        };

        if dir_path.is_dir() {
            // Save to settings
            let path_str = dir_path.to_string_lossy().to_string();
            update_last_folder(path_str, cx);

            // Update tree
            let items = build_file_items(&dir_path);
            self.roots = items.clone();
            self.tree_state.update(cx, |state, _cx| {
                state.set_items(items, _cx);
            });
            cx.notify();
        }
    }

    pub fn on_item_expanded(&mut self, item_id: String, cx: &mut Context<Self>) {
        if self.loaded_paths.contains(&item_id) {
            return;
        }

        let path = PathBuf::from(&item_id);
        let item_id_clone = item_id.clone();

        cx.spawn(
            move |view: WeakEntity<FilesPanel>, spawned_async_cx: &mut AsyncApp| {
                let mut async_app = spawned_async_cx.clone();

                async move {
                    let children = build_file_items_sync(&path);

                    view.update(&mut async_app, |this, cx| {
                        if update_tree_item_in_vec(&mut this.roots, &item_id_clone, children) {
                            let new_roots = this.roots.clone();

                            this.tree_state.update(cx, |state, cx| {
                                state.set_items(new_roots, cx);
                            });

                            this.loaded_paths.insert(item_id_clone);
                            cx.notify();
                        }
                    })
                    .ok();
                }
            },
        )
        .detach();
    }
}

// Helper function to recursively build tree items from a directory
fn build_file_items(path: &Path) -> Vec<TreeItem> {
    eprintln!("build_file_items: Scanning directory: {:?}", path);
    let mut items = Vec::new();
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            let name = entry_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let id = entry_path.to_string_lossy().to_string();

            if entry_path.is_dir() {
                // DON'T recurse here. Just create the node.
                // You can add an empty child or a "Loading..." flag if your TreeItem supports it.
                items.push(
                    TreeItem::new(id, name)
                        .expanded(false)
                        .child(TreeItem::new("dummy", "")),
                );
            } else {
                items.push(TreeItem::new(id, name));
            }
        }
    } else {
        eprintln!(
            "build_file_items: FAILED to read directory: {:?} (Error: {:?})",
            path,
            std::io::Error::last_os_error()
        );
    }
    items
}

fn build_file_items_sync(path: &Path) -> Vec<TreeItem> {
    let mut items = Vec::new();

    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            let name = entry_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Unknown")
                .to_string();
            let id = entry_path.to_string_lossy().to_string();

            if entry_path.is_dir() {
                // IMPORTANT: Do NOT recurse here.
                // We just create the directory item. The lazy-loading logic
                // will call this function again for 'id' when expanded.
                items.push(
                    TreeItem::new(id, name)
                        .expanded(false)
                        .child(TreeItem::new("dummy", "")),
                );
            } else {
                items.push(TreeItem::new(id, name));
            }
        }
    } else {
        eprintln!("Failed to read: {:?}", path);
    }

    // Optional: Sort items so folders appear first, then alphabetically
    items.sort_by(|a, b| {
        let a_is_dir = Path::new(a.id.as_ref()).is_dir();
        let b_is_dir = Path::new(b.id.as_ref()).is_dir();
        b_is_dir.cmp(&a_is_dir).then(a.label.cmp(&b.label))
    });

    items
}

impl Render for FilesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();

        div().size_full().child(tree(
            &self.tree_state,
            move |ix, entry, selected, _window, app_cx| {
                view.update(app_cx, |_, cx| {
                    let item = entry.item();
                    let icon = if !entry.is_folder() {
                        IconName::File
                    } else if entry.is_expanded() {
                        IconName::FolderOpen
                    } else {
                        IconName::Folder
                    };

                    let mut list_item = ListItem::new(ix)
                        .selected(selected)
                        .pl(px(16.) * entry.depth() as f32 + px(12.))
                        .child(h_flex().gap_2().child(icon).child(item.label.clone()));

                    if !entry.is_folder() {
                        let item_id = item.id.clone();
                        let file_path = PathBuf::from(item_id.to_string());

                        list_item =
                            list_item.on_click(cx.listener(move |_, _event, _win, listener_cx| {
                                listener_cx.emit(OpenFileEvent {
                                    path: file_path.clone(),
                                });
                            }));
                    }

                    list_item
                })
            },
        ))
    }
}

impl Focusable for FilesPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        cx.focus_handle()
    }
}

impl EventEmitter<OpenFileEvent> for FilesPanel {}

impl EventEmitter<gpui_kit::component::dock::PanelEvent> for FilesPanel {}

impl BasePanel for FilesPanel {
    fn panel_name(&self) -> &'static str {
        "FilesPanel"
    }
}

impl DockPanel for FilesPanel {
    fn title(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().child("FilesPanel")
    }
}

fn update_tree_item_in_vec(
    items: &mut Vec<TreeItem>,
    target_id: &str,
    new_children: Vec<TreeItem>,
) -> bool {
    for item in items.iter_mut() {
        if item.id == target_id {
            let name = item.label.to_string();

            *item = TreeItem::new(target_id.to_string(), name)
                .children(new_children)
                .expanded(true);
            return true;
        }

        if update_tree_item_in_vec(&mut item.children, target_id, new_children.clone()) {
            return true;
        }
    }
    false
}
