//! Between the window and the rest of the app.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use vault_api::{Change, Proof};
use vault_client::Address;
use vault_core::{
    generator::Options,
    item::{Card, Rule},
    strength::Strength,
};
use vault_town::House;

use crate::{
    desk::{
        self, library::CLASSIC, Cmd, Offered as Offer, Sharing as How, Text, Update, View, Where,
    },
    paint,
};

slint::include_modules!();

/// Whether the app runs only because Windows asked for a passkey. People have
/// not opened its window themselves.
pub static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// In the order that the form offers them.
const RULES: [Rule; 5] = [Rule::Site, Rule::Host, Rule::Path, Rule::Exact, Rule::Never];

/// Shows the window. Its first picture is painted while it is still hidden,
/// and Windows may throw that one away on some graphics cards. Then there
/// would be a window with nothing in it, so it is painted again.
pub fn appear(ui: &AppWindow) -> Result<(), slint::PlatformError> {
    ui.show()?;
    for wait in [50, 250, 1000] {
        let window = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(wait), move || {
            if let Some(ui) = window.upgrade() {
                ui.window().request_redraw();
            }
        });
    }
    Ok(())
}

pub fn front(ui: &AppWindow) {
    let shown = appear(ui);
    #[cfg(windows)]
    if shown.is_err() {
        crate::windows::draw_without_card();
    }
    // Elsewhere trouble with the screen shows itself.
    drop(shown);
    cino_ui::window::bring_to_front(ui.window());
}

