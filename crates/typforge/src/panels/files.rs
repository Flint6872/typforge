use crate::actions;
use crate::settings::{AppSettings, update_last_folder};
use gpui_kit::{
    App, AppContext, AsyncApp, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement,
    Pixels, Point, Render, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window,
    base::dock::Panel as BasePanel,
    component::{
        ActiveTheme, IconName,
        dock::Panel as DockPanel,
        h_flex,
        input::{Input, InputEvent, InputState},
        list::ListItem,
        tree::{TreeItem, TreeState, tree},
        v_flex,
    },
    deferred, div,
    prelude::FluentBuilder,
    px, svg,
};
use std::{
    collections::HashSet,
    ffi::OsStr,
    fs::{self, OpenOptions},
    path::{Component, Path, PathBuf},
    process::Command,
};

const PENDING_CREATE_ID: &str = "__typforge_pending_create__";
const DUMMY_CHILD_ID: &str = "__typforge_dummy__";
const MAX_VISIBLE_BREADCRUMBS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct OpenFileEvent {
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRenamedEvent {
    pub old_path: PathBuf,
    pub new_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingEdit {
    CreateFile { parent: PathBuf },
    CreateFolder { parent: PathBuf },
    Rename { path: PathBuf },
}

const CONTEXT_MENU_WIDTH: f32 = 248.0;
const CONTEXT_MENU_HEIGHT: f32 = 296.0;
const CONTEXT_MENU_PADDING: f32 = 8.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDeletedEvent {
    pub path: PathBuf,
    pub trashed: bool,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub target_path: PathBuf,
    pub is_folder: bool,
    pub position: Point<Pixels>,
}

pub struct FilesPanel {
    tree_state: Entity<TreeState>,
    loaded_paths: HashSet<String>,
    pub roots: Vec<TreeItem>,
    pub root_path: PathBuf,
    focus_handle: FocusHandle,
    // Phase 1: Pending inline edit state
    pending_edit: Option<PendingEdit>,
    pending_input: Option<Entity<InputState>>,
    pending_error: Option<String>,
    _pending_input_subscription: Option<Subscription>,
    // Phase 2: Quick filter state
    filter_input: Entity<InputState>,
    filter_query: String,
    pre_filter_expanded: Option<HashSet<String>>,
    _filter_subscription: Subscription,
    pub context_menu: Option<ContextMenuState>,
    pub confirm_delete_target: Option<PathBuf>,
}

impl FilesPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let default_project_root = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Documents").join("TypForge"))
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|h| PathBuf::from(h).join("Documents").join("TypForge"))
            })
            .unwrap_or_else(|| PathBuf::from("./documents"));

        if !default_project_root.exists()
            && let Err(e) = fs::create_dir_all(&default_project_root)
        {
            eprintln!(
                "FilesPanel: FAILED to create default project root {:?}: {}",
                default_project_root, e
            );
        }

        let settings = cx.global::<AppSettings>();
        let root_path = settings
            .last_folder_open
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or(default_project_root);

        let initial_items = build_root_items(&root_path);
        let mut loaded_paths = HashSet::new();
        loaded_paths.insert(root_path.to_string_lossy().to_string());
        let tree_state = cx.new(|cx| TreeState::new(cx).items(initial_items.clone()));
        let focus_handle = cx.focus_handle();

        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files..."));
        let filter_subscription =
            cx.subscribe(&filter_input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value().trim().to_string();
                    this.apply_filter(query, cx);
                }
            });

        cx.observe(&tree_state, |this, tree_handle, cx| {
            if let Some(entry) = tree_handle.read(cx).selected_entry()
                && entry.is_folder()
                && entry.is_expanded()
            {
                let id = entry.item().id.to_string();
                if id != PENDING_CREATE_ID {
                    this.on_item_expanded(id, cx);
                }
            }
        })
        .detach();

        Self {
            tree_state,
            loaded_paths: HashSet::new(),
            roots: initial_items,
            root_path,
            focus_handle,
            pending_edit: None,
            pending_input: None,
            pending_error: None,
            _pending_input_subscription: None,
            filter_input,
            filter_query: String::new(),
            pre_filter_expanded: None,
            _filter_subscription: filter_subscription,
            context_menu: None,
            confirm_delete_target: None,
        }
    }

    pub fn open_context_menu(
        &mut self,
        target_path: PathBuf,
        is_folder: bool,
        click_pos: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let viewport = window.viewport_size();
        let max_x = (f32::from(viewport.width) - CONTEXT_MENU_WIDTH - CONTEXT_MENU_PADDING)
            .max(CONTEXT_MENU_PADDING);
        let max_y = (f32::from(viewport.height) - CONTEXT_MENU_HEIGHT - CONTEXT_MENU_PADDING)
            .max(CONTEXT_MENU_PADDING);

        let clamped_x = px(f32::from(click_pos.x).clamp(CONTEXT_MENU_PADDING, max_x));
        let clamped_y = px(f32::from(click_pos.y).clamp(CONTEXT_MENU_PADDING, max_y));

        self.context_menu = Some(ContextMenuState {
            target_path,
            is_folder,
            position: Point {
                x: clamped_x,
                y: clamped_y,
            },
        });
        cx.notify();
    }

    pub fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    pub fn selected_target_path(&self, cx: &App) -> Option<PathBuf> {
        let entry = self.tree_state.read(cx).selected_entry()?;
        let id = entry.item().id.as_ref();
        if id == PENDING_CREATE_ID || id == DUMMY_CHILD_ID {
            return None;
        }
        Some(PathBuf::from(id))
    }

    pub fn select_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        let target_id = path.to_string_lossy();
        let target_item = Self::find_tree_item_by_id(&self.roots, target_id.as_ref()).cloned();
        self.tree_state.update(cx, |state, cx| {
            state.set_selected_item(target_item.as_ref(), cx);
        });
    }

    pub fn trash_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.close_context_menu(cx);
        if path == self.root_path {
            return;
        }
        if let Err(e) = trash::delete(&path) {
            eprintln!("FilesPanel: FAILED to trash {:?}: {}", path, e);
            return;
        }
        self.after_path_removed(&path, true, cx);
    }

    pub fn request_permanent_delete(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.close_context_menu(cx);
        if path == self.root_path {
            return;
        }
        self.confirm_delete_target = Some(path);
        cx.notify();
    }

    pub fn cancel_permanent_delete(&mut self, cx: &mut Context<Self>) {
        if self.confirm_delete_target.take().is_some() {
            cx.notify();
        }
    }

    pub fn confirm_permanent_delete(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.confirm_delete_target.take() else {
            return;
        };

        let result = if path.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };

        if let Err(e) = result {
            eprintln!("FilesPanel: FAILED to permanently delete {:?}: {}", path, e);
            cx.notify();
            return;
        }

        self.after_path_removed(&path, false, cx);
    }

    fn after_path_removed(&mut self, path: &Path, trashed: bool, cx: &mut Context<Self>) {
        self.loaded_paths.retain(|entry| {
            let entry_path = Path::new(entry);
            entry_path != path && !entry_path.starts_with(path)
        });

        if let Some(parent) = path.parent() {
            self.refresh_directory(parent, cx);
        } else {
            self.sync_tree_items(cx);
        }

        cx.emit(FileDeletedEvent {
            path: path.to_path_buf(),
            trashed,
        });
        cx.notify();
    }

    pub fn reveal_in_file_explorer(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.close_context_menu(cx);

        #[cfg(target_os = "windows")]
        let result = if path.is_dir() {
            Command::new("explorer").arg(path).spawn()
        } else {
            Command::new("explorer").arg("/select,").arg(path).spawn()
        };

        #[cfg(target_os = "macos")]
        let result = if path.is_dir() {
            Command::new("open").arg(path).spawn()
        } else {
            Command::new("open").arg("-R").arg(path).spawn()
        };

        #[cfg(all(unix, not(target_os = "macos")))]
        let result = {
            let target = if path.is_dir() {
                path
            } else {
                path.parent().unwrap_or(path)
            };
            Command::new("xdg-open").arg(target).spawn()
        };

        if let Err(e) = result {
            eprintln!("FilesPanel: FAILED to reveal {:?}: {}", path, e);
        }
    }

    pub fn expand_all_under(&mut self, folder_path: &Path, cx: &mut Context<Self>) {
        self.close_context_menu(cx);
        if !folder_path.is_dir() {
            return;
        }
        let target_id = folder_path.to_string_lossy().to_string();
        if folder_path == self.root_path {
            expand_all_recursive(&mut self.roots, &mut self.loaded_paths);
        } else {
            expand_subtree_by_id(&mut self.roots, &target_id, &mut self.loaded_paths);
        }
        self.sync_tree_items(cx);
        cx.notify();
    }

    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.close_context_menu(cx);
        collapse_all_recursive(&mut self.roots);
        self.sync_tree_items(cx);
        cx.notify();
    }

    /// Renders the clamped context menu and permanent-delete confirmation modal.
    /// Call this from `TypstNoteView::render` so window-space coordinates align exactly.
    pub fn render_overlays(&mut self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        use gpui_kit::IntoElement;

        if let Some(target) = self.confirm_delete_target.clone() {
            return Self::render_delete_confirm_dialog(target, cx).into_any_element();
        }

        let Some(menu) = self.context_menu.clone() else {
            return div().into_any_element();
        };

        let (popover_bg, border_color, secondary_bg, muted_fg) = {
            let theme = cx.theme();
            (
                theme.popover,
                theme.border,
                theme.secondary,
                theme.muted_foreground,
            )
        };

        let target_path = menu.target_path;
        let is_folder = menu.is_folder;
        let is_root = target_path == self.root_path;
        let path_display = target_path.to_string_lossy().to_string();

        let new_file_parent = if is_folder {
            target_path.clone()
        } else {
            target_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.root_path.clone())
        };
        let new_folder_parent = new_file_parent.clone();
        let rename_path = target_path.clone();
        let trash_path = target_path.clone();
        let delete_path = target_path.clone();
        let reveal_path = target_path.clone();
        let expand_path = target_path.clone();

        let new_file_shortcut = if cfg!(target_os = "macos") {
            "Cmd-N"
        } else {
            "Ctrl-N"
        };
        let delete_shortcut = if cfg!(target_os = "macos") {
            "Cmd-Delete"
        } else {
            "Ctrl-Delete"
        };

        deferred(
            div()
                .size_full()
                .absolute()
                .top_0()
                .left_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.close_context_menu(cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| this.close_context_menu(cx)),
                )
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_context_menu(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    div()
                        .absolute()
                        .left(menu.position.x)
                        .top(menu.position.y)
                        .w(px(CONTEXT_MENU_WIDTH))
                        .bg(popover_bg)
                        .border_1()
                        .border_color(border_color)
                        .rounded_md()
                        .shadow_lg()
                        .py_1()
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        // Path pill header
                        .child(
                            div().px_2().py_1().child(
                                div()
                                    .w_full()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(secondary_bg)
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .truncate()
                                    .child(path_display),
                            ),
                        )
                        // Group 1: Create
                        .child(Self::render_menu_item(
                            "ctx-new-file",
                            "New File",
                            Some(new_file_shortcut),
                            true,
                            cx,
                            move |this, win, cx| {
                                this.close_context_menu(cx);
                                this.begin_pending_edit(
                                    PendingEdit::CreateFile {
                                        parent: new_file_parent.clone(),
                                    },
                                    win,
                                    cx,
                                );
                            },
                        ))
                        .child(Self::render_menu_item(
                            "ctx-new-folder",
                            "New Folder",
                            Some("Alt-N"),
                            true,
                            cx,
                            move |this, win, cx| {
                                this.close_context_menu(cx);
                                this.begin_pending_edit(
                                    PendingEdit::CreateFolder {
                                        parent: new_folder_parent.clone(),
                                    },
                                    win,
                                    cx,
                                );
                            },
                        ))
                        .child(render_menu_divider(border_color))
                        // Group 2: Edit / Remove
                        .child(Self::render_menu_item(
                            "ctx-rename",
                            "Rename",
                            Some("F2"),
                            !is_root,
                            cx,
                            move |this, win, cx| {
                                this.close_context_menu(cx);
                                this.begin_pending_edit(
                                    PendingEdit::Rename {
                                        path: rename_path.clone(),
                                    },
                                    win,
                                    cx,
                                );
                            },
                        ))
                        .child(Self::render_menu_item(
                            "ctx-trash",
                            "Trash",
                            Some("Delete"),
                            !is_root,
                            cx,
                            move |this, _, cx| {
                                this.trash_path(trash_path.clone(), cx);
                            },
                        ))
                        .child(Self::render_menu_item(
                            "ctx-delete",
                            "Delete",
                            Some(delete_shortcut),
                            true,
                            cx,
                            move |this, _, cx| {
                                this.request_permanent_delete(delete_path.clone(), cx);
                            },
                        ))
                        .child(render_menu_divider(border_color))
                        // Group 3: OS Reveal
                        .child(Self::render_menu_item(
                            "ctx-reveal",
                            "Reveal in File Explorer",
                            None,
                            true,
                            cx,
                            move |this, _, cx| {
                                this.reveal_in_file_explorer(&reveal_path, cx);
                            },
                        ))
                        .child(render_menu_divider(border_color))
                        // Group 4: Tree Expand / Collapse
                        .child(Self::render_menu_item(
                            "ctx-expand-all",
                            "Expand All",
                            None,
                            is_folder,
                            cx,
                            move |this, _, cx| {
                                this.expand_all_under(&expand_path, cx);
                            },
                        ))
                        .child(Self::render_menu_item(
                            "ctx-collapse-all",
                            "Collapse All",
                            None,
                            true,
                            cx,
                            |this, _, cx| {
                                this.collapse_all(cx);
                            },
                        )),
                ),
        )
        .into_any_element()
    }

    fn render_menu_item(
        id: &'static str,
        label: &'static str,
        shortcut: Option<&'static str>,
        enabled: bool,
        cx: &Context<Self>,
        handler: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let (popover_fg, muted_fg, accent, fg) = {
            let theme = cx.theme();
            (
                theme.popover_foreground,
                theme.muted_foreground,
                theme.accent,
                theme.foreground,
            )
        };

        let text_color = if enabled { popover_fg } else { muted_fg };

        let mut row = h_flex()
            .id(id)
            .w_full()
            .px_3()
            .py_1()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(text_color)
            .child(div().child(label));

        if let Some(keys) = shortcut {
            row = row.child(div().text_color(muted_fg).child(keys));
        }

        if enabled {
            row = row
                .cursor_pointer()
                .hover(move |s| s.bg(accent).text_color(fg))
                .on_click(cx.listener(move |this, _, win, cx| handler(this, win, cx)));
        }

        row
    }

    fn render_delete_confirm_dialog(target: PathBuf, cx: &Context<Self>) -> impl IntoElement {
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| target.to_string_lossy().to_string());
        let kind = if target.is_dir() { "folder" } else { "file" };

        let (popover_bg, border_color, popover_fg, muted_fg, foreground, accent, danger) = {
            let theme = cx.theme();
            (
                theme.popover,
                theme.border,
                theme.popover_foreground,
                theme.muted_foreground,
                theme.foreground,
                theme.accent,
                theme.danger,
            )
        };

        deferred(
            div()
                .size_full()
                .absolute()
                .top_0()
                .left_0()
                .flex()
                .justify_center()
                .items_center()
                .p_4()
                .bg(gpui_kit::Rgba {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.65,
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.cancel_permanent_delete(cx)),
                )
                .child(
                    v_flex()
                        .w_full()
                        .max_w(px(380.))
                        .bg(popover_bg)
                        .border_1()
                        .border_color(border_color)
                        .rounded_lg()
                        .shadow_lg()
                        .p_4()
                        .gap_3()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(popover_fg)
                                .child(format!("Permanently delete {kind}?")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(format!(
                                    "\"{name}\" will be permanently deleted and cannot be recovered from the Trash."
                                )),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .justify_end()
                                .gap_2()
                                .child(
                                    div()
                                        .id("confirm-delete-cancel")
                                        .px_3()
                                        .py_1()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(border_color)
                                        .text_xs()
                                        .text_color(foreground)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(accent))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_permanent_delete(cx);
                                        }))
                                        .child("Cancel"),
                                )
                                .child(
                                    div()
                                        .id("confirm-delete-accept")
                                        .px_3()
                                        .py_1()
                                        .rounded_md()
                                        .bg(danger)
                                        .text_xs()
                                        .text_color(foreground)
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.confirm_permanent_delete(cx);
                                        }))
                                        .child("Delete Permanently"),
                                ),
                        ),
                ),
        )
    }

    fn find_tree_item_by_id<'a>(items: &'a [TreeItem], target_id: &str) -> Option<&'a TreeItem> {
        for item in items {
            if item.id == target_id {
                return Some(item);
            }
            if let Some(found) = Self::find_tree_item_by_id(&item.children, target_id) {
                return Some(found);
            }
        }
        None
    }

    pub fn set_project_root(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let dir_path = if path.is_file() {
            path.parent().map(Path::to_path_buf).unwrap_or(path)
        } else {
            path
        };

        if !dir_path.is_dir() {
            return;
        }

        self.cancel_pending_edit(cx);
        let path_str = dir_path.to_string_lossy().to_string();
        update_last_folder(path_str, cx);

        self.root_path = dir_path;
        self.loaded_paths.clear();
        self.loaded_paths
            .insert(self.root_path.to_string_lossy().to_string());
        self.pre_filter_expanded = None;
        self.roots = build_root_items(&self.root_path);
        self.sync_tree_items(cx);
        cx.notify();
    }

    pub fn on_item_expanded(&mut self, item_id: String, cx: &mut Context<Self>) {
        if self.loaded_paths.contains(&item_id) || item_id == PENDING_CREATE_ID {
            return;
        }

        let path = PathBuf::from(&item_id);

        cx.spawn(
            move |view: WeakEntity<FilesPanel>, spawned_async_cx: &mut AsyncApp| {
                let mut async_app = spawned_async_cx.clone();

                async move {
                    let children = build_file_items(&path);

                    let _ = view.update(&mut async_app, |this, cx| {
                        if update_tree_item_in_vec(&mut this.roots, &item_id, children) {
                            this.loaded_paths.insert(item_id);
                            this.sync_tree_items(cx);
                            cx.notify();
                        }
                    });
                }
            },
        )
        .detach();
    }

    fn apply_filter(&mut self, new_query: String, cx: &mut Context<Self>) {
        let was_empty = self.filter_query.is_empty();
        let is_empty = new_query.is_empty();

        if was_empty && !is_empty && self.pre_filter_expanded.is_none() {
            let mut expanded = HashSet::new();
            collect_expanded_ids(&self.roots, &mut expanded);
            self.pre_filter_expanded = Some(expanded);
        }

        self.filter_query = new_query;

        if !was_empty
            && is_empty
            && let Some(saved) = self.pre_filter_expanded.take()
        {
            restore_expanded_ids(&mut self.roots, &saved);
        }

        self.sync_tree_items(cx);
        cx.notify();
    }

    fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_input.update(cx, |state, cx| {
            state.set_value(String::new(), window, cx);
        });
        self.apply_filter(String::new(), cx);
    }

    /// Resolves the target directory for New File / New Folder based on current selection.
    pub fn resolve_target_parent(&self, cx: &App) -> PathBuf {
        let Some(entry) = self.tree_state.read(cx).selected_entry() else {
            return self.root_path.clone();
        };

        let id = entry.item().id.as_ref();
        if id == PENDING_CREATE_ID {
            return match &self.pending_edit {
                Some(PendingEdit::CreateFile { parent })
                | Some(PendingEdit::CreateFolder { parent }) => parent.clone(),
                _ => self.root_path.clone(),
            };
        }

        let path = PathBuf::from(id);
        if entry.is_folder() {
            path
        } else {
            path.parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.root_path.clone())
        }
    }

    pub fn start_create_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self.resolve_target_parent(cx);
        self.begin_pending_edit(PendingEdit::CreateFile { parent }, window, cx);
    }

    pub fn start_create_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self.resolve_target_parent(cx);
        self.begin_pending_edit(PendingEdit::CreateFolder { parent }, window, cx);
    }

    pub fn start_rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.tree_state.read(cx).selected_entry() else {
            return;
        };
        let id = entry.item().id.as_ref();
        if id == PENDING_CREATE_ID {
            return;
        }
        let path = PathBuf::from(id);
        if path == self.root_path {
            return;
        }
        self.begin_pending_edit(PendingEdit::Rename { path }, window, cx);
    }

    fn begin_pending_edit(
        &mut self,
        edit: PendingEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_pending_edit(cx);

        if let PendingEdit::CreateFile { parent } | PendingEdit::CreateFolder { parent } = &edit
            && parent != &self.root_path
        {
            let parent_id = parent.to_string_lossy().to_string();
            if !self.loaded_paths.contains(&parent_id) {
                let children = build_file_items(parent);
                if update_tree_item_in_vec(&mut self.roots, &parent_id, children) {
                    self.loaded_paths.insert(parent_id);
                }
            }
        }

        let (initial_value, selection_range) = match &edit {
            PendingEdit::CreateFile { .. } | PendingEdit::CreateFolder { .. } => {
                (String::new(), None)
            }
            PendingEdit::Rename { path } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let is_dir = path.is_dir();
                let range = rename_selection_range(&name, is_dir);
                (name, Some(range))
            }
        };

        let input_state = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(initial_value, window, cx);
            if let Some(range) = selection_range {
                state.set_selected_range(range, cx);
            }
            state
        });

        let subscription = cx.subscribe_in(
            &input_state,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.commit_pending_edit(window, cx);
                }
                InputEvent::Blur => {
                    let is_empty = input.read(cx).value().trim().is_empty();
                    if is_empty {
                        this.cancel_pending_edit(cx);
                    }
                }
                _ => {}
            },
        );

        input_state.update(cx, |state, cx| {
            state.focus(window, cx);
        });

        self.pending_edit = Some(edit);
        self.pending_input = Some(input_state);
        self.pending_error = None;
        self._pending_input_subscription = Some(subscription);
        self.sync_tree_items(cx);
        cx.notify();
    }

    pub fn cancel_pending_edit(&mut self, cx: &mut Context<Self>) {
        if self.pending_edit.is_none() {
            return;
        }
        self.pending_edit = None;
        self.pending_input = None;
        self.pending_error = None;
        self._pending_input_subscription = None;
        self.sync_tree_items(cx);
        cx.notify();
    }

    pub fn commit_pending_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.pending_edit.clone() else {
            return;
        };
        let Some(input) = self.pending_input.clone() else {
            self.cancel_pending_edit(cx);
            return;
        };

        let raw_value = input.read(cx).value().to_string();
        let trimmed = raw_value.trim();

        if trimmed.is_empty() {
            self.cancel_pending_edit(cx);
            return;
        }

        if let PendingEdit::Rename { ref path } = edit
            && let Some(current_name) = path.file_name().and_then(|n| n.to_str())
            && trimmed == current_name
        {
            self.cancel_pending_edit(cx);
            return;
        }

        if let Err(err_msg) = validate_entry_name(trimmed, &edit) {
            self.pending_error = Some(err_msg);
            input.update(cx, |state, cx| state.focus(window, cx));
            cx.notify();
            return;
        }

        match edit {
            PendingEdit::CreateFile { parent } => {
                let target = parent.join(trimmed);
                match OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&target)
                {
                    Ok(_) => {
                        self.refresh_directory(&parent, cx);
                        self.cancel_pending_edit(cx);
                        cx.emit(OpenFileEvent { path: target });
                    }
                    Err(e) => {
                        self.pending_error = Some(format!("Failed to create file: {e}"));
                        input.update(cx, |state, cx| state.focus(window, cx));
                        cx.notify();
                    }
                }
            }
            PendingEdit::CreateFolder { parent } => {
                let target = parent.join(trimmed);
                match fs::create_dir(&target) {
                    Ok(_) => {
                        self.refresh_directory(&parent, cx);
                        self.cancel_pending_edit(cx);
                    }
                    Err(e) => {
                        self.pending_error = Some(format!("Failed to create folder: {e}"));
                        input.update(cx, |state, cx| state.focus(window, cx));
                        cx.notify();
                    }
                }
            }
            PendingEdit::Rename { path } => {
                let Some(parent) = path.parent().map(Path::to_path_buf) else {
                    self.pending_error = Some("Cannot rename root path".to_string());
                    input.update(cx, |state, cx| state.focus(window, cx));
                    cx.notify();
                    return;
                };
                let target = parent.join(trimmed);
                match fs::rename(&path, &target) {
                    Ok(_) => {
                        self.remap_loaded_paths(&path, &target);
                        self.refresh_directory(&parent, cx);
                        self.cancel_pending_edit(cx);
                        cx.emit(FileRenamedEvent {
                            old_path: path,
                            new_path: target,
                        });
                    }
                    Err(e) => {
                        self.pending_error = Some(format!("Failed to rename: {e}"));
                        input.update(cx, |state, cx| state.focus(window, cx));
                        cx.notify();
                    }
                }
            }
        }
    }

    pub fn refresh_directory(&mut self, dir: &Path, cx: &mut Context<Self>) {
        if dir == self.root_path {
            self.roots = build_root_items(&self.root_path);
            self.loaded_paths
                .insert(self.root_path.to_string_lossy().to_string());
        } else {
            let children = build_file_items(dir);
            let dir_id = dir.to_string_lossy().to_string();
            if update_tree_item_in_vec(&mut self.roots, &dir_id, children) {
                self.loaded_paths.insert(dir_id);
            }
        }
        self.sync_tree_items(cx);
    }

    fn remap_loaded_paths(&mut self, old_path: &Path, new_path: &Path) {
        let updated: HashSet<String> = self
            .loaded_paths
            .drain()
            .map(|entry| {
                let entry_path = Path::new(&entry);
                if entry_path == old_path {
                    new_path.to_string_lossy().to_string()
                } else if let Ok(rel) = entry_path.strip_prefix(old_path) {
                    new_path.join(rel).to_string_lossy().to_string()
                } else {
                    entry
                }
            })
            .collect();
        self.loaded_paths = updated;
    }

    fn sync_tree_items(&mut self, cx: &mut Context<Self>) {
        let mut display_items = if self.filter_query.is_empty() {
            self.roots.clone()
        } else {
            let needle = self.filter_query.to_lowercase();
            filter_tree_items(&self.roots, &needle, self.pending_edit.as_ref())
        };

        if let Some(PendingEdit::CreateFile { parent } | PendingEdit::CreateFolder { parent }) =
            &self.pending_edit
        {
            let placeholder = TreeItem::new(PENDING_CREATE_ID, "");
            let parent_id = parent.to_string_lossy();
            insert_placeholder_in_vec(&mut display_items, parent_id.as_ref(), placeholder);
        }

        self.tree_state.update(cx, |state, cx| {
            state.set_items(display_items, cx);
        });
    }

    fn render_breadcrumbs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let segments = build_breadcrumb_segments(&self.root_path);
        let len = segments.len();

        let (visible_segments, collapsed_parent) = if len > MAX_VISIBLE_BREADCRUMBS {
            let mut visible = Vec::with_capacity(MAX_VISIBLE_BREADCRUMBS);
            visible.push(segments[0].clone());
            // Jump target for the ellipsis: parent of the first trailing visible segment
            let tail_start = len - (MAX_VISIBLE_BREADCRUMBS - 2);
            let jump_target = segments[tail_start - 1].1.clone();
            visible.extend_from_slice(&segments[tail_start..]);
            (visible, Some(jump_target))
        } else {
            (segments, None)
        };

        let mut bar = h_flex()
            .w_full()
            .h(px(28.))
            .px_2()
            .gap_1()
            .items_center()
            .overflow_hidden()
            .border_b_1()
            .border_color(theme.border)
            .text_xs();

        let last_idx = visible_segments.len().saturating_sub(1);
        for (ix, (label, path)) in visible_segments.into_iter().enumerate() {
            let is_last = ix == last_idx;
            let text_color = if is_last {
                theme.foreground
            } else {
                theme.muted_foreground
            };

            bar = bar.child(
                div()
                    .id(("breadcrumb", ix))
                    .max_w(px(120.))
                    .truncate()
                    .px_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(text_color)
                    .hover(|s| s.bg(theme.accent).text_color(theme.foreground))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_project_root(path.clone(), cx);
                    }))
                    .child(label),
            );

            if !is_last {
                bar = bar.child(div().text_color(theme.muted_foreground).child("/"));
            }

            if ix == 0
                && let Some(jump_path) = collapsed_parent.clone()
            {
                bar = bar
                    .child(
                        div()
                            .id("breadcrumb-ellipsis")
                            .px_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_color(theme.muted_foreground)
                            .hover(|s| s.bg(theme.accent).text_color(theme.foreground))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_project_root(jump_path.clone(), cx);
                            }))
                            .child("…"),
                    )
                    .child(div().text_color(theme.muted_foreground).child("/"));
            }
        }

        bar
    }

    fn render_filter_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let has_query = !self.filter_query.is_empty();

        h_flex()
            .w_full()
            .px_2()
            .py_1()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, win, cx| {
                    if event.keystroke.key == "escape" && !this.filter_query.is_empty() {
                        this.clear_filter(win, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.filter_input)),
            )
            .when(has_query, |el| {
                el.child(
                    div()
                        .id("files-filter-clear")
                        .px_1()
                        .rounded_sm()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .hover(|s| s.bg(theme.accent).text_color(theme.foreground))
                        .on_click(cx.listener(|this, _, win, cx| {
                            this.clear_filter(win, cx);
                        }))
                        .child("×"),
                )
            })
    }

    fn render_inline_edit_row(
        &self,
        depth: usize,
        is_folder: bool,
        input_state: Entity<InputState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let icon = if is_folder {
            IconName::Folder
        } else {
            IconName::File
        };

        let mut container = v_flex()
            .w_full()
            .pl(px(16.) * depth as f32 + px(12.))
            .pr_2()
            .py_0p5()
            .gap_0p5()
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, _win, cx| {
                    if event.keystroke.key == "escape" {
                        this.cancel_pending_edit(cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                h_flex().w_full().gap_2().items_center().child(icon).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when_some(self.pending_error.as_ref(), |el, _| {
                            el.border_1().border_color(theme.danger).rounded_sm()
                        })
                        .child(Input::new(&input_state)),
                ),
            );

        if let Some(error) = &self.pending_error {
            container = container.child(
                div()
                    .text_xs()
                    .text_color(theme.danger)
                    .pl(px(24.))
                    .truncate()
                    .child(error.clone()),
            );
        }

        container
    }
}

