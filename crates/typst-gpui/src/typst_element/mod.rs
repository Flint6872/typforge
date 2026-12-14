mod frame_item;
mod frame_item_text;
mod typst_curve;
mod typst_point;
mod utils;

use crate::PreviewPanelEvent;
use gpui_kit::{
    App, Bounds, Element, ElementId, EventEmitter, LayoutId, Pixels, Point, TransformationMatrix,
    Window,
};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    fmt::Debug,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};
use typforge_core::spellcheck::TextDiagnostic;
use typst::{
    layout::{Frame, FrameItem},
    syntax::Span,
};
use typst_curve::TypstCurveExt;
use typst_layout::PagedDocument;
use typst_point::TypstPointExt;

const DPI: f32 = 96.0;
const PT_TO_PX: f32 = DPI / 72.0;

pub type HitMapUpdatedCallback = Arc<Mutex<dyn FnMut(HitMap, &mut App) + Send + Sync + 'static>>;

// NEW: Struct to store information about each rendered glyph for hit-testing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphInfo {
    pub bounds: Bounds<Pixels>, // Bounding box of the glyph in screen pixels
    pub byte_offset: usize,
    pub byte_len: usize, // UTF-8 byte offset in the source file
    pub span: Span,      // Typst's source span for this glyph
}

#[derive(Debug, Clone)]
pub struct AnimationState {
    current_frame_index: usize,
    last_frame_updated_time: Instant,
}

#[derive(Clone)]
pub struct LinkInfo {
    pub bounds: Bounds<Pixels>,
    pub destination: typst::model::Destination,
}

#[derive(Clone)]
pub struct AnchorInfo {
    pub location: typst::introspection::Location,
    pub position: Point<Pixels>,
}

#[derive(Default, Clone)]
pub struct HitMap {
    pub glyphs: Vec<GlyphInfo>,
    pub links: Vec<LinkInfo>,
    pub anchors: Vec<AnchorInfo>,
}

impl HitMap {
    pub fn push_glyph(&mut self, info: GlyphInfo) {
        self.glyphs.push(info);
    }

    pub fn push_link(&mut self, bounds: Bounds<Pixels>, destination: typst::model::Destination) {
        self.links.push(LinkInfo {
            bounds,
            destination,
        });
    }

    pub fn push_anchor(
        &mut self,
        location: typst::introspection::Location,
        position: Point<Pixels>,
    ) {
        self.anchors.push(AnchorInfo { location, position });
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct GradientCacheKey {
    pub gradient: typst::visualize::Gradient,
    pub width: u32,
    pub height: u32,
}

pub struct TypstRenderState {
    pub image_cache: Mutex<HashMap<typst::visualize::Image, Arc<gpui_kit::Image>>>,
    pub animation_cache: Mutex<HashMap<gpui_kit::ImageId, AnimationState>>,
    pub has_active_animations: AtomicBool,
    pub gradient_cache: Mutex<HashMap<GradientCacheKey, Arc<gpui_kit::Image>>>, // <-- ADDED
    pub hit_map_layout_key: Mutex<Option<(usize, u32, i32, i32)>>,
}

impl Default for TypstRenderState {
    fn default() -> Self {
        Self {
            image_cache: Mutex::new(HashMap::new()),
            animation_cache: Mutex::new(HashMap::new()),
            has_active_animations: AtomicBool::new(false),
            gradient_cache: Mutex::new(HashMap::new()), // <-- ADDED
            hit_map_layout_key: Mutex::new(None),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FrameTransformState {
    pub origin: Point<Pixels>,
    pub y_offset_from_top: Pixels,
    pub scale_factor: f32,
    pub current_transform: TransformationMatrix,
}

// Our custom GPUI element for rendering Typst content.
pub struct TypstElement {
    id: ElementId,
    document: Arc<PagedDocument>, // This will hold the compiled Typst document.
    page_margin: f32,
    zoom: f32,

    render_state: Arc<TypstRenderState>,
    //scroll_offset: Point<Pixels>,
    cursor_offset: Option<usize>,
    selection_range: Option<std::ops::Range<usize>>,
    on_hit_map_updated: Option<HitMapUpdatedCallback>,
    show_cursor: bool,
    pub span_resolver: Option<Arc<dyn Fn(Span, u16) -> usize + Send + Sync + 'static>>,
    diagnostics: Vec<TextDiagnostic>,
}

// Manual implementation of Debug for TypstElement
impl Debug for TypstElement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypstElement")
            .field("id", &self.id)
            .field("document", &Arc::as_ptr(&self.document)) // Ptr for debugging Arc
            .field("page_margin", &self.page_margin)
            .field("zoom", &self.zoom)
            .field("cursor_offset", &self.cursor_offset)
            // DO NOT include `on_hit_map_updated` here, as it doesn't implement Debug
            .finish()
    }
}

// Manual implementation of PartialEq
impl PartialEq for TypstElement {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && // Include ID in equality check
            Arc::<PagedDocument>::ptr_eq(&self.document, &other.document)
                && self.page_margin == other.page_margin
                && self.zoom == other.zoom
    }
}

impl gpui_kit::IntoElement for TypstElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
    // `into_any_element` will use the default implementation now that TypstElement derives Debug.
}

impl Element for TypstElement {
    type RequestLayoutState = (); // No complex layout needed for the root element itself
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    // Request layout: For the root element, we just need to indicate our size.
    // The actual layout is done by Typst internally. We'll pass the document's size.
    fn request_layout(
        &mut self,
        _id: Option<&gpui_kit::GlobalElementId>,
        _inspector_id: Option<&gpui_kit::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let scale = PT_TO_PX * self.zoom;
        let mut total_height = 0.0;
        let mut max_width: f32 = 0.0;

        for (i, page) in self.document.pages().iter().enumerate() {
            let size = page.frame.size();
            total_height += size.y.to_pt() as f32 * scale;
            max_width = max_width.max(size.x.to_pt() as f32 * scale);

            if i < self.document.pages().len() - 1 {
                // Scale the margin as well
                total_height += self.page_margin * self.zoom;
            }
        }

        let layout_id = window.request_layout(
            gpui_kit::Style {
                size: gpui_kit::Size {
                    width: gpui_kit::px(max_width).into(),
                    height: gpui_kit::px(total_height).into(),
                },
                ..Default::default()
            },
            [],
            cx,
        );

        (layout_id, ())
    }

