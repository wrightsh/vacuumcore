//! The ribbon every editor shares (D113, D152): one row of actions in
//! three groups in a fixed order. Add, the editor's own entries, armed
//! with a click and placed with a second; Edit, the editor's own actions;
//! and at the right end Draft, the same everywhere: the problem count,
//! the editor's view entry (Preview or Fit), Discard, and Save. Nothing is
//! hidden: what cannot be used now is greyed with the reason. Each entry
//! is an icon and a word, the word its accessible name. The row never
//! wraps or scrolls: an Add group that does not fit becomes a menu, and an
//! editor with more Add entries than fit may give them as menus from the
//! start.

use eframe::egui::{self, Button, RichText, Sense, Ui, Vec2};
use vc_theme::Theme;

use crate::icons::RibbonIcon;

/// A ribbon entry: a painted icon and a word, the word its accessible
/// name; greyed with `why` when it cannot be used now. `selected` for an
/// armed kind; `drag` lets an Add entry be dragged onto the canvas.
#[allow(clippy::too_many_arguments)]
pub(crate) fn entry(
    ui: &mut Ui,
    theme: &Theme,
    icon: RibbonIcon,
    word: &str,
    selected: bool,
    enabled: bool,
    why: &str,
    drag: bool,
) -> egui::Response {
    let salt = egui::IdSalt::new(("ribbon icon", word));
    let mut button = Button::new((egui::Atom::custom(salt, Vec2::splat(theme.size.icon)), word))
        .selected(selected);
    if drag {
        button = button.sense(Sense::click_and_drag());
    }
    let shown = ui.add_enabled_ui(enabled, |ui| button.atom_ui(ui)).inner;
    let color = if enabled {
        theme.color.control.text
    } else {
        theme.color.text.disabled
    };
    if let Some(r) = shown.rect(salt) {
        crate::icons::paint_ribbon_icon(ui.painter(), r, icon, color, theme);
    }
    shown.response.on_disabled_hover_text(why)
}

/// An entry drawn as its icon alone, where the whole row would not fit
/// with words (D161): the word is still its accessible name, and shows
/// on hover.
pub(crate) fn icon_entry(
    ui: &mut Ui,
    theme: &Theme,
    icon: RibbonIcon,
    word: &str,
    selected: bool,
    enabled: bool,
    why: &str,
) -> egui::Response {
    let salt = egui::IdSalt::new(("ribbon icon", word));
    let button =
        Button::new(egui::Atom::custom(salt, Vec2::splat(theme.size.icon))).selected(selected);
    let shown = ui.add_enabled_ui(enabled, |ui| button.atom_ui(ui)).inner;
    let color = if enabled {
        theme.color.control.text
    } else {
        theme.color.text.disabled
    };
    if let Some(r) = shown.rect(salt) {
        crate::icons::paint_ribbon_icon(ui.painter(), r, icon, color, theme);
    }
    let response = shown.response;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, word));
    if enabled {
        response.on_hover_text(word)
    } else {
        response.on_disabled_hover_text(format!("{word}: {why}"))
    }
}

/// An entry that opens a menu of `content`: an icon and a word, or the
/// icon alone with `short`; `selected` while one of its entries is
/// armed. Greyed with `why`, it opens nothing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn menu(
    ui: &mut Ui,
    theme: &Theme,
    icon: RibbonIcon,
    word: &str,
    short: bool,
    selected: bool,
    enabled: bool,
    why: &str,
    content: impl FnOnce(&mut Ui),
) {
    let response = if short {
        icon_entry(ui, theme, icon, word, selected, enabled, why)
    } else {
        entry(ui, theme, icon, word, selected, enabled, why, false)
    };
    egui::Popup::menu(&response).show(content);
}

/// The width one entry with `word` takes in the row, for deciding whether
/// a group fits before drawing it.
pub(crate) fn entry_width(ui: &Ui, theme: &Theme, word: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let spacing = ui.spacing();
    let pad = spacing.button_padding.x * 2.0 + spacing.item_spacing.x * 2.0 + theme.size.icon;
    ui.ctx().fonts_mut(|f| {
        f.layout_no_wrap(word.to_owned(), font, theme.color.text.primary)
            .size()
            .x
    }) + pad
}

/// The width the entries with `words` take in the row.
pub(crate) fn width<'a>(ui: &Ui, theme: &Theme, words: impl IntoIterator<Item = &'a str>) -> f32 {
    words.into_iter().map(|w| entry_width(ui, theme, w)).sum()
}

