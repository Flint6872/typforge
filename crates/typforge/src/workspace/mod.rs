pub mod handlers;
pub mod render;

use crate::{
    actions::RibbonAction,
    editor::{
        DiagnosticsPanel, EditorPanel, EditorSelectionChanged, EditorStateExt, FileContentUpdated,
    },
    panels::{FilesPanel, OpenFileEvent},
    ribbon::RibbonPanel,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Context, Entity, EventEmitter, FocusHandle, Task,
    Window,
    component::{
        dock::{DockArea, DockLayout, DockSkin, panel_handle},
        menu::AppMenuBar,
    },
    px,
};
use gpui_util::ResultExt;
use parking_lot::Mutex;
use std::{sync::Arc, time::Duration};
use typastry::{
    Source,
    edit::{apply_edit_action, detect_properties_at_offset},
    inspector::TypastryInspector,
};
use typforge_core::{CompileOutput, CompilerHost, DocumentSession, EditOrigin, ProjectWorld};
use typst::World;
use typst_gpui::{PreviewPanel, PreviewPanelEvent};

pub struct TypstNoteView {
    pub dock_area: Entity<DockArea>,
    pub menu_bar: Option<Entity<AppMenuBar>>,
    pub ribbon_panel: Entity<RibbonPanel>,
    pub editor_panel: Entity<EditorPanel>,
    pub diagnostics_panel: Entity<DiagnosticsPanel>,
    pub has_diagnostics: bool,
    pub preview_panel: Entity<PreviewPanel>,
    pub files_panel: Entity<FilesPanel>,
    pub window_handle: AnyWindowHandle,
    pub show_recent_files_picker: bool,
    pub recent_picker_selected_index: Option<usize>,
    pub recent_picker_focus_handle: FocusHandle,
    pub active_selection: Option<std::ops::Range<usize>>,
    pub current_screen_class: crate::workspace::render::ScreenClass,
    pub show_mobile_menu: bool,
    ribbon_inspect_task: Option<Task<()>>,
    editor_sync_task: Option<Task<()>>,
    pub session: DocumentSession,
    pub compiler_host: typforge_core::CompilerHost,
    pub is_compiling: bool,
}

impl EventEmitter<FileContentUpdated> for TypstNoteView {}

