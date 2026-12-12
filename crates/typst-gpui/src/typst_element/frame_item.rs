use crate::typst_element::{
    AnimationState, GradientCacheKey, HitMap, TypstCurveExt, TypstElement, TypstPointExt,
    utils::{
        typst_color_to_gpui_hsla, typst_dash_to_gpui, typst_paint_to_gpui_background,
        typst_paint_to_gpui_hsla_from_paint,
    },
};
use gpui_kit::{App, Bounds, Pixels, Point, TransformationMatrix, Window};
use std::{sync::Arc, time::Instant};
use typst::{
    layout::Size,
    visualize::{Gradient, Image, Paint},
};

// --- Helper Functions for SVG Masks & CPU Rasterization ---

// Helper to convert Typst Color to an SVG RGBA string
// fn svg_color(color: &typst::visualize::Color) -> String {
//     let rgb = color.to_rgb();
//     format!(
//         "rgba({}, {}, {}, {})",
//         (rgb.red * 255.0).round() as u8,
//         (rgb.green * 255.0).round() as u8,
//         (rgb.blue * 255.0).round() as u8,
//         rgb.alpha
//     )
// }

// Helper to generate a monochrome SVG mask of a shape geometry with stroke padding
fn render_shape_mask_as_svg(
    geometry: &typst::visualize::Geometry,
    stroke: Option<&typst::visualize::FixedStroke>,
    fill_rule: typst::visualize::FillRule,
    scale_factor: f32,
) -> Option<Vec<u8>> {
    let (w, h) = match geometry {
        typst::visualize::Geometry::Rect(size) => (
            size.x.to_pt() as f32 * scale_factor,
            size.y.to_pt() as f32 * scale_factor,
        ),
        typst::visualize::Geometry::Curve(curve) => {
            let bbox_size = curve.bbox(None).size();
            (
                bbox_size.x.to_pt() as f32 * scale_factor,
                bbox_size.y.to_pt() as f32 * scale_factor,
            )
        }
        typst::visualize::Geometry::Line(target) => {
            let target_gpui_rel = target.to_gpui_pixels(scale_factor);
            (
                target_gpui_rel.x.as_f32().abs(),
                target_gpui_rel.y.as_f32().abs(),
            )
        }
    };

    if w <= 0.0 && h <= 0.0 {
        return None;
    }

    // Ensure non-zero dimensions
    let w = w.max(1.0);
    let h = h.max(1.0);

    let thickness = stroke
        .map(|s| s.thickness.to_pt() as f32 * scale_factor)
        .unwrap_or(0.0);
    let padding = thickness;
    let half_padding = padding / 2.0;

    let svg_w = w + padding;
    let svg_h = h + padding;

    let mut svg = String::new();
    svg.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {} {}">"#,
        svg_w, svg_h, svg_w, svg_h
    ));

    let fill_attr = if stroke.is_none() {
        r#"fill="black""#
    } else {
        r#"fill="none""#
    };

    let stroke_attr = if let Some(stroke) = stroke {
        let mut attr = format!(r#"stroke="black" stroke-width="{}""#, thickness);
        let line_cap = match stroke.cap {
            typst::visualize::LineCap::Butt => "butt",
            typst::visualize::LineCap::Round => "round",
            typst::visualize::LineCap::Square => "square",
        };
        let line_join = match stroke.join {
            typst::visualize::LineJoin::Miter => "miter",
            typst::visualize::LineJoin::Bevel => "bevel",
            typst::visualize::LineJoin::Round => "round",
        };
        attr.push_str(&format!(
            r#" stroke-linecap="{}" stroke-linejoin="{}""#,
            line_cap, line_join
        ));

        if let Some(dash) = &stroke.dash {
            let dash_array: Vec<String> = dash
                .array
                .iter()
                .map(|len| (len.to_pt() as f32 * scale_factor).to_string())
                .collect();
            attr.push_str(&format!(
                r#" stroke-dasharray="{}" stroke-dashoffset="{}""#,
                dash_array.join(","),
                dash.phase.to_pt() as f32 * scale_factor
            ));
        }
        attr
    } else {
        r#"stroke="none""#.to_string()
    };

    let svg_fill_rule_attr = match fill_rule {
        typst::visualize::FillRule::NonZero => r#"fill-rule="nonzero""#,
        typst::visualize::FillRule::EvenOdd => r#"fill-rule="evenodd""#,
    };

    match geometry {
        typst::visualize::Geometry::Rect(_) => {
            svg.push_str(&format!(
                r#"<rect x="{}" y="{}" width="{}" height="{}" {} {} />"#,
                half_padding, half_padding, w, h, fill_attr, stroke_attr
            ));
        }
        typst::visualize::Geometry::Line(target) => {
            let target_gpui_rel = target.to_gpui_pixels(scale_factor);
            // Translate line coordinates to sit inside the padded container
            let x1 = half_padding
                + if target_gpui_rel.x.as_f32() < 0.0 {
                    target_gpui_rel.x.as_f32().abs()
                } else {
                    0.0
                };
            let y1 = half_padding
                + if target_gpui_rel.y.as_f32() < 0.0 {
                    target_gpui_rel.y.as_f32().abs()
                } else {
                    0.0
                };
            let x2 = x1 + target_gpui_rel.x.as_f32();
            let y2 = y1 + target_gpui_rel.y.as_f32();

            svg.push_str(&format!(
                r#"<line x1="{}" y1="{}" x2="{}" y2="{}" {} />"#,
                x1, y1, x2, y2, stroke_attr
            ));
        }
        typst::visualize::Geometry::Curve(curve) => {
            if curve.is_ellipse() {
                let rx = w / 2.0;
                let ry = h / 2.0;
                svg.push_str(&format!(
                    r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" {} {} />"#,
                    rx + half_padding,
                    ry + half_padding,
                    rx,
                    ry,
                    fill_attr,
                    stroke_attr
                ));
            } else {
                svg.push_str(&format!(
                    r#"<g transform="translate({}, {})">"#,
                    half_padding, half_padding
                ));
                let mut d = String::new();
                for item in curve.0.iter() {
                    match item {
                        typst::visualize::CurveItem::Move(p) => {
                            d.push_str(&format!(
                                "M {} {} ",
                                p.x.to_pt() as f32 * scale_factor,
                                p.y.to_pt() as f32 * scale_factor
                            ));
                        }
                        typst::visualize::CurveItem::Line(p) => {
                            d.push_str(&format!(
                                "L {} {} ",
                                p.x.to_pt() as f32 * scale_factor,
                                p.y.to_pt() as f32 * scale_factor
                            ));
                        }
                        typst::visualize::CurveItem::Cubic(c1, c2, p) => {
                            d.push_str(&format!(
                                "C {} {}, {} {}, {} {} ",
                                c1.x.to_pt() as f32 * scale_factor,
                                c1.y.to_pt() as f32 * scale_factor,
                                c2.x.to_pt() as f32 * scale_factor,
                                c2.y.to_pt() as f32 * scale_factor,
                                p.x.to_pt() as f32 * scale_factor,
                                p.y.to_pt() as f32 * scale_factor
                            ));
                        }
                        typst::visualize::CurveItem::Close => {
                            d.push_str("Z ");
                        }
                    }
                }
                svg.push_str(&format!(
                    r#"<path d="{}" {} {} {} />"#,
                    d, svg_fill_rule_attr, fill_attr, stroke_attr
                ));
                svg.push_str("</g>");
            }
        }
    }

    svg.push_str("</svg>");
    Some(svg.into_bytes())
}

