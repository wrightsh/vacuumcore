//! The layout editor's panel, on the right of the Manual tab in edit mode
//! (Goal 14, D154), as the Run tab's: of a fixed width, it shows one
//! thing, its problems first. With nothing selected, the system's grid
//! and its devices with no place; a device's place; a rectangle; a line;
//! a text. Typed values apply on Enter and nothing is clamped: a value
//! that is not allowed is refused with the reason.

use eframe::egui::{self, Button, ComboBox, Label, RichText, ScrollArea, Ui};
use vc_config::{Cell, LayoutItem, LayoutPlace, LayoutShape, ValueSide};
use vc_theme::Theme;

use crate::layout_draft::{Item, LayoutDraft};
use crate::manual::Manual;
use crate::run_panel::{cells_field, heading, problem, section, text_field};

/// What the panel asks of the tab after drawing.
#[derive(Default)]
struct Out {
    note: Option<String>,
    delete: Option<Item>,
    /// A line's vertex to remove, and whether to add one at its end.
    remove_vertex: Option<usize>,
    add_vertex: bool,
}

impl Manual {
    /// The panel is drawn: a draft is open, and not in Preview.
    pub fn panel_shown(&self) -> bool {
        self.ribbon_shown()
    }

    /// The panel's contents.
    pub fn panel(&mut self, ui: &mut Ui, theme: &Theme) {
        let s = self.system;
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let draft = &mut edit.draft;
        let mut out = Out::default();
        ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| match draft.selected(s) {
                None => system_panel(ui, theme, draft, s, &mut out),
                Some(Item::Device(n)) => device_panel(ui, theme, draft, s, n, &mut out),
                Some(Item::Shape(n)) => shape_panel(ui, theme, draft, s, n, &mut out),
            });
        if let Some(Item::Shape(n)) = draft.selected(s) {
            if let Some(k) = out.remove_vertex
                && let Err(p) = draft.delete_vertex(s, n, k)
            {
                out.note = Some(format!("not removed: {p}"));
            }
            if out.add_vertex
                && let Err(p) = draft.append_vertex(s, n)
            {
                out.note = Some(format!("not added: {p}"));
            }
        }
        if let Some(item) = out.delete
            && let Err(p) = draft.delete(s, item)
        {
            out.note = Some(format!("not deleted: {p}"));
        }
        if out.note.is_some() {
            edit.note = out.note;
        }
    }
}

/// The problems of system `s`, or of one item in it, said of the item.
fn problems_of(draft: &LayoutDraft, s: usize, item: Option<LayoutItem>) -> Vec<String> {
    let Some(name) = draft.devices().systems.get(s).map(|x| x.name.clone()) else {
        return Vec::new();
    };
    draft
        .problems()
        .iter()
        .filter(|p| p.system.as_deref() == Some(name.as_str()))
        .filter(|p| item.is_none() || p.item == item)
        .map(crate::layout_draft::said)
        .collect()
}

fn problems(ui: &mut Ui, theme: &Theme, list: &[String]) {
    for p in list {
        problem(ui, theme, p);
    }
}

/// X and Y of a grid point, as two fields.
fn point_fields(
    ui: &mut Ui,
    theme: &Theme,
    id: egui::Id,
    names: [&str; 2],
    at: Cell,
    out: &mut Out,
) -> Option<Cell> {
    let mut wanted = None;
    egui::Grid::new(id).num_columns(2).show(ui, |ui| {
        cells_field(
            ui,
            theme,
            names[0],
            id.with("x"),
            at[0],
            |v| wanted = Some([v, at[1]]),
            &mut out.note,
        );
        cells_field(
            ui,
            theme,
            names[1],
            id.with("y"),
            at[1],
            |v| wanted = Some([at[0], v]),
            &mut out.note,
        );
    });
    wanted
}

/// The size an icon is given first, in cells: a little over the one that every
/// icon has. A wide one for a kind that takes any shape.
const FIRST_SIZE: Cell = [2, 2];
const FIRST_STRETCHED: Cell = [4, 2];

/// A note, kept in the file and never drawn (D155): empty is none.
fn note_field(
    ui: &mut Ui,
    theme: &Theme,
    id: egui::Id,
    note: Option<&str>,
) -> Option<Option<String>> {
    section(ui, theme, "Note");
    text_field(ui, id, "Note", note.unwrap_or_default(), "None")
        .map(|typed| Some(typed).filter(|t| !t.is_empty()))
}

fn delete_button(ui: &mut Ui, theme: &Theme, item: Item, out: &mut Out) {
    ui.add_space(theme.space.m);
    if ui.add(Button::new("Delete")).clicked() {
        out.delete = Some(item);
    }
}

fn applied(result: Result<(), String>, out: &mut Out) {
    if let Err(p) = result {
        out.note = Some(format!("not changed: {p}"));
    }
}

