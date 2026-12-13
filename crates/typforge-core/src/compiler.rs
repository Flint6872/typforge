use crate::spellcheck::{TextDiagnostic, checker::check_source_with_harper};
use crate::world::ProjectWorld;
use parking_lot::Mutex;
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};
use typst::{
    World,
    diag::SourceDiagnostic,
    layout::{Frame, FrameItem},
    syntax::{FileId, Source},
    text::Font,
};
use typst_layout::PagedDocument;

/// Compilation request sent to the background compiler worker.
#[derive(Debug, Clone)]
pub struct CompileRequest {
    pub revision: u64,
    pub path: Option<PathBuf>,
    pub source: String,
}

/// Headless compilation output delivered to the host application.
#[derive(Clone)]
pub struct CompileOutput {
    pub revision: u64,
    pub document: Option<Arc<PagedDocument>>,
    pub warnings: Vec<SourceDiagnostic>,
    pub errors: Vec<SourceDiagnostic>,
    pub used_fonts: HashSet<Font>,
    pub sources: HashMap<FileId, Arc<Source>>,
    pub main_file_id: FileId,
    pub spell_diagnostics: Vec<TextDiagnostic>,
}

impl CompilerHost {
    pub fn new(mut world: ProjectWorld) -> Self {
        let (tx_req, rx_req) = channel::<CompileRequest>();
        let (tx_out, rx_out) = channel::<CompileOutput>();

        thread::spawn(move || {
            while let Ok(mut req) = rx_req.recv() {
                while let Ok(next_req) = rx_req.try_recv() {
                    req = next_req;
                }

                let output = perform_compile(&mut world, req);
                if tx_out.send(output).is_err() {
                    break;
                }
            }
        });

        Self {
            tx_request: tx_req,
            rx_output: Arc::new(Mutex::new(rx_out)),
            current_revision: 0,
        }
    }

    pub fn request_compile(&mut self, path: Option<PathBuf>, source: String) -> u64 {
        self.current_revision += 1;
        let rev = self.current_revision;
        let _ = self.tx_request.send(CompileRequest {
            revision: rev,
            path,
            source,
        });
        rev
    }

    pub fn try_recv(&self) -> Option<CompileOutput> {
        self.rx_output.lock().try_recv().ok()
    }

    pub fn output_receiver(&self) -> Arc<Mutex<Receiver<CompileOutput>>> {
        Arc::clone(&self.rx_output)
    }

    pub fn current_revision(&self) -> u64 {
        self.current_revision
    }
}

/// Headless compiler manager operating on a dedicated background thread.
/// Coalesces rapid keystrokes automatically by draining pending requests.
pub struct CompilerHost {
    tx_request: Sender<CompileRequest>,
    rx_output: Arc<Mutex<Receiver<CompileOutput>>>,
    current_revision: u64,
}

fn perform_compile(world: &mut ProjectWorld, req: CompileRequest) -> CompileOutput {
    world.set_main_document_info(req.path, req.source);

    let warned = typst::compile::<PagedDocument>(world);
    let warnings: Vec<_> = warned.warnings.into_iter().collect();

    match warned.output {
        Ok(doc) => {
            let doc_arc = Arc::new(doc);
            #[expect(
                clippy::mutable_key_type,
                reason = "typst::text::Font uses LazyHash for memoization; its hash is immutable"
            )]
            let mut used_fonts = HashSet::new();
            let mut referenced_ids = HashSet::new();

            for page in doc_arc.pages() {
                collect_file_ids_from_frame(&page.frame, &mut referenced_ids);
                collect_fonts_from_frame(&page.frame, &mut used_fonts);
            }

            let mut sources_map = HashMap::new();
            let main_id = world.main_file_id();
            if let Ok(main_source) = world.source(main_id) {
                sources_map.insert(main_id, Arc::new(main_source));
            }
            for id in referenced_ids {
                if let Entry::Vacant(e) = sources_map.entry(id)
                    && let Ok(src) = world.source(id)
                {
                    e.insert(Arc::new(src));
                }
            }

            CompileOutput {
                revision: req.revision,
                document: Some(doc_arc),
                warnings,
                errors: Vec::new(),
                used_fonts,
                sources: sources_map,
                main_file_id: world.main_file_id(),
                spell_diagnostics: Vec::new(), // Background worker handles spellcheck asynchronously
            }
        }
        Err(errors) => {
            let errors: Vec<_> = errors.into_iter().collect();
            let mut sources_map = HashMap::new();
            collect_diagnostic_sources(world, &warnings, &mut sources_map);
            collect_diagnostic_sources(world, &errors, &mut sources_map);

            CompileOutput {
                revision: req.revision,
                document: None,
                warnings,
                errors,
                used_fonts: HashSet::new(),
                sources: sources_map,
                main_file_id: world.main_file_id(),
                spell_diagnostics: Vec::new(),
            }
        }
    }
}

#[expect(
    clippy::mutable_key_type,
    reason = "typst::text::Font uses LazyHash for memoization; its hash is immutable"
)]
fn collect_fonts_from_frame(frame: &Frame, fonts_set: &mut HashSet<Font>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Text(text) => {
                fonts_set.insert(text.font.font().clone());
            }
            FrameItem::Group(group) => {
                collect_fonts_from_frame(&group.frame, fonts_set);
            }
            _ => {}
        }
    }
}

fn collect_file_ids_from_frame(frame: &Frame, file_ids: &mut HashSet<FileId>) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Text(text_item) => {
                for glyph_instance in &text_item.glyphs {
                    let (span, _) = glyph_instance.span;
                    if let Some(id) = span.id() {
                        file_ids.insert(id);
                    }
                }
            }
            FrameItem::Image(_, _, span) => {
                if let Some(id) = span.id() {
                    file_ids.insert(id);
                }
            }
            FrameItem::Shape(_, span) => {
                if let Some(id) = span.id() {
                    file_ids.insert(id);
                }
            }
            FrameItem::Group(group_item) => {
                collect_file_ids_from_frame(&group_item.frame, file_ids);
            }
            _ => {}
        }
    }
}

fn collect_diagnostic_sources(
    world: &ProjectWorld,
    diagnostics: &[SourceDiagnostic],
    sources_map: &mut HashMap<FileId, Arc<Source>>,
) {
    let main_id = world.main_file_id();
    if let Entry::Vacant(e) = sources_map.entry(main_id)
        && let Ok(main_source) = world.source(main_id)
    {
        e.insert(Arc::new(main_source));
    }

    for diag in diagnostics {
        if let Some(id) = diag.span.id()
            && !sources_map.contains_key(&id)
            && let Ok(src) = world.source(id)
        {
            sources_map.insert(id, Arc::new(src));
        }
        for trace_point in &diag.trace {
            if let Some(id) = trace_point.span.id()
                && !sources_map.contains_key(&id)
                && let Ok(src) = world.source(id)
            {
                sources_map.insert(id, Arc::new(src));
            }
        }
    }
}