// Helper to rasterize Typst Gradients to raw PNG bytes
fn rasterize_gradient_to_png(
    gradient: &typst::visualize::Gradient,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    let w_f = width as f32;
    let h_f = height as f32;
    for y in 0..height {
        for x in 0..width {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let color = gradient.sample_at((px, py), (w_f, h_f));
            let rgb = color.to_rgb();
            pixels.push((rgb.red * 255.0).round() as u8);
            pixels.push((rgb.green * 255.0).round() as u8);
            pixels.push((rgb.blue * 255.0).round() as u8);
            pixels.push((rgb.alpha * 255.0).round() as u8);
        }
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = encoder.write_header() {
            let _ = writer.write_image_data(&pixels);
        }
    }
    png_bytes
}

// Helper to calculate the bounding box for a line, accounting for stroke thickness
fn calculate_line_bbox(
    origin_gpui: Point<Pixels>,
    target_rel_typst: typst::layout::Point,
    stroke_thickness_pt: f32,
    scale_factor: f32,
) -> gpui_kit::Bounds<Pixels> {
    let target_gpui_rel = target_rel_typst.to_gpui_pixels(scale_factor);
    let end_p = origin_gpui + target_gpui_rel;

    let min_x = origin_gpui.x.min(end_p.x);
    let max_x = origin_gpui.x.max(end_p.x);
    let min_y = origin_gpui.y.min(end_p.y);
    let max_y = origin_gpui.y.max(end_p.y);

    let half_stroke_px = Pixels::from(stroke_thickness_pt / 2.0 * scale_factor);

    gpui_kit::Bounds::new(
        gpui_kit::point(min_x - half_stroke_px, min_y - half_stroke_px),
        gpui_kit::size(
            max_x - min_x + half_stroke_px * 2.0,
            max_y - min_y + half_stroke_px * 2.0,
        ),
    )
}

