use crate::print::error::PrintError;
use gpui_kit::{App, AppContext, Context, Entity, RenderImage, Window, component::ActiveTheme};
use gpui_pdf::{Document, LoadError, PdfStyle, PdfView};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

/// Hard ceiling on rasterization scale (matches gpui-pdf's memory-safety cap).
pub const MAX_PREVIEW_SCALE: f32 = 3.0;
/// Number of neighbor pages prefetched before/after the active preview sheet.
pub const NEIGHBOR_PREFETCH: usize = 1;

/// RAII temp-file guard used only for external viewer handoff or refresh cleanup.
pub struct TempPdfFile {
    path: PathBuf,
}

impl TempPdfFile {
    pub fn write(bytes: &[u8], tag: &str) -> Result<Self, PrintError> {
        let filename = format!("typforge-{tag}-{}.pdf", std::process::id());
        let path = std::env::temp_dir().join(filename);
        std::fs::write(&path, bytes).map_err(|e| PrintError::Io(e.to_string()))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempPdfFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Cross-platform escape hatch for hayro fidelity edge cases (transparency,
/// rotated link annotations, complex/encrypted PDFs).
pub fn open_in_system_viewer(path: &Path) -> Result<(), PrintError> {
    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(path)
        .spawn();

    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open").arg(path).spawn();

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let status = std::process::Command::new("xdg-open").arg(path).spawn();

    status
        .map(|_| ())
        .map_err(|e| PrintError::SystemViewer(e.to_string()))
}

// ───────────────────── Standalone PDF Tab Adapter ─────────────────────

/// Thin wrapper around `gpui_pdf::PdfView` for standalone PDF tabs.
#[derive(Clone)]
pub struct StandalonePdfAdapter {
    view: Entity<PdfView>,
}

impl StandalonePdfAdapter {
    pub fn open(path: PathBuf, cx: &mut App) -> Self {
        let path_for_ext = path.clone();
        let style = theme_pdf_style(cx);
        let style_fn = Rc::new(move || style);
        let quality_fn = Rc::new(|| 1.0_f32);

        let view = cx.new(|cx| {
            let mut pdf_view = PdfView::new(path, style_fn, quality_fn, cx);
            pdf_view.set_on_open_external(Rc::new(move |_, _| {
                if let Err(err) = open_in_system_viewer(&path_for_ext) {
                    eprintln!("{err}");
                }
            }));
            pdf_view
        });

        Self { view }
    }

    pub fn entity(&self) -> Entity<PdfView> {
        self.view.clone()
    }

    /// Always call before closing a standalone PDF tab so GPU atlas textures are freed.
    pub fn release(&self, window: &mut Window, cx: &mut App) {
        self.view
            .update(cx, |v, view_cx| v.release(window, view_cx));
    }
}

// ───────────────────── Print Preview Page Cache Adapter ─────────────────────

#[derive(Default)]
struct CachedPage {
    image: Option<Arc<RenderImage>>,
    scale_bits: u32,
    loading: bool,
}

/// Low-level `gpui-pdf` adapter for Print Preview:
/// - Reuses a single parsed `Arc<Document>` across page renders.
/// - Renders page-on-demand with a strict 1-page neighbor prefetch.
/// - Caps render scale to prevent RAM spikes on zoom or large spreads.
/// - Explicitly drops every `RenderImage` from the GPU atlas on refresh/close.
pub struct PdfPreviewAdapter {
    document: Option<Arc<Document>>,
    dims: Vec<(f32, f32)>,
    slots: Vec<CachedPage>,
    pending_drops: Vec<Arc<RenderImage>>,
    doc_generation: u64,
    last_error: Option<PrintError>,
}

impl Default for PdfPreviewAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfPreviewAdapter {
    pub fn new() -> Self {
        Self {
            document: None,
            dims: Vec::new(),
            slots: Vec::new(),
            pending_drops: Vec::new(),
            doc_generation: 0,
            last_error: None,
        }
    }

    pub fn page_count(&self) -> usize {
        self.dims.len()
    }

    pub fn page_dims(&self, idx: usize) -> Option<(f32, f32)> {
        self.dims.get(idx).copied()
    }

    pub fn page_image(&self, idx: usize) -> Option<Arc<RenderImage>> {
        self.slots.get(idx).and_then(|s| s.image.clone())
    }

    pub fn last_error(&self) -> Option<&PrintError> {
        self.last_error.as_ref()
    }

    pub fn doc_generation(&self) -> u64 {
        self.doc_generation
    }

    pub fn clear_document(&mut self) {
        self.doc_generation = self.doc_generation.saturating_add(1);
        self.document = None;
        self.dims.clear();
        for slot in std::mem::take(&mut self.slots) {
            if let Some(arc) = slot.image {
                self.pending_drops.push(arc);
            }
        }
        self.last_error = None;
    }

    /// Parses PDF bytes on a background executor (never call `gpui_pdf::parse` on UI thread).
    pub fn parse_bytes_sync(
        bytes: Arc<Vec<u8>>,
    ) -> Result<(Arc<Document>, Vec<(f32, f32)>), PrintError> {
        let doc = gpui_pdf::parse(bytes).map_err(|err| match err {
            LoadError::Locked => PrintError::ViewerRender("PDF is password-protected".to_string()),
            LoadError::Other(msg) => PrintError::ViewerRender(msg),
        })?;
        let dims = gpui_pdf::page_dims(&doc);
        Ok((doc, dims))
    }

    pub fn install_parsed(&mut self, doc: Arc<Document>, dims: Vec<(f32, f32)>) {
        self.clear_document();
        let count = dims.len();
        self.document = Some(doc);
        self.dims = dims;
        self.slots = (0..count).map(|_| CachedPage::default()).collect();
    }

    pub fn set_error(&mut self, err: PrintError) {
        self.clear_document();
        self.last_error = Some(err);
    }

    /// Flushes retired GPU atlas textures. Safe to call during render/update with a `Window`.
    pub fn drain_pending_drops(&mut self, window: &mut Window, cx: &mut App) {
        for arc in std::mem::take(&mut self.pending_drops) {
            cx.drop_image(arc, Some(window));
        }
    }

    /// Frees every cached bitmap and GPU atlas texture. Always call on modal dismiss/close.
    pub fn release(&mut self, window: &mut Window, cx: &mut App) {
        self.drain_pending_drops(window, cx);
        for slot in std::mem::take(&mut self.slots) {
            if let Some(arc) = slot.image {
                cx.drop_image(arc, Some(window));
            }
        }
        self.document = None;
        self.dims.clear();
        self.last_error = None;
    }

    /// Computes which pages to keep rasterized (active page ± `NEIGHBOR_PREFETCH`)
    /// and evicts everything else. Returns `(doc_gen, doc, pages_to_render)`.
    pub fn sync_window(
        &mut self,
        active_page: usize,
        desired_scale: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(u64, Arc<Document>, Vec<(usize, f32)>)> {
        self.drain_pending_drops(window, cx);
        let doc = self.document.clone()?;
        if self.dims.is_empty() {
            return None;
        }

        let clamped_scale = desired_scale.clamp(0.5, MAX_PREVIEW_SCALE);
        let scale_bits = clamped_scale.to_bits();
        let current = active_page.min(self.dims.len() - 1);
        let start = current.saturating_sub(NEIGHBOR_PREFETCH);
        let end = (current + NEIGHBOR_PREFETCH).min(self.dims.len() - 1);

        let mut to_render = Vec::new();
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            let in_window = idx >= start && idx <= end;
            if in_window {
                if !slot.loading && (slot.image.is_none() || slot.scale_bits != scale_bits) {
                    slot.loading = true;
                    to_render.push((idx, clamped_scale));
                }
            } else if let Some(arc) = slot.image.take() {
                slot.scale_bits = 0;
                cx.drop_image(arc, Some(window));
            }
        }

        // Prioritize the visible page before its neighbors.
        to_render.sort_by_key(|(idx, _)| idx.abs_diff(current));

        if to_render.is_empty() {
            None
        } else {
            Some((self.doc_generation, doc, to_render))
        }
    }

    pub fn render_one_sync(
        doc: &Document,
        page_idx: usize,
        scale: f32,
    ) -> Result<Arc<RenderImage>, PrintError> {
        gpui_pdf::render_page(doc, page_idx, scale).map_err(PrintError::ViewerRender)
    }

    pub fn store_rendered_page(
        &mut self,
        doc_gen: u64,
        page_idx: usize,
        scale: f32,
        result: Result<Arc<RenderImage>, PrintError>,
    ) {
        if doc_gen != self.doc_generation {
            return;
        }
        let Some(slot) = self.slots.get_mut(page_idx) else {
            return;
        };
        slot.loading = false;
        match result {
            Ok(img) => {
                if let Some(old) = slot.image.replace(img) {
                    self.pending_drops.push(old);
                }
                slot.scale_bits = scale.to_bits();
            }
            Err(err) => {
                self.last_error = Some(err);
            }
        }
    }
}

/// Helper to build a themed `PdfStyle` for standalone `gpui-pdf` tabs.
pub fn theme_pdf_style(cx: &App) -> PdfStyle {
    let colors = &cx.theme().colors;
    PdfStyle {
        bg: colors.background,
        border: colors.border,
        placeholder_bg: colors.muted,
        placeholder_fg: colors.muted_foreground,
        header_fg: colors.foreground,
        header_muted: colors.muted_foreground,
    }
}
