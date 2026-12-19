//! The Files section of the Settings tab (Goal 15, D159): every file and
//! folder the application reads or writes, where it is, why, and its
//! state. Open to everyone to read (D61); nothing here changes a
//! location.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, Button, Label, RichText, Ui};
use vc_host::{Backend, Locations, Row, Source};
use vc_theme::Theme;

/// The Files section: the rows, and their state as last read.
pub struct Files {
    locations: Option<Locations>,
    backend: Backend,
    /// This application's own rows: its themes and settings file.
    own: Vec<Row>,
    /// Below this free space the runs directory is warned of.
    min_free: u64,
    rows: Vec<Row>,
    /// The state of each row, once read.
    states: Option<Vec<String>>,
    /// The states being read off the UI thread.
    pending: Option<Receiver<Vec<String>>>,
    /// The path last put on the clipboard.
    copied: Option<String>,
}

impl Files {
    pub fn new(
        locations: Option<Locations>,
        backend: Backend,
        own: Vec<Row>,
        min_free: u64,
    ) -> Self {
        Self {
            locations,
            backend,
            own,
            min_free,
            rows: Vec::new(),
            states: None,
            pending: None,
            copied: None,
        }
    }

    /// The recipe folder now in use, after Settings changed it: `dir`,
    /// or the default.
    pub fn set_recipes(&mut self, dir: Option<PathBuf>) {
        if let Some(l) = &mut self.locations {
            let (dir, from) = match dir {
                Some(dir) => (dir, Source::Setting),
                None if l.station.is_some() => (l.recipes_default.clone(), Source::Station),
                None => (l.recipes_default.clone(), Source::Default),
            };
            l.recipes = vc_host::Location {
                place: vc_host::Place::Path(dir),
                from,
            };
            self.states = None;
            self.pending = None;
        }
    }

    /// Make the rows again and read their state off the UI thread.
    pub fn refresh(&mut self) {
        let Some(locations) = &self.locations else {
            return;
        };
        self.rows = locations.rows(&self.own);
        let (tx, rx) = channel();
        let (locations, rows, min_free) = (locations.clone(), self.rows.clone(), self.min_free);
        std::thread::spawn(move || {
            let _ = tx.send(vc_host::states(&locations, &rows, min_free));
        });
        self.states = None;
        self.pending = Some(rx);
    }

    /// Whether the states are still being read.
    pub fn reading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &Theme) {
        if self.states.is_none() && self.pending.is_none() {
            self.refresh();
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(states) => {
                    self.states = Some(states);
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint(),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.pending = None,
            }
        }
        let Some(locations) = &self.locations else {
            ui.label("Where the files are is not known here.");
            return;
        };
        let header = locations.header(self.backend);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Tool").strong());
            match &header.tool {
                Some((title, name, from)) => {
                    ui.label(title);
                    ui.label(name);
                    ui.weak(from);
                }
                None => {
                    ui.label("From flags alone");
                }
            }
            ui.separator();
            ui.label(format!("Version {}", header.version));
            ui.label(header.backend);
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.reading(), Button::new("Refresh"))
                .clicked()
            {
                self.refresh();
            }
            if self.reading() {
                ui.spinner();
                ui.weak("Reading…");
            }
        });
        if let Some(path) = &self.copied {
            ui.colored_label(theme.color.success.text, format!("Copied {path}"));
        }
        ui.add_space(theme.space.s);
        let where_width = theme.size.tray_width * 1.2;
        let state_width = theme.size.tray_width * 0.7;
        let mut copy = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("files")
                .num_columns(4)
                .striped(true)
                .spacing(egui::Vec2::splat(theme.space.s))
                .show(ui, |ui| {
                    ui.label(RichText::new("What").strong());
                    ui.label(RichText::new("Where").strong());
                    ui.label(RichText::new("From").strong());
                    ui.label(RichText::new("State").strong());
                    ui.end_row();
                    for (k, row) in self.rows.iter().enumerate() {
                        ui.label(&row.what);
                        ui.vertical(|ui| {
                            ui.set_max_width(where_width);
                            ui.add(Label::new(row.place.to_string()).wrap());
                            if let Some(path) = row.path() {
                                let r = ui.small_button("Copy");
                                let name = format!("Copy the path of {}", row.what);
                                r.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, &name)
                                });
                                if r.clicked() {
                                    copy = Some(path.display().to_string());
                                }
                            }
                        });
                        ui.label(&row.from);
                        ui.vertical(|ui| {
                            ui.set_max_width(state_width);
                            let state = self.states.as_ref().and_then(|s| s.get(k));
                            match state {
                                Some(text) => {
                                    ui.add(Label::new(text.as_str()).wrap());
                                }
                                None => {
                                    ui.weak("…");
                                }
                            }
                        });
                        ui.end_row();
                    }
                });
        });
        if let Some(path) = copy {
            ui.ctx().copy_text(path.clone());
            self.copied = Some(path);
        }
    }
}

#[cfg(test)]
impl Files {
    /// The path last copied.
    pub fn copied(&self) -> Option<&str> {
        self.copied.as_deref()
    }
}