    // Prepaint: Prepare the frame items for painting.
    fn prepaint(
        &mut self,
        _id: Option<&gpui_kit::GlobalElementId>,
        _inspector_id: Option<&gpui_kit::InspectorElementId>,
        _bounds: gpui_kit::Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    // Paint: Draw the actual content.
    fn paint(
        &mut self,
        _id: Option<&gpui_kit::GlobalElementId>,
        _inspector_id: Option<&gpui_kit::InspectorElementId>,
        bounds: gpui_kit::Bounds<Pixels>, // Bounds allocated by request_layout
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale_factor = PT_TO_PX * self.zoom;
        let mut generated_hit_map: HitMap = HitMap::default();
        let page_margin_px = gpui_kit::px(self.page_margin * self.zoom);

        let layout_key = (
            Arc::as_ptr(&self.document) as usize,
            self.zoom.to_bits(),
            (bounds.origin.x.as_f32() * 10.0) as i32,
            (bounds.origin.y.as_f32() * 10.0) as i32,
        );
        let layout_changed = {
            let mut key_guard = self.render_state.hit_map_layout_key.lock();
            if *key_guard != Some(layout_key) {
                *key_guard = Some(layout_key);
                true
            } else {
                false
            }
        };

        let mut current_page_screen_y = bounds.origin.y; // For actual painting
        let mut y_offset_from_top = Pixels::ZERO; // For STABLE hit-mapping

        let viewport = window.content_mask().bounds;
        let view_top = viewport.origin.y - gpui_kit::px(500.0);
        let view_bottom = viewport.origin.y + viewport.size.height + gpui_kit::px(500.0);

        for (i, page) in self.document.pages().iter().enumerate() {
            let page_height = Pixels::from(page.frame.height().to_pt() as f32 * scale_factor);
            let page_bottom_screen_y = current_page_screen_y + page_height;

            if layout_changed {
                self.collect_anchors_recursive(
                    &page.frame,
                    y_offset_from_top,
                    scale_factor,
                    &mut generated_hit_map,
                );
            }

            // 2. CHECK INTERSECTION: Is this page inside the visible screen area?
            let is_visible =
                page_bottom_screen_y >= view_top && current_page_screen_y <= view_bottom;

            if is_visible {
                let page_width = Pixels::from(page.frame.width().to_pt() as f32 * scale_factor);
                let frame_origin_in_gpui = gpui_kit::point(bounds.origin.x, current_page_screen_y);

                let page_size_gpui = gpui_kit::Size {
                    width: page_width,
                    height: page_height,
                };

                // Draw Background Quad
                window.paint_quad(gpui_kit::quad(
                    gpui_kit::Bounds::new(frame_origin_in_gpui, page_size_gpui),
                    gpui_kit::Corners::default(),
                    gpui_kit::rgb(0xFFFFFF),
                    gpui_kit::Edges::default(),
                    gpui_kit::black(),
                    gpui_kit::BorderStyle::default(),
                ));

                // Paint items ONLY for visible pages
                self.paint_frame_items(
                    &page.frame,
                    FrameTransformState {
                        origin: frame_origin_in_gpui,
                        y_offset_from_top,
                        scale_factor,
                        current_transform: gpui_kit::TransformationMatrix::unit(),
                    },
                    window,
                    cx,
                    &mut generated_hit_map,
                );
            }

            // 3. Always advance the Y tracking counters so the next page starts at the right coordinate
            let advance = page_height
                + if i < self.document.pages().len() - 1 {
                    page_margin_px
                } else {
                    Pixels::ZERO
                };

            current_page_screen_y += advance;
            y_offset_from_top += advance;
        }
        // Immutable borrow of self.document.pages ends here.

        if layout_changed && let Some(callback_mutex) = &self.on_hit_map_updated {
            let mut locked_callback = callback_mutex.lock();
            locked_callback(generated_hit_map.clone(), cx);
        }

        // --- Draw Selection Highlight ---
        if let Some(selection) = &self.selection_range {
            let sel_start = selection.start.min(selection.end);
            let sel_end = selection.start.max(selection.end);

            if sel_start != sel_end {
                let highlight_color = gpui_kit::Rgba {
                    r: 0.29,
                    g: 0.56,
                    b: 0.88,
                    a: 0.3,
                };

                for glyph_info in &generated_hit_map.glyphs {
                    let glyph_end = glyph_info.byte_offset + glyph_info.byte_len;
                    // Check for any overlap between selection and glyph
                    if glyph_end > sel_start && glyph_info.byte_offset < sel_end {
                        let highlight_bounds = glyph_info.bounds; // Direct aligned bounds!
                        window.paint_quad(gpui_kit::fill(highlight_bounds, highlight_color));
                    }
                }
            }
        }

        // --- Draw Cursor ---
        if let Some(cursor_offset) = self.cursor_offset {
            let mut cursor_visual_position_px: Option<gpui_kit::Point<Pixels>> = None;
            let mut cursor_line_height_px: Option<Pixels> = None;

            for glyph_info in &generated_hit_map.glyphs {
                let glyph_start = glyph_info.byte_offset;
                let glyph_end = glyph_info.byte_offset + glyph_info.byte_len;

                // 1. Caret is inside or at the start of this glyph
                if cursor_offset >= glyph_start && cursor_offset < glyph_end {
                    cursor_visual_position_px = Some(glyph_info.bounds.origin);
                    cursor_line_height_px = Some(glyph_info.bounds.size.height);
                    break;
                }
                // 2. Caret is at the trailing boundary of this glyph (e.g. right before markup ']')
                else if cursor_offset == glyph_end {
                    cursor_visual_position_px = Some(gpui_kit::point(
                        glyph_info.bounds.top_right().x,
                        glyph_info.bounds.origin.y,
                    ));
                    cursor_line_height_px = Some(glyph_info.bounds.size.height);
                    // Keep scanning in case the next glyph starts at the same offset
                }
            }

            // Fallback for end of document or trailing whitespace
            if cursor_visual_position_px.is_none()
                && !generated_hit_map.glyphs.is_empty()
                && let Some(last_glyph) = generated_hit_map.glyphs.last()
                && cursor_offset >= last_glyph.byte_offset + last_glyph.byte_len
            {
                cursor_visual_position_px = Some(gpui_kit::point(
                    last_glyph.bounds.top_right().x,
                    last_glyph.bounds.origin.y,
                ));
                cursor_line_height_px = Some(last_glyph.bounds.size.height);
            }

            if let Some(point_px) = cursor_visual_position_px {
                let cursor_height = cursor_line_height_px.unwrap_or(gpui_kit::px(16.0));

                let cursor_rect = gpui_kit::Bounds {
                    origin: point_px,
                    size: gpui_kit::Size {
                        width: gpui_kit::px(1.5),
                        height: cursor_height,
                    },
                };

                if self.show_cursor {
                    window.paint_quad(gpui_kit::quad(
                        cursor_rect,
                        gpui_kit::Corners::default(),
                        gpui_kit::rgb(0x4a90e2),
                        gpui_kit::Edges::default(),
                        gpui_kit::black(),
                        gpui_kit::BorderStyle::default(),
                    ));
                }
            }
        }

        // --- Draw Diagnostic Underlines ---
        for diag in &self.diagnostics {
            let color = match diag.severity {
                typforge_core::spellcheck::DiagnosticSeverity::Error => gpui_kit::rgb(0xFF4D4D), // Red for spelling
                _ => gpui_kit::rgb(0xFFA500), // Amber for grammar
            };

            for glyph_info in &generated_hit_map.glyphs {
                let glyph_end = glyph_info.byte_offset + glyph_info.byte_len;
                if glyph_end > diag.range.start && glyph_info.byte_offset < diag.range.end {
                    let underline_bounds = gpui_kit::Bounds {
                        origin: gpui_kit::point(
                            glyph_info.bounds.left(),
                            glyph_info.bounds.bottom() - gpui_kit::px(1.0),
                        ),
                        size: gpui_kit::size(glyph_info.bounds.size.width, gpui_kit::px(1.5)),
                    };
                    window.paint_quad(gpui_kit::fill(underline_bounds, color));
                }
            }
        }
    }
}

impl EventEmitter<PreviewPanelEvent> for TypstElement {}

impl TypstElement {
    pub fn new(document: Arc<PagedDocument>, render_state: Arc<TypstRenderState>) -> Self {
        Self {
            id: gpui_kit::ElementId::from(0),
            document,
            page_margin: 20.0,
            zoom: 1.0,
            render_state,
            cursor_offset: None,
            selection_range: None,
            on_hit_map_updated: None,
            show_cursor: false,
            span_resolver: None,
            diagnostics: Vec::new(),
        }
    }

