use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintError {
    NoActiveDocument,
    InvalidPageRange(String),
    PdfGeneration(String),
    Imposition(String),
    ViewerRender(String),
    Io(String),
    Spooler(String),
    SystemViewer(String),
    Unsupported(String),
}

impl fmt::Display for PrintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoActiveDocument => f.write_str("No active compiled document to print"),
            Self::InvalidPageRange(msg) => write!(f, "Invalid page range: {msg}"),
            Self::PdfGeneration(msg) => write!(f, "PDF generation failed: {msg}"),
            Self::Imposition(msg) => write!(f, "Imposition failed: {msg}"),
            Self::ViewerRender(msg) => write!(f, "PDF preview render failed: {msg}"),
            Self::Io(msg) => write!(f, "I/O error: {msg}"),
            Self::Spooler(msg) => write!(f, "Print spooler error: {msg}"),
            Self::SystemViewer(msg) => write!(f, "Failed to open system PDF viewer: {msg}"),
            Self::Unsupported(msg) => write!(f, "Unsupported print operation: {msg}"),
        }
    }
}

impl std::error::Error for PrintError {}
