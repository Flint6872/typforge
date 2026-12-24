Here is a structured, multi-phase prompt you can copy and paste directly to your coding LLM along with your current file explorer code. Each phase is designed to compile cleanly and be verified before moving to the next.

---

### Prompt to Copy & Paste

You are helping me upgrade the in-app file explorer sidebar in **TypForge**, an offline-first, pure-Rust word processor built with Zed's GPUI framework.

**Strict Rules:**

* Only work with **standard files and folders** on disk (do not add any `.typz` virtual archive logic).
* **Do not use `.unwrap()`, `.expect()`, or unnecessary `.clone()`.** Handle all I/O and path errors gracefully using `Result` / `Option` and surface user-facing errors without panicking. Avoid collapsible_ifs
* Keep changes minimal, idiomatic to GPUI, and compile-verified at the end of each phase.
* Wait for my confirmation after completing each phase before starting the next.

---

#### Phase 1: Pending Edit State & Zed-Style Inline Create/Rename

Implement an in-memory pending edit state machine in the file explorer sidebar:

1. Add a `PendingEdit` enum to sidebar state:
* `CreateFile { parent: PathBuf }`
* `CreateFolder { parent: PathBuf }`
* `Rename { path: PathBuf }`


2. **No premature disk I/O:** Triggering "New File" or "New Folder" inserts a temporary placeholder row with an empty, focused inline text input. Do not create anything on disk until the user commits.
3. **Target parent resolution:**
* Selected folder → create inside it (auto-expand if collapsed).
* Selected file → create inside its parent directory.
* Nothing selected → create at the workspace root.


4. **Input & cancellation rules:**
* `Escape` always cancels immediately (discards pending create; reverts pending rename).
* Focus loss (blur) with an empty/whitespace-only trimmed input silently cancels (no error popup).
* `Enter` with an empty/whitespace-only trimmed input cancels silently.
* `Enter` with a valid name validates against empty strings, path separators, OS-reserved characters (especially Windows `\ / : * ? " < > |`), and existing collisions. If invalid, keep focus in the input and show a subtle inline error state.


5. **Rename QoL:** When renaming a file (e.g., `document.typ`), pre-select only the file stem (`document`) so the extension isn't accidentally erased. Select the full name for folders and dotfiles.
6. **Active document sync:** If a file currently open in the editor is renamed, update the open tab/document path in place (or emit an event so the workspace handles it).

*(Verify with `cargo check` and summarize the changes made.)*

---

#### Phase 2: Breadcrumb Header, Quick Filter & Flat SVG Icons

Upgrade the sidebar visual layout and navigation:

1. **Breadcrumb header:** Replace the old "Up" button with a breadcrumb bar showing the current root path segments. Clicking a segment navigates/reveals that directory without losing unsaved editor state. Collapse overflowing middle segments with an ellipsis (`…`) if the sidebar is narrow.
2. **Quick filter:** Add a compact filter input to narrow visible entries:
* Hide non-matching files while keeping their parent folders visible so hierarchy context is preserved.
* Temporarily expand branches with matches while filtering, and restore the user's prior expanded/collapsed state when the filter is cleared.
* Keep any active `PendingEdit` row visible regardless of the filter text.


3. **Sorting & flat SVG icons:**
* Sort **folders first, then files**, case-insensitively alphabetically.
* Render flat monochrome/clean SVG icons mapped by file extension (e.g., `.typ`, `.md`, `.pdf`, `.png`, `.svg`, `.toml`), with distinct open/closed folder icons and a generic file fallback.



*(Verify with `cargo check` and summarize the changes made.)*

---

#### Phase 3: Lean Zed-Inspired Right-Click Context Menu

Implement a right-click context menu on file tree rows:

1. **Hit-testing & clamping:** Right-clicking an unselected row selects it first. Clamp the popup menu coordinates to the window bounds so it never clips off-screen.
2. **Path pill header:** Display the full resolved target path in a compact pill/header at the top of the menu.
3. **Exact v1 menu items & dividers:**
* **New File** (`Ctrl-N` when sidebar focused)
* **New Folder** (`Alt-N` when sidebar focused)
* *— divider —*
* **Rename** (`F2`)
* **Trash** (`Delete`)
* **Delete** (`Ctrl-Delete` — prompt with a confirmation dialog before permanent removal)
* *— divider —*
* **Reveal in File Explorer** *(use OS file manager command per platform)*
* *— divider —*
* **Expand All** *(folders only; disabled/dimmed on files)*
* **Collapse All**


4. **Focus-aware shortcuts:** Route `Ctrl-N`, `Alt-N`, `F2`, `Delete`, and `Ctrl-Delete` to the file explorer only when the sidebar has focus so they don't collide with editor canvas typing/shortcuts.
5. **Active document sync on delete:** If an open document is trashed or permanently deleted, cleanly notify the workspace to close or flag it.

*(Verify with `cargo check` and list any new crates or icons needed.)*

---

#### Here is my current relevant file explorer code:

`[PASTE YOUR CURRENT CODE HERE]`
