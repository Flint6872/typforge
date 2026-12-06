# TypForge Roadmap

TypForge is an evolving environment for professional typesetting. Our roadmap focuses on bridging the gap between high-performance IDE intelligence and distraction-free document authoring.

## Development Status
> **⚠️ Alpha:** TypForge is in active, experimental development. We are currently building the foundational architecture for a zero-socket, high-performance editor.

---

## 🗺️ The Path Ahead

Since priorities and development realities change, this roadmap is not set in stone. Features that are listed here will not necessarily be implemented and features that will be implemented might be missing here. [^1]: Roadmap adopted from the [The Typst documentation](https://typst.app/docs/roadmap/).

### Core Engine & Architecture
*Goal: Building a high-performance, responsive foundation.*
- [x] **Headless Compilation:** Migrate logic to `typforge-core` for non-blocking builds.
- [x] **Revision Tracking:** Implement revision-based buffer synchronization.
- [ ] **State Machine:** Finalize `EditorMode` for "Portal Edit" transitions.
- [ ] **Typst World:** Optimize `World` trait for zero-latency, in-memory editing.

### IDE Intelligence & Diagnostics
*Goal: Bringing professional, IDE-level tooling to a word processor.*
- [ ] **Centralized Diagnostic System:** Unified engine for Typst, BibTeX, and system errors.
- [ ] **Intelligent Completions:** UI-agnostic suggestions powered by `typastry`.
- [ ] **Grammar & Spellcheck:** Integrate `harper-core` and `spellbook` via background workers.
- [ ] **Signature Help:** In-process function signature mapping.

### User Experience & Advanced Editing
*Goal: Rich, intuitive tools for distraction-free writing.*
- [ ] **Modular Ribbon Component:** Context-aware toolbar for fonts, elements, and layout.
- [ ] **Portal Edit Mode:** Visual isolation and editing for `#include` sections.
- [ ] **BibTeX Management:** Native bibliography manager and automated GUI form re-writers.
- [ ] **WYSIWYG Helpers:** AST-backed parameter mutation and formatting tools.

### Project Ecosystem & Interoperability
*Goal: Seamless integration with the broader Typst ecosystem and mobile platforms.*
- [ ] **`.typz` Project Container:** ZIP-based project portability (Typesetter spec).
- [ ] **Mobile Portability (iOS/Android):** Leverage GPUI’s cross-platform capabilities to bring TypForge to mobile devices, focusing on touch-optimized editor interfaces.
- [ ] **Version History:** Loro-based CRDT for multi-file workspace management.
- [ ] **Review Workflow:** Branching and "Request to Change" review interface.
- [ ] **Export Pipeline:** Expand DOCX/PDF export robustness.

### Stability & Optimization
*Goal: Ensuring TypForge is as reliable as it is fast.*
- [ ] **Stress Testing:** Benchmarking for 1500+ page document handling.
- [ ] **Cross-Platform UX:** Refining window controls and file explorer behavior for Windows/Linux/macOS.
- [ ] **Memory Profiling:** Continuous reduction of RAM usage through zero-copy AST access.
- [ ] **Functional Verification Scripts:** Automated UI/behavioral scripts to verify key interactions (Ribbon actions, Menu state, Preview syncing) remain functional after refactors or feature additons.

---

## 📈 Contributing
TypForge is built in the open. Whether you are a Rust expert or someone passionate about professional writing, we welcome your input:

1. **Start a Discussion:** Visit our [GitHub Discussions](https://github.com/Flint6872/typforge/discussions) to share ideas, ask questions, or propose new features.
2. **Report Issues:** Use our [Issue Tracker](https://github.com/Flint6872/typforge/issues) to report bugs or request "Quality of Life" improvements.
3. **Propose Features:** Review the files in the `/roadmap/features/` directory and share your refinements in the relevant discussion thread.
4. **Submit Pull Requests:** Feel free to submit drafts for any modules—we prioritize iterative improvement over perfection.


*For more details on specific features, refer to the individual documentation files within the `/roadmap/features/` folder.*
