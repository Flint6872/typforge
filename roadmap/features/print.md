Implement a **Print modal dialog** (bound to `Ctrl+P`) and wire **`gpui-pdf`** for both standalone PDF viewing and PDF-backed Print Preview in my Typst + GPUI desktop word processor.

### Terminology & UI Expectations
- Use **Print modal / dialog** (not a transient popup), opened via `Ctrl+P` and a File/Print menu action, dismissible via `Escape` or **Cancel**.
- Keep all printing options inside one `PrintPlan` state: Printer dropdown, Pages (`All` / `Current` / `Custom`), Copies, Collate, Sides (`All` / `Odd` / `Even` + Reverse stack order), Paper size, Orientation, Scale, Margins, and Pages per sheet.
- Action bar: **Cancel**, **Save as PDF** *(secondary)*, **Print** *(primary)*, plus a physical sheet/page count summary.
- Keep **Save as PDF** and **Print** fed by the exact same `PrintPlan` + immutable `PreviewArtifact` (what-you-see-is-what-you-print).

### Crate & Fork Policy (`gpui-pdf`)
- Adopt `gpui-pdf` (pure-Rust / `hayro`-backed; no Chrome/Chromium, Electron, or webview) as a workspace dependency for PDF tabs and PDF-backed Print Preview.
- Pin/align `gpui` and `gpui-pdf` on the same dependency graph. If GPUI version alignment or generic embedding/lifecycle hooks are needed, work against a fork/branch intended for an upstream PR and wire it temporarily via `[patch.crates-io]` rather than vendoring its source into the main word-processor crate.
- Keep optional `gpui-pdf` features minimal (avoid pulling unnecessary bloat into preview/print paths) and encapsulate `gpui-pdf` behind an internal viewer module rather than leaking its widget types into `PrintPlan` or `PrintBackend`.
- Provide an **"Open in system viewer"** escape hatch if a PDF fails to parse/render or hits `hayro` fidelity edge cases (transparency/blending, rotated link annotations, complex/encrypted PDFs).

### Rust & GPUI Architecture Requirements
- **Memory safety & mindful management:** Idiomatic Rust with explicit errors (`Result` / domain error enums)—**no `.unwrap()`, no `.expect()`, and no unnecessary `.clone()`**. Share immutable PDF/snapshot buffers via `Arc`/`Bytes` or slices; manage temp files cleanly on refresh/close.
- **Explicit GPU cleanup:** Always invoke `release` on `gpui-pdf` views when closing a tab or dismissing/canceling the Print modal so GPU atlas textures do not leak.
- **Bounded preview rendering:** Reuse parsed document handles across page renders; render page-on-demand with a 1-page neighbor prefetch and capped DPI so zoom spikes or large/imposed spreads cannot exhaust RAM.
- **Background executors & cancellation:** Never run `typst-pdf`, imposition, or rasterization on GPUI's UI thread. Dispatch off-thread via existing workspace executors/workers with `generation_id` cancellation tokens so rapid `Ctrl+P` toggles or `PrintPlan` edits drop stale work.
- **Snapshot & staleness:** Freeze `(doc_revision, config_hash)` on open; edits while open mark the preview `Stale` (with a Refresh action) instead of mutating an in-flight job.
- **Spooler boundary:** Keep OS printing behind a small `PrintBackend` trait (`list_printers`, `submit_pdf`) with a working no-op / export-only fallback.

### Phased Deliverables & Verification
1. **Inspect & Plan:** Check existing GPUI keymaps, `typst-pdf` export paths, and workspace `Cargo.toml` / `[patch]` setup; state assumptions and module paths before editing.
2. **Snapshot, Cache & State Machine:** Implement the immutable print snapshot, cache key `(doc_revision, config_hash)`, and job state machine (`Idle`, `Generating(job_id)`, `Ready(PreviewArtifact)`, `Stale`, `Failed(Error)`) with `generation_id` cancellation.
3. **Viewer Adapter & Print Modal:** Wrap `gpui-pdf` with explicit `release` cleanup and system-viewer fallback; build the `Ctrl+P` modal, `PrintPlan` controls, debounced preview rebuilds, and sheet/fold/cut overlay chrome.
4. **Output Wiring & Checks:** Wire **Save as PDF** (secondary) and **Print** (primary) to `PreviewArtifact` + `PrintBackend`, then verify with `cargo check` and unit tests for state transitions, cancellation, and `PrintPlan` filtering.



