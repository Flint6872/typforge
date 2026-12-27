use crate::print::{error::PrintError, plan::PrintPlan};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterInfo {
    pub id: String,
    pub display_name: String,
    pub is_default: bool,
}

pub trait PrintBackend: Send + Sync {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError>;
    fn submit_pdf(&self, plan: &PrintPlan, pdf_bytes: &[u8]) -> Result<(), PrintError>;
}

/// Export-only fallback used when no OS print spooler backend is wired.
#[derive(Debug, Default)]
pub struct NoopPrintBackend;

impl PrintBackend for NoopPrintBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        Ok(vec![PrinterInfo {
            id: "export-pdf".to_string(),
            display_name: "Save as PDF (Export Only)".to_string(),
            is_default: true,
        }])
    }

    fn submit_pdf(&self, _plan: &PrintPlan, _pdf_bytes: &[u8]) -> Result<(), PrintError> {
        Err(PrintError::Unsupported(
            "OS print spooling is not yet configured; use Save as PDF.".to_string(),
        ))
    }
}