/// Turns what people do in the window into commands.
pub fn connect(ui: &AppWindow, send: impl Fn(Cmd) + Clone + 'static) {
    let state = ui.global::<State>();
    paint::bind(&ui.global::<Town>());
    state.on_codes_in(|text| vault_core::recovery::find(&text).len() as i32);
    state.on_strength_of(|password| match password.is_empty() {
        true => -1,
        false => Strength::of(&password) as i32,
    });
    macro_rules! on {
        ($name:ident, |$($arg:ident),*| $cmd:expr) => {{
            let send = send.clone();
            state.$name(move |$($arg),*| send($cmd));
        }};
        ($name:ident, || $cmd:expr) => {
            on!($name, | | $cmd)
        };
    }
    on!(on_login, |server, name, password| Cmd::Login {
        server: server.into(),
        name: name.into(),
        password: password.into(),
    });
    on!(on_register, |server, invite, name, password, again| {
        Cmd::Register {
            server: server.into(),
            invite: invite.into(),
            name: name.into(),
            password: password.into(),
            again: again.into(),
        }
    });
    on!(on_create, |password, again| Cmd::Create {
        password: password.into(),
        again: again.into(),
    });
    on!(on_open_here, |password| Cmd::OpenHere(password.into()));
    on!(on_recover, |code, password, again| Cmd::Recover {
        code: code.into(),
        password: password.into(),
        again: again.into(),
    });
    on!(on_ask_reset, |server, name| Cmd::AskReset {
        server: server.into(),
        name: name.into(),
    });
    on!(on_reset, |server, reset, code, password, again| {
        Cmd::Reset {
            server: server.into(),
            reset: reset.into(),
            code: code.into(),
            password: password.into(),
            again: again.into(),
        }
    });
    on!(on_send_login_code, || Cmd::SendLoginCode);
    on!(on_finish_login, |way, code| {
        let code = code.into();
        Cmd::FinishLogin(match way {
            LoginWay::App => Proof::Totp { code },
            LoginWay::Mail => Proof::Mail { code },
            LoginWay::Backup => Proof::Backup { code },
        })
    });
    on!(on_login_with_passkey, || Cmd::LoginWithPasskey);
    on!(on_leave_browser, || Cmd::LeaveBrowser);
    on!(on_leave_login, || Cmd::LeaveLogin);
    on!(on_new_totp, || Cmd::NewTotp);
    on!(on_change_second, |step, text, password| {
        change_second(step, text.into(), password.into())
    });
    on!(on_change_password, |old, password, again| {
        Cmd::ChangePassword {
            old: old.into(),
            password: password.into(),
            again: again.into(),
        }
    });
    on!(on_log_out_device, |id| Cmd::LogOutDevice(id.into()));
    on!(on_add_phone, || Cmd::AddPhone);
    on!(on_leave_phone, || Cmd::LeavePhone);
    on!(on_remove_phone, |id| Cmd::RemovePhone(id.into()));
    on!(on_set_mail, |email| Cmd::SetMail(email.into()));
    on!(on_confirm_mail, |code| Cmd::ConfirmMail(code.into()));
    on!(on_backup, || Cmd::Backup);
    on!(on_restore, || Cmd::Restore);
    on!(on_read_file, || Cmd::ReadFile);
    on!(on_bring, || Cmd::Bring);
    on!(on_leave_file, |delete| Cmd::LeaveFile { delete });
    on!(on_export, |password| Cmd::Export(password.into()));
    let (window, tidy) = (ui.as_weak(), send.clone());
    state.on_tidy(move |what, keep| {
        let Some(ui) = window.upgrade() else { return };
        let english = ui.global::<Lang>().get_english();
        let keep = keep.into();
        tidy(Cmd::Tidy(match what {
            Tidy::Open => desk::Tidy::Open,
            Tidy::Close => desk::Tidy::Close,
            Tidy::Reveal => desk::Tidy::Reveal,
            Tidy::Merge => desk::Tidy::Merge { keep, english },
            Tidy::MergeAll => desk::Tidy::MergeAll { english },
            Tidy::Keep => desk::Tidy::Keep(keep),
            Tidy::Apart => desk::Tidy::Apart,
            Tidy::Later => desk::Tidy::Later,
            Tidy::Undo => desk::Tidy::Undo,
        }))
    });
    on!(on_connect_cloud, |id| Cmd::ConnectCloud(id.into()));
    on!(on_disconnect_cloud, || Cmd::DisconnectCloud);
    on!(on_sync_now, || Cmd::SyncNow);
    on!(on_join_cloud, |id| Cmd::JoinCloud(id.into()));
    on!(on_leave_cloud, || Cmd::LeaveCloud);
    on!(on_open_cloud, |password| Cmd::OpenCloud(password.into()));
    on!(on_unlock, |password| Cmd::Unlock(password.into()));
    on!(on_unlock_with_hello, || Cmd::UnlockWithHello);
    on!(on_set_hello, |on| Cmd::SetHello(on));
    on!(on_fetch_logos, |on| Cmd::FetchLogos(on));
    on!(on_stay_open, |on, password| Cmd::StayOpen {
        on,
        password: password.into(),
    });
    on!(on_show_cabinet, |on| Cmd::ShowCabinet(on));
    on!(on_set_tray, |on| Cmd::SetTray(on));
    on!(on_set_start, |on| Cmd::SetStart(on));
    on!(on_hide_screen, |on| Cmd::HideScreen(on));
    on!(on_lock_along, |on| Cmd::LockWithComputer(on));
    on!(on_check_leaks, |on| Cmd::CheckLeaks(on));
    on!(on_check_newer, |on| Cmd::CheckNewer(on));
    on!(on_open_newer, || Cmd::OpenNewer);
    on!(on_newer_page, || Cmd::NewerPage);
    on!(on_pin_settings, || Cmd::PinSettings);
    on!(on_offer_passkeys, |on| Cmd::OfferPasskeys(on));
    on!(on_passkey_settings, || Cmd::PasskeySettings);
    on!(on_use_passkey, |id, password| Cmd::UsePasskey {
        id: id.into(),
        password: password.into(),
    });
    on!(on_refuse_passkey, || Cmd::RefusePasskey(None));
    on!(on_lock, || Cmd::Lock);
    on!(on_logout, || Cmd::Logout);
    on!(on_set_lock_after, |minutes| Cmd::LockAfter(
        minutes.max(0) as u32
    ));
    on!(on_touch, || Cmd::Touch);
    on!(on_refresh, || Cmd::Refresh);
    on!(on_search, |query| Cmd::Search(query.into()));
    on!(on_step, |by| Cmd::Step(by));
    on!(on_leap, |down, columns| Cmd::Leap(
        down,
        columns.max(1) as usize
    ));
    on!(on_group, |on| Cmd::Group(on));
    on!(on_new_password, || Cmd::NewPassword);
    on!(on_select, |id| Cmd::Select(id.into()));
    on!(on_copy, |key| Cmd::Copy(key.into()));
    on!(on_copy_text, |text| Cmd::CopyText(text.into()));
    on!(on_reveal, |key| Cmd::Reveal(key.into()));
    on!(on_edit, |new| Cmd::Edit { new });
    on!(on_edit_value, |key| Cmd::EditValue(key.into()));
    on!(on_set_value, |key, value| Cmd::SetValue {
        key: key.into(),
        value: value.into(),
    });
    on!(on_add_hidden, |name, value| Cmd::AddHidden {
        name: name.into(),
        value: value.into(),
    });
    on!(on_use_code, |at| Cmd::UseCode(at.max(0) as usize));
    on!(on_open_site, || Cmd::OpenSite);
    on!(on_go, |place, id| Cmd::Go(match place.as_str() {
        "street" => Where::Street(id.parse().ok()),
        "leaked" => Where::Leaked,
        "agent" => id.parse().map_or(Where::Everywhere, Where::Agent),
        _ => Where::Everywhere,
    }));
    on!(on_add_street, |name| Cmd::AddStreet(name.into()));
    on!(on_rename_street, |id, name| Cmd::RenameStreet {
        id: id.into(),
        name: name.into(),
    });
    on!(on_remove_street, |id| Cmd::RemoveStreet(id.into()));
    let (window, move_to) = (ui.as_weak(), send.clone());
    state.on_move_to(move |item, street| {
        let Some(ui) = window.upgrade() else { return };
        let streets = ui.global::<Town>().get_streets();
        let street = streets.row_data(street.max(0) as usize);
        move_to(Cmd::MoveTo {
            item: item.into(),
            // After the last one comes no street at all.
            street: street.map(|one| one.id.into()).unwrap_or_default(),
        });
    });
    on!(on_take_back, |agent, item| Cmd::TakeBack {
        agent: agent.into(),
        item: item.into(),
    });
    on!(on_take_all_back, |agent| Cmd::TakeAllBack(agent.into()));
    on!(on_generate, || Cmd::Generate(None));
    on!(on_make, |new| Cmd::Generate(Some(Options {
        length: new.length.clamp(4, 128) as usize,
        upper: new.upper,
        digits: new.digits,
        symbols: new.symbols,
        easy: new.easy,
        ..Options::default()
    })));
    on!(on_untrash, |id| Cmd::Untrash(id.into()));
    on!(on_delete_for_good, |id| Cmd::DeleteForGood(id.into()));
    let window = ui.as_weak();
    state.on_add_address(move || {
        let Some(ui) = window.upgrade() else { return };
        let addresses = ui.global::<State>().get_addresses();
        if let Some(rows) = addresses.as_any().downcast_ref::<VecModel<AddressRow>>() {
            rows.push(AddressRow::default());
        }
    });
    let window = ui.as_weak();
    let addresses = move || {
        let ui = window.upgrade();
        let rows = ui.map(|ui| ui.global::<State>().get_addresses());
        let rows = rows.iter().flat_map(|rows| rows.iter());
        rows.map(|row| Address {
            url: row.url.into(),
            rule: RULES.get(row.rule as usize).copied().unwrap_or_default(),
        })
        .collect()
    };
    let save = send.clone();
    state.on_save(move |draft| {
        save(Cmd::Save(Box::new(vault_client::Draft {
            id: draft.id.into(),
            login: draft.login,
            card: draft.card.then(|| Card {
                holder: draft.holder.into(),
                number: String::from(draft.number).into(),
                expiry_month: draft.month.into(),
                expiry_year: draft.year.into(),
                code: String::from(draft.code).into(),
            }),
            name: draft.name.into(),
            username: draft.username.into(),
            password: draft.password.into(),
            totp: draft.totp.into(),
            addresses: addresses(),
            notes: draft.notes.into(),
            own: None,
        })))
    });
    on!(on_delete, || Cmd::Delete);
    on!(on_share, |agent, how, browser| Cmd::Share {
        agent: agent.into(),
        how: match how {
            Sharing::No => How::No,
            Sharing::Ask => How::Ask,
            Sharing::Auto => How::Auto,
        },
        browser,
    });
    on!(on_stop_post, || Cmd::StopPost);
    on!(on_add_agent, |name, way| Cmd::AddAgent {
        name: name.into(),
        way: match way {
            Way::Here => desk::Way::Here,
            Way::Elsewhere => desk::Way::Elsewhere,
            Way::Folder => desk::Way::Folder,
        },
    });
    on!(on_set_gate, |on| Cmd::SetGate(on));
    on!(on_gate_page, || Cmd::GatePage);
    on!(on_remove_agent, |id| Cmd::RemoveAgent(id.into()));
    on!(on_connect_app, |id| Cmd::Connect(id.into()));
    on!(on_disconnect_app, |id| Cmd::Disconnect(id.into()));
    on!(on_find_apps, || Cmd::FindApps);
    on!(on_answer, |request, reply, password| Cmd::Answer {
        request: request.into(),
        reply: reply.into(),
        password: password.into(),
    });
    on!(on_pair_browser, |password| Cmd::PairBrowser(
        password.into()
    ));
    on!(on_forget_browser, |id| Cmd::ForgetBrowser(id.into()));
    on!(on_stop, |agent, item| Cmd::Stop {
        agent: agent.into(),
        item: item.into(),
    });
}

