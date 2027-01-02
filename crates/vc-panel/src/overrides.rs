//! What both applications show of the interlock overrides (D252): the line
//! beside All off, the question before a Release, and the question before a
//! logout by hand. An override stays on until someone releases it, so each
//! says what a Release does now.

use egui::{Button, Context, Id, Modal, RichText, ScrollArea, Ui};
use vc_api::{
    Command, DeviceDescription, DeviceId, DeviceStatus, InterlockAction, InterlockStatus,
};
use vc_gateway::{Gateway, Session, Tab};

/// The most of the screen's height that the list at a logout takes.
const LIST_SHARE: f32 = 0.6;

/// "Interlock overridden: chamber.v_o2, by service since 14:05", and for
/// several how many, with the first one's who and since when. `None` while
/// there is none. The second text lists each, for a hover.
pub fn overrides_line(gateway: &Gateway) -> Option<(String, String)> {
    let on = gateway.overrides();
    let first = on.first()?;
    let devices = &gateway.description().devices;
    let each = |o: &vc_gateway::OverrideOn| {
        let name = devices.get(o.device.index()).map_or("?", |d| &d.name);
        match o.by_text() {
            Some(by) => format!("{name}, {by}"),
            None => name.to_owned(),
        }
    };
    let line = match on.len() {
        1 => format!("Interlock overridden: {}", each(first)),
        n => {
            // The one that has been on longest.
            let oldest = on.iter().filter(|o| o.by.is_some());
            let oldest = oldest.min_by_key(|o| o.by.as_ref().map(|by| by.since));
            let by = oldest.and_then(vc_gateway::OverrideOn::by_text);
            let by = by.map_or(String::new(), |by| format!(", first {by}"));
            format!("{n} interlocks overridden{by}")
        }
    };
    let list: Vec<String> = on.iter().map(each).collect();
    Some((line, list.join("\n")))
}

/// What a Release of the device's override does now: each thing it sends, and
/// under it what is not met.
fn consequences(
    ui: &mut Ui,
    info: &DeviceDescription,
    interlocks: InterlockStatus,
    status: &DeviceStatus,
) {
    let effects = info.release_effects(interlocks, status);
    for effect in &effects {
        let warn = ui.visuals().warn_fg_color;
        ui.colored_label(warn, RichText::new(&effect.text).strong());
        ui.label("Not met:");
        for reason in &effect.not_met {
            ui.label(format!("• {reason}"));
        }
    }
    if effects.is_empty() {
        ui.label("Nothing will move.");
    }
}

/// Ask before the override of a device ends, with what moves then.
/// `Some(true)` to release, `Some(false)` to leave it on, `None` while it
/// waits. What it says follows the tool while it is open.
pub fn release_dialog(
    ctx: &Context,
    info: &DeviceDescription,
    interlocks: InterlockStatus,
    status: &DeviceStatus,
    width: f32,
) -> Option<bool> {
    let mut answer = None;
    let modal = Modal::new(Id::unique("release override")).show(ctx, |ui| {
        ui.set_max_width(width);
        ui.heading(format!("Release the override of {}?", info.name));
        consequences(ui, info, interlocks, status);
        ui.weak("Its interlocks block and trip again from then on.");
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Release override").clicked() {
                answer = Some(true);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(false);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    answer
}

/// What the person who logs out with an override on chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogoutAnswer {
    /// Release this one; the question stays open.
    Release(DeviceId),
    /// Log out, and leave on what is on.
    LogOut,
    Cancel,
}

/// Ask about the overrides that are on before a logout by hand: each with who
/// set it, what its Release does now, and a button for it. `None` while it
/// waits.
pub fn logout_dialog(
    ctx: &Context,
    gateway: &Gateway,
    session: &Session,
    tab: Option<Tab>,
    width: f32,
) -> Option<LogoutAnswer> {
    let mut answer = None;
    let on = gateway.overrides();
    let snapshot = gateway.snapshot();
    let modal = Modal::new(Id::unique("log out with overrides")).show(ctx, |ui| {
        ui.set_max_width(width);
        ui.heading("Log out?");
        if on.is_empty() {
            ui.label("No override is on.");
        } else {
            ui.label("These overrides stay on after you log out, until someone releases them:");
        }
        // The list scrolls, so that the answers stay on a small screen.
        let tall = ui.ctx().content_rect().height() * LIST_SHARE;
        let list = ScrollArea::vertical().max_height(tall);
        list.show(ui, |ui| {
            for o in &on {
                let n = o.device.index();
                let (Some(info), Some(status)) = (
                    gateway.description().devices.get(n),
                    snapshot.devices.get(n),
                ) else {
                    continue;
                };
                ui.separator();
                ui.strong(&info.name);
                if let Some(by) = o.by_text() {
                    ui.label(format!("Overridden {by}"));
                }
                let interlocks = snapshot.interlocks.get(n).copied().unwrap_or_default();
                consequences(ui, info, interlocks, status);
                let release = Command::Interlock {
                    device: o.device,
                    action: InterlockAction::Release,
                };
                let denied = gateway.check(session, tab, &release).err();
                let button = Button::new(format!("Release {}", info.name));
                let mut response = ui.add_enabled(denied.is_none(), button);
                if let Some(denied) = denied {
                    response = response.on_disabled_hover_text(denied.to_string());
                }
                if response.clicked() {
                    answer = Some(LogoutAnswer::Release(o.device));
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let leave = match on.is_empty() {
                true => "Log out now",
                false => "Leave on and log out",
            };
            if ui.button(leave).clicked() {
                answer = Some(LogoutAnswer::LogOut);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(LogoutAnswer::Cancel);
            }
        });
    });
    if modal.should_close() && answer.is_none() {
        answer = Some(LogoutAnswer::Cancel);
    }
    answer
}
