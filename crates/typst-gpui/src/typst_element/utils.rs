use gpui_kit::{App, Pixels, TransformationMatrix};

pub fn typst_paint_to_gpui_hsla_from_paint(paint: &typst::visualize::Paint) -> gpui_kit::Hsla {
    match paint {
        typst::visualize::Paint::Solid(color) => typst_color_to_gpui_hsla(color),
        typst::visualize::Paint::Gradient(gradient) => {
            // Sample the center for a single color representation
            let color = gradient.sample_at((0.5, 0.5), (1.0, 1.0)); // (x,y), (width,height)
            typst_color_to_gpui_hsla(&color)
        }
        _ => gpui_kit::black(), // Fallback for unsupported paint types
    }
}

pub fn typst_color_to_gpui_hsla(color: &typst::visualize::Color) -> gpui_kit::Hsla {
    let rgb = color.to_rgb();
    gpui_kit::Rgba {
        r: rgb.red,
        g: rgb.green,
        b: rgb.blue,
        a: rgb.alpha,
    }
    .into()
}

pub fn typst_paint_to_gpui_background(paint: &typst::visualize::Paint) -> gpui_kit::Background {
    // Use TypstPaint alias
    match paint {
        typst::visualize::Paint::Solid(color) => {
            gpui_kit::solid_background(typst_color_to_gpui_hsla(color))
        }
        typst::visualize::Paint::Gradient(gradient_arc) => {
            match gradient_arc {
                typst::visualize::Gradient::Linear(linear) => {
                    let stops: Vec<gpui_kit::LinearColorStop> = linear
                        .stops
                        .iter()
                        .map(|(color, offset)| gpui_kit::LinearColorStop {
                            color: typst_color_to_gpui_hsla(color),
                            percentage: offset.get() as f32,
                        })
                        .collect();

                    if stops.is_empty() {
                        return gpui_kit::solid_background(gpui_kit::transparent_black());
                    }

                    // Angle Fix: +90.0 to align Typst and GPUI coordinate systems
                    let angle = (linear.angle.to_deg() as f32 + 90.0) % 360.0;

                    if stops.len() < 2 {
                        let color = stops
                            .first()
                            .map(|s| s.color)
                            .unwrap_or(gpui_kit::transparent_black());
                        return gpui_kit::solid_background(color);
                    }

                    // LIMITATION: GPUI 0.2.2 only supports 2 stops per quad.
                    // This is why complex gradients (rainbow, repeat) only work on
                    // Rects (which we tessellate manually) and not Circles/Lines yet.
                    gpui_kit::linear_gradient(angle, stops[0], stops[stops.len() - 1])
                }
                typst::visualize::Gradient::Radial(_radial) => {
                    // GPUI 0.2.2 has no native Radial Gradient Background.
                    // For now, we sample the middle of the gradient to provide a solid color fallback.
                    let color = gradient_arc.sample_at((0.5, 0.5), (1.0, 1.0));
                    gpui_kit::solid_background(typst_color_to_gpui_hsla(&color))
                }
                typst::visualize::Gradient::Conic(_conic) => {
                    // GPUI 0.2.2 has no native Conic Gradient Background.
                    // Fallback to solid color.
                    let color = gradient_arc.sample_at((0.5, 0.5), (1.0, 1.0));
                    gpui_kit::solid_background(typst_color_to_gpui_hsla(&color))
                }
            }
        }

        // Handle Tiling as a separate Paint variant
        typst::visualize::Paint::Tiling(_) => {
            // This `typst_paint_to_gpui_background` function is generally for returning
            // a single `gpui_kit::Background` for `paint_quad`. For Tiling, the actual rendering
            // happens in `render_tiling` which is called earlier.
            // Here, we return a transparent background as a placeholder.
            gpui_kit::solid_background(gpui_kit::transparent_black())
        }
    }
}

pub fn resolve_font_with_fallback(family: &str, weight: u16, cx: &App) -> Option<gpui_kit::FontId> {
    let text_system = cx.text_system();

    // 1. Try exact name
    let mut request = gpui_kit::font(family.to_string());
    request.weight = gpui_kit::FontWeight(weight as f32);
    let id = text_system.resolve_font(&request);
    if let Some(resolved) = text_system.get_font_for_id(id)
        && resolved.family == family
    {
        return Some(id);
    }

    // 2. Try name without spaces (e.g. NewComputerModernMath)
    let collapsed = family.replace(" ", "");
    if collapsed != family {
        let mut request = gpui_kit::font(collapsed.clone());
        request.weight = gpui_kit::FontWeight(weight as f32);
        let id = text_system.resolve_font(&request);
        if let Some(resolved) = text_system.get_font_for_id(id)
            && resolved.family == collapsed
        {
            return Some(id);
        }
    }

    None
}