pub fn update(ui: &AppWindow, updates: Vec<Update>) {
    let state = ui.global::<State>();
    let english = ui.global::<Lang>().get_english();
    let say = |text: Text| match english {
        true => text.1,
        false => text.0,
    };
    for update in updates {
        match update {
            Update::All(view) => {
                state.set_busy(false);
                show(&state, &ui.global::<Town>(), *view);
            }
            Update::Leave => drop(slint::quit_event_loop()),
            Update::Code(code) => show_code(&state, Some(code)),
            Update::Form(draft) => {
                state.set_made(false);
                state.set_error("".into());
                let card = draft.card.clone().unwrap_or_default();
                state.set_draft(Draft {
                    id: draft.id.into(),
                    login: draft.login,
                    card: draft.card.is_some(),
                    holder: card.holder.into(),
                    number: card.number.as_str().into(),
                    month: card.expiry_month.into(),
                    year: card.expiry_year.into(),
                    code: card.code.as_str().into(),
                    name: draft.name.into(),
                    username: draft.username.into(),
                    password: draft.password.into(),
                    totp: draft.totp.into(),
                    notes: draft.notes.into(),
                });
                let mut rows = rows(draft.addresses, |one| AddressRow {
                    url: one.url.into(),
                    rule: RULES.iter().position(|rule| *rule == one.rule).unwrap_or(0) as i32,
                });
                if rows.is_empty() {
                    rows.push(AddressRow::default());
                }
                state.set_addresses(ModelRc::new(VecModel::from(rows)));
                state.set_form_open(true);
            }
            Update::Password(password) if !state.get_form_open() => {
                state.set_editing_text(password.into());
                state.set_made(true);
            }
            Update::Value(key, value) => {
                state.set_made(false);
                state.set_error("".into());
                state.set_editing_text(value.into());
                state.set_editing(key.into());
            }
            Update::Said(text) => {
                state.set_error("".into());
                state.set_toast(say(text).into());
                state.set_toast_shown(true);
            }
            Update::Password(password) => {
                let mut draft = state.get_draft();
                draft.password = password.into();
                state.set_made(true);
                state.set_draft(draft);
            }
            Update::Recovery(code) => state.set_recovery(code.into()),
            Update::Ticket { agent, ticket } => {
                state.set_ticket_agent(agent.into());
                state.set_ticket(ticket.into());
            }
            Update::Letter {
                agent,
                server,
                code,
                file,
            } => {
                state.set_letter_file(file.into());
                state.set_letter_agent(agent.into());
                state.set_letter_server(server.into());
                state.set_letter_code(code.into());
            }
            Update::Pairing(code) => state.set_pairing(code.into()),
            Update::Totp { secret, qr } => {
                // In groups, for typing it.
                let letters: Vec<char> = secret.chars().collect();
                let groups: Vec<String> = letters
                    .chunks(4)
                    .map(|four| four.iter().collect())
                    .collect();
                state.set_totp_secret(groups.join(" ").into());
                state.set_totp_qr(picture(&qr));
            }
            Update::Phone(qr) => {
                state.set_error("".into());
                state.set_has_phone_code(!qr.is_empty());
                state.set_phone_qr(picture(&qr));
            }
            Update::BackupCodes(codes) => state.set_backup_codes(codes.join("\n").into()),
            Update::Mailed => state.set_mailed(true),
            Update::Front => {
                BACKGROUND.store(false, Ordering::Relaxed);
                front(ui);
            }
            Update::Asked => front(ui),
            Update::Back => match BACKGROUND.load(Ordering::Relaxed) {
                true => drop(ui.hide()),
                false => ui.window().set_minimized(true),
            },
            Update::Done(text) => {
                state.set_error("".into());
                state.set_form_open(false);
                state.set_mail_open(false);
                state.set_exporting(false);
                state.set_changing(StepChange::None);
                state.set_totp_secret("".into());
                state.set_totp_qr(Image::default());
                // What was typed must not stay behind in the closed form.
                state.set_editing("".into());
                state.set_editing_text("".into());
                state.set_draft(Draft::default());
                state.set_addresses(ModelRc::default());
                state.set_toast(say(text).into());
                state.set_toast_shown(true);
            }
            Update::Failed(text) => state.set_error(say(text).into()),
        }
    }
}

