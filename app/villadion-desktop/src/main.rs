//! VILLADION REBORN desktop entry point.
//!
//! Builds the platform dependencies, starts the automation controller (which
//! opens the data folder, logging, capture and hotkeys) and runs the egui UI.

mod app;
mod pages;
mod theme;

use std::sync::Arc;

use anyhow::Context;
use automation_controller::{AutomationController, ControllerDeps};
use eframe::egui::ViewportBuilder;
use hotkey_manager::HotkeyListener;
use input_manager::{AlwaysFocused, FocusValidator, InputBackend};
use platform_windows::{WindowsHotkeyListener, WindowsInputBackend, WindowsScreenSource};
use villadion_core::FrameSource;

fn main() -> anyhow::Result<()> {
    let data_dir = villadion_core::app_data_dir();

    // Screen capture and input use the real Windows implementations there.
    // On other operating systems they return explicit errors so nothing is
    // faked; the UI and all offline features (library, profiles, backups,
    // statistics, log console) stay usable.
    let source: Arc<dyn FrameSource> = Arc::new(WindowsScreenSource::new());
    let backend: Arc<dyn InputBackend> = Arc::new(WindowsInputBackend);

    #[cfg(windows)]
    let hotkey_listener: Arc<dyn HotkeyListener> = Arc::new(WindowsHotkeyListener::new());
    #[cfg(not(windows))]
    let hotkey_listener: Arc<dyn HotkeyListener> = Arc::new(hotkey_manager::LocalListener::new());
    let _ = WindowsHotkeyListener::new;

    let focus: Arc<dyn FocusValidator> = Arc::new(AlwaysFocused);

    let controller = AutomationController::new(ControllerDeps {
        data_dir,
        source,
        backend,
        hotkey_listener,
        focus,
    })
    .map_err(|err| anyhow::anyhow!(err))
    .context("could not start the automation controller")?;
    let controller = Arc::new(controller);

    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1280.0, 840.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("VILLADION Reborn"),
        ..Default::default()
    };

    let ui_controller = controller.clone();
    let result = eframe::run_native(
        "VILLADION Reborn",
        options,
        Box::new(move |cc| Ok(Box::new(app::VilladionApp::new(cc, ui_controller)))),
    );

    controller.shutdown();
    result.map_err(|err| anyhow::anyhow!("UI error: {err}"))?;
    Ok(())
}
