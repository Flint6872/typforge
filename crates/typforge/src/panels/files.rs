use crate::settings::{AppSettings, update_last_folder};
use gpui_kit::{
    App, AppContext, AsyncApp, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Render, Styled, Subscription, WeakEntity,
    Window,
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
    div,
    prelude::FluentBuilder,
    px,
};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
};

const PENDING_CREATE_ID: &str = "__typforge_pending_create__";
const DUMMY_CHILD_ID: &str = "__typforge_dummy__";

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

pub struct FilesPanel {
    tree_state: Entity<TreeState>,
    loaded_paths: HashSet<String>,
    pub roots: Vec<TreeItem>,
    pub root_path: PathBuf,
    focus_handle: FocusHandle,
    pending_edit: Option<PendingEdit>,
    pending_input: Option<Entity<InputState>>,
    pending_error: Option<String>,
    _pending_input_subscription: Option<Subscription>,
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

        let initial_items = build_file_items(&root_path);
        let tree_state = cx.new(|cx| TreeState::new(cx).items(initial_items.clone()));
        let focus_handle = cx.focus_handle();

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
        }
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
        self.roots = build_file_items(&self.root_path);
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
        self.begin_pending_edit(PendingEdit::Rename { path }, window, cx);
    }

    fn begin_pending_edit(
        &mut self,
        edit: PendingEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_pending_edit(cx);

        // Ensure target parent folder is loaded & expanded before showing placeholder row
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

        // For rename, identical name is a silent no-op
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
        let children = build_file_items(dir);
        if dir == self.root_path {
            self.roots = children;
        } else {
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
        let mut display_items = self.roots.clone();

        if let Some(PendingEdit::CreateFile { parent } | PendingEdit::CreateFolder { parent }) =
            &self.pending_edit
        {
            let placeholder = TreeItem::new(PENDING_CREATE_ID, "");
            if parent == &self.root_path {
                display_items.insert(0, placeholder);
            } else {
                let parent_id = parent.to_string_lossy();
                insert_placeholder_in_vec(&mut display_items, parent_id.as_ref(), placeholder);
            }
        }

        self.tree_state.update(cx, |state, cx| {
            state.set_items(display_items, cx);
        });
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

        div()
            .size_full()
            .track_focus(&self.focus_handle)
            .child(tree(
                &self.tree_state,
                move |ix, entry, selected, _window, app_cx| {
                    view.update(app_cx, |this, cx| {
                        let item = entry.item();
                        let item_id = item.id.as_ref();

                        // Inline input for pending create
                        if item_id == PENDING_CREATE_ID
                            && let Some(input_state) = this.pending_input.clone()
                        {
                            let is_folder =
                                matches!(this.pending_edit, Some(PendingEdit::CreateFolder { .. }));
                            return ListItem::new(ix).selected(true).child(
                                this.render_inline_edit_row(
                                    entry.depth(),
                                    is_folder,
                                    input_state,
                                    cx,
                                ),
                            );
                        }

                        // Inline input for pending rename
                        if let Some(PendingEdit::Rename { path }) = &this.pending_edit
                            && let Some(input_state) = this.pending_input.clone()
                            && path.as_os_str() == std::ffi::OsStr::new(item_id)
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

                        list_item
                    })
                },
            ))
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