fn change_second(step: StepChange, text: String, password: String) -> Cmd {
    let change = match step {
        StepChange::AddTotp => {
            return Cmd::SetTotp {
                code: text,
                password,
            }
        }
        StepChange::AddPasskey => {
            return Cmd::AddPasskey {
                name: text,
                password,
            }
        }
        StepChange::RemoveTotp => Change::RemoveTotp,
        StepChange::AddMail => Change::SetMail { on: true },
        StepChange::RemoveMail => Change::SetMail { on: false },
        StepChange::RemovePasskey => Change::RemovePasskey { id: text },
        StepChange::NewCodes
        | StepChange::NewPassword
        | StepChange::StayOpen
        | StepChange::None => Change::NewBackupCodes,
    };
    Cmd::ChangeSecond { change, password }
}

/// A QR code, with the white edge that cameras need.
fn picture(qr: &[Vec<bool>]) -> Image {
    const EDGE: usize = 4;
    let side = qr.len() + 2 * EDGE;
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(side as u32, side as u32);
    let white = Rgb8Pixel::new(255, 255, 255);
    let dark = |x: usize, y: usize| {
        let row = y.checked_sub(EDGE).and_then(|y| qr.get(y));
        row.and_then(|row| row.get(x.checked_sub(EDGE)?)).copied()
    };
    for (at, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let is_dark = dark(at % side, at / side).unwrap_or_default();
        *pixel = if is_dark {
            Rgb8Pixel::new(0, 0, 0)
        } else {
            white
        };
    }
    Image::from_rgb8(pixels)
}