// We will pass a reference to the TypstElement or a struct containing these dependencies
pub fn frame_item_image(
    image: &Image,
    typst_image_size: &Size,
    origin: Point<Pixels>,
    scale_factor: f32,
    window: &mut Window,
    cx: &mut App,
    current_transform: TransformationMatrix,
    render_state: &Arc<crate::typst_element::TypstRenderState>,
) {
    let width_px = Pixels::from(typst_image_size.x.to_pt() as f32 * scale_factor);
    let height_px = Pixels::from(typst_image_size.y.to_pt() as f32 * scale_factor);

    // Calculate rotation angle in degrees from current_transform
    let angle_rad =
        current_transform.rotation_scale[1][0].atan2(current_transform.rotation_scale[0][0]);
    let angle_deg = (angle_rad.to_degrees().round() as i32 % 360 + 360) % 360;

    let is_rotated = angle_deg > 5 && angle_deg < 355;

    let image_bounds = gpui_kit::Bounds::new(origin, gpui_kit::size(width_px, height_px));

    let gpui_image_arc = if is_rotated {
        // Build a tiny SVG wrapper that applies the rotation around the center
        let w = width_px.as_f32();
        let h = height_px.as_f32();
        let cx = w / 2.0;
        let cy = h / 2.0;

        let (mime, data_bytes) = match image.kind() {
            typst::visualize::ImageKind::Raster(r) => {
                let m = match r.format() {
                    typst::visualize::RasterFormat::Exchange(
                        typst::visualize::ExchangeFormat::Png,
                    ) => "image/png",
                    typst::visualize::RasterFormat::Exchange(
                        typst::visualize::ExchangeFormat::Jpg,
                    ) => "image/jpeg",
                    typst::visualize::RasterFormat::Exchange(
                        typst::visualize::ExchangeFormat::Gif,
                    ) => "image/gif",
                    typst::visualize::RasterFormat::Exchange(
                        typst::visualize::ExchangeFormat::Webp,
                    ) => "image/webp",
                    _ => "image/png",
                };
                (m, r.data().as_slice())
            }
            typst::visualize::ImageKind::Svg(s) => ("image/svg+xml", s.data().as_slice()),
            _ => ("image/png", [].as_slice()),
        };

        // Standard base64 encoding (very fast, done only once per image load)
        let b64 = {
            const CHARS: &[u8] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = String::with_capacity(data_bytes.len() * 4 / 3 + 4);
            for chunk in data_bytes.chunks(3) {
                let b0 = chunk[0] as usize;
                let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
                let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
                let n = (b0 << 16) | (b1 << 8) | b2;
                out.push(CHARS[(n >> 18) & 63] as char);
                out.push(CHARS[(n >> 12) & 63] as char);
                if chunk.len() > 1 {
                    out.push(CHARS[(n >> 6) & 63] as char);
                } else {
                    out.push('=');
                }
                if chunk.len() > 2 {
                    out.push(CHARS[n & 63] as char);
                } else {
                    out.push('=');
                }
            }
            out
        };

        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">
                  <g transform="rotate({angle_deg}, {cx}, {cy})">
                      <image href="data:{mime};base64,{b64}" width="{w}" height="{h}"/>
                  </g>
              </svg>"#
        );

        Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Svg,
            svg.into_bytes(),
        ))
    } else {
        // Standard unrotated path (zero overhead, identical to what you have now)
        let mut cache = render_state.image_cache.lock();
        cache
            .entry(image.clone())
            .or_insert_with(|| {
                match image.kind() {
                    typst::visualize::ImageKind::Raster(raster_image) => {
                        let format = match raster_image.format() {
                            typst::visualize::RasterFormat::Exchange(
                                typst::visualize::ExchangeFormat::Png,
                            ) => Some(gpui_kit::ImageFormat::Png),
                            typst::visualize::RasterFormat::Exchange(
                                typst::visualize::ExchangeFormat::Jpg,
                            ) => Some(gpui_kit::ImageFormat::Jpeg),
                            typst::visualize::RasterFormat::Exchange(
                                typst::visualize::ExchangeFormat::Gif,
                            ) => Some(gpui_kit::ImageFormat::Gif),
                            typst::visualize::RasterFormat::Exchange(
                                typst::visualize::ExchangeFormat::Webp,
                            ) => Some(gpui_kit::ImageFormat::Webp),
                            _ => None,
                        };
                        format.map(|gpui_format| {
                            Arc::new(gpui_kit::Image::from_bytes(
                                gpui_format,
                                raster_image.data().to_vec(),
                            ))
                        })
                    }
                    typst::visualize::ImageKind::Svg(svg_image) => {
                        Some(Arc::new(gpui_kit::Image::from_bytes(
                            gpui_kit::ImageFormat::Svg,
                            svg_image.data().to_vec(),
                        )))
                    }
                    typst::visualize::ImageKind::Pdf(_) => None,
                }
                .unwrap_or_else(|| Arc::new(gpui_kit::Image::empty()))
            })
            .clone()
    };

    if let Some(render_image) = gpui_image_arc.use_render_image(window, cx) {
        let mut current_frame_index = 0;

        if render_image.frame_count() > 1 {
            let mut animation_cache = render_state.animation_cache.lock();
            let image_id_for_cache = render_image.id;
            let current_paint_time = Instant::now();

            let animation_state = animation_cache
                .entry(image_id_for_cache)
                .or_insert_with(|| AnimationState {
                    current_frame_index: 0,
                    last_frame_updated_time: current_paint_time,
                });

            let frame_delay_duration: std::time::Duration = render_image
                .delay(animation_state.current_frame_index)
                .into();

            let elapsed_since_last_update =
                current_paint_time.duration_since(animation_state.last_frame_updated_time);

            if elapsed_since_last_update >= frame_delay_duration {
                animation_state.current_frame_index =
                    (animation_state.current_frame_index + 1) % render_image.frame_count();
                animation_state.last_frame_updated_time = current_paint_time;
            }
            current_frame_index = animation_state.current_frame_index;

            render_state
                .has_active_animations
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }

        window
            .paint_image(
                image_bounds,
                image_bounds,
                gpui_kit::Corners::default(),
                render_image,
                current_frame_index,
                false,
            )
            .ok();
    } else {
        window.paint_quad(gpui_kit::quad(
            image_bounds,
            gpui_kit::Corners::default(),
            gpui_kit::black().alpha(0.05),
            gpui_kit::Edges::all(Pixels::from(1.0)),
            gpui_kit::black().alpha(0.1),
            gpui_kit::BorderStyle::default(),
        ));
    }
}

