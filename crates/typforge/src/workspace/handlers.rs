use crate::{actions, editor::editor_panel::EditorPanel, workspace::TypstNoteView};
use gpui_kit::{AppContext, AsyncApp, Context, Focusable, PathPromptOptions, Window};

impl TypstNoteView {
    pub(crate) fn handle_package_manager(
        &mut self,
        _action: &actions::PackageManager,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        println!("Action: PackageManager triggered!");
        self.editor_panel.update(cx, |editor, editor_cx| {
            editor.open_package_manager(window, editor_cx);
        });
    }

    pub(crate) fn handle_file_new(
        &mut self,
        _action: &actions::FileNew,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        println!("Action: FileNew triggered!");
        self.editor_panel.update(cx, |editor, editor_cx| {
            editor.new_file(window, editor_cx);
        });
    }

    pub(crate) fn handle_file_open(
        &mut self,
        _action: &actions::FileOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        println!("Action: FileOpen triggered!");
        let editor_panel_handle = self.editor_panel.clone();
        let files_panel_handle = self.files_panel.clone();
        let window_handle = window.window_handle();

        cx.spawn(move |_this, spawned_async_cx: &mut AsyncApp| {
            let mut cx_for_async_block = spawned_async_cx.clone();

            async move {
                let options = PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Open File".into()),
                };

                // Request the prompt - returns Receiver<Result<Option<Vec<PathBuf>>, Error>>
                let receiver = cx_for_async_block.update(|app_cx| app_cx.prompt_for_paths(options));

                // Await once and match all possible outcomes
                match receiver.await {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            window_handle
                                .update(&mut cx_for_async_block, |_, window, app_cx| {
                                    crate::settings::update_recent_files(
                                        path.to_string_lossy().to_string(),
                                        app_cx,
                                    );
                                    // 1. Open the file in the editor
                                    editor_panel_handle.update(app_cx, |editor, editor_cx| {
                                        let _ = editor.open_file(path.clone(), window, editor_cx);
                                    });
                                    // 2. Point the file tree to the directory containing this file
                                    files_panel_handle.update(app_cx, |files, files_cx| {
                                        files.set_project_root(path, files_cx);
                                    });
                                })
                                .ok();
                        }
                    }
                    Ok(Ok(None)) => {
                        println!("File selection cancelled by user.");
                    }
                    Ok(Err(e)) => {
                        eprintln!("Error during file selection: {:?}", e);
                    }
                    Err(e) => {
                        eprintln!("Failed to receive paths from prompt: {:?}", e);
                    }
                }
            }
        })
        .detach();
    }

    /// Handles the `Ctrl+R` / `Cmd+R` keybinding to show/hide the recent files picker
    pub(crate) fn handle_file_open_recent(
        &mut self,
        _action: &actions::FileOpenRecent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        println!("Action: FileOpenRecent triggered! Toggling picker UI.");
        self.show_recent_files_picker = !self.show_recent_files_picker;

        if self.show_recent_files_picker {
            self.recent_picker_selected_index = Some(0); // Default to the first item
            self.recent_picker_focus_handle.focus(window, cx);
        } else {
            self.recent_picker_selected_index = None;
        }

        cx.notify();
    }

    /// Handles opening a specific recent file selected from the menu or picker UI.
    pub(crate) fn handle_open_specific_recent_file(
        // Renamed for clarity
        &mut self,
        action: &actions::OpenRecentFiles, // Parameterized action struct
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = std::path::PathBuf::from(&action.path);
        println!("Opening specific recent file: {:?}", path);

        // 1. Load the file in the editor
        self.editor_panel.update(cx, |editor, editor_cx| {
            // Assuming editor.open_file takes PathBuf, Window, Context
            let _ = editor.open_file(path.clone(), window, editor_cx);
        });

        // 2. Bring file to the top of the recents list
        let path_str = action.path.clone();
        crate::settings::update_recent_files(path_str, cx);

        // 3. Hide the picker if it's currently open (important after selection)
        self.show_recent_files_picker = false;
        cx.notify();
    }

    pub(crate) fn handle_folder_open(
        &mut self,
        _action: &actions::FolderOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files_panel_handle = self.files_panel.clone();
        let window_handle = window.window_handle();

        // Use cx.spawn, but we don't move the original `cx` into the closure.
        // Instead, we rely on the `AsyncApp` provided by `spawn` to perform updates.
        cx.spawn(move |_, spawned_async_cx: &mut AsyncApp| {
            let mut cx_for_async = spawned_async_cx.clone();

            async move {
                let options = PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Open Directory".into()),
                };

                // Use the cloned AsyncApp to prompt
                let receiver = cx_for_async.update(|app_cx| app_cx.prompt_for_paths(options));

                if let Ok(Ok(Some(paths))) = receiver.await
                    && let Some(path) = paths.into_iter().next()
                {
                    let path_str = path.to_string_lossy().to_string();

                    // Update the global state via the AsyncApp clone
                    cx_for_async.update(|app_cx| {
                        let mut settings = app_cx.global::<crate::settings::AppSettings>().clone();
                        settings.last_folder_open = Some(path_str);
                        app_cx.set_global(settings);
                    });

                    // Update the file panel
                    window_handle
                        .update(&mut cx_for_async, |_, _, app_cx| {
                            files_panel_handle.update(app_cx, |files_panel, files_cx| {
                                files_panel.set_project_root(path, files_cx);
                            });
                        })
                        .ok();
                }
            }
        })
        .detach();
    }

    pub(crate) fn handle_file_save(
        &mut self,
        _action: &actions::FileSave,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor_panel_handle = self.editor_panel.clone();

        // Read the editor panel's state to check if any files are open
        let editor = editor_panel_handle.read(cx); // Read here to avoid multiple reads

        if editor.open_files.is_empty() {
            println!("Save ignored: No files open.");
            return;
        }

        // Find the active file to check its `is_untitled` status
        let active_file_is_untitled = editor
            .active_file_path
            .as_ref()
            .and_then(|path| editor.open_files.iter().find(|f| &f.path == path))
            .is_some_and(|file| file.is_untitled);

        if active_file_is_untitled {
            println!("Save detected an untitled file, delegating to Save As...");
            // Delegate to handle_file_save_as if the active file is untitled
            // We call the full handle_file_save_as method as it includes the prompt
            self.handle_file_save_as(&actions::FileSaveAs, _window, cx);
            return; // Exit after delegating
        }

        self.editor_panel
            .update(cx, |editor: &mut EditorPanel, editor_cx| {
                println!("Action: FileSave triggered!");
                editor.save_active_file(_window, editor_cx);
            });
    }

    pub(crate) fn handle_file_save_as(
        &mut self,
        _action: &actions::FileSaveAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor_panel.read(cx).open_files.is_empty() {
            println!("Save As ignored: No active file to save.");
            return;
        }

        println!("Action: FileSaveAs triggered!");
        let editor_panel_handle = self.editor_panel.clone();
        let window_handle = window.window_handle();

        cx.spawn(move |_, spawned_async_cx: &mut AsyncApp| {
            let mut cx_for_async = spawned_async_cx.clone();

            async move {
                let (active_path, dir) = cx_for_async.update(|app_cx| {
                    let editor = editor_panel_handle.read(app_cx);
                    (
                        editor.active_file_path.clone(),
                        Self::get_default_save_dir(editor, app_cx),
                    )
                });

                // If active_path exists, combine the dir and the filename so the dialog
                // defaults to the specific file's location.
                let default_path = if let Some(path) = active_path {
                    dir.join(path.file_name().unwrap_or_default())
                } else {
                    dir // Just the directory if no active file
                };

                let receiver =
                    cx_for_async.update(|app_cx| app_cx.prompt_for_new_path(&default_path, None));

                if let Ok(Ok(Some(path))) = receiver.await {
                    window_handle
                        .update(&mut cx_for_async, |_, window, app_cx| {
                            editor_panel_handle.update(app_cx, |editor, editor_cx| {
                                let _ = editor.save_file_as(path, window, editor_cx);
                            });
                        })
                        .ok();
                }
            }
        })
        .detach();
    }

    pub(crate) fn handle_file_close(
        &mut self,
        _action: &actions::FileClose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        println!("Action: FileClose triggered!");
        self.editor_panel.update(cx, |editor, editor_cx| {
            if let Some(path_to_close) = editor.active_file_path.clone() {
                editor.close_file(path_to_close, window, editor_cx);
            }
        });
    }

    pub(crate) fn handle_file_quit(
        &mut self,
        _action: &actions::FileQuit,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        println!("Action: FileQuit triggered!");
        cx.quit();
    }

    pub(crate) fn handle_file_print(
        &mut self,
        _action: &actions::FilePrint,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        println!("Action: FilePrint triggered!");

        if let Some(existing) = self.print_modal.take() {
            existing.update(cx, |m, m_cx| m.release(window, m_cx));
            cx.notify();
            return;
        }

        let doc_opt = self.editor_panel.read(cx).document.clone();
        let Some(doc) = doc_opt else {
            eprintln!("Print ignored: no compiled document available.");
            return;
        };

        let editor = self.editor_panel.read(cx);
        let dir = Self::get_default_save_dir(editor, cx);
        let default_name = editor
            .active_file_path
            .as_ref()
            .map(|p| p.with_extension("pdf"))
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .unwrap_or_else(|| "document.pdf".to_string());

        let snapshot = crate::print::PrintSnapshot::new(self.session.revision(), doc);
        let modal = cx.new(|cx| crate::print::PrintModal::new(snapshot, dir, default_name, cx));

        cx.subscribe(
            &modal,
            |this, _modal_handle, event: &crate::print::modal::PrintModalEvent, cx| {
                match event {
                    crate::print::modal::PrintModalEvent::RefreshRequested => {
                        let doc_opt = this.editor_panel.read(cx).document.clone();
                        if let Some(doc) = doc_opt
                            && let Some(modal) = &this.print_modal
                        {
                            let new_snapshot =
                                crate::print::PrintSnapshot::new(this.session.revision(), doc);
                            modal.update(cx, |m, m_cx| m.refresh_snapshot(new_snapshot, m_cx));
                        }
                    }
                    crate::print::modal::PrintModalEvent::Dismissed => {
                        // Handled via actions::Dismiss
                    }
                }
            },
        )
        .detach();

        modal.read(cx).focus_handle(cx).focus(window, cx);
        self.print_modal = Some(modal);
        cx.notify();
    }

    pub(crate) fn close_print_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(modal) = self.print_modal.take() {
            modal.update(cx, |m, m_cx| m.release(window, m_cx));
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    pub(crate) fn handle_export_pdf(
        &mut self,
        _action: &actions::FileExportPdf,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor_panel.read(cx).open_files.is_empty() {
            println!("Save As ignored: No active file to export to pdf.");
            return;
        }

        let pdf_bytes = self.preview_panel.read(cx).export_pdf();
        let editor = self.editor_panel.read(cx);

        // Get the directory using the helper
        let dir = Self::get_default_save_dir(editor, cx);

        // Determine suggested filename
        let default_name = editor
            .active_file_path
            .as_ref()
            .map(|p| p.with_extension("pdf"))
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .or_else(|| Some("document.pdf".to_string()));

        if let Some(bytes) = pdf_bytes {
            cx.spawn(move |_, spawned_async_cx: &mut AsyncApp| {
                let cx_for_async_block = spawned_async_cx.clone();

                async move {
                    // 1. Pass the directory path as the first argument
                    // 2. Pass the filename as the second argument (the &str)
                    let receiver = cx_for_async_block
                        .update(|app_cx| app_cx.prompt_for_new_path(&dir, default_name.as_deref()));

                    if let Ok(Ok(Some(path))) = receiver.await {
                        if let Err(e) = std::fs::write(&path, &bytes) {
                            eprintln!("Failed to save export to {:?}: {}", path, e);
                        } else {
                            println!("Successfully exported to {:?}", path);
                        }
                    }
                }
            })
            .detach();
        }
    }

    pub(crate) fn handle_export_docx(
        &mut self,
        _action: &actions::FileExportDocx,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor_panel.read(cx).open_files.is_empty() {
            println!("Save As ignored: No active file to export to docx.");
            return;
        }

        let docx_bytes = self.preview_panel.read(cx).export_docx();
        let editor = self.editor_panel.read(cx);

        // Use the centralized helper for the base directory
        let dir = Self::get_default_save_dir(editor, cx);
        //let dir_clone = dir.clone();

        // Determine suggested filename
        let default_name = editor
            .active_file_path
            .as_ref()
            .map(|p| p.with_extension("docx"))
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
            .or_else(|| Some("document.docx".to_string()));

        if let Some(bytes) = docx_bytes {
            cx.spawn(move |_, spawned_async_cx: &mut AsyncApp| {
                let cx_for_async_block = spawned_async_cx.clone();

                async move {
                    // 1. Pass the directory path as the first argument
                    // 2. Pass the filename as the second argument (the &str)
                    let receiver = cx_for_async_block
                        .update(|app_cx| app_cx.prompt_for_new_path(&dir, default_name.as_deref()));

                    if let Ok(Ok(Some(path))) = receiver.await {
                        if let Err(e) = std::fs::write(&path, &bytes) {
                            eprintln!("Failed to save export to {:?}: {}", path, e);
                        } else {
                            println!("Successfully exported to {:?}", path);
                        }
                    }
                }
            })
            .detach();
        } else {
            eprintln!("Export failed: Word conversion returned no data.");
        }
    }

    pub(crate) fn handle_reload_settings(
        &mut self,
        _action: &actions::ReloadSettings,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::settings::load_settings(cx);
        crate::components::theme::apply_settings_theme(cx);
        cx.notify(); // Or cx.notify() to redraw everything
    }

    fn get_default_save_dir(editor: &EditorPanel, cx: &impl AppContext) -> std::path::PathBuf {
        // 1. If we have an active file path, suggest its parent directory
        if let Some(path) = &editor.active_file_path
            && let Some(parent) = path.parent()
        {
            return parent.to_path_buf();
        }

        // 2. Fallback to the user's last opened folder
        // We use read_global to access the AppSettings securely
        let last_folder = cx.read_global::<crate::settings::AppSettings, _>(|settings, _| {
            settings.last_folder_open.clone()
        });

        if let Some(folder) = last_folder {
            return std::path::PathBuf::from(folder);
        }

        // 3. Absolute fallback
        std::path::PathBuf::from(".")
    }
}