fn show(state: &State, town: &Town, view: View) {
    let stage = match view.stage {
        desk::Stage::LoggedOut => Stage::LoggedOut,
        desk::Stage::Locked => Stage::Locked,
        desk::Stage::Open => Stage::Open,
    };
    if stage != state.get_stage() {
        state.set_addresses(ModelRc::default());
        state.set_error("".into());
        state.set_draft(Draft::default());
        state.set_pairing("".into());
    }
    state.set_here(stage != Stage::LoggedOut && view.server.is_empty());
    state.set_has_here(view.has_here);
    state.set_signing_in(view.signing_in);
    state.set_found(view.found.into());
    set(
        &state.get_clouds(),
        |new| state.set_clouds(new),
        rows(view.clouds, |one| CloudRow {
            id: one.id.into(),
            title: one.title.into(),
            linked: one.linked,
            about: words(one.about),
            ended: one.ended,
        }),
    );
    state.set_server(view.server.into());
    state.set_account(view.account.into());
    state.set_in_browser(view.in_browser);
    state.set_second(view.login.is_some());
    let login = view.login.unwrap_or_default();
    state.set_login_app(login.totp);
    state.set_login_mail(login.mail.into());
    state.set_login_backup(login.backup);
    state.set_login_passkey(login.passkey);
    state.set_knows_second(view.second.is_some());
    if let Some(second) = view.second {
        state.set_can_passkey(second.can_passkey);
        state.set_has_totp(second.settings.totp);
        state.set_has_mail_code(second.settings.mail);
        state.set_backup_left(second.settings.backup_left as i32);
        set(
            &state.get_step_passkeys(),
            |new| state.set_step_passkeys(new),
            rows(second.settings.passkeys, |one| BrowserRow {
                id: one.id.into(),
                name: one.name.into(),
            }),
        );
    }
    let device = |one: desk::DeviceRow| DeviceRow {
        id: one.id.into(),
        name: one.name.into(),
        about: words(one.about),
        current: one.current,
    };
    set(
        &state.get_devices(),
        |new| state.set_devices(new),
        rows(view.devices, device),
    );
    state.set_can_phone(view.phones.is_some());
    set(
        &state.get_phones(),
        |new| state.set_phones(new),
        rows(view.phones.unwrap_or_default(), device),
    );
    state.set_knows_mail(view.mail.is_some());
    let mail = view.mail.unwrap_or_default();
    state.set_can_mail(mail.on);
    state.set_mail(mail.email.unwrap_or_default().into());
    state.set_cabinet(view.cabinet);
    state.set_tray(view.tray);
    state.set_can_stay(view.stays.is_some());
    state.set_stays(view.stays.unwrap_or_default());
    state.set_can_start(view.starts.is_some());
    state.set_starts(view.starts.unwrap_or_default());
    state.set_can_lock_along(view.locks_along.is_some());
    state.set_locks_along(view.locks_along.unwrap_or_default());
    state.set_is_away(view.away.is_some());
    state.set_away(words(view.away.unwrap_or_default()));
    state.set_can_hide(view.hides.is_some());
    state.set_hides(view.hides.unwrap_or_default());
    state.set_lock_after(view.lock_after as i32);
    state.set_gate(match view.gate.state {
        desk::GateState::Unused => GateState::Unused,
        desk::GateState::Closed => GateState::Closed,
        desk::GateState::Looking => GateState::Looking,
        desk::GateState::Missing => GateState::Missing,
        desk::GateState::Off => GateState::Off,
        desk::GateState::Allow => GateState::Allow,
        desk::GateState::Open => GateState::Open,
        desk::GateState::Busy => GateState::Busy,
        desk::GateState::Failed => GateState::Failed,
    });
    state.set_gate_address(view.gate.address.into());
    state.set_post_folder(view.post.folder.into());
    state.set_post_why(words(view.post.why));
    state.set_gate_why(view.gate.why.into());
    state.set_newer(NewerRow {
        on: view.newer.on,
        version: view.newer.version.into(),
        able: view.newer.able,
        ready: view.newer.ready,
        going: view.newer.going,
        part: view.newer.part as i32,
        why: words(view.newer.why),
        current: env!("CARGO_PKG_VERSION").into(),
    });
    state.set_leaks(LeaksRow {
        on: view.leaks.on,
        checked: view.leaks.checked as i32,
        found: view.leaks.found as i32,
        busy: view.leaks.busy,
        failed: view.leaks.failed,
    });
    state.set_logos(LogosRow {
        on: view.logos.on,
        sites: view.logos.sites as i32,
        found: view.logos.found as i32,
        busy: view.logos.busy,
    });
    let coming = view.coming;
    state.set_coming(ComingRow {
        step: match coming.step {
            desk::Step::Nothing => Coming::Nothing,
            desk::Step::Asking => Coming::Asking,
            desk::Step::Running => Coming::Running,
            desk::Step::Done => Coming::Done,
        },
        file: coming.file.into(),
        new: coming.new as i32,
        known: coming.known as i32,
        folders: coming.folders as i32,
        passkeys: coming.passkeys as i32,
        done: coming.done as i32,
    });
    set(
        &state.get_trash(),
        |new| state.set_trash(new),
        rows(view.trash, |one| TrashRow {
            id: one.id.into(),
            name: one.name.into(),
            left: words(one.left),
        }),
    );
    state.set_making(MakingRow {
        length: view.making.length as i32,
        upper: view.making.upper,
        digits: view.making.digits,
        symbols: view.making.symbols,
        easy: view.making.easy,
    });
    let twice = view.twice;
    state.set_twice(TwiceRow {
        open: twice.open,
        groups: twice.groups as i32,
        plain: twice.plain as i32,
        at: twice.at as i32,
        same: twice.same,
        seen: twice.seen,
        agents: twice.agents.into(),
        can_undo: twice.can_undo,
    });
    set(
        &state.get_copies(),
        |new| state.set_copies(new),
        rows(twice.copies, |one| CopyRow {
            id: one.id.into(),
            name: one.name.into(),
            about: one.about.into(),
            sites: one.sites.into(),
            password: one.password.into(),
            has_password: one.has_password,
            more: words(one.more),
            agents: one.agents.into(),
        }),
    );
    state.set_total(view.total as i32);
    set(
        &state.get_items(),
        |new| state.set_items(new),
        rows(view.items.clone(), item),
    );
    if view.grouped {
        let whole = view.items.len() == view.total;
        show_groups(state, view.items, &view.town.streets, whole);
    } else if state.get_groups().row_count() > 0 {
        state.set_groups(ModelRc::default());
    }
    state.set_synced(words(view.synced));
    state.set_at(view.at.map_or(-1, |at| at as i32));
    set(
        &state.get_actions(),
        |new| state.set_actions(new),
        rows(view.actions, |(id, name)| ActionRow {
            id: id.into(),
            name: words(name),
        }),
    );
    state.set_has_detail(view.detail.is_some());
    let detail = view.detail.unwrap_or_default();
    if detail.row.id != state.get_detail().id.as_str() {
        // What was typed was meant for the other item.
        state.set_editing("".into());
        state.set_editing_text("".into());
    }
    show_town(
        town,
        state,
        view.town,
        &view.apps,
        view.guests,
        view.grouped,
    );
    set(
        &state.get_lent(),
        |new| state.set_lent(new),
        rows(view.lent, |one| LentRow {
            item: one.item.into(),
            name: one.name.into(),
            lasts: words(one.lasts),
        }),
    );
    state.set_detail(item(detail.row));
    state.set_style(detail.house.style.into());
    state.set_seed(detail.house.seed as i32);
    let streets = town.get_streets();
    let street = streets.iter().position(|one| one.id == detail.street);
    let nowhere = town.get_street_names_vi().row_count() as i32 - 1;
    state.set_street_at(match detail.street.is_empty() {
        true => nowhere,
        false => street.map_or(nowhere, |at| at as i32),
    });
    state.set_first(field(detail.first));
    state.set_safe(field(detail.safe));
    let left = detail.codes.iter().filter(|one| one.used.is_none()).count();
    state.set_codes_left(left as i32);
    state.set_codes_seen(detail.codes_seen);
    set(
        &state.get_codes(),
        |new| state.set_codes(new),
        rows(detail.codes, |one| CodeRow {
            code: one.code.into(),
            used: one.used.unwrap_or_default().into(),
        }),
    );
    set(
        &state.get_old(),
        |new| state.set_old(new),
        rows(detail.old, field),
    );
    state.set_strength(detail.strength.unwrap_or(-1));
    state.set_twins(detail.twins.into());
    state.set_leaked(detail.leaked.map(words).unwrap_or_default());
    state.set_logo(paint::logo(detail.logo.as_ref()));
    state.set_has_site(detail.has_site);
    let inside = detail.shares.iter().filter(|one| one.how != How::No);
    state.set_guests_inside(inside.count() as i32);
    set(
        &state.get_fields(),
        |new| state.set_fields(new),
        rows(detail.fields, field),
    );
    set(
        &state.get_shares(),
        |new| state.set_shares(new),
        rows(detail.shares, |one| ShareRow {
            agent: one.agent.into(),
            name: one.name.into(),
            how: match one.how {
                How::No => Sharing::No,
                How::Ask => Sharing::Ask,
                How::Auto => Sharing::Auto,
            },
            browser: one.browser,
            lasts: words(one.lasts),
            last: words(one.last),
        }),
    );
    state.set_passkeys(detail.passkeys.join(", ").into());
    show_code(state, detail.code);
    set(
        &state.get_agents(),
        |new| state.set_agents(new),
        rows(view.agents, agent),
    );
    set(
        &state.get_apps(),
        |new| state.set_apps(new),
        rows(view.apps, |one| AppRow {
            id: one.id.into(),
            title: one.title.into(),
            connected: one.agent.is_some(),
            agent: one.agent.map(agent).unwrap_or_default(),
        }),
    );
    let asked: Vec<_> = state.get_waiting().iter().map(|one| one.homes).collect();
    set(
        &state.get_waiting(),
        |new| state.set_waiting(new),
        rows(view.waiting, |one| WaitingRow {
            request: one.request.into(),
            agent: one.agent.into(),
            items: one.items.join(", ").into(),
            command: one.command.into(),
            purpose: one.purpose.into(),
            change: one.change,
            passkey: one.passkey,
            plan: one.plan.is_some(),
            lasts: words(one.plan.unwrap_or_default()),
            homes: {
                let houses = one.houses.into_iter();
                let houses = houses.map(|(name, house, logo)| HouseRow {
                    name: name.into(),
                    logo: paint::logo(logo.as_ref()),
                    ..looks(&house)
                });
                same_or_new(&asked, houses.collect())
            },
        }),
    );
    set(
        &state.get_plans(),
        |new| state.set_plans(new),
        rows(view.plans, |one| PlanRow {
            agent: one.agent.into(),
            agent_name: one.agent_name.into(),
            item: one.item.into(),
            item_name: one.item_name.into(),
            lasts: words(one.lasts),
            changes: one.changes,
        }),
    );
    set(
        &state.get_browsers(),
        |new| state.set_browsers(new),
        rows(view.browsers, |one| BrowserRow {
            id: one.id.into(),
            name: one.name.into(),
        }),
    );
    state.set_can_hello(view.can_hello);
    state.set_needs_pin(view.needs_pin);
    state.set_hello(view.hello);
    state.set_offered(match view.offered {
        Offer::Cannot => Offered::Cannot,
        Offer::No => Offered::No,
        Offer::Waiting => Offered::Waiting,
        Offer::Yes => Offered::Yes,
    });
    state.set_has_passkey(view.passkey.is_some());
    let passkey = view.passkey.unwrap_or_default();
    state.set_passkey_site(passkey.site.into());
    state.set_passkey_user(passkey.username.into());
    state.set_passkey_new(passkey.new);
    state.set_passkey_password(passkey.password);
    set(
        &state.get_passkey_choices(),
        |new| state.set_passkey_choices(new),
        rows(passkey.choices, |one| {
            item(desk::Row {
                id: one.id,
                name: one.username,
                about: one.name,
                ..desk::Row::default()
            })
        }),
    );
    state.set_stage(stage);
}

