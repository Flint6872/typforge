use crate::{
    actions,
    print::{
        Orientation, PageSelection, PagesPerSheet, PaperSize, PdfPreviewAdapter, PreviewArtifact,
        PrintBackend, PrintController, PrintError, PrintJobState, PrintPlan, PrintSnapshot,
        PrinterInfo, ScaleMode, SidesMode, TempPdfFile, default_print_backend,
        open_in_system_viewer,
    },
};
use gpui_kit::{
    AsyncApp, Context, FocusHandle, Focusable, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, StatefulInteractiveElement, Styled, Task, Window,
    component::{ActiveTheme, h_flex},
    deferred, div, img,
    prelude::FluentBuilder,
    px, rgb,
};
use std::{path::PathBuf, sync::Arc, time::Duration};

#[derive(Debug, Clone)]
pub enum PrintModalEvent {
    RefreshRequested,
    Dismissed,
}

impl gpui_kit::EventEmitter<PrintModalEvent> for PrintModal {}

pub struct PrintModal {
    plan: PrintPlan,
    controller: PrintController,
    viewer: PdfPreviewAdapter,
    backend: Arc<dyn PrintBackend>,
    printers: Vec<PrinterInfo>,
    active_sheet: usize,
    zoom: f32,
    status_message: Option<String>,
    temp_external_pdf: Option<TempPdfFile>,
    default_save_dir: PathBuf,
    default_pdf_name: String,
    rebuild_task: Option<Task<()>>,
    focus_handle: FocusHandle,
    printer_dropdown_open: bool,
    custom_pages_text: String,
    custom_pages_error: Option<String>,
    is_submitting: bool,
}

