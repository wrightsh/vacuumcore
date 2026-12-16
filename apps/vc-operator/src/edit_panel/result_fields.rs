//! A behavior's results in the draft's panel (Goal 13, D144 to D147),
//! under its log shape: what the recorder calculates from the rows when a
//! run ends. A result is a record; nothing in control reads it.
//!
//! Each field offers what exists: the log's readings, the behavior's
//! windows, the units a rate of that reading can be in, the other rates
//! to subtract. What is still wrong is the draft's problem, shown at the
//! top of the panel.

use eframe::egui::{self, Checkbox, ComboBox, RichText, TextEdit, Ui};
use vc_config::{BehaviorDef, Number, ResultDef};

use super::{Choices, Param, button, number_or_param, of_kind, params_of, title_field};
use crate::editor::{self, Draft, in_handler};

/// The two kinds, with what a list shows for each.
const KINDS: [(&str, &str); 2] = [("rate", "Rate of change"), ("flow", "Flow by rate of rise")];

/// The results, closed at first under a heading that counts them.
pub(super) fn results(ui: &mut Ui, draft: &mut Draft, choices: &Choices) {
    ui.add_space(ui.spacing().item_spacing.y);
    let count = draft.content().behavior.results.len();
    let summary = match count {
        0 => "Results: none".to_owned(),
        1 => "Results: 1".to_owned(),
        n => format!("Results: {n}"),
    };
    egui::CollapsingHeader::new(RichText::new(summary).strong())
        .id_salt("results")
        .default_open(false)
        .show(ui, |ui| {
            let params = params_of(&draft.content().behavior, choices);
            draft.edit(|c| body(ui, &mut c.behavior, choices, &params));
        });
}

/// A change to the list asked for on screen, made after it is drawn.
enum Change {
    Swap(usize, usize),
    Remove(usize),
    Add,
}

fn body(ui: &mut Ui, behavior: &mut BehaviorDef, choices: &Choices, params: &[Param]) {
    let Some(log) = &behavior.log else {
        ui.weak("A result reads the rows its log shape records: add a log shape first.");
        return;
    };
    ui.weak("Calculated from the rows when a run ends. A record: it never fails a run.");
    let variables: Vec<String> = log.entries.iter().map(|e| e.variable.clone()).collect();
    let windows = windows_of(behavior);
    if windows.is_empty() {
        ui.weak("Name a window on a wait for a result to read.");
    }
    let floats = of_kind(params, "float");
    let settings: Vec<Param> = floats.iter().filter(|p| p.setting).cloned().collect();
    let rates: Vec<String> = behavior
        .results
        .iter()
        .filter(|r| r.kind == "rate")
        .map(|r| r.name.clone())
        .collect();
    let last = behavior.results.len().saturating_sub(1);
    let mut change = None;
    for (n, r) in behavior.results.iter_mut().enumerate() {
        ui.push_id(("result", n), |ui| {
            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&r.name).strong());
                    let named = |what: &str| format!("{what} result {}", r.name);
                    if button(ui, "Up", &named("Move up"), n > 0) {
                        change = Some(Change::Swap(n - 1, n));
                    }
                    if button(ui, "Down", &named("Move down"), n < last) {
                        change = Some(Change::Swap(n, n + 1));
                    }
                    if button(ui, "Remove", &named("Remove"), true) {
                        change = Some(Change::Remove(n));
                    }
                });
                let others: Vec<&String> = rates.iter().filter(|s| **s != r.name).collect();
                fields(
                    ui, r, choices, &variables, &windows, &floats, &settings, &others,
                );
            });
        });
    }
    let max = vc_config::MAX_RESULTS;
    let can = !variables.is_empty() && behavior.results.len() < max;
    if ui
        .add_enabled(can, egui::Button::new("Add a result"))
        .on_disabled_hover_text(format!(
            "At most {max}, each reading an entry of the log shape"
        ))
        .clicked()
    {
        change = Some(Change::Add);
    }
    match change {
        Some(Change::Swap(a, b)) => behavior.results.swap(a, b),
        Some(Change::Remove(n)) => {
            behavior.results.remove(n);
        }
        Some(Change::Add) => {
            let taken: Vec<&str> = behavior.results.iter().map(|r| r.name.as_str()).collect();
            let name = editor::unique_name("result", &taken);
            let variable = variables.first().cloned().unwrap_or_default();
            let mut r = ResultDef {
                name,
                kind: "rate".to_owned(),
                variable,
                window: windows.first().cloned().unwrap_or_default(),
                ..ResultDef::default()
            };
            r.unit = rate_units(&unit_of(choices, &r.variable))
                .into_iter()
                .last();
            behavior.results.push(r);
        }
        None => {}
    }
}