impl TypstNoteView {
    pub fn new(
        window: &mut Window,
        shared_world_arc: Arc<Mutex<ProjectWorld>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let files_panel = cx.new(|cx| FilesPanel::new(window, cx));

        let (world_for_editor, compiler_host, font_families) = {
            let world = shared_world_arc.lock();
            let world_for_editor = Arc::new(Mutex::new(world.clone_shared()));
            let compiler_host = CompilerHost::new(world.clone_shared());
            let font_families: Vec<String> = world
                .book()
                .families()
                .map(|(name, _)| name.to_string())
                .collect();
            (world_for_editor, compiler_host, font_families)
        };

        let editor_panel_entity = cx.new(|cx| EditorPanel::new(world_for_editor, window, cx));
        let diagnostics_panel = cx.new(|cx| DiagnosticsPanel::new(window, cx));

        let preview_panel = cx.new(|cx| PreviewPanel::new(window, cx));
        let ribbon_panel = cx.new(|cx| RibbonPanel::new(font_families, window, cx));

        let window_handle = window.window_handle();
        let editor_panel_entity_clone_for_subscriptions = editor_panel_entity.clone();
        let files_panel_clone_for_subscriptions = files_panel.clone();

        cx.subscribe(&ribbon_panel, move |this, _emitter, event, cx| {
            this.handle_ribbon_action(event, cx);
        })
        .detach();

        cx.observe(&editor_panel_entity, |_this, editor_handle, cx| {
            let editor = editor_handle.read(cx);
            let has_file = !editor.open_files.is_empty();
            crate::components::menus::update_menu_file_state(has_file, cx);
        })
        .detach();

        cx.subscribe(
            &editor_panel_entity,
            move |this, _emitter, event: &FileContentUpdated, cx| {
                if this
                    .session
                    .update(
                        event.path.clone(),
                        event.content.clone(),
                        EditOrigin::Editor,
                    )
                    .is_some()
                {
                    this.trigger_compile(cx);
                }
            },
        )
        .detach();

        cx.subscribe(
            &editor_panel_entity,
            move |this, _emitter, _event: &EditorSelectionChanged, cx| {
                this.active_selection = None;
                let cursor = this
                    .editor_panel
                    .read(cx)
                    .active_file_path
                    .as_ref()
                    .and_then(|p| {
                        this.editor_panel
                            .read(cx)
                            .open_files
                            .iter()
                            .find(|f| &f.path == p)
                            .map(|f| f.editor_state.read(cx).cursor())
                    });
                if let Some(offset) = cursor {
                    this.schedule_ribbon_inspect(offset, cx);
                }
            },
        )
        .detach();

        let initial_editor_state_content = editor_panel_entity
            .read(cx)
            .active_file_path
            .clone()
            .and_then(|path| {
                editor_panel_entity
                    .read(cx)
                    .open_files
                    .iter()
                    .find(|f| f.path == path)
                    .map(|f| f.editor_state.read(cx).text().to_string())
            });

        let mut session = DocumentSession::new();
        let (initial_path, initial_text) = if let Some(content) = initial_editor_state_content {
            let path = editor_panel_entity.read(cx).active_file_path.clone();
            (path, content)
        } else {
            (None, "".to_string())
        };

        session.update(initial_path, initial_text, EditOrigin::Disk);

        cx.subscribe(
            &preview_panel,
            move |this, _emitter, event, cx| match event {
                PreviewPanelEvent::CursorMoved { offset, selection } => {
                    this.active_selection = Some(selection.clone().unwrap_or(*offset..*offset));
                    let target_offset = selection.as_ref().map(|r| r.start).unwrap_or(*offset);
                    this.schedule_ribbon_inspect(target_offset, cx);
                }
                PreviewPanelEvent::SourceChanged(new_content) => {
                    let active_path = this.editor_panel.read(cx).active_file_path.clone();

                    if let Some(target_rev) =
                        this.session
                            .update(active_path, new_content.clone(), EditOrigin::Preview)
                    {
                        this.trigger_compile(cx);
                        this.schedule_editor_sync(target_rev, new_content.clone(), cx);
                    }
                }
                PreviewPanelEvent::UndoRequested => {
                    this.window_handle
                        .update(cx, |_, window, app_cx| {
                            this.editor_panel
                                .update(app_cx, |editor, cx| editor.undo(window, cx));
                        })
                        .log_err();
                }
                PreviewPanelEvent::RedoRequested => {
                    this.window_handle
                        .update(cx, |_, window, app_cx| {
                            this.editor_panel
                                .update(app_cx, |editor, cx| editor.redo(window, cx));
                        })
                        .log_err();
                }
                PreviewPanelEvent::CursorMoved { offset, selection } => {
                    let range = selection.clone().unwrap_or(*offset..*offset);
                    this.active_selection = Some(range.clone());
                    this.schedule_ribbon_inspect(range.start, cx);
                }
                _ => {}
            },
        )
        .detach();

        cx.subscribe(
            &files_panel,
            move |_this, _emitter, event: &OpenFileEvent, cx_for_note_view| {
                let path = event.path.clone();
                let editor_panel_handle = editor_panel_entity_clone_for_subscriptions.clone();
                let window_handle = window_handle.clone();

                if path.is_dir() {
                    files_panel_clone_for_subscriptions.update(
                        cx_for_note_view,
                        |panel, panel_cx| {
                            panel.on_item_expanded(path.to_string_lossy().to_string(), panel_cx);
                        },
                    );
                } else {
                    cx_for_note_view
                        .spawn(move |_, spawned_async_cx: &mut AsyncApp| {
                            let mut async_cx = spawned_async_cx.clone();
                            let path_for_recent = path.clone();
                            async move {
                                window_handle
                                    .update(&mut async_cx, |_, window_ref, app_cx| {
                                        crate::settings::update_recent_files(
                                            path_for_recent.to_string_lossy().to_string(),
                                            app_cx,
                                        );

                                        editor_panel_handle.update(
                                            app_cx,
                                            |editor_panel_view, editor_cx| {
                                                let _ = editor_panel_view
                                                    .open_file(path, window_ref, editor_cx);
                                            },
                                        );
                                    })
                                    .log_err();
                            }
                        })
                        .detach();
                }
            },
        )
        .detach();

        let (dock_area_entity, _skin) = DockSkin::dock_area("main-dock", Some(1), window, cx);

        dock_area_entity.update(cx, |dock_area, cx| {
            let layout = DockLayout::h_split()
                .child(
                    DockLayout::tabs().panel_view(panel_handle(files_panel.clone()), cx),
                    Some(px(200.0)),
                )
                .child(
                    DockLayout::v_split()
                        .child(
                            DockLayout::tabs()
                                .panel_view(panel_handle(editor_panel_entity.clone()), cx),
                            None,
                        )
                        .child(
                            DockLayout::tabs()
                                .panel_view(panel_handle(diagnostics_panel.clone()), cx),
                            Some(px(180.0)),
                        ),
                    None,
                )
                .child(
                    DockLayout::tabs().panel_view(panel_handle(preview_panel.clone()), cx),
                    None,
                );

            dock_area.set_center(layout, window, cx);
        });

        #[cfg(not(target_os = "macos"))]
        let menu_bar = Some(gpui_kit::component::menu::AppMenuBar::new(cx));
        #[cfg(target_os = "macos")]
        let menu_bar = None;

        let initial_screen_class =
            crate::workspace::render::ScreenClass::from_width(window.viewport_size().width);

        let mut note_view = Self {
            dock_area: dock_area_entity,
            menu_bar,
            ribbon_panel,
            editor_panel: editor_panel_entity,
            preview_panel,
            diagnostics_panel,
            files_panel,
            window_handle,
            show_recent_files_picker: false,
            recent_picker_selected_index: None,
            recent_picker_focus_handle: cx.focus_handle(),
            active_selection: None,
            has_diagnostics: false,
            current_screen_class: initial_screen_class,
            show_mobile_menu: false,
            ribbon_inspect_task: None,
            editor_sync_task: None,
            session,
            compiler_host,
            is_compiling: false,
        };

        note_view.trigger_compile(cx);
        note_view.update_dock_layout(window, cx);
        note_view
    }

