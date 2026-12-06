> **⚠️ Active Development Status**
> TypForge is currently in active, experimental development and has not yet reached v0.1.0 status. Expect breaking changes and unfinished features as we iterate toward a stable release.

<div align="center">
  <img src="assets/TypForge-logo.png" alt="TypForge Logo" width="500">
</div>


# TypForge
**A lightweight, pure-Rust, offline-first word processor for Typst.**


TypForge is a distraction-free, local-first writing environment built with **GPUI**, the high-performance, GPU-accelerated UI framework developed by the [Zed](https://zed.dev) team.

Built for privacy and speed, TypForge operates entirely on your local machine—no internet connection, cloud dependencies, or mandatory accounts required. TypForge is **Rust all the way down**. By using the same language as the Typst compiler itself, we provide a seamless, high-efficiency experience that feels native to your desktop without the "browser bloat."

## Why Typst? (And Why TypForge?)

If you are curious about [Typst](https://typst.app), you're in the right place. Typst is a modern, refreshing successor to LaTeX and traditional word processors. 

* **No Complex Build Chains:** Unlike LaTeX, which requires massive multi-gigabyte distributions, fragile package managers, and multi-pass compilation scripts, Typst is a single, lightning-fast binary. 
* **Human-Readable Syntax:** No more wrestling with arcane backslash commands. Typst uses clean, intuitive markup that feels as natural as Markdown but packs the punch of a professional typesetting engine.
* **Instant Gratification:** Typst compiles documents in milliseconds, meaning your changes render almost instantly.

**TypForge** takes this incredible engine and wraps it in a desktop application designed for everyone. Our goal is to lower the barrier to entry so writers, researchers, and students can experience professional typesetting without ever needing to touch a terminal.

## The Vision
Our goal is to make Typst accessible to a general audience, bridging the gap between technical power and mainstream accessibility. You shouldn't have to navigate a complex code editor just to create a beautiful document. Should you want to bring in those more advanced features of Typst, the full power of the editor remains available to you. 

### The Foundation
The initial release focuses on a robust "Split-View" writing experience inspired by the clean aesthetic of the Zed editor:
* **Zed-Inspired Interface:** A minimal, focused UI with a fast file explorer and customizable window controls.
* **Dual-Pane Editing:** Raw Typst markup on the left, with an instant live-preview panel on the right.
* **Native Performance:** Leveraging GPUI for GPU-accelerated rendering and a minimal memory footprint.

## Project Structure
TypForge is organized as a Rust workspace consisting of several specialized crates:

- **`typforge`**: The primary entry point and orchestrator. This binary application handles the windowing, menu systems, and overall state management via GPUI.
- **`typst-gpui`**: The rendering engine. It handles the translation of Typst documents into visual elements, rendering them into the preview pane.
- **`typforge-core`**: The brain of the application. This crate holds the `World` implementation, managing document compilation, fonts, and file system resolution.
- **`typASTry`**: An editor intelligence engine built as a high-performance alternative to traditional LSPs. It is GUI-agnostic, designed to provide AST-backed completion and mutation capabilities to any frontend (GPUI, GTK, Python, etc.).

## Why Pure Rust?
Because when your document compiler (Typst) and your user interface framework (GPUI) are both written in native Rust, magic happens:

* **Unmatched Efficiency:** Tiny binary sizes and a fraction of the RAM usage compared to apps running embedded web browsers.
* **A Unified Stack:** A seamless architecture where the UI layer and the document engine speak the exact same language, eliminating serialization overhead.
* **Lightning Performance:** Harnessing Rust's multi-threading capabilities to ensure your typing experience is entirely lag-free.

## Alternatives
If you want to explore other projects in the ecosystem, check these out:
* [Typesetter](https://codeberg.org/haydn/typesetter) (GTK)
* [TypstWriter](https://github.com/Bzero/typstwriter)
* [TypWriter](https://github.com/Ahdeyyy/typwriter)
* [TypStudio](https://github.com/Cubxity/typstudio)
* [InkPond](https://github.com/Lin0u0/InkPond) (Tailored for macOS and iOS)
* [typsteditor](https://github.com/aburousan/typsteditor) (no Windows version)
* [Edist](https://edist.app/) (for macOS)
* and more at https://days-since-last-typst-editor.samake.se/ 

## Visual Showcase

<table>
  <tr>
    <td width="40%">
      <video width="100%" autoplay loop muted playsinline>
        <source src="https://raw.githubusercontent.com/Flint6872/typforge/dev/assets/communication%20media/large-doc.mp4" type="video/mp4">
        Your browser does not support the video tag.
      </video>
    </td>
    <td width="60%" style="vertical-align: top; padding-left: 20px;">
      <b>Large Document</b><br>
      With a 1500+ page document, initial loading takes about 2-3 seconds, with smooth scrolling performance thereafter.
    </td>
  </tr>
  <tr>
    <td width="40%">
      <video width="100%" autoplay loop muted playsinline>
        <source src="https://raw.githubusercontent.com/Flint6872/typforge/dev/assets/communication%20media/packagemanger-diagnosic-preview.mp4" type="video/mp4">
        Your browser does not support the video tag.
      </video>
    </td>
    <td width="60%" style="vertical-align: top; padding-left: 20px;">
      <b>Package Manager & Diagnostics</b><br>
      The Package Manager requires a manual request to fetch the list from the Typst Universe. Diagnostics utilize a Rust-style compiler error format.
    </td>
  </tr>
  <tr>
    <td width="40%">
      <video width="100%" autoplay loop muted playsinline>
        <source src="https://raw.githubusercontent.com/Flint6872/typforge/dev/assets/communication%20media/theme-change.mp4" type="video/mp4">
        Your browser does not support the video tag.
      </video>
    </td>
    <td width="60%" style="vertical-align: top; padding-left: 20px;">
      <b>Theme Change</b><br>
      Themes are sourced from the <a href="https://github.com/longbridge/gpui-kit/tree/main/themes">gpui-kit repository</a> and are fully editable or extensible via JSON.
    </td>
  </tr>
</table>

## How to Contribute
TypForge is in its early, experimental days, and a huge chunk of it is being built using AI-assisted development. We welcome contributions from everyone—whether you are a seasoned Rust engineer or just starting your journey.

* **Break Things & Report Bugs:** Download the code and tell us what crashes by opening a GitHub Issue.
* **Contribute Code:** Pull requests are welcome. Don't worry about perfect code formatting—we'll figure that out together as the project grows!

## License
Licensed under either of
 * Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
 * MIT license ([LICENSE-MIT](LICENSE-MIT))
at your option.