/// With nothing selected: the system's grid, and its devices with no
/// place.
fn system_panel(ui: &mut Ui, theme: &Theme, draft: &mut LayoutDraft, s: usize, out: &mut Out) {
    let Some(system) = draft.devices().systems.get(s) else {
        return;
    };
    let title = if system.title.is_empty() {
        system.name.clone()
    } else {
        system.title.clone()
    };
    heading(ui, theme, &title);
    problems(ui, theme, &problems_of(draft, s, None));
    ui.label(
        RichText::new("Select a device or a shape to change it.").color(theme.color.text.secondary),
    );
    section(ui, theme, "Grid");
    let Some(grid) = draft.system(s).map(|l| l.grid) else {
        return;
    };
    let id = ui.make_persistent_id(("layout grid", s));
    if let Some(grid) = point_fields(ui, theme, id, ["Columns", "Rows"], grid, out) {
        applied(draft.set_grid(s, grid), out);
    }
    let unplaced = draft.unplaced(s);
    if !unplaced.is_empty() {
        section(ui, theme, "Not placed");
        for k in unplaced {
            ui.label(&draft.devices().devices[k].name);
        }
        ui.add(
            Label::new(
                RichText::new("Place them from the Device menu.").color(theme.color.text.secondary),
            )
            .wrap(),
        );
    }
}

/// A device's place: its name and kind, where it is, how it is turned,
/// the side its reading goes, its note.
fn device_panel(
    ui: &mut Ui,
    theme: &Theme,
    draft: &mut LayoutDraft,
    s: usize,
    n: usize,
    out: &mut Out,
) {
    let Some(place) = draft.system(s).and_then(|l| l.devices.get(n)).cloned() else {
        return;
    };
    heading(ui, theme, &place.name);
    if let Some(k) = draft.device(s, &place.name) {
        ui.label(crate::tray::kind_title(draft.devices().devices[k].kind()));
    }
    problems(
        ui,
        theme,
        &problems_of(draft, s, Some(LayoutItem::Device(n))),
    );
    let id = ui.make_persistent_id(("layout device", s, place.name.as_str()));
    let set = |draft: &mut LayoutDraft, out: &mut Out, place: LayoutPlace| {
        applied(draft.set_place(s, n, place), out);
    };
    section(ui, theme, "Place");
    if let Some(at) = point_fields(ui, theme, id.with("at"), ["X", "Y"], place.at, out) {
        set(
            draft,
            out,
            LayoutPlace {
                at,
                ..place.clone()
            },
        );
    }
    egui::Grid::new(id.with("look"))
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Rotation");
            let mut rotate = place.rotate;
            ComboBox::from_id_salt(id.with("rotate"))
                .selected_text(format!("{rotate}°"))
                .show_ui(ui, |ui| {
                    for r in [0, 90, 180, 270] {
                        ui.selectable_value(&mut rotate, r, format!("{r}°"));
                    }
                });
            ui.end_row();
            ui.label("Reading");
            let mut value = place.value;
            ComboBox::from_id_salt(id.with("value"))
                .selected_text(side_word(value))
                .show_ui(ui, |ui| {
                    for side in [
                        ValueSide::Right,
                        ValueSide::Left,
                        ValueSide::Above,
                        ValueSide::Below,
                    ] {
                        ui.selectable_value(&mut value, side, side_word(side));
                    }
                });
            ui.end_row();
            if rotate != place.rotate || value != place.value {
                // A quarter turn takes its size with it.
                let quarter = (rotate + 360 - place.rotate) % 180 != 0;
                let turned = |[w, h]: Cell| if quarter { [h, w] } else { [w, h] };
                set(
                    draft,
                    out,
                    LayoutPlace {
                        rotate,
                        value,
                        size: place.size.map(turned),
                        ..place.clone()
                    },
                );
            }
        });
    section(ui, theme, "Size");
    let kind = draft
        .device(s, &place.name)
        .map(|k| draft.devices().devices[k].kind());
    let stretches = kind.is_some_and(crate::icons::stretches);
    let mut own = place.size.is_some();
    if ui.checkbox(&mut own, "Its own size").changed() {
        let size = own.then_some(if stretches {
            FIRST_STRETCHED
        } else {
            FIRST_SIZE
        });
        set(
            draft,
            out,
            LayoutPlace {
                size,
                ..place.clone()
            },
        );
    } else if let Some(size) = place.size {
        let wanted = if stretches {
            let names = ["Width", "Height"];
            point_fields(ui, theme, id.with("size"), names, size, out)
        } else {
            // One number: the icon keeps its shape at the smaller of the two,
            // so that one of them alone would do nothing.
            let mut wanted = None;
            egui::Grid::new(id.with("size"))
                .num_columns(2)
                .show(ui, |ui| {
                    cells_field(
                        ui,
                        theme,
                        "Size",
                        id.with("size").with("both"),
                        size[0].min(size[1]),
                        |v| wanted = Some([v, v]),
                        &mut out.note,
                    );
                });
            wanted
        };
        if let Some(size) = wanted {
            set(
                draft,
                out,
                LayoutPlace {
                    size: Some(size),
                    ..place.clone()
                },
            );
        }
        if !stretches {
            ui.weak("It keeps its shape.");
        }
    }
    if let Some(note) = note_field(ui, theme, id.with("note"), place.note.as_deref()) {
        set(
            draft,
            out,
            LayoutPlace {
                note,
                ..place.clone()
            },
        );
    }
    delete_button(ui, theme, Item::Device(n), out);
}

