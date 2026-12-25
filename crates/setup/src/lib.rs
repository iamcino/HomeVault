//! The installer of Home Vault: its window, and the programs inside it.

pub mod package;
pub mod scene;
#[cfg(windows)]
pub mod win;

slint::include_modules!();

use scene::Stage;
use slint::ComponentHandle;

/// Sets the font, the materials and the scene. The scene lives as long as what
/// this returns.
#[must_use]
pub fn dress(ui: &SetupWindow) -> Stage {
    cino_ui::bind_materials!(ui.global::<Material>());
    ui.global::<Theme>().set_font("Be Vietnam Pro".into());
    Stage::new(ui)
}