fn field(one: desk::FieldRow) -> FieldRow {
    FieldRow {
        own: one.key.starts_with("hidden:"),
        key: one.key.into(),
        label: words(one.label),
        value: one.value.into(),
        secret: one.secret,
        filled: one.filled,
    }
}

fn show_town(
    ui: &Town,
    state: &State,
    town: desk::Town,
    apps: &[desk::AppRow],
    guests: Vec<desk::GuestRow>,
    grouped: bool,
) {
    let mut guest = GuestRow::default();
    let guests = rows(guests, |one| {
        let is_it = |app: &&desk::AppRow| app.agent.as_ref().is_some_and(|it| it.id == one.id);
        let app = apps.iter().find(is_it);
        let row = GuestRow {
            id: one.id.into(),
            name: one.name.into(),
            count: one.count as i32,
            app: app.map(|app| app.id.as_str()).unwrap_or_default().into(),
            title: app.map(|app| app.title.as_str()).unwrap_or_default().into(),
        };
        (one.on, row)
    });
    if let Some((_, row)) = guests.iter().find(|(on, _)| *on) {
        guest = row.clone();
    }
    ui.set_somewhere(!guest.id.is_empty() || town.streets.iter().any(|one| one.on) || town.leaked);
    ui.set_leaked(town.leaked);
    ui.set_guest(guest);
    set(
        &state.get_guests(),
        |new| state.set_guests(new),
        rows(guests, |(_, row)| row),
    );
    ui.set_width(town.width);
    if let Some(house) = town.houses.iter().find(|one| one.chosen) {
        let height = house.house.size().height();
        ui.set_here_x(house.x);
        ui.set_here_y(house.y - height / 2.0);
        ui.set_here_height(height);
    }
    ui.set_focused(town.focus.is_some());
    if let Some([x, y, width, height]) = town.focus {
        ui.set_focus_x(x);
        ui.set_focus_y(y);
        ui.set_focus_width(width);
        ui.set_focus_height(height);
    }
    ui.set_threads(town.threads.into());
    let stand = town.houses.iter();
    paint::expect(stand.map(|one| (one.row, one.away, one.house)).collect());
    ui.set_height(town.height);
    ui.set_square(town.square);
    let count = town.rows.len();
    let mut houses: Vec<Vec<HouseRow>> = vec![Vec::new(); count];
    for one in town.houses {
        houses[one.row].push(HouseRow {
            id: one.id.into(),
            name: one.name.into(),
            about: one.about.into(),
            x: one.x,
            y: one.y,
            room: one.room,
            agents: one.agents as i32,
            away: one.away,
            chosen: one.chosen,
            logo: paint::logo(one.logo.as_ref()),
            weak: one.weak,
            leaked: one.leaked,
            ..looks(&one.house)
        });
    }
    let mut trees: Vec<Vec<TreeRow>> = vec![Vec::new(); count];
    for one in town.trees {
        // Those on the far hill stand behind the first row.
        trees[(one.row - 1).max(0) as usize].push(TreeRow {
            kind: one.kind,
            x: one.x,
            y: one.y,
            size: one.size,
            roomy: one.roomy,
        });
    }
    let old = ui.get_rows();
    let all = houses.into_iter().zip(trees).zip(town.rows).enumerate();
    let all = all.map(|(at, ((houses, trees), y))| {
        // The models stay, so that a house does not lose the pointer.
        let known = old.row_data(at).unwrap_or_default();
        let (homes, grown) = (RefCell::new(known.houses), RefCell::new(known.trees));
        let (was, had) = (homes.borrow().clone(), grown.borrow().clone());
        set(&was, |new| drop(homes.replace(new)), houses);
        set(&had, |new| drop(grown.replace(new)), trees);
        TownRow {
            y,
            hill: at.min(2) as i32,
            houses: homes.into_inner(),
            trees: grown.into_inner(),
        }
    });
    set(&old, |new| ui.set_rows(new), all.collect());
    set(
        &ui.get_signs(),
        |new| ui.set_signs(new),
        rows(town.signs, |one| SignRow {
            name: words(one.name),
            x: one.x,
            y: one.y,
        }),
    );
    // To choose from: the streets, and none.
    let real = town.streets.iter().filter(|one| !one.id.is_empty());
    let mut names: Vec<_> = real.map(|one| one.name.clone()).collect();
    names.push(match grouped {
        true => Text("Chưa xếp nhóm".into(), "No group yet".into()),
        false => Text("Chưa xếp phố".into(), "No street yet".into()),
    });
    let (vi, en) = names
        .into_iter()
        .map(|one| (one.0.into(), one.1.into()))
        .unzip();
    set(
        &ui.get_street_names_vi(),
        |new| ui.set_street_names_vi(new),
        vi,
    );
    set(
        &ui.get_street_names_en(),
        |new| ui.set_street_names_en(new),
        en,
    );
    let on = town.streets.iter().position(|one| one.on);
    ui.set_street_on(on.map_or(-1, |at| at as i32));
    set(
        &ui.get_streets(),
        |new| ui.set_streets(new),
        rows(town.streets, |one| StreetRow {
            id: one.id.into(),
            name: words(one.name),
            count: one.count as i32,
            on: one.on,
        }),
    );
}