// Helper for converting Typst's DashPattern to GPUI's dash array and offset
pub fn typst_dash_to_gpui(
    // Now takes the exact type from FixedStroke::dash
    dash_pattern_option: &Option<
        typst::visualize::DashPattern<typst::layout::Abs, typst::layout::Abs>,
    >,
    scale_factor: f32,
) -> (Option<Vec<Pixels>>, Pixels) {
    if let Some(dash) = dash_pattern_option {
        // Since `dash.array` is `Vec<Abs>`, `l` here is `&Abs`.
        // We can just `map` it directly to Pixels.
        let dash_array: Vec<Pixels> = dash
            .array
            .iter()
            .map(|&length_abs| {
                // Dereference `length_abs` as it's `&Abs`
                Pixels::from(length_abs.to_pt() as f32 * scale_factor)
            })
            .collect();

        let dash_offset = Pixels::from(dash.phase.to_pt() as f32 * scale_factor);

        (Some(dash_array), dash_offset)
    } else {
        (None, Pixels::ZERO)
    }
}

pub fn typst_transform_to_gpui_matrix(
    transform: typst::layout::Transform,
    scale_factor: f32,
) -> TransformationMatrix {
    // Typst transform: (sx, ky, kx, sy, tx, ty)
    // GPUI TransformationMatrix: [[sx, kx], [ky, sy]] and translation [tx, ty]
    TransformationMatrix {
        rotation_scale: [
            [transform.sx.get() as f32, transform.kx.get() as f32],
            [transform.ky.get() as f32, transform.sy.get() as f32],
        ],
        translation: [
            transform.tx.to_pt() as f32 * scale_factor,
            transform.ty.to_pt() as f32 * scale_factor,
        ],
    }
}

/// Converts a `FrameItem::Group` placement (`pos` in parent frame + `transform`)
/// into a page-local GPUI `TransformationMatrix`: `Translate(pos) * T`.
pub fn typst_group_transform_to_gpui(
    pos: typst::layout::Point,
    transform: typst::layout::Transform,
    scale_factor: f32,
) -> TransformationMatrix {
    let mut matrix = typst_transform_to_gpui_matrix(transform, scale_factor);
    matrix.translation[0] += pos.x.to_pt() as f32 * scale_factor;
    matrix.translation[1] += pos.y.to_pt() as f32 * scale_factor;
    matrix
}

/// Computes a tight axis-aligned bounding box around four transformed corners.
pub fn aabb_from_corners(corners: [gpui_kit::Point<Pixels>; 4]) -> gpui_kit::Bounds<Pixels> {
    let min_x = corners[0]
        .x
        .min(corners[1].x)
        .min(corners[2].x)
        .min(corners[3].x);
    let max_x = corners[0]
        .x
        .max(corners[1].x)
        .max(corners[2].x)
        .max(corners[3].x);
    let min_y = corners[0]
        .y
        .min(corners[1].y)
        .min(corners[2].y)
        .min(corners[3].y);
    let max_y = corners[0]
        .y
        .max(corners[1].y)
        .max(corners[2].y)
        .max(corners[3].y);

    gpui_kit::Bounds::new(
        gpui_kit::point(min_x, min_y),
        gpui_kit::size(max_x - min_x, max_y - min_y),
    )
}

/// Composes two GPUI 2x3 affine transforms (`parent * child`) using column-vector semantics.
pub fn compose_gpui_transforms(
    parent: &TransformationMatrix,
    child: &TransformationMatrix,
) -> TransformationMatrix {
    let p = &parent.rotation_scale;
    let c = &child.rotation_scale;
    let pt = &parent.translation;
    let ct = &child.translation;

    TransformationMatrix {
        rotation_scale: [
            [
                p[0][0] * c[0][0] + p[0][1] * c[1][0],
                p[0][0] * c[0][1] + p[0][1] * c[1][1],
            ],
            [
                p[1][0] * c[0][0] + p[1][1] * c[1][0],
                p[1][0] * c[0][1] + p[1][1] * c[1][1],
            ],
        ],
        translation: [
            p[0][0] * ct[0] + p[0][1] * ct[1] + pt[0],
            p[1][0] * ct[0] + p[1][1] * ct[1] + pt[1],
        ],
    }
}

