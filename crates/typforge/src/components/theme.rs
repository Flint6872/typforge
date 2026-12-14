use crate::{actions::ChangeTheme, components::menus::setup_menus};
use gpui_kit::{
    App, SharedString,
    component::{Theme, ThemeRegistry},
};
use std::path::PathBuf;

pub fn init(cx: &mut App) {
    // 1. Resolve the themes directory without panicking
    let themes_dir = std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("themes");

    eprintln!(
        "Diagnostic: Checking for themes in {}",
        themes_dir.display()
    );

    match std::fs::read_dir(&themes_dir) {
        Ok(entries) => {
            let files = entries
                .flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                })
                .count();
            eprintln!("Diagnostic: Found {files} .json files in directory");
        }
        Err(err) => {
            eprintln!(
                "Error: Could not read themes directory '{}': {err}",
                themes_dir.display()
            );
        }
    }

    // 2. Register Action Handler
    cx.on_action(|action: &ChangeTheme, cx| {
        // Update persistent settings and global state
        crate::settings::update_theme_setting(action.name.clone(), cx);

        let theme_name: &str = &action.name;

        if let Some(theme) = ThemeRegistry::global(cx).themes().get(theme_name).cloned() {
            Theme::global_mut(cx).apply_config(&theme);
            eprintln!("Theme changed to: {}", action.name);
        } else {
            eprintln!("Error: Could not find theme '{}' in registry", action.name);
        }
    });

    // 3. Start watching
    if let Err(err) = ThemeRegistry::watch_dir(themes_dir, cx, move |cx| {
        eprintln!("Callback: ThemeRegistry on_load triggered!");

        // Refresh the menus whenever themes are reloaded
        setup_menus(cx);

        // Apply the saved theme from settings.json
        apply_settings_theme(cx);
    }) {
        eprintln!("Failed to watch: {err}");
    }

    // Apply the saved default
    apply_settings_theme(cx);
}

pub fn apply_settings_theme(cx: &mut App) {
    let settings = cx.global::<crate::settings::AppSettings>();
    let theme_name: SharedString = settings.theme.clone().into();

    if let Some(theme) = ThemeRegistry::global(cx).themes().get(&theme_name).cloned() {
        Theme::global_mut(cx).apply_config(&theme);
        eprintln!("Applied theme from settings: {theme_name}");
    } else {
        eprintln!("Warning: Theme '{theme_name}' not found in registry");
    }
}