impl EventEmitter<FileDeletedEvent> for FilesPanel {}

fn render_menu_divider(border_color: gpui_kit::Hsla) -> impl IntoElement {
    div().w_full().h(px(1.)).my_1().bg(border_color)
}

fn expand_all_recursive(items: &mut [TreeItem], loaded_paths: &mut HashSet<String>) {
    for item in items.iter_mut() {
        let path = PathBuf::from(item.id.as_ref());
        if !path.is_dir() {
            continue;
        }
        let id = item.id.to_string();
        let label = item.label.to_string();
        let mut children = if loaded_paths.contains(&id) {
            std::mem::take(&mut item.children)
        } else {
            loaded_paths.insert(id.clone());
            build_file_items(&path)
        };
        expand_all_recursive(&mut children, loaded_paths);
        *item = TreeItem::new(id, label).children(children).expanded(true);
    }
}

fn expand_subtree_by_id(
    items: &mut [TreeItem],
    target_id: &str,
    loaded_paths: &mut HashSet<String>,
) -> bool {
    for item in items.iter_mut() {
        if item.id == target_id {
            let path = PathBuf::from(target_id);
            let label = item.label.to_string();
            let mut children = if loaded_paths.contains(target_id) {
                std::mem::take(&mut item.children)
            } else {
                loaded_paths.insert(target_id.to_string());
                build_file_items(&path)
            };
            expand_all_recursive(&mut children, loaded_paths);
            *item = TreeItem::new(target_id.to_string(), label)
                .children(children)
                .expanded(true);
            return true;
        }
        if expand_subtree_by_id(&mut item.children, target_id, loaded_paths) {
            return true;
        }
    }
    false
}