/// Applies a GPUI 2x3 affine transform to a point in local pixel coordinates.
pub fn apply_gpui_transform(
    matrix: &TransformationMatrix,
    point: gpui_kit::Point<Pixels>,
) -> gpui_kit::Point<Pixels> {
    let x = point.x.as_f32();
    let y = point.y.as_f32();
    gpui_kit::point(
        gpui_kit::px(
            matrix.rotation_scale[0][0] * x
                + matrix.rotation_scale[0][1] * y
                + matrix.translation[0],
        ),
        gpui_kit::px(
            matrix.rotation_scale[1][0] * x
                + matrix.rotation_scale[1][1] * y
                + matrix.translation[1],
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use typst::layout::{Abs, Point as TypstPoint, Ratio, Transform};

    const EPS: f32 = 1e-4;

    fn assert_approx_eq(a: f32, b: f32) {
        assert!((a - b).abs() < EPS, "expected {b}, got {a}");
    }

    fn rotation_transform(deg: f64, tx_pt: f64, ty_pt: f64) -> Transform {
        let (sin, cos) = deg.to_radians().sin_cos();
        Transform {
            sx: Ratio::new(cos),
            ky: Ratio::new(sin),
            kx: Ratio::new(-sin),
            sy: Ratio::new(cos),
            tx: Abs::pt(tx_pt),
            ty: Abs::pt(ty_pt),
        }
    }

    #[test]
    fn test_transform_0_deg() {
        let m = typst_transform_to_gpui_matrix(rotation_transform(0.0, 10.0, 20.0), 2.0);
        let out = m.apply(gpui_kit::point(gpui_kit::px(5.0), gpui_kit::px(3.0)));
        assert_approx_eq(out.x.as_f32(), 25.0);
        assert_approx_eq(out.y.as_f32(), 43.0);
    }

    #[test]
    fn test_transform_45_deg() {
        let m = typst_transform_to_gpui_matrix(rotation_transform(45.0, 0.0, 0.0), 1.0);
        let out = m.apply(gpui_kit::point(gpui_kit::px(10.0), gpui_kit::px(0.0)));
        let expected = 10.0 * std::f32::consts::FRAC_1_SQRT_2;
        assert_approx_eq(out.x.as_f32(), expected);
        assert_approx_eq(out.y.as_f32(), expected);
    }

    #[test]
    fn test_transform_90_deg() {
        let m = typst_transform_to_gpui_matrix(rotation_transform(90.0, 0.0, 0.0), 1.0);
        let out = m.apply(gpui_kit::point(gpui_kit::px(10.0), gpui_kit::px(2.0)));
        assert_approx_eq(out.x.as_f32(), -2.0);
        assert_approx_eq(out.y.as_f32(), 10.0);
    }

    #[test]
    fn test_transform_180_deg() {
        let m = typst_transform_to_gpui_matrix(rotation_transform(180.0, 0.0, 0.0), 1.0);
        let out = m.apply(gpui_kit::point(gpui_kit::px(10.0), gpui_kit::px(5.0)));
        assert_approx_eq(out.x.as_f32(), -10.0);
        assert_approx_eq(out.y.as_f32(), -5.0);
    }

    #[test]
    fn test_nested_groups_composition() {
        let scale = 1.0;
        let outer = typst_group_transform_to_gpui(
            TypstPoint::new(Abs::pt(10.0), Abs::pt(0.0)),
            rotation_transform(90.0, 0.0, 0.0),
            scale,
        );
        let inner = typst_group_transform_to_gpui(
            TypstPoint::new(Abs::pt(5.0), Abs::pt(0.0)),
            rotation_transform(90.0, 0.0, 0.0),
            scale,
        );

        let combined = outer.compose(inner);
        let out = combined.apply(gpui_kit::point(gpui_kit::px(2.0), gpui_kit::px(0.0)));
        assert_approx_eq(out.x.as_f32(), 8.0);
        assert_approx_eq(out.y.as_f32(), 5.0);
    }
}