/// The Draft group's words, at their widest, for measuring a whole row.
pub(crate) fn draft_words(view: &'static str) -> [&'static str; 4] {
    ["9 problems", view, "Discard", "Save"]
}

/// One kind an editor's Add group offers: armed with a click, placed by
/// the editor. `why` greys it with the reason it cannot be added now; it
/// is listed all the same.
pub(crate) struct AddEntry<K> {
    pub kind: K,
    pub icon: RibbonIcon,
    pub word: String,
    pub why: Option<String>,
}

/// What a drag from an Add entry did this frame.
#[derive(Default)]
pub(crate) struct Dragged {
    /// An entry's drag ended: the editor drops what is armed.
    pub stopped: bool,
}

/// Arm `kind`, or disarm it if it is armed already (one kind at a time).
pub(crate) fn toggle<K: Copy + Eq>(armed: &mut Option<K>, kind: K) {
    *armed = if *armed == Some(kind) {
        None
    } else {
        Some(kind)
    };
}

/// An Add group laid out in the row. A click arms or disarms an entry;
/// with `drag`, dragging one arms it and letting go is reported.
pub(crate) fn add_row<K: Copy + Eq>(
    ui: &mut Ui,
    theme: &Theme,
    entries: &[AddEntry<K>],
    armed: &mut Option<K>,
    drag: bool,
) -> Dragged {
    let mut dragged = Dragged::default();
    for e in entries {
        let response = entry(
            ui,
            theme,
            e.icon,
            &e.word,
            *armed == Some(e.kind),
            e.why.is_none(),
            e.why.as_deref().unwrap_or_default(),
            drag,
        );
        if response.clicked() {
            toggle(armed, e.kind);
        }
        if drag && response.drag_started() {
            *armed = Some(e.kind);
        }
        if drag && response.drag_stopped() {
            dragged.stopped = true;
        }
    }
    dragged
}

/// An Add group as one menu of the ribbon, titled `title`. A click arms
/// or disarms an entry and closes the menu.
pub(crate) fn add_menu<K: Copy + Eq>(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    entries: &[AddEntry<K>],
    armed: &mut Option<K>,
) {
    ui.menu_button(title, |ui| {
        for e in entries {
            let response = entry(
                ui,
                theme,
                e.icon,
                &e.word,
                *armed == Some(e.kind),
                e.why.is_none(),
                e.why.as_deref().unwrap_or_default(),
                false,
            );
            if response.clicked() {
                toggle(armed, e.kind);
                ui.close();
            }
        }
    });
}

/// The editor's view entry in the Draft group: Preview on the Run tab
/// and the layout editor, Fit on the Behaviors tab.
#[derive(Clone, Copy)]
pub(crate) struct View {
    pub icon: RibbonIcon,
    pub word: &'static str,
}

/// What was pressed in the Draft group this frame.
#[derive(Default)]
pub(crate) struct DraftPressed {
    pub save: bool,
    pub discard: bool,
    pub view: bool,
}

/// The Draft group, at the right end of the row: the problem count (each
/// problem on hover), the view entry, Discard, and Save, greyed with
/// `save_why`.
pub(crate) fn draft_group(
    ui: &mut Ui,
    theme: &Theme,
    problems: &[String],
    view: View,
    save_why: Option<&str>,
) -> DraftPressed {
    use RibbonIcon as I;
    let mut pressed = DraftPressed::default();
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let plain = |ui: &mut Ui, icon: I, word: &str, enabled: bool, why: &str| {
            entry(ui, theme, icon, word, false, enabled, why, false)
        };
        pressed.save = plain(
            ui,
            I::Save,
            "Save",
            save_why.is_none(),
            save_why.unwrap_or_default(),
        )
        .clicked();
        pressed.discard = plain(ui, I::Discard, "Discard", true, "").clicked();
        pressed.view = plain(ui, view.icon, view.word, true, "").clicked();
        problem_count(ui, theme, problems);
    });
    pressed
}

/// "No problems", or the count in the problem colour with each on hover.
fn problem_count(ui: &mut Ui, theme: &Theme, problems: &[String]) {
    match problems.len() {
        0 => {
            ui.label(RichText::new("No problems").color(theme.color.text.secondary));
        }
        n => {
            let text = if n == 1 {
                "1 problem".to_owned()
            } else {
                format!("{n} problems")
            };
            ui.label(RichText::new(text).color(theme.color.error.text))
                .on_hover_text(problems.join("\n"));
        }
    }
}
