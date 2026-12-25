//! Draws every state of the window. With `HOME_VAULT_SHOTS` the pictures stay.

use cino_ui::render::{init, render, save, Meta, Variant};
use slint::ComponentHandle;
use std::{path::PathBuf, time::Duration};
use vault_setup::{dress, Lang, Material, SetupState, SetupWindow, Theme};

#[test]
fn every_state_draws() {
    init().unwrap();
    let folder = std::env::var_os("HOME_VAULT_SHOTS").map(PathBuf::from);
    for (name, state, kind) in [
        ("start-porcelain", SetupState::Start, 0),
        ("start-glass", SetupState::Start, 1),
        ("start-paper", SetupState::Start, 2),
        ("start-ink", SetupState::Start, 3),
        ("start-christmas", SetupState::Start, 4),
        ("start-tet", SetupState::Start, 5),
        ("done-porcelain", SetupState::Done, 0),
        ("done-glass", SetupState::Done, 1),
        ("done-paper", SetupState::Done, 2),
        ("done-ink", SetupState::Done, 3),
        ("done-christmas", SetupState::Done, 4),
        ("done-tet", SetupState::Done, 5),
        ("upgrade", SetupState::Upgrade, 0),
        ("failed", SetupState::Failed, 1),
        ("remove", SetupState::Remove, 0),
        ("removed", SetupState::Removed, 2),
    ] {
        for english in [false, true] {
            let variant = Variant {
                dark: english,
                english,
            };
            let ui = SetupWindow::new().unwrap();
            ui.global::<Lang>().set_english(english);
            ui.global::<Theme>().set_dark(english);
            ui.global::<Material>().set_kind(kind);
            ui.set_material(kind);
            ui.set_season(kind >= 4);
            ui.global::<Material>().set_season(kind.max(4));
            ui.set_version("0.1.0".into());
            ui.set_failure("Chưa ghi được tệp. Hãy đóng Home Vault rồi thử lại.".into());
            ui.set_state(state);
            let stage = dress(&ui);
            ui.show().unwrap();
            stage.still();
            render(ui.window(), 760, 500, 1.0, Duration::from_millis(50)).unwrap();
            if let Some(folder) = &folder {
                let meta = Meta::default().with(variant, 760, 500, 1.0);
                save(ui.window(), &folder.join(variant.file_name(name)), &meta).unwrap();
            }
        }
    }
}