/// Classic shows the items under the names of the streets.
fn show_groups(state: &State, items: Vec<desk::Row>, streets: &[desk::TownStreet], whole: bool) {
    let old = state.get_groups();
    let real = streets.iter().filter(|one| !one.id.is_empty()).count();
    let mut groups: Vec<_> = (0..=real).map(|at| (at, Vec::new())).collect();
    for one in items {
        groups[one.group.min(real)].1.push(one);
    }
    // One that is still empty is there too, unless something is looked for.
    groups.retain(|(group, all)| !all.is_empty() || (whole && *group < real));
    let groups = groups.into_iter().enumerate().map(|(at, (group, all))| {
        // The models stay, so that an item does not lose the pointer.
        let known = RefCell::new(old.row_data(at).unwrap_or_default().items);
        let was = known.borrow().clone();
        set(&was, |new| drop(known.replace(new)), rows(all, item));
        let street = streets[..real].get(group);
        GroupRow {
            id: street.map(|one| one.id.as_str()).unwrap_or_default().into(),
            name: match street {
                Some(street) => words(street.name.clone()),
                None if real == 0 => Words::default(),
                None => words(Text("Chưa xếp nhóm".into(), "No group yet".into())),
            },
            items: known.into_inner(),
        }
    });
    set(&old, |new| state.set_groups(new), groups.collect());
}

fn show_code(state: &State, code: Option<desk::Code>) {
    state.set_has_code(code.is_some());
    let code = code.unwrap_or_default();
    // In two halves, for reading it.
    let (one, other) = code.value.split_at(code.value.len() / 2);
    state.set_code_shown(format!("{one} {other}").into());
    state.set_code(code.value.into());
    state.set_code_seconds(code.seconds as i32);
    state.set_code_period(code.period.max(1) as i32);
}