fn collapse_all_recursive(items: &mut [TreeItem]) {
    for item in items.iter_mut() {
        let id = item.id.to_string();
        let label = item.label.to_string();
        let mut children = std::mem::take(&mut item.children);
        collapse_all_recursive(&mut children);
        *item = TreeItem::new(id, label).children(children).expanded(false);
    }
}

/// Breaks a filesystem path into `(display_label, full_path)` breadcrumb segments.
fn build_breadcrumb_segments(path: &Path) -> Vec<(String, PathBuf)> {
    let mut segments = Vec::new();
    let mut current = PathBuf::new();

    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                current.push(prefix.as_os_str());
            }
            Component::RootDir => {
                current.push(component.as_os_str());
                let label = if current.to_string_lossy().len() > 1 {
                    current.to_string_lossy().to_string()
                } else {
                    "/".to_string()
                };
                segments.push((label, current.clone()));
            }
            Component::Normal(part) => {
                current.push(part);
                segments.push((part.to_string_lossy().to_string(), current.clone()));
            }
            Component::CurDir | Component::ParentDir => {
                current.push(component.as_os_str());
            }
        }
    }

    if segments.is_empty() {
        segments.push((path.to_string_lossy().to_string(), path.to_path_buf()));
    }

    segments
}

fn collect_expanded_ids(items: &[TreeItem], out: &mut HashSet<String>) {
    for item in items {
        if item.is_expanded() {
            out.insert(item.id.to_string());
        }
        collect_expanded_ids(&item.children, out);
    }
}