    pub fn with_zoom(mut self, zoom: f32) -> Self {
        self.zoom = zoom;
        self
    }

    pub fn with_cursor_offset(mut self, cursor_offset: Option<usize>) -> Self {
        self.cursor_offset = cursor_offset;
        self
    }

    pub fn with_selection_range(mut self, selection_range: Option<std::ops::Range<usize>>) -> Self {
        self.selection_range = selection_range;
        self
    }

    pub fn with_on_hit_map_updated(
        mut self,
        on_hit_map_updated: Option<HitMapUpdatedCallback>,
    ) -> Self {
        self.on_hit_map_updated = on_hit_map_updated;
        self
    }

    pub fn with_show_cursor(mut self, show_cursor: bool) -> Self {
        self.show_cursor = show_cursor;
        self
    }

    pub fn with_span_resolver(
        mut self,
        span_resolver: Option<Arc<dyn Fn(Span, u16) -> usize + Send + Sync + 'static>>,
    ) -> Self {
        self.span_resolver = span_resolver;
        self
    }

    pub fn with_diagnostics(mut self, diagnostics: Vec<TextDiagnostic>) -> Self {
        self.diagnostics = diagnostics;
        self
    }

    fn paint_frame_items(
        &self,
        frame: &Frame,
        frame_state: FrameTransformState,
        window: &mut Window,
        cx: &mut App,
        hit_map_collector: &mut HitMap,
    ) {
        let FrameTransformState {
            origin,
            y_offset_from_top,
            scale_factor,
            current_transform,
        } = frame_state;

        for (item_relative_pos_typst, frame_item_variant) in frame.items() {
            // `item_absolute_origin_gpui` here represents the UNTRANSFORMED base origin of the current item,
            // relative to the `origin` of the current frame/group.
            // The `current_transform` will be applied to the *contents* of this item.
            let item_absolute_origin_gpui =
                origin + item_relative_pos_typst.to_gpui_pixels(scale_factor);

            let item_document_y =
                y_offset_from_top + item_relative_pos_typst.to_gpui_pixels(scale_factor).y;

            let item_state = FrameTransformState {
                origin: item_absolute_origin_gpui,
                y_offset_from_top,
                scale_factor,
                current_transform,
            };

            match frame_item_variant {
                FrameItem::Text(text_item) => {
                    frame_item_text::frame_item_text(
                        text_item,
                        item_state,
                        window,
                        cx,
                        &self.span_resolver,
                        hit_map_collector,
                    );
                }

                FrameItem::Image(image, typst_image_size, _span) => {
                    frame_item::frame_item_image(
                        image,
                        typst_image_size,
                        item_state,
                        window,
                        cx,
                        &self.render_state,
                    );
                }

                FrameItem::Group(group_item) => {
                    // 1. Convert the Typst group transform to GPUI matrix
                    let group_local_transform =
                        utils::typst_transform_to_gpui_matrix(group_item.transform, scale_factor);

                    // 2. Compose: ParentTransform * GroupTransform
                    let new_current_transform = current_transform.compose(group_local_transform);

                    self.paint_frame_items(
                        &group_item.frame,
                        FrameTransformState {
                            origin: item_absolute_origin_gpui, // This is already the transformed origin
                            y_offset_from_top,
                            scale_factor,
                            current_transform: new_current_transform, // Pass the NEW composed transform
                        },
                        window,
                        cx,
                        hit_map_collector,
                    );
                }

                FrameItem::Shape(shape, _span) => {
                    frame_item::frame_item_shape(
                        self,
                        shape,
                        item_state,
                        window,
                        cx,
                        hit_map_collector,
                    );
                }

                FrameItem::Link(dest, size) => {
                    frame_item::frame_item_link(
                        dest,
                        *size,
                        item_absolute_origin_gpui,
                        scale_factor,
                        current_transform,
                        hit_map_collector,
                    );
                }
                FrameItem::Tag(tag) => {
                    frame_item::frame_item_tag(tag, item_document_y, hit_map_collector);
                }
            }
        }
    }