1. Wire PrintPlan into the Actual PDF Artifact (What-You-See-Is-What-You-Print)
Right now, PrintModal::schedule_preview_rebuild exports snapshot.document directly with typst_pdf::pdf(&snapshot.document, &options), so pages, sides, reverse_order, paper_size, orientation, scale, margins, and pages_per_sheet affect the summary counts and overlay grid, not the generated PreviewArtifact bytes yet.
Recommended approach (zero new crates):
Add a pure build_imposed_document(doc: &PagedDocument, plan: &PrintPlan) -> Result<PagedDocument, PrintError> step on the background thread before calling typst_pdf::pdf(...):
Use plan.resolve_page_indices(doc.pages.len())? to filter and reorder pages (All/Current/Custom, Odd/Even, reverse_order).
Compute target physical sheet size (sheet_w, sheet_h) from (plan.paper_size, plan.orientation) and printable rect after plan.margins.
Group pages by plan.pages_per_sheet.count() (1, 2, 4, 6, 9), scale/translate each source Page.frame into its grid cell according to plan.scale, and emit a new PagedDocument for typst_pdf::pdf(...).
Because Save as PDF and Print both read PreviewArtifact::pdf_bytes, both outputs automatically stay identical to the preview.
2. Finish Interactive Controls & Stale Refresh in PrintModal
In crates/typforge/src/print/modal.rs:
Wire the Refresh button in stale_banner: emit an event (e.g., PrintModalEvent::RefreshRequested) subscribed by TypstNoteView, which reads the latest editor_panel.read(cx).document + session.revision() and calls modal.refresh_snapshot(new_snapshot, cx).
Printer dropdown: turn the Printer: label into a clickable popover/dropdown listing self.printers and updating plan.printer_id.
Custom page range & Margins inputs: add EditorState (single-line) or inline inputs for PageSelection::Custom(String) (validating with parse_page_range and showing inline PrintError::InvalidPageRange) and MarginsMm / custom ScaleMode::Percent.
Zoom controls in the preview pane (- / 100% / +) that re-trigger ensure_visible_pages (capped at MAX_PREVIEW_SCALE).
3. Wire Standalone PDF Viewing (StandalonePdfAdapter)
Currently, OpenedFile::new in crates/typforge/src/editor/mod.rs calls fs::read_to_string(&path)?, so opening a .pdf from FilesPanel or FileOpen will fail.
Update EditorPanel to support PDF tabs alongside code tabs (e.g. an enum OpenedTab::Code(OpenedFile) | OpenedTab::Pdf { path: PathBuf, viewer: StandalonePdfAdapter }).
When path.extension() is "pdf" (case-insensitive), instantiate StandalonePdfAdapter::open(path, cx) instead of OpenedFile::new.
In EditorPanel::close_file, when closing a PDF tab, invoke viewer.release(window, cx) so gpui-pdf’s GPU atlas textures are freed.
4. OS Print Spooler (PrintBackend)
NoopPrintBackend is currently the export-only fallback. Next, add platform implementations behind crates/typforge/src/print/backend.rs:
macOS / Linux (#[cfg(unix)]): CupsPrintBackend using lpstat -p -d for list_printers and lp (stdin or temp PDF file cleaned via TempPdfFile) with copies/page-ranges/media flags for submit_pdf.
Windows (#[cfg(windows)]): WindowsPrintBackend listing printers via powershell (Get-Printer) or winspool FFI and submitting jobs, keeping NoopPrintBackend as a fallback if no printers are available.
5. Verification & Lint Check
Run these locally as you complete steps 1–3:
cargo clippy -p typforge --all-targets
cargo test -p typforge print::
Also add unit tests in crates/typforge/src/print/state.rs covering:
Idle -> Generating -> Ready -> Stale on on_document_revision_changed
Failed(PrintError) transition
Cache hit in begin_generation returning None and moving back to Ready without re-generating.
