
## To-Do List

*  [X] fix having to double click on a file with #include to show in preview

### `typsdocx` (Export to Word *.docx file)
Post TypForge 0.1.0
* [ ] translate typst through docx-rs to export to word *.docx.

### `typst-gpui` (Preview Panel)
* [X] export to pdf using typst-pdf.
* [X] setup package manager using typst-kit 
* [X] **Fix visual caret navigation through markup**
    - Currently, arrow key navigation in the Preview Panel steps through raw Typst source characters (including `#`, `*`, `_`, `[`, `]`) rather than visual words or glyphs. We need to finalize the spatial 2D navigation (Up/Down) and visual word-stepping (Left/Right) by exclusively using the `HitMap` coordinate data as the source of truth, effectively ignoring the underlying hidden `InputState` caret during navigation.
    - A quick suggestion for when you return to this:
    When you pick this back up, I recommend looking at **"The Interceptor Pattern"**. Instead of trying to "fix" the existing hidden `Input` navigation, we could set the `InputState` to be completely detached from the keyboard focus for arrow keys and *only* use it to collect characters for typing.
    
    By fully routing navigation through the `capture_key_down` logic we built, and simply "teleporting" the hidden `Input` cursor to the new `HitMap` coordinate after every jump, you'll bypass the raw-code stepping entirely.


Issues color.map not working on non-square objects
  - * [X] converted images to png files show properly
To get true multi-stop radial gradients or rainbow circles in GPUI, we would eventually need to implement a **Triangle Fan Tessellator** or a **Custom Shader**, which are much deeper tasks. This fix gets your basic visualization looking correct and consistent.

- `typst features` 
  - * [X] #include 
  - * [X] fill: gradient.linear( ..color.map.viridis,),


### `typforge` (Main Application)
*   [X] Lazily load folders in the files panel to improve performance and responsiveness, especially for large projects.
*  [X] impliment a simple AST rather than a LSP
*  [X] fix when saving a new file to be save file as
*  [X] inactiveate menu itmes when not available (example.. Export when no file open)
  - [X] Should work on macOS and Linux
  - [ ] issues with Windows as Windows behaves differently. In the Win32 API, if you modify, enable, disable, or replace an HMENU after it has already been attached to a window and rendered, you must explicitly tell the OS to redraw the menu bar. If you don't, the internal state updates, but the UI remains stale until something else forces a window repaint (like resizing the window).
      
      Currently, GPUI's Windows platform backend—which is still catching up to the macOS baseline—doesn't automatically trigger this redraw when you call cx.set_menus() dynamically.

*   figure out Distribution Strategy Use cargo-dist in your CI/CD. It can - - - 
  - automatically generate:
    - [X] using Github actions I'm able to compile to different formats
    

*  [ ] build out FilePanel to mirror Zed's ability for right click and drag and drop
* [ ] **Active Doc Sync:** Verify/Fix `DocumentSession` path sync on file rename. Currently, the editor tab path updates via `FileRenamedEvent`, but we need to ensure the session and underlying `CompilerHost` correctly switch to the new path without caching the old one.
* [ ] **Blur Behavior:** Refine `InputEvent::Blur` behavior for inline edits. Determine if we should automatically commit or discard when focus is lost.
* [ ] **Assets:** Ensure SVG icons (`icons/file-*.svg`) are correctly included in the build assets directory.
* [ ] **Memory Management:** Implement file closing logic in `typst-gpui` and `typforge` to ensure that when a tab is closed, the associated document state, diagnostics, and session data are explicitly dropped/released from memory.

*  [ ] Menu -> View: build out ablity to show/hide/pop dock panels

* [ ] ablitiy to save to Git for version history. (possibly using [https://github.com/gitoxidelabs/gitoxide])

## Completed Items

### `typforge` - Files Panel & Editor Integration

*   The foundational structure for the `FilesPanel` and `EditorPanel` has been laid out, with initial plans for displaying project structure and handling file opening.
    *   Refer to: `typforge/crates/typforge/.zed/files_project_outline.md` for the detailed project outline.
*   The basic file system scanning and tree display for the `FilesPanel` is being implemented.
*   The `EditorPanel` is being set up to manage multiple open files in a tabbed interface.
*   An event mechanism for opening files from the `FilesPanel` to the `EditorPanel` is in progress.

### `typforge` - Menu Bar & Window Controls

*   A clear pattern for defining actions, key bindings, and integrating them into a `MenuBar` component has been established.
*   The structure for a custom title bar, including draggable areas and window control buttons (minimize, maximize, close), is defined.

### `typst-gpui` - Core Rendering & Library Structure

*   The `typst-gpui` crate is being refactored into a library to be consumed by `typforge`.
    *   Refer to: `typforge/crates/typst-gpui/.zed/preview_project.md` for the integration plan.
*   The core rendering logic for Typst documents within GPUI views is being defined, including coordinate system mappings and font synchronization.
    *   Refer to: `typforge/crates/typst-gpui/.zed/rules.md` for detailed API and coordinate system rules.
    *   Refer to: `typforge/crates/typst-gpui/.zed/project.md` for the broader project objective and roadmap.
git tag v0.0.1
git push origin v0.0.1