impl Focusable for PrintModal {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PrintModal {
    pub fn new(
        snapshot: PrintSnapshot,
        default_save_dir: PathBuf,
        default_pdf_name: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut controller = PrintController::new();
        controller.open_with_snapshot(snapshot);

        let backend = default_print_backend();
        let mut modal = Self {
            plan: PrintPlan::default(),
            controller,
            viewer: PdfPreviewAdapter::new(),
            backend: backend.clone(),
            printers: Vec::new(),
            active_sheet: 0,
            zoom: 1.0,
            status_message: None,
            temp_external_pdf: None,
            default_save_dir,
            default_pdf_name,
            rebuild_task: None,
            focus_handle: cx.focus_handle(),
            printer_dropdown_open: false,
            custom_pages_text: String::new(),
            custom_pages_error: None,
            is_submitting: false,
        };

        let weak = cx.weak_entity();
        cx.spawn(move |_, spawned_cx: &mut AsyncApp| {
            let mut async_cx = spawned_cx.clone();
            async move {
                let result = async_cx
                    .background_executor()
                    .spawn(async move { backend.list_printers() })
                    .await;
                let _ = weak.update(&mut async_cx, |this, cx| {
                    match result {
                        Ok(printers) => {
                            if this.plan.printer_id.is_none() {
                                this.plan.printer_id = printers
                                    .iter()
                                    .find(|p| p.is_default)
                                    .or_else(|| printers.first())
                                    .map(|p| p.id.clone());
                            }
                            this.printers = printers;
                        }
                        Err(err) => {
                            this.status_message = Some(err.to_string());
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();

        modal.schedule_preview_rebuild(0, cx);
        modal
    }

    /// Marks the open preview as Stale when the live document revision changes.
    pub fn on_document_revision_changed(&mut self, new_revision: u64, cx: &mut Context<Self>) {
        self.controller.on_document_revision_changed(new_revision);
        cx.notify();
    }

    /// Refresh replaces the frozen snapshot with the latest compiled document.
    pub fn refresh_snapshot(&mut self, snapshot: PrintSnapshot, cx: &mut Context<Self>) {
        self.controller.open_with_snapshot(snapshot);
        self.active_sheet = 0;
        self.status_message = None;
        self.schedule_preview_rebuild(0, cx);
        cx.notify();
    }

    /// Always invoke when dismissing/canceling the modal to free GPU atlas textures.
    pub fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rebuild_task = None;
        self.temp_external_pdf = None;
        self.controller.close();
        self.viewer.release(window, cx);
        cx.emit(PrintModalEvent::Dismissed);
    }

    fn update_plan(&mut self, cx: &mut Context<Self>, mutate: impl FnOnce(&mut PrintPlan)) {
        let prev_hash = self.plan.config_hash();
        mutate(&mut self.plan);
        self.status_message = None;
        if self.plan.config_hash() != prev_hash {
            self.active_sheet = 0;
            self.schedule_preview_rebuild(120, cx);
        }
        cx.notify();
    }

    fn schedule_preview_rebuild(&mut self, debounce_ms: u64, cx: &mut Context<Self>) {
        let Some(snapshot) = self.controller.snapshot().cloned() else {
            return;
        };
        let Some((gen_id, key)) = self.controller.begin_generation(&self.plan) else {
            cx.notify();
            return;
        };
        let plan = self.plan.clone();
        let weak = cx.weak_entity();

        self.rebuild_task = Some(cx.spawn(move |_, spawned_cx: &mut AsyncApp| {
            let mut async_cx = spawned_cx.clone();
            async move {
                if debounce_ms > 0 {
                    async_cx
                        .background_executor()
                        .timer(Duration::from_millis(debounce_ms))
                        .await;
                }

                let work = async_cx
                    .background_executor()
                    .spawn(async move {
                        let summary = plan.sheet_summary(snapshot.total_pages)?;
                        let imposed = crate::print::impose::build_imposed_document(
                            &snapshot.document,
                            &plan,
                        )?;
                        let options = typst_pdf::PdfOptions::default();
                        let raw_pdf = typst_pdf::pdf(&imposed, &options)
                            .map_err(|e| PrintError::PdfGeneration(format!("{e:?}")))?;
                        let pdf_bytes: Arc<[u8]> = Arc::from(raw_pdf.into_boxed_slice());
                        let parse_input = Arc::new(pdf_bytes.to_vec());
                        let (doc, dims) = PdfPreviewAdapter::parse_bytes_sync(parse_input)?;
                        let artifact = PreviewArtifact {
                            key,
                            pdf_bytes,
                            sheet_count: summary.physical_sheets_per_copy,
                            logical_page_count: summary.logical_pages,
                        };
                        Ok::<_, PrintError>((artifact, doc, dims))
                    })
                    .await;

                let _ = weak.update(&mut async_cx, |this, cx| {
                    match work {
                        Ok((artifact, doc, dims)) => {
                            if this.controller.complete_generation(gen_id, Ok(artifact)) {
                                this.temp_external_pdf = None;
                                this.viewer.install_parsed(doc, dims);
                            }
                        }
                        Err(err) => {
                            if this
                                .controller
                                .complete_generation(gen_id, Err(err.clone()))
                            {
                                this.viewer.set_error(err);
                            }
                        }
                    }
                    cx.notify();
                });
            }
        }));
    }

    fn ensure_visible_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scale = (1.35 * window.scale_factor() * self.zoom).clamp(0.5, 3.0);
        let Some((doc_gen, doc, to_render)) =
            self.viewer
                .sync_window(self.active_sheet, scale, window, cx)
        else {
            return;
        };

        let weak = cx.weak_entity();
        for (page_idx, page_scale) in to_render {
            let doc = doc.clone();
            let weak = weak.clone();
            cx.spawn(move |_, spawned_cx: &mut AsyncApp| {
                let mut async_cx = spawned_cx.clone();
                async move {
                    let rendered = async_cx
                        .background_executor()
                        .spawn(async move {
                            PdfPreviewAdapter::render_one_sync(&doc, page_idx, page_scale)
                        })
                        .await;
                    let _ = weak.update(&mut async_cx, |this, cx| {
                        this.viewer
                            .store_rendered_page(doc_gen, page_idx, page_scale, rendered);
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    fn handle_save_as_pdf(&mut self, cx: &mut Context<Self>) {
        let Some(artifact) = self.controller.ready_artifact().cloned() else {
            return;
        };
        let dir = self.default_save_dir.clone();
        let name = self.default_pdf_name.clone();
        let weak = cx.weak_entity();

        cx.spawn(move |_, spawned_cx: &mut AsyncApp| {
            let mut async_cx = spawned_cx.clone();
            async move {
                let receiver =
                    async_cx.update(|app_cx| app_cx.prompt_for_new_path(&dir, Some(&name)));
                let outcome = match receiver.await {
                    Ok(Ok(Some(path))) => std::fs::write(&path, &artifact.pdf_bytes)
                        .map(|_| format!("Saved PDF to {}", path.display()))
                        .map_err(|e| format!("Failed to save PDF: {e}")),
                    Ok(Ok(None)) => return,
                    Ok(Err(e)) => Err(format!("File dialog error: {e}")),
                    Err(e) => Err(format!("File dialog cancelled: {e}")),
                };
                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.status_message = Some(match outcome {
                        Ok(msg) | Err(msg) => msg,
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn handle_print(&mut self, cx: &mut Context<Self>) {
        if self.is_submitting {
            return;
        }
        let Some(artifact) = self.controller.ready_artifact().cloned() else {
            return;
        };

        self.is_submitting = true;
        self.status_message = Some("Sending job to printer…".to_string());
        cx.notify();

        let backend = self.backend.clone();
        let plan = self.plan.clone();
        let weak = cx.weak_entity();

        cx.spawn(move |_, spawned_cx: &mut AsyncApp| {
            let mut async_cx = spawned_cx.clone();
            async move {
                let result = async_cx
                    .background_executor()
                    .spawn(async move { backend.submit_pdf(&plan, &artifact.pdf_bytes) })
                    .await;

                let _ = weak.update(&mut async_cx, |this, cx| {
                    this.is_submitting = false;
                    this.status_message = Some(match result {
                        Ok(()) => "Sent job to printer.".to_string(),
                        Err(err) => err.to_string(),
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn handle_open_external(&mut self, cx: &mut Context<Self>) {
        let Some(artifact) = self.controller.ready_artifact() else {
            return;
        };
        match TempPdfFile::write(&artifact.pdf_bytes, "print-preview") {
            Ok(temp) => {
                let path = temp.path().to_path_buf();
                self.temp_external_pdf = Some(temp);
                if let Err(err) = open_in_system_viewer(&path) {
                    self.status_message = Some(err.to_string());
                }
            }
            Err(err) => {
                self.status_message = Some(err.to_string());
            }
        }
        cx.notify();
    }

    fn handle_custom_pages_change(&mut self, text: String, cx: &mut Context<Self>) {
        self.custom_pages_text = text.clone();
        let total_pages = self.viewer.page_count();

        // VALIDATE LIVE:
        match crate::print::plan::parse_page_range(&text, total_pages) {
            Ok(_) => {
                self.custom_pages_error = None;
                self.update_plan(cx, |p| p.pages = PageSelection::Custom(text));
            }
            Err(err) => {
                // If it's a partial range like "1-", don't show error yet, just wait
                if !text.ends_with('-') && !text.ends_with(',') {
                    self.custom_pages_error = Some(err.to_string());
                }
            }
        }
        cx.notify();
    }

    fn render_overlay_grid(&self, border: gpui_kit::Hsla) -> Option<gpui_kit::AnyElement> {
        let (cols, rows) = self.plan.pages_per_sheet.grid();
        if cols <= 1 && rows <= 1 {
            return None;
        }
        let mut grid = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col();
        for r in 0..rows {
            let mut row = div().flex_1().w_full().flex().flex_row();
            for c in 0..cols {
                let mut cell = div().flex_1().h_full();
                if r > 0 {
                    cell = cell.border_t_1().border_color(border);
                }
                if c > 0 {
                    cell = cell.border_l_1().border_color(border);
                }
                row = row.child(cell);
            }
            grid = grid.child(row);
        }
        Some(grid.into_any_element())
    }
}

impl Render for PrintModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_visible_pages(window, cx);
        let theme = cx.theme();
        let total_sheets = self.viewer.page_count();
        let is_ready = self.controller.ready_artifact().is_some();

        let summary_text = if let Some(artifact) = self.controller.ready_artifact() {
            format!(
                "{} pages · {} sheet(s)/copy",
                artifact.logical_page_count, artifact.sheet_count
            )
        } else {
            "Calculating...".to_string()
        };

        let stale_banner = matches!(self.controller.state(), PrintJobState::Stale).then(|| {
            div()
                .w_full()
                .px_3()
                .py_2()
                .bg(theme.muted)
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .child("Document changed while Print dialog is open.")
                .child(
                    div()
                        .id("print-refresh-btn")
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(theme.secondary)
                        .border_1()
                        .border_color(theme.border)
                        .cursor_pointer()
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(PrintModalEvent::RefreshRequested);
                        }))
                        .child("Refresh"),
                )
        });

        let preview_body = match self.controller.state() {
            PrintJobState::Failed(err) => div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .p_4()
                .child(div().text_sm().child(format!("{err}")))
                .child(
                    div()
                        .id("print-open-external-btn")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(theme.secondary)
                        .border_1()
                        .border_color(theme.border)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.handle_open_external(cx)))
                        .child("Open in system viewer"),
                )
                .into_any_element(),
            PrintJobState::Generating { job_id: _ } => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("Generating print preview…")
                .into_any_element(),
            _ => {
                let page_el = if let Some(image) = self.viewer.page_image(self.active_sheet) {
                    div()
                        .relative()
                        .w(px(460.0 * self.zoom))
                        .border_1()
                        .border_color(theme.border)
                        .shadow_md()
                        .child(img(image).w_full())
                        .children(self.render_overlay_grid(theme.border))
                        .into_any_element()
                } else {
                    div()
                        .w(px(460.0))
                        .h(px(595.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme.muted)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Rendering sheet…")
                        .into_any_element()
                };

                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .overflow_hidden()
                    .child(page_el)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .child(
                                div()
                                    .id("print-prev-sheet")
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(theme.secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_sheet = this.active_sheet.saturating_sub(1);
                                        cx.notify();
                                    }))
                                    .child("‹"),
                            )
                            .child(format!(
                                "Sheet {} / {}",
                                if total_sheets == 0 {
                                    0
                                } else {
                                    self.active_sheet + 1
                                },
                                total_sheets
                            ))
                            .child(
                                div()
                                    .id("print-next-sheet")
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(theme.secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if total_sheets > 0 {
                                            this.active_sheet =
                                                (this.active_sheet + 1).min(total_sheets - 1);
                                        }
                                        cx.notify();
                                    }))
                                    .child("›"),
                            )
                            .child(div().w(px(1.0)).h_3().bg(theme.border))
                            .child(
                                div()
                                    .id("preview-zoom-out")
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(theme.secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.zoom = (this.zoom / 1.25).max(0.5);
                                        cx.notify();
                                    }))
                                    .child("−"),
                            )
                            .child(format!("{}%", (self.zoom * 100.0).round() as i32))
                            .child(
                                div()
                                    .id("preview-zoom-in")
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(theme.secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.zoom = (this.zoom * 1.25).min(3.0);
                                        cx.notify();
                                    }))
                                    .child("+"),
                            ),
                    )
                    .into_any_element()
            }
        };

        let is_custom = matches!(self.plan.pages, PageSelection::Custom(_));
        let pages_control = div().flex().flex_col().gap_1().child("Pages:").child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    h_flex()
                        .gap_1()
                        .child(self.render_tab_btn(
                            "All",
                            matches!(self.plan.pages, PageSelection::All),
                            cx,
                            |this, cx| {
                                this.custom_pages_error = None;
                                this.update_plan(cx, |p| p.pages = PageSelection::All);
                            },
                        ))
                        .child(self.render_tab_btn(
                            "Current",
                            matches!(self.plan.pages, PageSelection::Current(_)),
                            cx,
                            |this, cx| {
                                this.custom_pages_error = None;
                                let cur = this.active_sheet + 1;
                                this.update_plan(cx, |p| p.pages = PageSelection::Current(cur));
                            },
                        ))
                        .child(self.render_tab_btn("Custom", is_custom, cx, |this, cx| {
                            let text = this.custom_pages_text.clone();
                            this.handle_custom_pages_change(text, cx);
                        })),
                )
                .when(is_custom, |this| {
                    this.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(if self.custom_pages_error.is_some() {
                                        theme.button_danger_active
                                    } else {
                                        theme.border
                                    })
                                    .child(if self.custom_pages_text.is_empty() {
                                        "e.g. 1-3, 5".to_string()
                                    } else {
                                        self.custom_pages_text.clone()
                                    }),
                            )
                            .when_some(self.custom_pages_error.clone(), |this, err| {
                                this.child(div().text_color(rgb(0xff0000)).text_xs().child(err))
                            }),
                    )
                }),
        );

        let selected_printer_label = self
            .printers
            .iter()
            .find(|p| Some(&p.id) == self.plan.printer_id.as_ref())
            .map(|p| p.display_name.clone())
            .unwrap_or_else(|| {
                if self.printers.is_empty() {
                    "No printers found (use Save as PDF)".to_string()
                } else {
                    "System Default Printer".to_string()
                }
            });

        let controls = div()
            .w(px(300.0))
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .text_xs()
            .child(div().text_sm().child("Print Settings"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child("Printer:")
                    .child(
                        div()
                            .id("printer-select-btn")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(theme.secondary)
                            .border_1()
                            .border_color(theme.border)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.printer_dropdown_open = !this.printer_dropdown_open;
                                cx.notify();
                            }))
                            .child(selected_printer_label),
                    )
                    .when(self.printer_dropdown_open, |this_div| {
                        this_div.children(self.printers.iter().map(|p| {
                            let pid = p.id.clone();
                            div()
                                .id(gpui_kit::SharedString::from(format!("printer-opt-{}", pid)))
                                .px_2()
                                .py_1()
                                .bg(theme.popover)
                                .hover(|s| s.bg(theme.accent))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.plan.printer_id = Some(pid.clone());
                                    this.printer_dropdown_open = false;
                                    cx.notify();
                                }))
                                .child(p.display_name.clone())
                        }))
                    }),
            )
            .child(
                div().flex().flex_col().gap_1().child("Pages:").child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            div()
                                .id("pages-all")
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .bg(if matches!(self.plan.pages, PageSelection::All) {
                                    theme.accent
                                } else {
                                    theme.secondary
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.custom_pages_error = None;
                                    this.update_plan(cx, |p| p.pages = PageSelection::All);
                                }))
                                .child("All"),
                        )
                        .child(
                            div()
                                .id("pages-current")
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .bg(if matches!(self.plan.pages, PageSelection::Current(_)) {
                                    theme.accent
                                } else {
                                    theme.secondary
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.custom_pages_error = None;
                                    let cur = this.active_sheet + 1;
                                    this.update_plan(cx, |p| p.pages = PageSelection::Current(cur));
                                }))
                                .child("Current"),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(format!("Copies: {}", self.plan.copies))
                    .child(
                        div()
                            .id("copies-dec")
                            .px_2()
                            .bg(theme.secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_plan(cx, |p| {
                                    p.copies = p.copies.saturating_sub(1).max(1)
                                });
                            }))
                            .child("-"),
                    )
                    .child(
                        div()
                            .id("copies-inc")
                            .px_2()
                            .bg(theme.secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_plan(cx, |p| {
                                    p.copies = p.copies.saturating_add(1).min(999)
                                });
                            }))
                            .child("+"),
                    ),
            )
            .child(
                div()
                    .id("toggle-collate")
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(theme.secondary)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_plan(cx, |p| p.collate = !p.collate);
                    }))
                    .child(format!(
                        "Collate: {}",
                        if self.plan.collate { "On" } else { "Off" }
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        div()
                            .id("sides-all")
                            .px_2()
                            .py_1()
                            .bg(theme.secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_plan(cx, |p| p.sides = SidesMode::All);
                            }))
                            .child("All"),
                    )
                    .child(
                        div()
                            .id("sides-odd")
                            .px_2()
                            .py_1()
                            .bg(theme.secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_plan(cx, |p| p.sides = SidesMode::Odd);
                            }))
                            .child("Odd"),
                    )
                    .child(
                        div()
                            .id("sides-even")
                            .px_2()
                            .py_1()
                            .bg(theme.secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_plan(cx, |p| p.sides = SidesMode::Even);
                            }))
                            .child("Even"),
                    )
                    .child(
                        div()
                            .id("toggle-reverse")
                            .px_2()
                            .py_1()
                            .bg(theme.secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_plan(cx, |p| p.reverse_order = !p.reverse_order);
                            }))
                            .child(if self.plan.reverse_order {
                                "Rev ✓"
                            } else {
                                "Rev"
                            }),
                    ),
            )
            .child(
                div()
                    .id("cycle-paper")
                    .px_2()
                    .py_1()
                    .bg(theme.secondary)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_plan(cx, |p| {
                            p.paper_size = match p.paper_size {
                                PaperSize::UsLetter => PaperSize::A4,
                                PaperSize::A4 => PaperSize::Legal,
                                PaperSize::Legal => PaperSize::A5,
                                PaperSize::A5 => PaperSize::UsLetter,
                            };
                        });
                    }))
                    .child(format!("Paper: {:?}", self.plan.paper_size)),
            )
            .child(
                div()
                    .id("toggle-orientation")
                    .px_2()
                    .py_1()
                    .bg(theme.secondary)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_plan(cx, |p| {
                            p.orientation = match p.orientation {
                                Orientation::Portrait => Orientation::Landscape,
                                Orientation::Landscape => Orientation::Portrait,
                            };
                        });
                    }))
                    .child(format!("Orientation: {:?}", self.plan.orientation)),
            )
            .child(
                div()
                    .id("cycle-scale")
                    .px_2()
                    .py_1()
                    .bg(theme.secondary)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_plan(cx, |p| {
                            p.scale = match p.scale {
                                ScaleMode::FitToPage => ScaleMode::ActualSize,
                                ScaleMode::ActualSize => ScaleMode::Percent(75),
                                ScaleMode::Percent(_) => ScaleMode::FitToPage,
                            };
                        });
                    }))
                    .child(format!("Scale: {:?}", self.plan.scale)),
            )
            .child(
                div()
                    .id("cycle-nup")
                    .px_2()
                    .py_1()
                    .bg(theme.secondary)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_plan(cx, |p| {
                            p.pages_per_sheet = match p.pages_per_sheet {
                                PagesPerSheet::One => PagesPerSheet::Two,
                                PagesPerSheet::Two => PagesPerSheet::Four,
                                PagesPerSheet::Four => PagesPerSheet::Six,
                                PagesPerSheet::Six => PagesPerSheet::Nine,
                                PagesPerSheet::Nine => PagesPerSheet::One,
                            };
                        });
                    }))
                    .child(format!(
                        "Pages per sheet: {}",
                        self.plan.pages_per_sheet.count()
                    )),
            )
            .children(self.status_message.clone().map(|msg| {
                div()
                    .p_2()
                    .rounded_sm()
                    .bg(theme.muted)
                    .text_color(theme.muted_foreground)
                    .child(msg)
            }));

        deferred(
            div()
                .size_full()
                .absolute()
                .top_0()
                .left_0()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .bg(gpui_kit::Rgba {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.7,
                })
                .child(
                    div()
                        .track_focus(&self.focus_handle)
                        .w_full()
                        .max_w(px(1080.0))
                        .h_full()
                        .max_h(px(760.0))
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .rounded_lg()
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(stale_banner)
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_row()
                                .child(preview_body)
                                .child(controls),
                        )
                        // Action bar: summary + Cancel + Save as PDF (secondary) + Print (primary)
                        .child(
                            div()
                                .w_full()
                                .px_4()
                                .py_3()
                                .border_t_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(summary_text),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .id("print-cancel-btn")
                                                .px_3()
                                                .py_1()
                                                .rounded_md()
                                                .bg(theme.secondary)
                                                .border_1()
                                                .border_color(theme.border)
                                                .cursor_pointer()
                                                .on_click(|_, window, cx| {
                                                    window.dispatch_action(
                                                        Box::new(actions::Dismiss),
                                                        cx,
                                                    );
                                                })
                                                .child("Cancel"),
                                        )
                                        .child(
                                            div()
                                                .id("print-save-pdf-btn")
                                                .px_3()
                                                .py_1()
                                                .rounded_md()
                                                .bg(theme.secondary)
                                                .border_1()
                                                .border_color(theme.border)
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if is_ready {
                                                        this.handle_save_as_pdf(cx);
                                                    }
                                                }))
                                                .child("Save as PDF"),
                                        )
                                        .child(
                                            div()
                                                .id("print-submit-btn")
                                                .px_4()
                                                .py_1()
                                                .rounded_md()
                                                .bg(theme.primary)
                                                .text_color(theme.primary_foreground)
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if is_ready {
                                                        this.handle_print(cx);
                                                    }
                                                }))
                                                .child("Print"),
                                        ),
                                ),
                        ),
                ),
        )
    }
}

impl PrintModal {
    fn render_tab_btn(
        &self,
        label: &'static str,
        active: bool,
        _cx: &Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let theme = _cx.theme();
        div()
            .id("tab_btn")
            .px_2()
            .py_1()
            .rounded_sm()
            .bg(if active {
                theme.accent
            } else {
                theme.secondary
            })
            .cursor_pointer()
            .on_click(_cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(label)
    }
}
