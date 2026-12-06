I am implementing support for `.typz` (Typst Project Container Format: a ZIP archive using Stored [method 0] or Zstandard [method 93] compression, `/` path separators, and a root `typst.toml` with `[project].entrypoint` pointing to a project-relative `.typ` file) in my pure-Rust `gpui-kit` Typst word processor, starting with strict compatibility with the Typesetter `.typz` specification.

### Strict Coding & Style Rules
1. NEVER use `.unwrap()` or `.expect()`. Propagate errors cleanly using `Result` / `?` or explicit pattern matching/fallbacks.
2. AVOID `.clone()` whenever possible. Borrow (`&str`, `&Path`, `&[u8]`), pass references, use Cow/slices/iterators, or move ownership deliberately.
3. When I share my existing Rust code, DO NOT needlessly rename existing variables, types, functions, fields, or module names, and DO NOT duplicate existing helper logic. Extend and integrate with what is already there.
4. Keep the implementation modular and pure-Rust where possible; isolate archive/VFS logic from UI rendering, document small non-obvious invariants briefly, and keep functions focused and easy to read.

### Scope & Requirements for v1 (Typesetter-Compatible Baseline)
- **File Tree Behavior:**
  - `.typz` files are expanded by default in the editor file tree with distinct visual styling/iconography from regular folders so users clearly see they are inside a `.typz` container.
  - When a root `typst.toml` with a valid `[project].entrypoint` exists, opening/selecting the `.typz` loads that entrypoint in the editor/preview window; if `typst.toml` is missing or lacks a valid entrypoint, do not open or display anything in the preview/document window.
  - Clicking an entry inside an expanded `.typz` opens that file within the `.typz` project context.
- **No Nested `.typz`:** Never treat a `.typz` entry inside a `.typz` archive as an expandable container.
- **Folder -> `.typz` Conversion (Context Menu):**
  - Support right-clicking a folder in the file tree to convert/pack it into a `.typz` archive.
  - Run a structure check confirming the folder fits `.typz` rules (valid relative `/` paths, no path traversal, valid `.typ` entrypoint).
  - Create or update `typst.toml` at the archive root with `[project].entrypoint` during conversion, preserving existing TOML content via `toml_edit`.
  - Use Stored (method 0) for already-compressed binary/media assets and Zstd (method 93) for text/source/data files to remain compatible with Typesetter.
- **Deferred / Stretch Items:**
  - Do NOT implement font embedding for now.
  - Keep `.history/` / version history as a future stretch goal without breaking clean `.typz` structure.
  - Include a secondary "Extract / Unpack `.typz` to Folder" action if straightforward and clean.

### First Step
Before writing full code, ask any targeted questions needed about my existing file-system / project-tree types and crates, or outline the exact module/function plan to integrate cleanly with my codebase.