fn restore_expanded_ids(items: &mut [TreeItem], saved: &HashSet<String>) {
    for item in items.iter_mut() {
        let should_expand = saved.contains(item.id.as_ref());
        let id = item.id.to_string();
        let label = item.label.to_string();
        let mut children = std::mem::take(&mut item.children);
        restore_expanded_ids(&mut children, saved);
        *item = TreeItem::new(id, label)
            .children(children)
            .expanded(should_expand);
    }
}

fn pending_edit_matches_or_is_inside(pending: Option<&PendingEdit>, folder_id: &str) -> bool {
    let Some(edit) = pending else {
        return false;
    };
    let folder_path = Path::new(folder_id);
    match edit {
        PendingEdit::CreateFile { parent } | PendingEdit::CreateFolder { parent } => {
            parent == folder_path || parent.starts_with(folder_path)
        }
        PendingEdit::Rename { path } => path == folder_path || path.starts_with(folder_path),
    }
}

fn filter_tree_items(
    items: &[TreeItem],
    needle: &str,
    pending: Option<&PendingEdit>,
) -> Vec<TreeItem> {
    let mut result = Vec::new();

    for item in items {
        if item.id == DUMMY_CHILD_ID {
            continue;
        }

        let item_path = Path::new(item.id.as_ref());
        let label_matches = item.label.to_lowercase().contains(needle);
        let is_pending_target = matches!(
            pending,
            Some(PendingEdit::Rename { path }) if path == item_path
        );

        if item_path.is_dir() {
            let filtered_children = filter_tree_items(&item.children, needle, pending);
            let holds_pending = pending_edit_matches_or_is_inside(pending, item.id.as_ref());

            if label_matches || !filtered_children.is_empty() || holds_pending {
                let expand = !filtered_children.is_empty() || holds_pending;
                result.push(
                    TreeItem::new(item.id.to_string(), item.label.to_string())
                        .children(filtered_children)
                        .expanded(expand),
                );
            }
        } else if label_matches || is_pending_target {
            result.push(TreeItem::new(item.id.to_string(), item.label.to_string()));
        }
    }

    result
}