    pub fn render_tiling(
        &self,
        tiling: &typst::visualize::Tiling,
        bounds: gpui_kit::Bounds<Pixels>, // This is the overall area to fill
        frame_state: FrameTransformState,
        window: &mut Window,
        cx: &mut App,
        hit_map: &mut HitMap,
    ) {
        let cell_w_typst = tiling.size().x.to_pt() as f32;
        let cell_h_typst = tiling.size().y.to_pt() as f32;

        let cell_w_px = Pixels::from(cell_w_typst * frame_state.scale_factor);
        let cell_h_px = Pixels::from(cell_h_typst * frame_state.scale_factor);

        if cell_w_px <= Pixels::ZERO || cell_h_px <= Pixels::ZERO {
            return;
        }

        let cols = (f32::from(bounds.size.width) / f32::from(cell_w_px)).ceil() as i32;
        let rows = (f32::from(bounds.size.height) / f32::from(cell_h_px)).ceil() as i32;

        for row in 0..rows {
            for col in 0..cols {
                let cell_origin_in_target_area =
                    gpui_kit::point(cell_w_px * col as f32, cell_h_px * row as f32);
                let sub_origin = bounds.origin + cell_origin_in_target_area;

                // 1. Calculate cell bounds
                let cell_bounds =
                    gpui_kit::Bounds::new(sub_origin, gpui_kit::size(cell_w_px, cell_h_px));

                // 2. Intersect with the parent rect bounds (the 'bounds' argument)
                // This forces absolute clipping to the rect's original dimensions
                let clipped_cell_bounds = cell_bounds.intersect(&bounds);

                if !clipped_cell_bounds.is_empty() {
                    window.with_content_mask(
                        Some(gpui_kit::ContentMask {
                            bounds: clipped_cell_bounds,
                        }),
                        |window| {
                            self.paint_frame_items(
                                tiling.frame(),
                                FrameTransformState {
                                    origin: sub_origin,
                                    y_offset_from_top: frame_state.y_offset_from_top
                                        + cell_origin_in_target_area.y,
                                    ..frame_state
                                },
                                window,
                                cx,
                                hit_map,
                            );
                        },
                    );
                }
            }
        }
    }

    fn collect_anchors_recursive(
        &self,
        frame: &Frame,
        y_offset_from_top: Pixels,
        scale_factor: f32,
        hit_map: &mut HitMap,
    ) {
        for (pos, item) in frame.items() {
            let item_y = y_offset_from_top + pos.to_gpui_pixels(scale_factor).y;
            match item {
                FrameItem::Tag(tag) => {
                    hit_map.push_anchor(tag.location(), Point::new(Pixels::ZERO, item_y));
                }
                FrameItem::Group(group) => {
                    self.collect_anchors_recursive(&group.frame, item_y, scale_factor, hit_map);
                }
                _ => {}
            }
        }
    }
}