/// One result's fields, by its kind.
#[allow(clippy::too_many_arguments)]
fn fields(
    ui: &mut Ui,
    r: &mut ResultDef,
    choices: &Choices,
    variables: &[String],
    windows: &[String],
    floats: &[Param],
    settings: &[Param],
    rates: &[&String],
) {
    let who = r.name.clone();
    let of = |what: &str| format!("{what} of {who}");
    let label = ui.label("Result name");
    ui.add(TextEdit::singleline(&mut r.name).desired_width(f32::INFINITY))
        .labelled_by(label.id);
    title_field(ui, "Result title", &mut r.title);
    let kind_text = KINDS
        .iter()
        .find(|(k, _)| *k == r.kind)
        .map_or(r.kind.as_str(), |(_, t)| t);
    ComboBox::from_label("Kind")
        .selected_text(kind_text)
        .show_ui(ui, |ui| {
            for (kind, text) in KINDS {
                if ui.selectable_label(r.kind == kind, text).clicked() && r.kind != kind {
                    set_kind(r, kind, choices);
                }
            }
        })
        .response
        .accessible_name(of("Kind"));
    ComboBox::from_label("Reads")
        .selected_text(&r.variable)
        .show_ui(ui, |ui| {
            for v in variables {
                if ui.selectable_label(r.variable == *v, v).clicked() && r.variable != *v {
                    r.variable = v.clone();
                    // A rate's unit follows the reading's.
                    if r.kind == "rate" {
                        let units = rate_units(&unit_of(choices, v));
                        if !r.unit.as_ref().is_some_and(|u| units.contains(u)) {
                            r.unit = units.last().cloned();
                        }
                    }
                }
            }
        })
        .response
        .accessible_name(of("Reads"));
    ComboBox::from_label("Window")
        .selected_text(if r.window.is_empty() {
            "—"
        } else {
            &r.window
        })
        .show_ui(ui, |ui| {
            for w in windows {
                ui.selectable_value(&mut r.window, w.clone(), w);
            }
        })
        .response
        .accessible_name(of("Window"));
    if r.kind == "rate" {
        let units = rate_units(&unit_of(choices, &r.variable));
        ComboBox::from_label("Unit")
            .selected_text(r.unit.clone().unwrap_or_else(|| "—".to_owned()))
            .show_ui(ui, |ui| {
                for u in &units {
                    ui.selectable_value(&mut r.unit, Some(u.clone()), u);
                }
            })
            .response
            .accessible_name(of("Unit"));
        // A rate's limits are numbers or settings (D146).
        optional(ui, "Min", &who, &mut r.min, settings, 0.0);
        optional(ui, "Max", &who, &mut r.max, settings, 0.0);
    } else {
        let shown = r.subtract.clone().unwrap_or_else(|| "— (none)".to_owned());
        ComboBox::from_label("Subtract the rate")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut r.subtract, None, "— (none)");
                for s in rates {
                    ui.selectable_value(&mut r.subtract, Some((*s).clone()), s.as_str());
                }
            })
            .response
            .accessible_name(of("Subtract the rate"));
        required(ui, "Volume, l", &who, &mut r.volume, settings, 1.0);
        required(
            ui,
            "Gas temperature, °C",
            &who,
            &mut r.temperature,
            floats,
            20.0,
        );
        let reference = r.reference_c.unwrap_or(0.0);
        ComboBox::from_label("sccm defined at")
            .selected_text(format!("{reference} °C"))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut r.reference_c, None, "0 °C");
                ui.selectable_value(&mut r.reference_c, Some(20.0), "20 °C");
            })
            .response
            .accessible_name(of("sccm defined at"));
        optional(ui, "Expected, sccm", &who, &mut r.expected, floats, 0.0);
        if r.expected.is_some() {
            optional(
                ui,
                "Tolerance, %",
                &who,
                &mut r.tolerance_pct,
                settings,
                1.0,
            );
        } else {
            r.tolerance_pct = None;
        }
    }
}

