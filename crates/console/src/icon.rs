//! The app's icon: four rounded squares, the four slots of the evidence
//! contract, all filled. Drawn from code so the window icon and the Windows
//! `.ico` (built in `build.rs` from the same function) cannot differ.

include!("icon_pixels.rs");

/// The window/taskbar icon.
pub fn window_icon() -> egui::IconData {
    let size = 256;
    egui::IconData {
        rgba: rgba(size),
        width: size,
        height: size,
    }
}
