use crate::actions;
use gpui_kit::{App, KeyBinding};

/// Helper macro to map modifier keys (`cmd-` on macOS, `ctrl-` on Windows/Linux)
macro_rules! secondary {
    ($shortcut:expr) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $shortcut)
        } else {
            concat!("ctrl-", $shortcut)
        }
    };
}

pub fn bind_keys(cx: &mut App) {
    const GLOBAL_CONTEXT: Option<&str> = None;

    let mut bindings = vec![
        // --- Cross-Platform Global Keybindings ---
        KeyBinding::new("escape", actions::Dismiss, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("n"), actions::FileNew, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("o"), actions::FileOpen, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("r"), actions::FileOpenRecent, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("k"), actions::FolderOpen, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("s"), actions::FileSave, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("shift-s"), actions::FileSaveAs, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("w"), actions::FileClose, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("q"), actions::FileQuit, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("z"), actions::EditUndo, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("shift-z"), actions::EditRedo, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("x"), actions::EditCut, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("c"), actions::EditCopy, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("v"), actions::EditPaste, GLOBAL_CONTEXT),
        // --- Zoom ---
        KeyBinding::new(secondary!("="), actions::ZoomIn, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("+"), actions::ZoomIn, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("-"), actions::ZoomOut, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("0"), actions::ResetZoom, GLOBAL_CONTEXT),
        // --- Ribbon Panel ---
        KeyBinding::new(secondary!("b"), actions::ToggleBold, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("i"), actions::ToggleItalic, GLOBAL_CONTEXT),
        KeyBinding::new(secondary!("u"), actions::ToggleUnderline, GLOBAL_CONTEXT),
    ];

    // --- OS-Specific Conventions ---
    #[cfg(not(target_os = "macos"))]
    bindings.push(
        // Windows and Linux users commonly expect Ctrl+Y for Redo alongside Ctrl+Shift+Z
        KeyBinding::new("ctrl-y", actions::EditRedo, GLOBAL_CONTEXT),
    );

    cx.bind_keys(bindings);
}
