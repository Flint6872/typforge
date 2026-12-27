use crate::print::error::PrintError;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PageSelection {
    All,
    Current(usize), // 1-based page index
    Custom(String), // e.g., "1-3, 5, 8-10"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidesMode {
    All,
    Odd,
    Even,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaperSize {
    UsLetter,
    A4,
    Legal,
    A5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScaleMode {
    FitToPage,
    ActualSize,
    Percent(u16), // clamped to 10..=400
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MarginsMm {
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
    pub left: u16,
}

impl Default for MarginsMm {
    fn default() -> Self {
        Self {
            top: 12,
            right: 12,
            bottom: 12,
            left: 12,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PagesPerSheet {
    One = 1,
    Two = 2,
    Four = 4,
    Six = 6,
    Nine = 9,
}

impl PagesPerSheet {
    pub const fn count(self) -> usize {
        self as usize
    }

    pub const fn grid(self) -> (usize, usize) {
        match self {
            Self::One => (1, 1),
            Self::Two => (2, 1),
            Self::Four => (2, 2),
            Self::Six => (3, 2),
            Self::Nine => (3, 3),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PrintPlan {
    pub printer_id: Option<String>,
    pub pages: PageSelection,
    pub copies: u16,
    pub collate: bool,
    pub sides: SidesMode,
    pub reverse_order: bool,
    pub paper_size: PaperSize,
    pub orientation: Orientation,
    pub scale: ScaleMode,
    pub margins: MarginsMm,
    pub pages_per_sheet: PagesPerSheet,
}

impl Default for PrintPlan {
    fn default() -> Self {
        Self {
            printer_id: None,
            pages: PageSelection::All,
            copies: 1,
            collate: true,
            sides: SidesMode::All,
            reverse_order: false,
            paper_size: PaperSize::UsLetter,
            orientation: Orientation::Portrait,
            scale: ScaleMode::FitToPage,
            margins: MarginsMm::default(),
            pages_per_sheet: PagesPerSheet::One,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetSummary {
    pub logical_pages: usize,
    pub physical_sheets_per_copy: usize,
    pub total_physical_sheets: usize,
}

impl PrintPlan {
    /// Deterministic hash of all layout/selection settings that affect the preview PDF.
    /// Intentionally excludes `printer_id`, `copies`, and `collate` unless you want those
    /// to trigger a preview rebuild.
    pub fn config_hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.pages.hash(&mut hasher);
        self.sides.hash(&mut hasher);
        self.reverse_order.hash(&mut hasher);
        self.paper_size.hash(&mut hasher);
        self.orientation.hash(&mut hasher);
        self.scale.hash(&mut hasher);
        self.margins.hash(&mut hasher);
        self.pages_per_sheet.hash(&mut hasher);
        hasher.finish()
    }

    /// Resolves the ordered list of 0-based page indices to include in the output artifact.
    pub fn resolve_page_indices(&self, total_pages: usize) -> Result<Vec<usize>, PrintError> {
        if total_pages == 0 {
            return Ok(Vec::new());
        }

        let mut indices = match &self.pages {
            PageSelection::All => (0..total_pages).collect(),
            PageSelection::Current(page_1_based) => {
                if *page_1_based == 0 || *page_1_based > total_pages {
                    return Err(PrintError::InvalidPageRange(format!(
                        "Current page {page_1_based} is out of bounds (1..={total_pages})"
                    )));
                }
                vec![page_1_based - 1]
            }
            PageSelection::Custom(spec) => parse_page_range(spec, total_pages)?,
        };

        // Apply Sides filter based on the selected position (1-based)
        indices = match self.sides {
            SidesMode::All => indices,
            SidesMode::Odd => indices
                .into_iter()
                .enumerate()
                .filter_map(|(pos, idx)| if (pos + 1) % 2 == 1 { Some(idx) } else { None })
                .collect(),
            SidesMode::Even => indices
                .into_iter()
                .enumerate()
                .filter_map(|(pos, idx)| if (pos + 1) % 2 == 0 { Some(idx) } else { None })
                .collect(),
        };

        if self.reverse_order {
            indices.reverse();
        }

        Ok(indices)
    }

    pub fn sheet_summary(&self, total_pages: usize) -> Result<SheetSummary, PrintError> {
        let logical_pages = self.resolve_page_indices(total_pages)?.len();
        let per_sheet = self.pages_per_sheet.count();
        let physical_sheets_per_copy = logical_pages.div_ceil(per_sheet);
        let copies = usize::from(self.copies.max(1));
        Ok(SheetSummary {
            logical_pages,
            physical_sheets_per_copy,
            total_physical_sheets: physical_sheets_per_copy.saturating_mul(copies),
        })
    }
}

/// Parses ranges like `"1-3, 5, 8-10"` into deduplicated 0-based indices in input order.
pub fn parse_page_range(spec: &str, total_pages: usize) -> Result<Vec<usize>, PrintError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(PrintError::InvalidPageRange(
            "Page range cannot be empty".to_string(),
        ));
    }

    let mut result = Vec::new();
    for part in trimmed.split(',') {
        let token = part.trim();
        if token.is_empty() {
            return Err(PrintError::InvalidPageRange(format!(
                "Empty segment in '{spec}'"
            )));
        }

        if let Some((start_s, end_s)) = token.split_once('-') {
            let start = start_s.trim().parse::<usize>().map_err(|_| {
                PrintError::InvalidPageRange(format!("Invalid start page '{start_s}'"))
            })?;
            let end = end_s
                .trim()
                .parse::<usize>()
                .map_err(|_| PrintError::InvalidPageRange(format!("Invalid end page '{end_s}'")))?;
            if start == 0 || end == 0 || start > end || end > total_pages {
                return Err(PrintError::InvalidPageRange(format!(
                    "Range '{token}' is out of bounds (1..={total_pages})"
                )));
            }
            for p in start..=end {
                result.push(p - 1);
            }
        } else {
            let page = token.parse::<usize>().map_err(|_| {
                PrintError::InvalidPageRange(format!("Invalid page number '{token}'"))
            })?;
            if page == 0 || page > total_pages {
                return Err(PrintError::InvalidPageRange(format!(
                    "Page {page} is out of bounds (1..={total_pages})"
                )));
            }
            result.push(page - 1);
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_range_and_filters() {
        let plan = PrintPlan {
            pages: PageSelection::Custom("1-4, 6".to_string()),
            sides: SidesMode::Odd,
            reverse_order: true,
            pages_per_sheet: PagesPerSheet::Two,
            copies: 3,
            ..Default::default()
        };

        let resolved = plan.resolve_page_indices(8);
        assert_eq!(resolved, Ok(vec![5, 2, 0]));

        let summary = plan.sheet_summary(8);
        assert_eq!(
            summary,
            Ok(SheetSummary {
                logical_pages: 3,
                physical_sheets_per_copy: 2,
                total_physical_sheets: 6,
            })
        );
    }

    #[test]
    fn rejects_out_of_bounds_page_range() {
        assert!(parse_page_range("1-10", 5).is_err());
        assert!(parse_page_range("0", 5).is_err());
        assert!(parse_page_range("3-1", 5).is_err());
        assert!(parse_page_range("", 5).is_err());
    }

    #[test]
    fn config_hash_changes_with_layout_not_copies() {
        let a = PrintPlan::default();
        let mut b = a.clone();
        b.copies = 5;
        assert_eq!(a.config_hash(), b.config_hash());

        b.orientation = Orientation::Landscape;
        assert_ne!(a.config_hash(), b.config_hash());
    }
}
