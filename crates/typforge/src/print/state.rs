use crate::print::{PrintError, PrintPlan};
use std::sync::Arc;
use typst_layout::PagedDocument;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PrintCacheKey {
    pub doc_revision: u64,
    pub config_hash: u64,
}

#[derive(Clone)]
pub struct PrintSnapshot {
    pub doc_revision: u64,
    pub document: Arc<PagedDocument>,
    pub total_pages: usize,
}

impl PrintSnapshot {
    pub fn new(doc_revision: u64, document: Arc<PagedDocument>) -> Self {
        let total_pages = document.pages().len();
        Self {
            doc_revision,
            document,
            total_pages,
        }
    }

    pub fn cache_key(&self, plan: &PrintPlan) -> PrintCacheKey {
        PrintCacheKey {
            doc_revision: self.doc_revision,
            config_hash: plan.config_hash(),
        }
    }
}

/// Immutable PDF artifact shared by Print Preview, Save as PDF, and PrintBackend.
#[derive(Debug, Clone)]
pub struct PreviewArtifact {
    pub key: PrintCacheKey,
    pub pdf_bytes: Arc<[u8]>,
    pub sheet_count: usize,
    pub logical_page_count: usize,
}

#[derive(Debug, Clone)]
pub enum PrintJobState {
    Idle,
    Generating { job_id: u64 },
    Ready(PreviewArtifact),
    Stale,
    Failed(PrintError),
}

pub struct PrintController {
    next_generation: u64,
    active_generation: u64,
    snapshot: Option<PrintSnapshot>,
    state: PrintJobState,
    cached_artifact: Option<PreviewArtifact>,
}

impl Default for PrintController {
    fn default() -> Self {
        Self::new()
    }
}

impl PrintController {
    pub fn new() -> Self {
        Self {
            next_generation: 0,
            active_generation: 0,
            snapshot: None,
            state: PrintJobState::Idle,
            cached_artifact: None,
        }
    }

    pub fn state(&self) -> &PrintJobState {
        &self.state
    }

    pub fn snapshot(&self) -> Option<&PrintSnapshot> {
        self.snapshot.as_ref()
    }

    pub fn ready_artifact(&self) -> Option<&PreviewArtifact> {
        match &self.state {
            PrintJobState::Ready(artifact) => Some(artifact),
            _ => None,
        }
    }

    pub fn open_with_snapshot(&mut self, snapshot: PrintSnapshot) {
        self.cancel_in_flight();
        self.snapshot = Some(snapshot);
        self.cached_artifact = None;
        self.state = PrintJobState::Idle;
    }

    /// Bumps generation_id so any in-flight worker completion is dropped.
    pub fn cancel_in_flight(&mut self) -> u64 {
        self.next_generation = self.next_generation.saturating_add(1);
        self.active_generation = self.next_generation;
        self.active_generation
    }

    pub fn begin_generation(&mut self, plan: &PrintPlan) -> Option<(u64, PrintCacheKey)> {
        let snapshot = self.snapshot.as_ref()?;
        let key = snapshot.cache_key(plan);

        if matches!(&self.cached_artifact, Some(cached) if cached.key == key) {
            self.cancel_in_flight();
            if let Some(cached) = &self.cached_artifact {
                self.state = PrintJobState::Ready(cached.clone());
            }
            return None;
        }

        let gen_id = self.cancel_in_flight();
        self.state = PrintJobState::Generating { job_id: gen_id };
        Some((gen_id, key))
    }

    /// Returns `true` if the result was accepted, or `false` if dropped as stale.
    pub fn complete_generation(
        &mut self,
        gen_id: u64,
        result: Result<PreviewArtifact, PrintError>,
    ) -> bool {
        if gen_id != self.active_generation {
            return false;
        }
        match result {
            Ok(artifact) => {
                self.cached_artifact = Some(artifact.clone());
                self.state = PrintJobState::Ready(artifact);
            }
            Err(err) => {
                self.state = PrintJobState::Failed(err);
            }
        }
        true
    }

    /// Marks the open preview as stale when the underlying document revision advances.
    /// Does not mutate an in-flight job's snapshot.
    pub fn on_document_revision_changed(&mut self, new_revision: u64) {
        if let Some(snapshot) = &self.snapshot
            && new_revision != snapshot.doc_revision
        {
            self.state = PrintJobState::Stale;
        }
    }

    pub fn close(&mut self) {
        self.cancel_in_flight();
        self.snapshot = None;
        self.cached_artifact = None;
        self.state = PrintJobState::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_artifact(key: PrintCacheKey) -> PreviewArtifact {
        PreviewArtifact {
            key,
            pdf_bytes: Arc::from(&b"%PDF-1.7"[..]),
            sheet_count: 1,
            logical_page_count: 1,
        }
    }

    #[test]
    fn stale_generation_is_dropped() {
        let mut ctrl = PrintController::new();
        let g1 = ctrl.cancel_in_flight();
        let g2 = ctrl.cancel_in_flight();
        ctrl.state = PrintJobState::Generating { job_id: g2 };

        let key = PrintCacheKey {
            doc_revision: 1,
            config_hash: 42,
        };
        assert!(!ctrl.complete_generation(g1, Ok(fake_artifact(key))));
        assert!(matches!(ctrl.state(), PrintJobState::Generating { job_id } if job_id == &g2));

        assert!(ctrl.complete_generation(g2, Ok(fake_artifact(key))));
        assert!(matches!(ctrl.state(), PrintJobState::Ready(_)));
    }
}
