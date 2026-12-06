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
- [ ] **Grammar & Spellcheck:** Integrate spelling and gramer 
  - [ ] `harper-core` and `spellbook` via background workers.
  - [ ] **Signature Help:** In-process function signature mapping.

### User Experience & Advanced Editing
*Goal: Rich, intuitive tools for distraction-free writing.*
- [ ] **Modular Ribbon Component:** Context-aware toolbar for fonts, elements, and layout.
- [ ] **Portal Edit Mode:** Visual isolation and editing for `#include` sections.
- [ ] **BibTeX Management:** Native bibliography manager and automated GUI form re-writers.
- [ ] **WYSIWYG Helpers:** AST-backed parameter mutation and formatting tools.
- [ ] **Panel Management:** Add "View" menu controls to toggle dock panel visibility.

### Project Ecosystem & Interoperability
*Goal: Seamless integration with the broader Typst ecosystem.*
- [ ] **`.typz` Project Container:** ZIP-based project portability (Typesetter spec).
- [ ] **Word (.docx) Export:** Direct translation of Typst document frames to Word format.
- [ ] **Mobile Portability:** GPUI-based iOS/Android support with touch-optimized interfaces.

### Version Control & Collaboration
*Goal: Providing powerful tools to track, branch, and share your writing.*
- [ ] **Git Integration:** Native repository management using `gitoxide` for standard version control and remote synchronization.
- [ ] **Local Version History:** Use Loro-based CRDTs to provide granular, non-destructive history and local "Draft" branching for your projects.
- [ ] **Review Workflow:** Build a "Request to Change" interface that computes diffs across branches, allowing reviewers to curate updates before merging into `main`.
- [ ] **Real-time Collaboration:** (Future) Extend Loro/CRDT capabilities to support seamless, multi-user simultaneous editing.

### Stability & Optimization
*Goal: Ensuring TypForge is as reliable as it is fast.*
- [ ] **Functional Verification Scripts:** Automated UI/behavioral scripts to catch regressions.
- [ ] **Windows Menu Support:** Fix UI staleness in Win32 menu state via explicit redrawing.
- [ ] **File System UX:** Implement drag-and-drop and right-click actions in the `FilePanel`.
- [ ] **Stress Testing:** Benchmarking for 1500+ page document handling.
- [ ] **Memory Profiling:** Continuous reduction of RAM usage through zero-copy AST access.

---

## 📈 Contributing
TypForge is built in the open. Whether you are a Rust expert or someone passionate about professional writing, we welcome your input:

1. **Start a Discussion:** Visit our [GitHub Discussions](https://github.com/Flint6872/typforge/discussions) to share ideas, ask questions, or propose new features.
2. **Report Issues:** Use our [Issue Tracker](https://github.com/Flint6872/typforge/issues) to report bugs or request "Quality of Life" improvements.
3. **Propose Features:** Review the files in the `/roadmap/features/` directory and share your refinements in the relevant discussion thread.
4. **Submit Pull Requests:** Feel free to submit drafts for any modules—we prioritize iterative improvement over perfection.


*For more details on specific features, refer to the individual documentation files within the `/roadmap/features/` folder.*