fn side_word(side: ValueSide) -> &'static str {
    match side {
        ValueSide::Right => "Right",
        ValueSide::Left => "Left",
        ValueSide::Above => "Above",
        ValueSide::Below => "Below",
    }
}

/// A rectangle (from, to, label), a line (its points), or a text (where,
/// its words); and the note of any.
fn shape_panel(
    ui: &mut Ui,
    theme: &Theme,
    draft: &mut LayoutDraft,
    s: usize,
    n: usize,
    out: &mut Out,
) {
    let Some(shape) = draft.system(s).and_then(|l| l.shapes.get(n)).cloned() else {
        return;
    };
    let title = match shape.kind.as_str() {
        "rect" => "Rectangle",
        "line" => "Line",
        "text" => "Text",
        other => other,
    };
    heading(ui, theme, title);
    problems(
        ui,
        theme,
        &problems_of(draft, s, Some(LayoutItem::Shape(n))),
    );
    let id = ui.make_persistent_id(("layout shape", s, n));
    let mut wanted: Option<LayoutShape> = None;
    match shape.kind.as_str() {
        "rect" => {
            if let Some(from) = shape.from {
                section(ui, theme, "From");
                if let Some(from) =
                    point_fields(ui, theme, id.with("from"), ["From X", "From Y"], from, out)
                {
                    wanted = Some(LayoutShape {
                        from: Some(from),
                        ..shape.clone()
                    });
                }
            }
            if let Some(to) = shape.to {
                section(ui, theme, "To");
                if let Some(to) = point_fields(ui, theme, id.with("to"), ["To X", "To Y"], to, out)
                {
                    wanted = Some(LayoutShape {
                        to: Some(to),
                        ..shape.clone()
                    });
                }
            }
            section(ui, theme, "Label");
            let label = shape.label.as_deref().unwrap_or_default();
            if let Some(typed) = text_field(ui, id.with("label"), "Label", label, "None") {
                wanted = Some(LayoutShape {
                    label: Some(typed).filter(|t| !t.is_empty()),
                    ..shape.clone()
                });
            }
        }
        "line" => {
            section(ui, theme, "Points");
            let points = shape.points.clone().unwrap_or_default();
            for (k, point) in points.iter().enumerate() {
                let names = [format!("{} X", k + 1), format!("{} Y", k + 1)];
                let names = [names[0].as_str(), names[1].as_str()];
                if let Some(p) = point_fields(ui, theme, id.with(("point", k)), names, *point, out)
                {
                    let mut moved = points.clone();
                    moved[k] = p;
                    wanted = Some(LayoutShape {
                        points: Some(moved),
                        ..shape.clone()
                    });
                }
                // A line left with one vertex is removed (D154).
                let remove = ui
                    .add(Button::new("Remove"))
                    .on_hover_text("Remove this point; a line left with one point is removed");
                let label = format!("Remove point {}", k + 1);
                remove.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                if remove.clicked() {
                    out.remove_vertex = Some(k);
                }
            }
            if ui.add(Button::new("Add point")).clicked() {
                out.add_vertex = true;
            }
        }
        "text" => {
            if let Some(at) = shape.at {
                section(ui, theme, "Place");
                if let Some(at) = point_fields(ui, theme, id.with("at"), ["X", "Y"], at, out) {
                    wanted = Some(LayoutShape {
                        at: Some(at),
                        ..shape.clone()
                    });
                }
            }
            section(ui, theme, "Words");
            let label = shape.label.as_deref().unwrap_or_default();
            if let Some(typed) = text_field(ui, id.with("text"), "Words", label, "") {
                wanted = Some(LayoutShape {
                    label: Some(typed),
                    ..shape.clone()
                });
            }
        }
        _ => {}
    }
    if let Some(note) = note_field(ui, theme, id.with("note"), shape.note.as_deref()) {
        wanted = Some(LayoutShape {
            note,
            ..shape.clone()
        });
    }
    if let Some(shape) = wanted {
        applied(draft.set_shape(s, n, shape), out);
    }
    delete_button(ui, theme, Item::Shape(n), out);
}