fn item(row: desk::Row) -> ItemRow {
    let first = row.name.chars().find(|letter| letter.is_alphanumeric());
    let first = first.map_or("?".into(), |letter| letter.to_uppercase().to_string());
    ItemRow {
        tone: paint::tone(&row.id, row.sort, row.logo.as_ref()),
        id: row.id.into(),
        initial: first.into(),
        name: row.name.into(),
        about: row.about.into(),
        has_password: row.has_password,
        logo: paint::logo(row.logo.as_ref()),
        agents: row.agents as i32,
        weak: row.weak,
        leaked: row.leaked,
        twin: row.twin,
        sort: row.sort as i32,
    }
}

fn agent(one: desk::AgentRow) -> AgentRow {
    AgentRow {
        id: one.id.into(),
        name: one.name.into(),
        items: one.items.join(", ").into(),
    }
}

fn words(text: Text) -> Words {
    Words {
        vi: text.0.into(),
        en: text.1.into(),
    }
}

fn rows<A, B>(rows: Vec<A>, to: impl Fn(A) -> B) -> Vec<B> {
    rows.into_iter().map(to).collect()
}

/// Changes only the rows that are different. A new list would throw away what
/// is being typed in a row, and where the list was scrolled to.
/// How a house looks from the street.
fn looks(house: &House) -> HouseRow {
    let size = house.size();
    HouseRow {
        style: house.style.into(),
        seed: house.seed as i32,
        grown: house.grown.into(),
        lit: house.lit,
        ajar: house.ajar,
        width: size.width + 2.0 * vault_town::ROOM,
        height: size.height(),
        ..Default::default()
    }
}

/// Two models are never the same, so one with these rows is taken again. A
/// question that did not change is then not shown anew.
fn same_or_new<T: Clone + PartialEq + 'static>(known: &[ModelRc<T>], rows: Vec<T>) -> ModelRc<T> {
    let same = known.iter().find(|one| one.iter().eq(rows.iter().cloned()));
    same.cloned()
        .unwrap_or_else(|| ModelRc::new(VecModel::from(rows)))
}

fn set<T: Clone + PartialEq + 'static>(
    old: &ModelRc<T>,
    replace: impl Fn(ModelRc<T>),
    rows: Vec<T>,
) {
    let known = old.as_any().downcast_ref::<VecModel<T>>();
    let Some(known) = known.filter(|known| known.row_count() > 0 && !rows.is_empty()) else {
        if old.row_count() != rows.len() {
            replace(ModelRc::new(VecModel::from(rows)));
        }
        return;
    };
    while known.row_count() > rows.len() {
        known.remove(known.row_count() - 1);
    }
    for (at, row) in rows.into_iter().enumerate() {
        match known.row_data(at) {
            None => known.push(row),
            Some(same) if same == row => {}
            Some(_) => known.set_row_data(at, row),
        }
    }
}

/// The material to show, and the one to go back to after the season, which is 0
/// when there is none.
pub fn kept_material(file: &Path, season: i32) -> (i32, i32) {
    let known = std::fs::read_to_string(file).unwrap_or_default();
    let mut known = known.split_whitespace().map_while(|one| one.parse().ok());
    let chosen = known.next().unwrap_or(0);
    let before = match chosen {
        SEASONS.. => known.next().unwrap_or(0),
        _ => chosen,
    };
    let before = before.clamp(0, SEASONS - 1);
    match chosen {
        CLASSIC => (CLASSIC, before),
        SEASONS.. if season == chosen => (season, before),
        _ => (before, before),
    }
}

/// Paints the material that was chosen the last time, and keeps the next choice.
pub fn choose_material(ui: &AppWindow, file: PathBuf, season: i32) {
    // The material has its own colours, so these older choices do not count.
    ui.global::<AppearanceEvents>().set_auto_accent(false);
    let material = ui.global::<Material>();
    cino_ui::bind_materials!(&material);
    let (kind, before) = kept_material(&file, season);
    let classic = kind == CLASSIC;
    ui.global::<Theme>().set_classic(classic);
    material.set_kind(if classic { before } else { kind });
    ui.global::<State>().set_season(season);
    if season > 0 {
        material.set_season(season);
    }
    ui.global::<Town>().set_icon(paint::icon(season));
    let before = Cell::new(before);
    let window = ui.as_weak();
    ui.global::<State>().on_pick_material(move |kind| {
        let text = match kind {
            SEASONS.. => format!("{kind} {}", before.get()),
            _ => {
                before.set(kind);
                kind.to_string()
            }
        };
        if let Some(ui) = window.upgrade() {
            ui.global::<Theme>().set_classic(kind == CLASSIC);
            ui.global::<State>().invoke_group(kind == CLASSIC);
        }
        // When it cannot be kept, it only is the old one at the next start.
        let _ = std::fs::write(&file, text);
    });
}

/// The materials of Cino UI from this number on belong to a season.
const SEASONS: i32 = 4;

/// The material that is only offered now, or 0: Christmas from the first of
/// December to the sixth of January, and Tết from two weeks before its first
/// day to a week after.
pub fn season(time: SystemTime) -> i32 {
    let days = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    // Days since the first of March of the year 0, so that a leap day is the
    // last day of a year.
    let days = (days.as_secs() / 86_400 + 719_468) as i64;
    let (era, days) = (days / 146_097, days % 146_097);
    let year = (days - days / 1_460 + days / 36_524 - days / 146_096) / 365;
    let day = days - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    let year = era * 400 + year + next;
    let kind = cino_ui::season::on(year as i32, month as u32, day as u32);
    kind.map_or(0, |kind| kind as i32)
}