/// Maps file extensions to flat monochrome SVG asset paths, with `IconName` fallbacks.
fn render_entry_icon(
    path: &Path,
    is_folder: bool,
    is_expanded: bool,
    cx: &App,
) -> gpui_kit::AnyElement {
    use gpui_kit::IntoElement;

    if is_folder {
        let folder_icon = if is_expanded {
            IconName::FolderOpen
        } else {
            IconName::Folder
        };
        return folder_icon.into_any_element();
    }

    let ext = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase);

    let icon_path = match ext.as_deref() {
        Some("typ") => Some("icons/file-typ.svg"),
        Some("md" | "markdown") => Some("icons/file-md.svg"),
        Some("pdf") => Some("icons/file-pdf.svg"),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif") => Some("icons/file-image.svg"),
        Some("svg") => Some("icons/file-svg.svg"),
        Some("toml") => Some("icons/file-toml.svg"),
        _ => None,
    };

    if let Some(asset_path) = icon_path {
        svg()
            .path(asset_path)
            .size(px(14.))
            .text_color(cx.theme().muted_foreground)
            .into_any_element()
    } else {
        IconName::File.into_any_element()
    }
}

/// Returns the byte range to pre-select when renaming.
/// - Folders and dotfiles (e.g., `.gitignore`): full name.
/// - Normal files (e.g., `document.typ`): stem only (`document`).
fn rename_selection_range(name: &str, is_dir: bool) -> std::ops::Range<usize> {
    if is_dir {
        return 0..name.len();
    }
    if let Some(dot_pos) = name.rfind('.')
        && dot_pos > 0
    {
        return 0..dot_pos;
    }
    0..name.len()
}

