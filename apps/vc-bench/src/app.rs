//! The bench window: the shared panel over a cyclic task hosted in this
//! process.

use eframe::egui::Ui;
use vc_api::local::ClientEnd;
use vc_panel::Panel;
use vc_rt::RunnerHandle;

pub struct BenchApp {
    panel: Panel,
    client: ClientEnd,
    /// Dropped with the app; dropping it runs the shutdown cycles.
    runner: Option<RunnerHandle>,
    backend_label: String,
}

impl BenchApp {
    pub fn new(
        client: ClientEnd,
        runner: Option<RunnerHandle>,
        backend_label: String,
        cycle_rate_hz: f64,
    ) -> Self {
        BenchApp {
            panel: Panel::new(client.description().clone(), cycle_rate_hz),
            client,
            runner,
            backend_label,
        }
    }
}

impl eframe::App for BenchApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let stopped = self.runner.as_ref().is_some_and(RunnerHandle::is_finished);
        self.panel
            .show(ui, &mut self.client, &self.backend_label, stopped);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Stop explicitly rather than rely on drop order inside eframe.
        if let Some(runner) = self.runner.take() {
            let _ = runner.stop();
        }
        // The timing of the whole run, for the record.
        let (t, cycles) = (self.panel.snapshot.timing, self.panel.snapshot.cycle);
        println!(
            "{cycles} cycles: period min {} / mean {} / max {} µs, max latency {} µs, overruns {}",
            t.period_min_ns / 1000,
            t.period_mean_ns / 1000,
            t.period_max_ns / 1000,
            t.latency_max_ns / 1000,
            t.overruns
        );
    }
}
