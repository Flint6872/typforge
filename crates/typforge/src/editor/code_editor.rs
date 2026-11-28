use gpui_kit::{
    AnyElement, App, Context, DefiniteLength, ElementId, Entity, InteractiveElement, IntoElement,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, Render, Styled, Window,
    component::{
        h_flex,
        highlighter::{Diagnostic, DiagnosticSeverity},
        input::*,
        v_flex,
    },
    div, relative,
};
use typst::diag::{Severity, SourceDiagnostic};

pub struct CodeEditor {
    id: ElementId,
    editor: Entity<EditorState>,
    language: String,
    height: Option<DefiniteLength>,
    font_size: Option<Pixels>,
    line_height: Option<Pixels>,

    // Listeners passed from the parent to handle IDE logic (Hover, etc.)
    on_mouse_move: Option<Box<dyn Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static>>,
    on_mouse_down: Option<Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>>,
}

impl Clone for CodeEditor {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            editor: self.editor.clone(),
            language: self.language.clone(),
            height: self.height.clone(),
            font_size: self.font_size.clone(),
            line_height: self.font_size.clone(),
            on_mouse_move: None,
            on_mouse_down: None,
        }
    }
}

impl CodeEditor {
    pub fn new(
        editor_state: Entity<EditorState>,
        language: String,
        _initial_diagnostics: Vec<typst::diag::SourceDiagnostic>,
    ) -> Self {
        Self {
            id: ElementId::from("code-editor"),
            editor: editor_state,
            language,
            height: None,
            font_size: None,
            line_height: None,
            on_mouse_move: None,
            on_mouse_down: None,
        }
    }

    pub fn font_size(mut self, size: Pixels) -> Self {
        self.font_size = Some(size);
        self
    }

    pub fn line_height(mut self, line_height: impl Into<Pixels>) -> Self {
        self.line_height = Some(line_height.into());
        self
    }

    pub fn h_full(mut self) -> Self {
        self.height = Some(relative(1.));
        self
    }

    pub fn on_mouse_move(
        mut self,
        listener: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_move = Some(Box::new(listener));
        self
    }

    pub fn on_mouse_down(
        mut self,
        listener: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_mouse_down = Some(Box::new(listener));
        self
    }

    pub fn set_language(&mut self, language: String, _window: &mut Window, cx: &mut Context<Self>) {
        self.language = language.clone();
        self.editor.update(cx, |editor, cx| {
            editor.set_highlighter(language, cx);
        });
    }

    pub fn set_diagnostics(
        &mut self,
        diagnostics: Vec<SourceDiagnostic>,
        source: &typst::syntax::Source,
        cx: &mut Context<Self>,
    ) {
        // We filter based on the FileId associated with each diagnostic.
        // This ensures that diagnostics are only processed if they originate
        // from a Typst file.
        let filtered_diagnostics: Vec<SourceDiagnostic> = diagnostics
            .into_iter()
            .filter(|diag| {
                if let Some(file_id) = diag.span.id() {
                    file_id.vpath().extension() == Some("typ")
                } else {
                    // If a diagnostic has no associated FileId, we don't display it
                    // as it's not tied to a specific file in the project context.
                    false
                }
            })
            .collect();

        self.editor.update(cx, |input_state, input_cx| {
            let text = input_state.text().clone();

            if let Some(diagnostic_set) = input_state.diagnostics_mut() {
                diagnostic_set.clear();

                for diag in filtered_diagnostics {
                    // Use the filtered diagnostics here
                    let range = match diag.span.get() {
                        // If it's a standard numbered span, we can extract the SpanNumber
                        typst::syntax::DiagSpanKind::Number { num, .. } => {
                            source.range(num, None).unwrap_or(0..0)
                        }
                        // If it's a raw range span, we can use it directly
                        typst::syntax::DiagSpanKind::Range { range, .. } => range,
                        // If it's detached, we have no range
                        _ => 0..0,
                    };

                    // Convert byte range to Position range for GPUI
                    let start_pos = text.offset_to_position(range.start);
                    let end_pos = text.offset_to_position(range.end);
                    let position_range = start_pos..end_pos;

                    // Use the constructor provided by gpui_component
                    let severity = match diag.severity {
                        Severity::Error => DiagnosticSeverity::Error,
                        Severity::Warning => DiagnosticSeverity::Warning,
                    };

                    let diagnostic = Diagnostic::new(position_range, diag.message.to_string())
                        .with_severity(severity);

                    diagnostic_set.push(diagnostic);
                }
            }
            input_cx.notify();
        });
    }