fn validate_entry_name(name: &str, edit: &PendingEdit) -> Result<(), String> {
    if name.is_empty() {
        return Err("Name cannot be empty".to_string());
    }
    if name == "." || name == ".." {
        return Err("Invalid file or folder name".to_string());
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("Name cannot end with a dot or space".to_string());
    }

    const RESERVED_CHARS: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
    if name
        .chars()
        .any(|ch| RESERVED_CHARS.contains(&ch) || ch.is_control())
    {
        return Err(r#"Name cannot contain \ / : * ? " < > |"#.to_string());
    }

    let (target, is_case_only_rename) = match edit {
        PendingEdit::CreateFile { parent } | PendingEdit::CreateFolder { parent } => {
            (parent.join(name), false)
        }
        PendingEdit::Rename { path } => {
            let Some(parent) = path.parent() else {
                return Err("Cannot rename root path".to_string());
            };
            let case_only = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|cur| cur.eq_ignore_ascii_case(name) && cur != name);
            (parent.join(name), case_only)
        }
    };

    if !is_case_only_rename && target.exists() {
        return Err("An item with that name already exists".to_string());
    }

    Ok(())
}

fn build_root_items(root_path: &Path) -> Vec<TreeItem> {
    let label = root_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| root_path.to_string_lossy().to_string());
    let id = root_path.to_string_lossy().to_string();
    let children = build_file_items(root_path);
    vec![TreeItem::new(id, label).children(children).expanded(true)]
}