/// A number the result needs: its list and field.
fn required(
    ui: &mut Ui,
    label: &str,
    who: &str,
    value: &mut Option<Number<f64>>,
    offered: &[Param],
    default: f64,
) {
    let v = value.get_or_insert(Number::Value(default));
    ui.horizontal(|ui| {
        ui.label(label);
        number_or_param(ui, &format!("{label} of {who}"), v, offered, default, |d| {
            d.speed(0.01)
        });
    });
}

/// A number the result may have: a box, then its list and field.
fn optional(
    ui: &mut Ui,
    label: &str,
    who: &str,
    value: &mut Option<Number<f64>>,
    offered: &[Param],
    default: f64,
) {
    ui.horizontal(|ui| {
        let mut on = value.is_some();
        let check = ui.add(Checkbox::new(&mut on, label));
        check.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("{label} of {who}"))
        });
        if check.changed() {
            *value = on.then_some(Number::Value(default));
        }
        if let Some(v) = value.as_mut() {
            number_or_param(ui, &format!("{label} of {who}"), v, offered, default, |d| {
                d.speed(0.01)
            });
        }
    });
}

/// Make `r` a result of `kind`, keeping what both kinds have and
/// dropping what only the other has.
fn set_kind(r: &mut ResultDef, kind: &str, choices: &Choices) {
    *r = ResultDef {
        name: std::mem::take(&mut r.name),
        title: r.title.take(),
        kind: kind.to_owned(),
        variable: std::mem::take(&mut r.variable),
        window: std::mem::take(&mut r.window),
        ..ResultDef::default()
    };
    if kind == "rate" {
        r.unit = rate_units(&unit_of(choices, &r.variable))
            .into_iter()
            .last();
    } else {
        r.volume = Some(Number::Value(1.0));
        r.temperature = Some(Number::Value(20.0));
    }
}

/// The unit of a log entry, `device.reading`: the reading's own, or its
/// device's. Empty when the device is not known.
fn unit_of(choices: &Choices, variable: &str) -> String {
    let Some((device, reading)) = variable.rsplit_once('.') else {
        return String::new();
    };
    let own = reading_unit(reading);
    match (own, choices.own(device)) {
        (Some(u), _) => u.to_owned(),
        (None, Some(d)) => d.unit.clone(),
        (None, None) => String::new(),
    }
}

fn reading_unit(reading: &str) -> Option<&'static str> {
    vc_api::Reading::of_name(reading).and_then(vc_api::Reading::unit)
}

/// The units a rate of a reading in `unit` can be in: for a pressure,
/// Torr or mTorr per second or minute, else its own unit per second or
/// minute. The most used last.
fn rate_units(unit: &str) -> Vec<String> {
    if unit.is_empty() {
        return Vec::new();
    }
    let tops: Vec<&str> = if vc_config::torr_per(unit).is_some() {
        vec!["Torr", "mTorr"]
    } else {
        vec![unit]
    };
    let mut out: Vec<String> = Vec::new();
    for top in tops {
        out.push(format!("{top}/s"));
        out.push(format!("{top}/min"));
    }
    out
}

/// The behavior's windows, in the order its waits name them, outside
/// `on_abort` and `on_hold`.
pub(super) fn windows_of(behavior: &BehaviorDef) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in editor::paths(behavior) {
        if in_handler(&path) {
            continue;
        }
        if let Some(w) = editor::node_at(behavior, &path).and_then(|n| n.window.as_ref())
            && !out.contains(w)
        {
            out.push(w.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_of_a_pressure_is_in_torr_or_mtorr_and_another_in_its_own_unit() {
        assert_eq!(
            rate_units("Torr"),
            ["Torr/s", "Torr/min", "mTorr/s", "mTorr/min"]
        );
        assert_eq!(rate_units("sccm"), ["sccm/s", "sccm/min"]);
        assert!(rate_units("").is_empty());
    }
}