    /// Converts a screen position to a document byte offset using nested Binary Search O(log R + log C)
    pub fn screen_to_byte_offset(&self, screen_position: Point<Pixels>, cx: &App) -> Option<usize> {
        let input_state = self.editor.read(cx);
        let text = input_state.text();

        let visible_range = input_state.visible_row_range()?;
        if visible_range.is_empty() {
            return None;
        }

        // 1. Binary search to find the correct row vertically
        let mut low_row = visible_range.start;
        let mut high_row = visible_range.end.saturating_sub(1);
        let mut target_row = None;

        while low_row <= high_row {
            let mid_row = (low_row + high_row) / 2;
            let row_start = text.position_to_offset(&gpui_kit::component::input::Position {
                line: mid_row as u32,
                character: 0,
            });
            let next_row_start = text.position_to_offset(&gpui_kit::component::input::Position {
                line: (mid_row + 1) as u32,
                character: 0,
            });

            if let Some(line_bounds) = input_state.range_to_bounds(&(row_start..next_row_start)) {
                if screen_position.y < line_bounds.top() {
                    high_row = mid_row.saturating_sub(1);
                } else if screen_position.y > line_bounds.bottom() {
                    low_row = mid_row + 1;
                } else {
                    target_row = Some((row_start, next_row_start));
                    break;
                }
            } else {
                high_row = mid_row.saturating_sub(1);
            }
        }

        // 2. Binary search characters horizontally within that row
        if let Some((row_start, next_row_start)) = target_row {
            let mut low = row_start;
            let mut high = if next_row_start > row_start {
                next_row_start - 1
            } else {
                row_start
            };
            let mut best_offset = row_start;

            while low <= high {
                let mid = (low + high) / 2;
                if let Some(char_bounds) = input_state.range_to_bounds(&(mid..mid + 1)) {
                    if screen_position.x < char_bounds.left() {
                        high = mid.saturating_sub(1);
                    } else if screen_position.x > char_bounds.right() {
                        low = mid + 1;
                        best_offset = mid + 1;
                    } else {
                        best_offset = mid;
                        break;
                    }
                } else {
                    high = mid.saturating_sub(1);
                }
            }
            return Some(best_offset);
        }

        None
    }
}

impl Render for CodeEditor {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut input = Editor::new(&self.editor)
            .bordered(true)
            .h_full()
            .appearance(false);

        if let Some(size) = self.font_size {
            input = input.text_size(size);
        }

        if let Some(lh) = self.line_height {
            input = input.line_height(lh);
        }

        let mut input_container = div().id("input-container").size_full();

        if let Some(listener) = self.on_mouse_move.take() {
            input_container = input_container.on_mouse_move(listener);
        }

        if let Some(listener) = self.on_mouse_down.take() {
            input_container = input_container.on_any_mouse_down(listener);
        }

        v_flex()
            .id(self.id.clone())
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child("Language:")
                    .child(div().child(self.language.clone())),
            ) //changed felx_grow to flex_grow_1 when moved to gpui_kit
            .child(div().flex_grow_1().child(input_container.child(input)))
    }
}

impl IntoElement for CodeEditor {
    type Element = AnyElement;

    fn into_element(self) -> Self::Element {
        let mut input = Editor::new(&self.editor).bordered(true).h_full();

        if let Some(size) = self.font_size {
            input = input.text_size(size);
        }

        if let Some(lh) = self.line_height {
            input = input.line_height(lh);
        }

        let mut root = v_flex()
            .id(self.id)
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child("Language:")
                    .child(div().child(self.language.clone())),
            )
            .child(div().flex_grow_1().child(input));

        if let Some(height) = self.height {
            root = root.h(height);
        } else {
            root = root.h_full();
        }

        root.into_any_element()
    }
}
