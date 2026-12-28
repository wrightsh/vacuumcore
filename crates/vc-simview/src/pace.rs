//! Pause and step (D220): the simulator stands still between two cycles, and
//! bus time with it.

use egui::{Button, RichText, Ui};
use vc_sim::PaceHandle;
use vc_theme::Theme;

use crate::{Did, SimView};

/// The step that is given in bus time, not in cycles.
const SECOND_MS: u64 = 1000;

impl SimView {
    /// Paused, or in a step, after which it is paused: for the application to
    /// say so with this window shut too.
    pub fn is_paused(&self) -> bool {
        self.pace.as_ref().is_some_and(PaceHandle::is_paused)
    }

    pub(crate) fn pause_or_resume(&mut self) {
        let Some(pace) = &self.pace else {
            return;
        };
        if !pace.is_paused() {
            pace.pause();
            self.pause_to_tell = true;
            return;
        }
        pace.resume();
        self.tell_pause();
        let next = Some(self.now.cycle + 1);
        self.did_pace("resumed", None, next);
    }

    fn step(&mut self, cycles: u64) {
        let taken = self.pace.as_ref().is_some_and(|pace| pace.step(cycles));
        if taken {
            self.tell_pause();
            // After those of a step that has not ended.
            let next = Some(self.now.cycle + 1);
            self.did_pace("stepped", Some(cycles), next);
        }
    }

    /// Report a pause with the last cycle before it. Once the loop is known to
    /// stand still that is exact; what is done before it is known tells it as
    /// of the latest cycle there is.
    pub(crate) fn tell_pause(&mut self) {
        if std::mem::take(&mut self.pause_to_tell) {
            self.did_pace("paused", None, Some(self.now.cycle));
        }
    }

    fn did_pace(&mut self, event: &'static str, count: Option<u64>, cycle: Option<u64>) {
        self.done.push(Did {
            event,
            count,
            cycle,
            ..Did::default()
        });
    }

    /// Pause or Resume, and the steps, which are there only while it is
    /// paused.
    pub(crate) fn pace_controls(&mut self, ui: &mut Ui, theme: &Theme) {
        let Some(pace) = &self.pace else {
            return;
        };
        let (paused, left) = (pace.is_paused(), pace.left());
        let word = if paused { "Resume" } else { "Pause" };
        if ui.button(word).on_hover_text("Space").clicked() {
            self.pause_or_resume();
        }
        let second = SECOND_MS / u64::from(self.cycle_ms.max(1));
        let steps = [("1 cycle", 1), ("10 cycles", 10), ("1 s", second.max(1))];
        ui.label("Step");
        for (text, cycles) in steps {
            let button = ui.add_enabled(paused, Button::new(text));
            let what = format!("Run {text}, then stand still");
            button.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, paused, format!("Step {text}"))
            });
            if button.on_hover_text(what).clicked() {
                self.step(cycles);
            }
        }
        if paused {
            let text = if left > 0 { "Stepping" } else { "Paused" };
            ui.label(RichText::new(text).color(theme.color.warning.text).strong());
        }
    }
}