    fn schedule_ribbon_inspect(&mut self, offset: usize, cx: &mut Context<Self>) {
        let content = self.session.text().to_string();
        let ribbon_handle = self.ribbon_panel.clone();
        let window_handle = self.window_handle.clone();

        self.ribbon_inspect_task = Some(cx.spawn(move |_, spawned_cx: &mut AsyncApp| {
            let mut async_cx = spawned_cx.clone();
            async move {
                async_cx
                    .background_executor()
                    .timer(Duration::from_millis(50))
                    .await;

                let (props, cursor_context) = async_cx
                    .background_executor()
                    .spawn(async move {
                        let source = Source::detached(&content);
                        let props = detect_properties_at_offset(&content, offset);
                        let cursor_context = TypastryInspector::inspect_cursor(&source, offset);
                        (props, cursor_context)
                    })
                    .await;

                let _ = window_handle.update(&mut async_cx, |_, window, app_cx| {
                    ribbon_handle.update(app_cx, |ribbon, ribbon_cx| {
                        ribbon.update_active_properties(&props, &cursor_context, window, ribbon_cx);
                    });
                });
            }
        }));
    }

    /// Orchestrates formatting actions triggered from either the Editor or Preview Panel.
    pub fn handle_ribbon_action(&mut self, action: &RibbonAction, cx: &mut Context<Self>) {
        self.editor_sync_task = None;

        // 1. Prefer preview/tracked selection; fall back to editor's cursor if none
        let target_sel = self.active_selection.clone().unwrap_or_else(|| {
            let editor = self.editor_panel.read(cx);
            editor
                .active_file_path
                .as_ref()
                .and_then(|path| editor.open_files.iter().find(|f| &f.path == path))
                .map(|file| file.editor_state.read(cx).selected_range())
                .unwrap_or(0..0)
        });

        // 2. Apply edit headlessly via typforge-core + typastry
        let edit_action: typastry::edit::EditAction = action.into();
        let Some(applied) = self
            .session
            .apply_action(target_sel, &edit_action, EditOrigin::Ribbon)
        else {
            return;
        };

        let new_text = self.session.text().to_string();
        let edit = applied.edit;
        let new_sel = edit.new_selection.clone();

        // 3. Propagate edit to GPUI panels (editor keeps undo history; session deduplicates loopback)
        let editor_handle = self.editor_panel.clone();
        let preview_handle = self.preview_panel.clone();
        let _ = self.window_handle.update(cx, |_, window, app_cx| {
            editor_handle.update(app_cx, |editor, editor_cx| {
                if let Some(active_path) = editor.active_file_path.clone() {
                    if let Some(file) = editor.open_files.iter_mut().find(|f| f.path == active_path)
                    {
                        file.editor_state.update(editor_cx, |state, cx| {
                            state.replace_range_with_history(
                                edit.range.clone(),
                                &edit.new_text,
                                window,
                                cx,
                            );
                            state.set_selected_range(new_sel.clone(), cx);
                        });
                        file.has_unsaved_changes = true;
        let session_text = self.session.text().to_string();
        let preview_sel = self.active_selection.clone();

        let mut applied_selection: Option<std::ops::Range<usize>> = None;
        let mut edited_without_file: Option<String> = None;
        let mut new_text_for_preview: Option<String> = None;

        self.window_handle
            .update(cx, |_, window, app_cx| {
                let mut handled_by_editor = false;

                self.editor_panel.update(app_cx, |editor, editor_cx| {
                    if let Some(active_path) = &editor.active_file_path {
                        if let Some(file) = editor
                            .open_files
                            .iter_mut()
                            .find(|f| f.path == *active_path)
                        {
                            handled_by_editor = true;
                            file.editor_state.update(editor_cx, |state, cx| {
                                if state.text().to_string() != session_text {
                                    state.set_value(session_text.clone(), window, cx);
                                }
                                let content = state.text().to_string();
                                let raw_sel = preview_sel
                                    .clone()
                                    .unwrap_or_else(|| state.selected_range());
                                let len = content.len();
                                let sel = raw_sel.start.min(len)..raw_sel.end.min(len);

                                let edit = apply_edit_action(&content, sel, &action.into());
                                state.replace_range_with_history(
                                    edit.range,
                                    &edit.new_text,
                                    window,
                                    cx,
                                );
                                state.set_selected_range(edit.new_selection.clone(), cx);
                                applied_selection = Some(edit.new_selection);
                            });

                            let updated = file.editor_state.read(editor_cx).text().to_string();
                            new_text_for_preview = Some(updated.clone());
                            file.has_unsaved_changes = true;
                            editor_cx.emit(FileContentUpdated {
                                path: Some(active_path.clone()),
                                content: updated,
                            });
                        }
                    }
                }
            });

            preview_handle.update(app_cx, |preview, p_cx| {
                preview.set_source(new_text, window, p_cx);
                preview.set_selection(new_sel.clone(), window, p_cx);
            });
        });

        // 4. Recompile & refresh ribbon state
        self.trigger_compile(cx);
        self.active_selection = Some(new_sel.clone());
        self.schedule_ribbon_inspect(new_sel.start, cx);
    }

    fn schedule_ribbon_inspect(&mut self, offset: usize, cx: &mut Context<Self>) {
        let text = self.session.text().to_string();
        let ribbon_handle = self.ribbon_panel.clone();
        let window_handle = self.window_handle.clone();

        self.ribbon_inspect_task = Some(cx.spawn(move |_, spawned_cx: &mut AsyncApp| {
            let mut async_cx = spawned_cx.clone();
            async move {
                async_cx
                    .background_executor()
                    .timer(Duration::from_millis(50))
                    .await;

                let (props, cursor_ctx) = async_cx
                    .background_executor()
                    .spawn(async move {
                        let source = typastry::Source::detached(&text);
                        let cursor_ctx =
                            typastry::inspector::TypastryInspector::inspect_cursor(&source, offset);
                        let props = typastry::edit::detect_properties_at_offset(&text, offset);
                        (props, cursor_ctx)
                    })
                    .await;

                let _ = window_handle.update(&mut async_cx, |_, window, app_cx| {
                    ribbon_handle.update(app_cx, |ribbon, cx| {
                        ribbon.update_active_properties(&props, &cursor_ctx, window, cx);
                    });
                });
            }
        }));

                // Fallback when no file is open in EditorPanel (preview-only buffer)
                if !handled_by_editor {
                    let raw_sel = preview_sel.clone().unwrap_or(0..0);
                    let len = session_text.len();
                    let sel = raw_sel.start.min(len)..raw_sel.end.min(len);
                    let edit = apply_edit_action(&session_text, sel, &action.into());
                    let mut new_text = session_text.clone();
                    new_text.replace_range(edit.range, &edit.new_text);
                    applied_selection = Some(edit.new_selection);
                    new_text_for_preview = Some(new_text.clone());
                    edited_without_file = Some(new_text);
                }

                if preview_sel.is_some() {
                    self.preview_panel.update(app_cx, |preview, preview_cx| {
                        if let Some(text) = new_text_for_preview.take() {
                            preview.set_source(text, window, preview_cx);
                        }
                        if let Some(ref new_sel) = applied_selection {
                            preview.set_selection(new_sel.clone(), window, preview_cx);
                        }
                    });
                }
            })
            .log_err();

        if let Some(ref new_sel) = applied_selection {
            if self.active_selection.is_some() {
                self.active_selection = Some(new_sel.clone());
            }
        }

        if let Some(new_text) = edited_without_file {
            if self
                .session
                .update(None, new_text, EditOrigin::Preview)
                .is_some()
            {
                self.trigger_compile(cx);
            }
        }
    }

    pub fn update_dock_layout(&mut self, window: &mut Window, cx: &mut App) {
        let screen =
            crate::workspace::render::ScreenClass::from_width(window.viewport_size().width);
        self.current_screen_class = screen;

        let layout = match screen {
            crate::workspace::render::ScreenClass::Compact => {
                // Mobile: All panels share a single tab bar instead of horizontal splits
                let mut tabs = DockLayout::tabs()
                    .panel_view(panel_handle(self.editor_panel.clone()), cx)
                    .panel_view(panel_handle(self.preview_panel.clone()), cx)
                    .panel_view(panel_handle(self.files_panel.clone()), cx);

                if self.has_diagnostics {
                    tabs = tabs.panel_view(panel_handle(self.diagnostics_panel.clone()), cx);
                }

                tabs
            }
            crate::workspace::render::ScreenClass::Medium => {
                // Tablet: Hide file tree or collapse it, split Editor & Preview side-by-side
                let editor_column = if self.has_diagnostics {
                    DockLayout::v_split()
                        .child(
                            DockLayout::tabs()
                                .panel_view(panel_handle(self.editor_panel.clone()), cx),
                            None,
                        )
                        .child(
                            DockLayout::tabs()
                                .panel_view(panel_handle(self.diagnostics_panel.clone()), cx),
                            Some(px(160.0)),
                        )
                } else {
                    DockLayout::tabs().panel_view(panel_handle(self.editor_panel.clone()), cx)
                };

                DockLayout::h_split().child(editor_column, None).child(
                    DockLayout::tabs().panel_view(panel_handle(self.preview_panel.clone()), cx),
                    None,
                )
            }
            crate::workspace::render::ScreenClass::Expanded => {
                // Desktop: Full 3-column layout
                let editor_column = if self.has_diagnostics {
                    DockLayout::v_split()
                        .child(
                            DockLayout::tabs()
                                .panel_view(panel_handle(self.editor_panel.clone()), cx),
                            None,
                        )
                        .child(
                            DockLayout::tabs()
                                .panel_view(panel_handle(self.diagnostics_panel.clone()), cx),
                            Some(px(180.0)),
                        )
                } else {
                    DockLayout::tabs().panel_view(panel_handle(self.editor_panel.clone()), cx)
                };

                DockLayout::h_split()
                    .child(
                        DockLayout::tabs().panel_view(panel_handle(self.files_panel.clone()), cx),
                        Some(px(200.0)),
                    )
                    .child(editor_column, None)
                    .child(
                        DockLayout::tabs().panel_view(panel_handle(self.preview_panel.clone()), cx),
                        None,
                    )
            }
        };

        self.dock_area.update(cx, |dock_area, cx| {
            dock_area.set_center(layout, window, cx);
        });
    }

    fn trigger_compile(&mut self, cx: &mut Context<Self>) {
        let path = self.session.active_path().cloned();
        let text = self.session.text().to_string();

        self.compiler_host.request_compile(path, text);

        if !self.is_compiling {
            self.is_compiling = true;
            self.poll_compiler(cx);
        }
    }

    fn poll_compiler(&mut self, cx: &mut Context<Self>) {
        let rx = self.compiler_host.output_receiver();
        let handle = cx.weak_entity();

        cx.spawn(|_, spawned_cx: &mut AsyncApp| {
            let mut async_cx = spawned_cx.clone();
            async move {
                let output = async_cx
                    .background_executor()
                    .spawn(async move { rx.lock().recv().ok() })
                    .await;

                let _ = handle.update(&mut async_cx, |this, cx| {
                    if let Some(mut latest) = output {
                        // Coalesce: drain anything newer that finished while we were waiting
                        while let Some(newer) = this.compiler_host.try_recv() {
                            latest = newer;
                        }

                        let output_rev = latest.revision; // CAPTURE REVISION HERE
                        this.apply_compilation_result(latest, cx);

                        // Use captured revision to check against current state
                        if output_rev < this.compiler_host.current_revision() {
                            this.poll_compiler(cx);
                        } else {
                            this.is_compiling = false;
                        }
                    }
                });
            }
        })
        .detach();
    }

    fn apply_compilation_result(&mut self, output: CompileOutput, cx: &mut Context<Self>) {
        let diags = output
            .warnings
            .iter()
            .chain(output.errors.iter())
            .cloned()
            .collect::<Vec<_>>();
        let has_errors = diags
            .iter()
            .any(|d| d.severity == typst::diag::Severity::Error);
        let sources = Arc::new(output.sources.clone());
        let doc_opt = output.document.clone(); // <--- CAPTURE DOCUMENT

        // 1. Update Preview (Visuals)
        let output_for_preview = output.clone();
        self.preview_panel.update(cx, |preview, cx| {
            preview.apply_compilation_result(output_for_preview, cx);
        });

        // 2. Update Editor Squiggles & Document (Logic)
        self.editor_panel.update(cx, |panel, cx| {
            panel.document = doc_opt;

            if let Some(active_path) = &panel.active_file_path {
                if let Some(file) = panel.open_files.iter_mut().find(|f| f.path == *active_path) {
                    file.diagnostics = diags.clone();

                    let source_opt = sources.values().find(|s| {
                        let id = s.id();
                        let vpath = id.vpath().get_without_slash();
                        active_path.to_string_lossy().ends_with(vpath) || vpath == "__main__.typ"
                    });

                    if let Some(src) = source_opt {
                        file.code_editor_entity.update(cx, |ed, cx| {
                            ed.set_diagnostics(diags.clone(), src, cx);
                        });
                    }
                }
            }
        });

        // 3. Update Diagnostics Panel
        self.diagnostics_panel.update(cx, |panel, cx| {
            panel.set_diagnostics(&output.sources, diags, cx);
        });

        if self.has_diagnostics != has_errors {
            self.has_diagnostics = has_errors;
            self.update_dock_layout_cx(cx);
        }
    }

    // Helper to allow updating layout from a Context
    fn update_dock_layout_cx(&mut self, cx: &mut Context<Self>) {
        let window_handle = self.window_handle.clone();
        let _ = window_handle.update(cx, |_this, window, cx| {
            self.update_dock_layout(window, cx);
        });
    }

    fn schedule_editor_sync(&mut self, target_rev: u64, content: String, cx: &mut Context<Self>) {
        let editor_handle = self.editor_panel.clone();
        let window_handle = self.window_handle.clone();
        let note_view_weak = cx.weak_entity();

        self.editor_sync_task = Some(cx.spawn(move |_, spawned_cx: &mut AsyncApp| {
            let mut async_cx = spawned_cx.clone();
            async move {
                async_cx
                    .background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let is_latest = note_view_weak
                    .read_with(&async_cx, |this, _| this.session.revision() == target_rev)
                    .unwrap_or(false);
                if !is_latest {
                    return;
                }

                let _ = window_handle.update(&mut async_cx, |_, window, app_cx| {
                    editor_handle.update(app_cx, |editor, cx| {
                        if let Some(path) = &editor.active_file_path {
                            if let Some(file) =
                                editor.open_files.iter_mut().find(|f| &f.path == path)
                            {
                                file.editor_state.update(cx, |state, cx| {
                                    state.set_value(content.clone(), window, cx)
                                });
                                file.has_unsaved_changes = true;
                            }
                        }
                    });
                });
            }
        }));
    }
}