fn build_file_items(path: &Path) -> Vec<TreeItem> {
    let mut items = Vec::new();

    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            let name = entry_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Unknown".to_string());
            let id = entry_path.to_string_lossy().to_string();

            if entry_path.is_dir() {
                items.push(
                    TreeItem::new(id, name)
                        .expanded(false)
                        .child(TreeItem::new(DUMMY_CHILD_ID, "")),
                );
            } else {
                items.push(TreeItem::new(id, name));
            }
        }
    } else {
        eprintln!("build_file_items: FAILED to read directory: {:?}", path);
    }

    items.sort_by(|a, b| {
        let a_is_dir = Path::new(a.id.as_ref()).is_dir();
        let b_is_dir = Path::new(b.id.as_ref()).is_dir();
        b_is_dir
            .cmp(&a_is_dir)
            .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
    });

    items
}

impl Render for FilesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();

        v_flex()
            .size_full()
            .key_context("FilesPanel")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &actions::FilesNewFile, win, cx| {
                this.start_create_file(win, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FilesNewFolder, win, cx| {
                this.start_create_folder(win, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FilesRename, win, cx| {
                this.start_rename_selected(win, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FilesTrash, _, cx| {
                if let Some(path) = this.selected_target_path(cx) {
                    this.trash_path(path, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &actions::FilesDelete, _, cx| {
                if let Some(path) = this.selected_target_path(cx) {
                    this.request_permanent_delete(path, cx);
                }
            }))
            .size_full()
            .track_focus(&self.focus_handle)
            .child(self.render_breadcrumbs(cx))
            .child(self.render_filter_bar(cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, win, cx| {
                            let root = this.root_path.clone();
                            this.select_path(&root, cx);
                            this.open_context_menu(root, true, event.position, win, cx);
                        }),
                    )
                    .child(tree(
                        &self.tree_state,
                        move |ix, entry, selected, _window, app_cx| {
                            view.update(app_cx, |this, cx| {
                                let item = entry.item();
                                let item_id = item.id.as_ref();

                                if item_id == PENDING_CREATE_ID
                                    && let Some(input_state) = this.pending_input.clone()
                                {
                                    let is_folder = matches!(
                                        this.pending_edit,
                                        Some(PendingEdit::CreateFolder { .. })
                                    );
                                    return ListItem::new(ix).selected(true).child(
                                        this.render_inline_edit_row(
                                            entry.depth(),
                                            is_folder,
                                            input_state,
                                            cx,
                                        ),
                                    );
                                }

                                if let Some(PendingEdit::Rename { path }) = &this.pending_edit
                                    && let Some(input_state) = this.pending_input.clone()
                                    && path.as_os_str() == OsStr::new(item_id)
                                {
                                    return ListItem::new(ix).selected(true).child(
                                        this.render_inline_edit_row(
                                            entry.depth(),
                                            entry.is_folder(),
                                            input_state,
                                            cx,
                                        ),
                                    );
                                }

                                let icon = render_entry_icon(
                                    Path::new(item_id),
                                    entry.is_folder(),
                                    entry.is_expanded(),
                                    cx,
                                );

                                let mut list_item = ListItem::new(ix)
                                    .selected(selected)
                                    .pl(px(16.) * entry.depth() as f32 + px(12.))
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(icon)
                                            .child(item.label.clone()),
                                    );

                                if !entry.is_folder() && item_id != DUMMY_CHILD_ID {
                                    let file_path = PathBuf::from(item_id);
                                    list_item = list_item.on_click(cx.listener(
                                        move |_, _event, _win, listener_cx| {
                                            listener_cx.emit(OpenFileEvent {
                                                path: file_path.clone(),
                                            });
                                        },
                                    ));
                                }

                                if item_id != DUMMY_CHILD_ID && item_id != PENDING_CREATE_ID {
                                    let row_path = PathBuf::from(item_id);
                                    let row_is_folder = entry.is_folder();
                                    list_item = list_item.on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(
                                            move |this, event: &MouseDownEvent, win, cx| {
                                                this.select_path(&row_path, cx);
                                                this.open_context_menu(
                                                    row_path.clone(),
                                                    row_is_folder,
                                                    event.position,
                                                    win,
                                                    cx,
                                                );
                                                cx.stop_propagation();
                                            },
                                        ),
                                    );
                                }

                                list_item
                            })
                        },
                    )),
            )
    }
}

impl Focusable for FilesPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<OpenFileEvent> for FilesPanel {}
impl EventEmitter<FileRenamedEvent> for FilesPanel {}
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
    items: &mut [TreeItem],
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

fn insert_placeholder_in_vec(
    items: &mut [TreeItem],
    parent_id: &str,
    placeholder: TreeItem,
) -> bool {
    for item in items.iter_mut() {
        if item.id == parent_id {
            let mut children = item.children.clone();
            children.retain(|c| c.id != DUMMY_CHILD_ID);
            children.insert(0, placeholder);
            let name = item.label.to_string();
            *item = TreeItem::new(parent_id.to_string(), name)
                .children(children)
                .expanded(true);
            return true;
        }
        if insert_placeholder_in_vec(&mut item.children, parent_id, placeholder.clone()) {
            return true;
        }
    }
    false
}
