#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use crate::{
    components::{menus::setup_menus, theme},
    editor::init_editor_languages,
    key_bindings::bind_keys,
    settings::load_settings,
};
use anyhow::Result;
use gpui_kit::{
    App, AppContext, AssetSource, Bounds, QuitMode, SharedString, TaskExt, TitlebarOptions, Window,
    WindowBounds, WindowDecorations, WindowKind, WindowOptions, assets::Assets, component::Root,
    point, px, size,
};
use parking_lot::Mutex;
use std::sync::Arc;
pub use typforge_core::ProjectWorld as GpuiWorld;

mod actions;
mod components;
pub mod editor;
mod key_bindings;
pub mod package_manager;
mod panels;
mod print;
mod ribbon;
mod settings;

mod workspace;
use workspace::TypstNoteView;

fn main() -> Result<()> {
    // if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
    //     embed_resource::compile("assets/windows/resources.rc", embed_resource::NONE)
    //         .manifest_optional()
    //         .unwrap();
    // }
    // BAKE OPTION 1: Force XWayland/X11 backend on Linux to get native title bars
    #[cfg(target_os = "linux")]
    {
        if std::env::var("WAYLAND_DISPLAY").is_ok() && std::env::var("TYPFORGE_X11_FORCED").is_err()
        {
            if let Ok(current_exe) = std::env::current_exe() {
                let status = std::process::Command::new(current_exe)
                    .args(std::env::args().skip(1))
                    .env_remove("WAYLAND_DISPLAY")
                    .env("TYPFORGE_X11_FORCED", "1")
                    .status();

                if let Ok(code) = status {
                    std::process::exit(code.code().unwrap_or(0));
                }
            }
        }
    }

    gpui_kit::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .with_assets(TypForgeAssets)
        .run(|cx: &mut App| {
            // The closure receives &mut AppContext
            // Initialize GPUI components that might require a specific context setup
            //
            // cx.with_assets_directory(typforge::app::DEFAULT_ASSETS_DIRECTORY);
            // cx.run_migrations();
            cx.on_action(|_: &crate::actions::FileQuit, cx: &mut App| {
                cx.quit();
            });

            gpui_kit::component::init(cx);
            load_settings(cx);
            bind_keys(cx);
            theme::init(cx);
            theme::apply_settings_theme(cx);
            init_editor_languages(cx);

            #[cfg(target_os = "windows")]
            cx.set_global(crate::components::menus::MenuState {
                has_active_file: true,
            });

            #[cfg(not(target_os = "windows"))]
            cx.set_global(crate::components::menus::MenuState {
                has_active_file: false,
            });

            setup_menus(cx);

            #[cfg(not(target_os = "macos"))]
            if let Some(menus) = cx.get_menus() {
                gpui_kit::component::global_state::GlobalState::global_mut(cx).set_app_menus(menus);
            }

            // Theme::change(ThemeMode::Dark, None, cx);
            cx.set_global(typst_gpui::GpuiRegisteredFonts(
                std::collections::HashSet::new(),
            ));

            let fonts = Arc::new(load_fonts(cx));
            let mut world = GpuiWorld::new(fonts);
            world.set_source(String::new()); // Initialize empty source

            let shared_world = Arc::new(Mutex::new(world));
            let initial_bounds = Bounds::centered(None, size(px(1280.0), px(600.0)), cx);

            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(initial_bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("TypForge".into()),

                        // macOS: Makes the titlebar area transparent so your UI draws behind it
                        appears_transparent: cfg!(target_os = "macos"),

                        // macOS: Insets the red/yellow/green buttons
                        traffic_light_position: if cfg!(target_os = "macos") {
                            Some(point(px(16.0), px(16.0)))
                        } else {
                            None
                        },
                    }),
                    // Linux: Request native window borders
                    window_decorations: if cfg!(target_os = "linux") {
                        Some(WindowDecorations::Server)
                    } else {
                        None // Let macOS/Windows use their defaults
                    },
                    focus: true,
                    show: true,
                    kind: WindowKind::Normal,
                    is_resizable: true,
                    is_movable: true,
                    ..Default::default()
                },
                |window: &mut Window, cx: &mut App| {
                    let typst_note_view = cx.new(|cx| TypstNoteView::new(window, shared_world, cx));
                    cx.new(|cx| Root::new(typst_note_view, window, cx))
                },
            )
            .detach_and_log_err(cx);

            cx.activate(true);
        });
    Ok(())
}

fn load_fonts(cx: &mut App) -> typst_kit::fonts::FontStore {
    let mut store = typst_kit::fonts::FontStore::new();

    // 1. Populate the store with both system and embedded fonts
    store.extend(typst_kit::fonts::system());
    store.extend(typst_kit::fonts::embedded());

    let preferred_families = [
        "New Computer Modern Math",
        "Libertinus Serif",
        "Segoe UI",
        "Inter",
        "Source Code Pro",
        "Noto Sans CJK JP",
    ];

    for family_name in preferred_families {
        // 2. Select the font from the book (store.book() dereferences to FontBook)
        if let Some(font_id) = store
            .book()
            .select(family_name, typst::text::FontVariant::default())
        {
            // 3. Retrieve and load the actual font data from the store
            if let Some(font) = store.font(font_id) {
                println!("DEBUG: Found and loaded UI font: {}", family_name);
                let data = font.data().to_vec();

                // Add each found font to GPUI immediately
                let _ = cx
                    .text_system()
                    .add_fonts(vec![std::borrow::Cow::Owned(data)]);
            }
        }
    }

    store
}

struct TypForgeAssets;

impl AssetSource for TypForgeAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons_file/bilio.svg" => Some(include_bytes!("../../../assets/icons_file/bilio.svg")),
            "icons_file/csv.svg" => Some(include_bytes!("../../../assets/icons_file/csv.svg")),
            "icons_file/image.svg" => Some(include_bytes!("../../../assets/icons_file/image.svg")),
            "icons_file/pdf.svg" => Some(include_bytes!("../../../assets/icons_file/pdf.svg")),
            "icons_file/typst.svg" => Some(include_bytes!("../../../assets/icons_file/typst.svg")),
            "icons_file/xlsx.svg" => Some(include_bytes!("../../../assets/icons_file/xlsx.svg")),
            _ => None,
        };

        if let Some(data) = bytes {
            return Ok(Some(std::borrow::Cow::Borrowed(data)));
        }

        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Assets.list(path)
    }
}
