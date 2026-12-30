use crate::print::{MarginsMm, Orientation, PaperSize, PrintError, PrintPlan, ScaleMode};
use typst::{
    layout::{Abs, Frame, FrameItem, GroupItem, Point, Ratio, Size, Transform},
    model::Document,
};
use typst_layout::PagedDocument;

const PT_PER_MM: f64 = 72.0 / 25.4;

/// Physical sheet dimensions `(width_pt, height_pt)` accounting for orientation.
pub fn paper_size_pt(paper: PaperSize, orientation: Orientation) -> (f64, f64) {
    let (w_mm, h_mm) = match paper {
        PaperSize::UsLetter => (215.9, 279.4),
        PaperSize::A4 => (210.0, 297.0),
        PaperSize::Legal => (215.9, 355.6),
        PaperSize::A5 => (148.0, 210.0),
    };
    let (w_pt, h_pt) = (w_mm * PT_PER_MM, h_mm * PT_PER_MM);
    match orientation {
        Orientation::Portrait => (w_pt, h_pt),
        Orientation::Landscape => (h_pt, w_pt),
    }
}

/// Pure placement math for placing one source page inside a sheet grid cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellPlacement {
    pub x_pt: f64,
    pub y_pt: f64,
    pub scale: f64,
}

pub fn compute_cell_placement(
    src_size_pt: (f64, f64),
    cell_origin_pt: (f64, f64),
    cell_size_pt: (f64, f64),
    scale_mode: ScaleMode,
) -> CellPlacement {
    let (src_w, src_h) = src_size_pt;
    let (cell_w, cell_h) = cell_size_pt;

    let scale = match scale_mode {
        ScaleMode::FitToPage => {
            if src_w > 0.0 && src_h > 0.0 {
                (cell_w / src_w).min(cell_h / src_h)
            } else {
                1.0
            }
        }
        ScaleMode::ActualSize => 1.0,
        ScaleMode::Percent(pct) => f64::from(pct.clamp(10, 400)) / 100.0,
    };

    let drawn_w = src_w * scale;
    let drawn_h = src_h * scale;
    let x_pt = cell_origin_pt.0 + (cell_w - drawn_w) * 0.5;
    let y_pt = cell_origin_pt.1 + (cell_h - drawn_h) * 0.5;

    CellPlacement { x_pt, y_pt, scale }
}

fn margins_pt(margins: MarginsMm) -> (f64, f64, f64, f64) {
    (
        f64::from(margins.top) * PT_PER_MM,
        f64::from(margins.right) * PT_PER_MM,
        f64::from(margins.bottom) * PT_PER_MM,
        f64::from(margins.left) * PT_PER_MM,
    )
}

/// Applies page selection, odd/even filter, reverse order, paper size, orientation,
/// margins, scaling, and N-up imposition to produce a finished `PagedDocument`.
pub fn build_imposed_document(
    source: &PagedDocument,
    plan: &PrintPlan,
) -> Result<PagedDocument, PrintError> {
    let src_pages = source.pages();
    //is there a way I can combine these next 2 lines
    let indices = plan.resolve_page_indices(src_pages.len())?;
    if indices.is_empty() {
        return Err(PrintError::Imposition(
            "No pages selected to print".to_string(),
        ));
    }

    let (sheet_w, sheet_h) = paper_size_pt(plan.paper_size, plan.orientation);
    let (m_top, m_right, m_bottom, m_left) = margins_pt(plan.margins);

    let printable_w = (sheet_w - m_left - m_right).max(1.0);
    let printable_h = (sheet_h - m_top - m_bottom).max(1.0);
    let sheet_size = Size::new(Abs::pt(sheet_w), Abs::pt(sheet_h));

    let (cols, rows) = plan.pages_per_sheet.grid();
    let per_sheet = plan.pages_per_sheet.count();
    let cell_w = printable_w / cols as f64;
    let cell_h = printable_h / rows as f64;

    let mut out_pages = typst::ecow::EcoVec::new();

    for chunk in indices.chunks(per_sheet) {
        let mut sheet_frame = Frame::hard(sheet_size);

        for (slot_idx, &src_idx) in chunk.iter().enumerate() {
            let Some(src_page) = src_pages.get(src_idx) else {
                continue;
            };
            let col = slot_idx % cols;
            let row = slot_idx / cols;

            let src_w = src_page.frame.width().to_pt();
            let src_h = src_page.frame.height().to_pt();
            let cell_origin = (m_left + col as f64 * cell_w, m_top + row as f64 * cell_h);

            let placement =
                compute_cell_placement((src_w, src_h), cell_origin, (cell_w, cell_h), plan.scale);

            let mut group = GroupItem::new(src_page.frame.clone());
            group.transform = Transform {
                sx: Ratio::new(placement.scale),
                ky: Ratio::zero(),
                kx: Ratio::zero(),
                sy: Ratio::new(placement.scale),
                tx: Abs::zero(),
                ty: Abs::zero(),
            };

            sheet_frame.push(
                Point::new(Abs::pt(placement.x_pt), Abs::pt(placement.y_pt)),
                FrameItem::Group(group),
            );
        }

        if let Some(&first_idx) = chunk.first()
            && let Some(first_page) = src_pages.get(first_idx)
        {
            let mut sheet_page = first_page.clone();
            sheet_page.frame = sheet_frame;
            out_pages.push(sheet_page);
        }
    }

    Ok(PagedDocument::new(out_pages, source.info().clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landscape_swaps_paper_dimensions() {
        let (pw, ph) = paper_size_pt(PaperSize::UsLetter, Orientation::Portrait);
        let (lw, lh) = paper_size_pt(PaperSize::UsLetter, Orientation::Landscape);
        assert!((pw - lh).abs() < 1e-6);
        assert!((ph - lw).abs() < 1e-6);
    }

    #[test]
    fn fit_to_page_scales_and_centers() {
        let p = compute_cell_placement(
            (600.0, 800.0),
            (20.0, 30.0),
            (300.0, 400.0),
            ScaleMode::FitToPage,
        );
        assert!((p.scale - 0.5).abs() < 1e-6);
        assert!((p.x_pt - 20.0).abs() < 1e-6);
        assert!((p.y_pt - 30.0).abs() < 1e-6);
    }

    #[test]
    fn actual_size_keeps_unit_scale() {
        let p = compute_cell_placement(
            (600.0, 800.0),
            (0.0, 0.0),
            (300.0, 400.0),
            ScaleMode::ActualSize,
        );
        assert!((p.scale - 1.0).abs() < 1e-6);
    }
}