pub fn frame_item_link(
    destination: &typst::model::Destination,
    size: typst::layout::Size,
    origin: Point<Pixels>,
    scale_factor: f32,
    current_transform: TransformationMatrix,
    hit_map: &mut HitMap,
) {
    let width = Pixels::from(size.x.to_pt() as f32 * scale_factor);
    let height = Pixels::from(size.y.to_pt() as f32 * scale_factor);

    let transformed_origin = current_transform.apply(origin);

    let bounds = Bounds::new(transformed_origin, gpui_kit::size(width, height));
    hit_map.push_link(bounds, destination.clone());
}

pub fn frame_item_tag(
    tag: &typst::introspection::Tag,
    item_document_y: Pixels,
    hit_map: &mut HitMap,
) {
    hit_map.push_anchor(tag.location(), Point::new(Pixels::ZERO, item_document_y));
}

pub fn frame_item_shape(
    element: &TypstElement,
    shape: &typst::visualize::Shape,
    item_absolute_origin_gpui: Point<Pixels>,
    scale_factor: f32,
    window: &mut Window,
    cx: &mut App,
    y_offset_from_top: Pixels,
    _current_transform: TransformationMatrix,
    hit_map_collector: &mut HitMap,
) {
    // --- Initial setup for stroke and fill properties ---
    let stroke = shape.stroke.as_ref();
    let stroke_color = stroke
        .map(|s| typst_paint_to_gpui_hsla_from_paint(&s.paint))
        .unwrap_or(gpui_kit::transparent_black());
    let thickness = stroke
        .map(|s| Pixels::from(s.thickness.to_pt() as f32 * scale_factor))
        .unwrap_or(Pixels::ZERO);

    // --- Handle Tiling/Patterns (self-contained logic) ---
    if let Some(Paint::Tiling(tiling_paint)) = &shape.fill {
        let bbox = match &shape.geometry {
            typst::visualize::Geometry::Rect(size) => {
                let w = Pixels::from(size.x.to_pt() as f32 * scale_factor);
                let h = Pixels::from(size.y.to_pt() as f32 * scale_factor);
                gpui_kit::Bounds::new(item_absolute_origin_gpui, gpui_kit::size(w, h))
            }
            typst::visualize::Geometry::Curve(curve) => {
                let typst_bbox_size = curve.bbox(None).size();
                let w = Pixels::from(typst_bbox_size.x.to_pt() as f32 * scale_factor);
                let h = Pixels::from(typst_bbox_size.y.to_pt() as f32 * scale_factor);
                gpui_kit::Bounds::new(item_absolute_origin_gpui, gpui_kit::size(w, h))
            }
            typst::visualize::Geometry::Line(target) => {
                let line_stroke_thickness_pt = shape
                    .stroke
                    .as_ref()
                    .map(|s| s.thickness.to_pt() as f32)
                    .unwrap_or(1.0);

                calculate_line_bbox(
                    item_absolute_origin_gpui,
                    *target,
                    line_stroke_thickness_pt,
                    scale_factor,
                )
            }
        };

        if bbox.size.width > Pixels::ZERO && bbox.size.height > Pixels::ZERO {
            element.render_tiling(
                window,
                cx,
                tiling_paint,
                bbox,
                y_offset_from_top,
                scale_factor,
                gpui_kit::TransformationMatrix::unit(),
                hit_map_collector,
            );

            if thickness > Pixels::ZERO {
                let corner_radius = match &shape.geometry {
                    typst::visualize::Geometry::Rect(_) => gpui_kit::Corners::default(),
                    typst::visualize::Geometry::Curve(curve) if curve.is_ellipse() => {
                        let w_bbox =
                            Pixels::from(curve.bbox(None).size().x.to_pt() as f32 * scale_factor);
                        let h_bbox =
                            Pixels::from(curve.bbox(None).size().y.to_pt() as f32 * scale_factor);
                        if curve.is_circle(w_bbox, h_bbox) {
                            gpui_kit::Corners::all(w_bbox / 2.0)
                        } else {
                            gpui_kit::Corners::all(w_bbox.min(h_bbox) / 2.0)
                        }
                    }
                    _ => gpui_kit::Corners::default(),
                };

                window.paint_quad(gpui_kit::quad(
                    bbox,
                    corner_radius,
                    gpui_kit::solid_background(gpui_kit::transparent_black()),
                    gpui_kit::Edges::all(thickness),
                    stroke_color,
                    gpui_kit::BorderStyle::default(),
                ));
            }
            return;
        }
    }

    // --- Determine bounding box for general rendering ---
    let bbox = match &shape.geometry {
        typst::visualize::Geometry::Rect(size) => {
            let w = Pixels::from(size.x.to_pt() as f32 * scale_factor);
            let h = Pixels::from(size.y.to_pt() as f32 * scale_factor);
            gpui_kit::Bounds::new(item_absolute_origin_gpui, gpui_kit::size(w, h))
        }
        typst::visualize::Geometry::Curve(curve) => {
            let typst_bbox_size = curve.bbox(None).size();
            let w = Pixels::from(typst_bbox_size.x.to_pt() as f32 * scale_factor);
            let h = Pixels::from(typst_bbox_size.y.to_pt() as f32 * scale_factor);
            gpui_kit::Bounds::new(item_absolute_origin_gpui, gpui_kit::size(w, h))
        }
        typst::visualize::Geometry::Line(target) => {
            let line_stroke_thickness_pt = shape
                .stroke
                .as_ref()
                .map(|s| s.thickness.to_pt() as f32)
                .unwrap_or(1.0);

            calculate_line_bbox(
                item_absolute_origin_gpui,
                *target,
                line_stroke_thickness_pt,
                scale_factor,
            )
        }
    };

    if bbox.size.width <= Pixels::ZERO || bbox.size.height <= Pixels::ZERO {
        return;
    }

    // --- CASE A: GRADIENT FILLS (Linear, Radial, Conic) ---
    // Rendered perfectly using CPU rasterization and cached in the GPU texture atlas
    if let Some(Paint::Gradient(grad)) = &shape.fill {
        let width_px = bbox.size.width.as_f32().round() as u32;
        let height_px = bbox.size.height.as_f32().round() as u32;

        if width_px > 0 && height_px > 0 {
            let cache_key = GradientCacheKey {
                gradient: grad.clone(),
                width: width_px,
                height: height_px,
            };

            let gpui_image_arc = {
                let mut cache = element.render_state.gradient_cache.lock();
                cache
                    .entry(cache_key)
                    .or_insert_with(|| {
                        let png_bytes = rasterize_gradient_to_png(grad, width_px, height_px);
                        Arc::new(gpui_kit::Image::from_bytes(
                            gpui_kit::ImageFormat::Png,
                            png_bytes,
                        ))
                    })
                    .clone()
            };

            if let Some(render_image) = gpui_image_arc.use_render_image(window, cx) {
                let corner_radius =
                    if let typst::visualize::Geometry::Curve(curve) = &shape.geometry {
                        if curve.is_ellipse() {
                            if curve.is_circle(bbox.size.width, bbox.size.height) {
                                gpui_kit::Corners::all(bbox.size.width / 2.0)
                            } else {
                                gpui_kit::Corners::all(bbox.size.width.min(bbox.size.height) / 2.0)
                            }
                        } else {
                            gpui_kit::Corners::default()
                        }
                    } else {
                        gpui_kit::Corners::default()
                    };

                window
                    .paint_image(bbox, bbox, corner_radius, render_image, 0, false)
                    .ok();

                if thickness > Pixels::ZERO {
                    window.paint_quad(gpui_kit::quad(
                        bbox,
                        corner_radius,
                        gpui_kit::solid_background(gpui_kit::transparent_black()),
                        gpui_kit::Edges::all(thickness),
                        stroke_color,
                        gpui_kit::BorderStyle::default(),
                    ));
                }
                return;
            }
        }
    }

    // --- CASE B: GRADIENT STROKES (Linear/Radial) ---
    // If we have a line with a gradient stroke, we tessellate the line natively into
    // segments to draw the full multi-color gradient (like rainbow or orange-to-blue)
    let mut was_stroke_gradient_tessellated = false;
    if let Some(stroke) = &shape.stroke {
        if let Paint::Gradient(grad) = &stroke.paint {
            if let Gradient::Linear(linear) = grad {
                if let typst::visualize::Geometry::Line(target) = &shape.geometry {
                    let target_gpui_rel = target.to_gpui_pixels(scale_factor);
                    let start_p = item_absolute_origin_gpui;
                    let line_thickness_px =
                        Pixels::from(stroke.thickness.to_pt() as f32 * scale_factor);

                    if linear.stops.len() > 1 {
                        was_stroke_gradient_tessellated = true;

                        // Break the line into segments matching each gradient color stop
                        for stops in linear.stops.windows(2) {
                            let (c1, p1) = (&stops[0].0, stops[0].1.get() as f32);
                            let (c2, p2) = (&stops[1].0, stops[1].1.get() as f32);

                            let sub_start = start_p + target_gpui_rel * p1;
                            let sub_end = start_p + target_gpui_rel * p2;

                            let mut path_builder = gpui_kit::PathBuilder::stroke(line_thickness_px);

                            // Apply caps on endpoints of the entire gradient path
                            let is_start_cap = p1 == 0.0;
                            let is_end_cap = p2 == 1.0;
                            if let typst::visualize::LineCap::Round = stroke.cap {
                                let r = line_thickness_px / 2.0;

                                if is_start_cap {
                                    window.paint_quad(gpui_kit::quad(
                                        gpui_kit::Bounds::new(
                                            sub_start - gpui_kit::point(r, r),
                                            gpui_kit::size(line_thickness_px, line_thickness_px),
                                        ),
                                        gpui_kit::Corners::all(r),
                                        gpui_kit::solid_background(typst_color_to_gpui_hsla(c1)),
                                        gpui_kit::Edges::all(Pixels::ZERO),
                                        gpui_kit::transparent_black(),
                                        gpui_kit::BorderStyle::default(),
                                    ));
                                }

                                if is_end_cap {
                                    window.paint_quad(gpui_kit::quad(
                                        gpui_kit::Bounds::new(
                                            sub_end - gpui_kit::point(r, r),
                                            gpui_kit::size(line_thickness_px, line_thickness_px),
                                        ),
                                        gpui_kit::Corners::all(r),
                                        gpui_kit::solid_background(typst_color_to_gpui_hsla(c2)),
                                        gpui_kit::Edges::all(Pixels::ZERO),
                                        gpui_kit::transparent_black(),
                                        gpui_kit::BorderStyle::default(),
                                    ));
                                }
                            }

                            path_builder.move_to(sub_start);
                            path_builder.line_to(sub_end);

                            if let Ok(tessellated_path) = path_builder.build() {
                                let angle = (linear.angle.to_deg() as f32 + 90.0) % 360.0;
                                let sub_bg = gpui_kit::linear_gradient(
                                    angle,
                                    gpui_kit::LinearColorStop {
                                        color: typst_color_to_gpui_hsla(c1),
                                        percentage: 0.0,
                                    },
                                    gpui_kit::LinearColorStop {
                                        color: typst_color_to_gpui_hsla(c2),
                                        percentage: 1.0,
                                    },
                                );
                                window.paint_path(tessellated_path, sub_bg);
                            }
                        }
                    }
                }
            }
        }
    }

    if was_stroke_gradient_tessellated {
        return; // Stroke gradient fully drawn, exit
    }

    // --- Fast & exact path for solid, non-dashed axis-aligned lines (e.g., table borders) ---
    if let typst::visualize::Geometry::Line(target) = &shape.geometry {
        if let Some(stroke) = &shape.stroke {
            if stroke.thickness.to_pt() > 0.0
                && stroke.dash.is_none()
                && matches!(stroke.paint, Paint::Solid(_))
            {
                let start_p = _current_transform.apply(item_absolute_origin_gpui);
                let end_p = _current_transform
                    .apply(item_absolute_origin_gpui + target.to_gpui_pixels(scale_factor));

                let dx = (end_p.x - start_p.x).abs();
                let dy = (end_p.y - start_p.y).abs();
                let eps = Pixels::from(0.01);

                if dx < eps || dy < eps {
                    let half_t = thickness / 2.0;
                    let cap_ext = match stroke.cap {
                        typst::visualize::LineCap::Butt => Pixels::ZERO,
                        typst::visualize::LineCap::Square | typst::visualize::LineCap::Round => {
                            half_t
                        }
                    };

                    let line_bounds = if dy < eps {
                        // Horizontal line: exact X span, centered Y thickness
                        let min_x = start_p.x.min(end_p.x) - cap_ext;
                        let max_x = start_p.x.max(end_p.x) + cap_ext;
                        gpui_kit::Bounds::new(
                            gpui_kit::point(min_x, start_p.y - half_t),
                            gpui_kit::size(max_x - min_x, thickness),
                        )
                    } else {
                        // Vertical line: centered X thickness, exact Y span
                        let min_y = start_p.y.min(end_p.y) - cap_ext;
                        let max_y = start_p.y.max(end_p.y) + cap_ext;
                        gpui_kit::Bounds::new(
                            gpui_kit::point(start_p.x - half_t, min_y),
                            gpui_kit::size(thickness, max_y - min_y),
                        )
                    };

                    window.paint_quad(gpui_kit::quad(
                        line_bounds,
                        gpui_kit::Corners::default(),
                        gpui_kit::solid_background(stroke_color),
                        gpui_kit::Edges::all(Pixels::ZERO),
                        gpui_kit::transparent_black(),
                        gpui_kit::BorderStyle::default(),
                    ));
                    return;
                }
            }
        }
    }

    // --- CASE C: SOLID SHAPES, COMPLEX CURVES, STARS, AND SHAPES WITH FILL-RULES ---
    // Handled dynamically via Vector SVG Masking to guarantee flawless vector-math support
    // (such as "even-odd" vs "non-zero" star polygons) and perfect line cap/joins.
    let should_render_via_svg_mask =
        matches!(&shape.geometry, typst::visualize::Geometry::Curve(_))
            || matches!(&shape.geometry, typst::visualize::Geometry::Rect(_))
            || matches!(&shape.geometry, typst::visualize::Geometry::Line(_));

    if should_render_via_svg_mask {
        let stroke_thickness = thickness.as_f32();
        let half_thickness = stroke_thickness / 2.0;

        let padded_bbox = if matches!(&shape.geometry, typst::visualize::Geometry::Line(_)) {
            bbox
        } else {
            gpui_kit::Bounds::new(
                bbox.origin
                    - gpui_kit::point(Pixels::from(half_thickness), Pixels::from(half_thickness)),
                gpui_kit::size(
                    bbox.size.width + Pixels::from(stroke_thickness),
                    bbox.size.height + Pixels::from(stroke_thickness),
                ),
            )
        };

        // 1. Draw Solid Fill using SVG Mask
        if let Some(Paint::Solid(solid_color)) = &shape.fill {
            if let Some(svg_bytes) =
                render_shape_mask_as_svg(&shape.geometry, None, shape.fill_rule, scale_factor)
            {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                svg_bytes.hash(&mut hasher);
                let path_hash = format!("shape-fill-svg-{}", hasher.finish());

                window
                    .paint_svg(
                        padded_bbox,
                        path_hash.into(),
                        Some(&svg_bytes),
                        gpui_kit::TransformationMatrix::unit(),
                        typst_color_to_gpui_hsla(solid_color),
                        cx,
                    )
                    .ok();
            }
        }

        // 2. Draw Solid Stroke using SVG Mask (respects round caps, dashes, joins, etc.)
        if let Some(stroke) = &shape.stroke {
            if stroke.thickness.to_pt() > 0.0 && !matches!(stroke.paint, Paint::Gradient(_)) {
                if let Some(svg_bytes) = render_shape_mask_as_svg(
                    &shape.geometry,
                    Some(stroke),
                    shape.fill_rule,
                    scale_factor,
                ) {
                    use std::hash::{Hash, Hasher};
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    svg_bytes.hash(&mut hasher);
                    let path_hash = format!("shape-stroke-svg-{}", hasher.finish());

                    window
                        .paint_svg(
                            padded_bbox,
                            path_hash.into(),
                            Some(&svg_bytes),
                            gpui_kit::TransformationMatrix::unit(),
                            stroke_color,
                            cx,
                        )
                        .ok();
                }
            }
        }
        return;
    }

    // --- Final Fallback Rendering (Only reached if not captured by above cases) ---
    match &shape.geometry {
        typst::visualize::Geometry::Line(target) => {
            let target_gpui_rel = target.to_gpui_pixels(scale_factor);
            let start_p = item_absolute_origin_gpui;
            let end_p = item_absolute_origin_gpui + target_gpui_rel;

            if let Some(typst_stroke) = shape.stroke.as_ref() {
                let line_thickness_px =
                    Pixels::from(typst_stroke.thickness.to_pt() as f32 * scale_factor);

                let mut path_builder = gpui_kit::PathBuilder::stroke(line_thickness_px);
                path_builder.move_to(start_p);
                path_builder.line_to(end_p);

                let (dash_array, _dash_offset) =
                    typst_dash_to_gpui(&typst_stroke.dash, scale_factor);
                if let Some(da) = dash_array {
                    path_builder = path_builder.dash_array(&da);
                }

                if let Ok(tessellated_path) = path_builder.build() {
                    window.paint_path(
                        tessellated_path,
                        typst_paint_to_gpui_background(&typst_stroke.paint),
                    );
                }
            }
        }
        _ => {}
    }
}
