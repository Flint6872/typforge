use crate::actions;
use gpui_kit::{App, KeyBinding};
use parking_lot::Mutex;
use std::{collections::HashSet, sync::OnceLock};

pub(crate) fn static_keys(keys: &str) -> &'static str {
    static INTERNED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut set = INTERNED.get_or_init(Mutex::default).lock();

    if let Some(&existing) = set.get(keys) {
        return existing;
    }

    let leaked: &'static str = Box::leak(keys.to_owned().into_boxed_str());
    set.insert(leaked);
    leaked
}

fn primary_mod() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    }
}

fn secondary(key: &str) -> &'static str {
    static_keys(&format!("{}-{key}", primary_mod()))
}

pub fn bind_keys(cx: &mut App) {
    const GLOBAL_CONTEXT: Option<&str> = None;

    let mut bindings = vec![
        // --- Cross-Platform Global Keybindings ---
        KeyBinding::new("escape", actions::Dismiss, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("n"), actions::FileNew, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("o"), actions::FileOpen, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("r"), actions::FileOpenRecent, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("k"), actions::FolderOpen, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("s"), actions::FileSave, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("shift-s"), actions::FileSaveAs, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("w"), actions::FileClose, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("q"), actions::FileQuit, GLOBAL_CONTEXT),
        //KeyBinding::new(secondary("a"), actions::EditSelectAll, GLOBAL_CONTEXT), // <-- added (if defined in actions)
        KeyBinding::new(secondary("z"), actions::EditUndo, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("shift-z"), actions::EditRedo, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("x"), actions::EditCut, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("c"), actions::EditCopy, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("v"), actions::EditPaste, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("p"), actions::FilePrint, GLOBAL_CONTEXT),
        //KeyBinding::new(secondary("f"), actions::Find, GLOBAL_CONTEXT), // <-- added (if defined in actions)
        // --- Zoom ---
        KeyBinding::new(secondary("="), actions::ZoomIn, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("+"), actions::ZoomIn, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("-"), actions::ZoomOut, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("0"), actions::ResetZoom, GLOBAL_CONTEXT),
        // --- Ribbon Panel ---
        KeyBinding::new(secondary("b"), actions::ToggleBold, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("i"), actions::ToggleItalic, GLOBAL_CONTEXT),
        KeyBinding::new(secondary("u"), actions::ToggleUnderline, GLOBAL_CONTEXT),
    ];

    const FILES_CONTEXT: Option<&str> = Some("FilesPanel");
    bindings.extend([
        KeyBinding::new(secondary("n"), actions::FilesNewFile, FILES_CONTEXT),
        KeyBinding::new("alt-n", actions::FilesNewFolder, FILES_CONTEXT),
        KeyBinding::new("f2", actions::FilesRename, FILES_CONTEXT),
        KeyBinding::new("delete", actions::FilesTrash, FILES_CONTEXT),
        KeyBinding::new(secondary("delete"), actions::FilesDelete, FILES_CONTEXT),
    ]);

    // --- OS-Specific Conventions ---
    #[cfg(not(target_os = "macos"))]
    {
        // Windows and Linux users commonly expect Ctrl+Y for Redo alongside Ctrl+Shift+Z
        bindings.push(KeyBinding::new("ctrl-y", actions::EditRedo, GLOBAL_CONTEXT));
        bindings.push(KeyBinding::new("alt-f4", actions::FileQuit, GLOBAL_CONTEXT)); // <-- added
    }

    cx.bind_keys(bindings);
}
