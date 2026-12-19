//! The recorder (Goal 12, D135): a thread that writes a file per run of
//! a behavior with a log shape, and the index of each month's runs, so
//! that neither the cyclic task nor the screen waits for the disk.
//!
//! The ring drain hands it, in order, the rows the task sent and the
//! start and end of each run (`crate::process`). A run's file is opened
//! at its start, its rows are written as they come and flushed once a
//! second, and its footer and the index's end line are written at its
//! end. A run whose behavior has results keeps a copy of its rows, up to
//! [`RecorderLimits::result_rows`], to calculate them from when it ends
//! (Goal 13, D144). Rows that come before their run's start wait in memory, up to a
//! bound.
//!
//! When it cannot write (a full disk, permissions), what it has waits in
//! memory up to a bound and is tried again each second; rows past the
//! bound are counted in the run's `lost_rows`, and
//! [`Recorder::problem`] says what is wrong. Commands, runs, and All off
//! are not affected: nothing in control reads process data. Nothing is
//! ever deleted. At startup, each run the index started and never ended
//! gets an end line, "cut short".

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, SecondsFormat};
use serde_json::{Value, json};
use vc_api::process_data::Row;

use crate::results;
use crate::run_file::{self, Footer, Header, INDEX, Steps};

/// How often rows are written and synced, and a failing write retried.
const FLUSH_EVERY: Duration = Duration::from_secs(1);

/// How often the free space is looked at.
const SPACE_EVERY: Duration = Duration::from_secs(60);

/// Below this much free space in the runs directory the status bar says
/// so (D135); a station setting.
pub const DEFAULT_MIN_FREE_BYTES: u64 = 5_000_000_000;

/// How much the recorder holds in memory while it cannot write, or while
/// rows wait for their run's start.
#[derive(Clone, Copy, Debug)]
pub struct RecorderLimits {
    /// Messages between the ring drain and the writer.
    pub channel: usize,
    /// Bytes of rows, headers, and footers not yet written, over every
    /// run: 64 MB, about 14 hours of a 30-entry run at 10 rows a second.
    pub memory: usize,
    /// Rows kept while their run's start has not come.
    pub early_rows: usize,
    /// Below this free space the status bar warns.
    pub min_free_bytes: u64,
    /// Bytes of rows kept, per run, to calculate its results from: 32 MB,
    /// over 7 hours of a 30-entry run at 10 rows a second. Past it the
    /// run's results have no value, and say why.
    pub result_rows: usize,
}

impl Default for RecorderLimits {
    fn default() -> Self {
        Self {
            channel: 4096,
            memory: 64 << 20,
            early_rows: 16_384,
            min_free_bytes: DEFAULT_MIN_FREE_BYTES,
            result_rows: 32 << 20,
        }
    }
}

/// A run begins: what its file's header says.
#[derive(Clone, Debug)]
pub(crate) struct Opening {
    pub system: u16,
    pub run: u32,
    pub started: DateTime<Local>,
    pub header: Header,
}

/// A run ended.
#[derive(Clone, Debug)]
pub(crate) struct Ending {
    pub system: u16,
    pub run: u32,
    pub ended: DateTime<Local>,
    pub outcome: &'static str,
    pub cause: Option<String>,
}

pub(crate) enum Msg {
    Open(Box<Opening>),
    Rows(Vec<Row>),
    End(Box<Ending>),
    /// Rows the task dropped (its ring was full) since the last report:
    /// counted in every run being recorded.
    TaskLost(u64),
    /// Write what is left and stop. The ring drain may still hold a way
    /// to the writer, so it does not stop by itself.
    Close,
}

/// What the writer thread tells the gateway.
#[derive(Default)]
struct Shared {
    problem: Mutex<Option<String>>,
    low_space: Mutex<Option<String>>,
    /// Rows the channel had no room for, not yet counted in a run.
    channel_lost: AtomicU64,
    /// Files whose footer has been written, for tests and the screens.
    finished: AtomicU64,
    /// The runs whose file is being written: listed as running.
    open: Arc<Mutex<Vec<String>>>,
}

/// The writer thread and the way to it. Dropping it, or
/// [`Recorder::close`], writes what it can and syncs.
pub struct Recorder {
    dir: PathBuf,
    tx: Option<SyncSender<Msg>>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// The sending side, for the ring drain.
#[derive(Clone)]
pub(crate) struct RecorderLink {
    tx: SyncSender<Msg>,
    shared: Arc<Shared>,
}

impl RecorderLink {
    /// Hand `msg` to the writer. Never blocks: rows that find no room are
    /// counted in their runs' `lost_rows`; a start or an end that finds
    /// none is lost, and the run is not recorded or is cut short.
    pub fn send(&self, msg: Msg) {
        if let Err(TrySendError::Full(msg) | TrySendError::Disconnected(msg)) =
            self.tx.try_send(msg)
            && let Msg::Rows(rows) = msg
        {
            let n = u64::try_from(rows.len()).unwrap_or(u64::MAX);
            self.shared.channel_lost.fetch_add(n, Ordering::Relaxed);
        }
    }
}

impl Recorder {
    /// Start recording into `dir`, created when the first run starts. A
    /// directory that cannot be written is not an error here: the
    /// recorder says so through [`Recorder::problem`] and keeps trying.
    pub fn start(dir: impl Into<PathBuf>) -> std::io::Result<Self> {
        Self::start_with(dir, RecorderLimits::default())
    }

    pub fn start_with(dir: impl Into<PathBuf>, limits: RecorderLimits) -> std::io::Result<Self> {
        let dir = dir.into();
        let (tx, rx) = std::sync::mpsc::sync_channel(limits.channel.max(1));
        let shared = Arc::new(Shared::default());
        let writer = Writer {
            dir: dir.clone(),
            shared: Arc::clone(&shared),
            limits,
            runs: Vec::new(),
            early: VecDeque::new(),
            next_flush: Instant::now() + FLUSH_EVERY,
            next_space: Instant::now(),
        };
        let thread = std::thread::Builder::new()
            .name("vc-recorder".into())
            .spawn(move || writer.run(&rx))?;
        Ok(Self {
            dir,
            tx: Some(tx),
            shared,
            thread: Some(thread),
        })
    }

    /// The runs directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub(crate) fn link(&self) -> Option<RecorderLink> {
        Some(RecorderLink {
            tx: self.tx.clone()?,
            shared: Arc::clone(&self.shared),
        })
    }

    /// What stops process data being written, or `None` while it is.
    pub fn problem(&self) -> Option<String> {
        lock(&self.shared.problem).clone()
    }

    /// A warning that the runs directory is short of space, or `None`.
    pub fn low_space(&self) -> Option<String> {
        lock(&self.shared.low_space).clone()
    }

    /// What reads the runs this recorder writes (Goal 12, D137).
    pub fn runs(&self) -> crate::runs::Runs {
        crate::runs::Runs::new(self.dir.clone(), Arc::clone(&self.shared.open))
    }

    /// Run files finished since the start: footer and index end written.
    pub fn finished(&self) -> u64 {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// Write what is left, sync, and stop the thread. A run still open
    /// stays without a footer: cut short.
    pub fn close(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(tx) = self.tx.take() {
            // Waits only for room in the channel, which the writer empties.
            let _ = tx.send(Msg::Close);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn rfc3339(t: &DateTime<Local>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, false)
}

/// One run, from its start until all of it is on disk.
struct RunState {
    system: u16,
    run: u32,
    header: Header,
    /// Its month's folder.
    folder: PathBuf,
    /// Its file, once created.
    file: Option<File>,
    path: Option<PathBuf>,
    /// Rows, then the footer, not yet in the file; the header is written
    /// when the file is created.
    pending: Vec<u8>,
    /// Lines for the month's index not yet written.
    index: Vec<String>,
    unsynced: bool,
    rows: u64,
    lost: u64,
    last: Option<(u32, u8)>,
    steps: Steps,
    /// The rows as stored, for its results; `None` when it has none, or
    /// once they passed the bound.
    kept: Option<Vec<u8>>,
    /// The kept rows passed the bound.
    kept_over: bool,
    /// The footer has been added to `pending`.
    ended: bool,
}

impl RunState {
    fn done(&self) -> bool {
        self.ended && self.file.is_some() && self.pending.is_empty() && self.index.is_empty()
    }

    /// Create the file, `<id>.vcrun`, or `<id>-2.vcrun` if that is taken,
    /// and write the header and the index's start line.
    fn create(&mut self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        let base = self.header.run.clone();
        let mut n = 1;
        let (file, path) = loop {
            let id = if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            let path = self.folder.join(format!("{id}.{}", run_file::EXTENSION));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    self.header.run = id;
                    break (file, path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => return Err(e),
            }
        };
        // An end line made before the file was: it names the file.
        for line in &mut self.index {
            if let Ok(Value::Object(mut map)) = serde_json::from_str::<Value>(line) {
                map.insert("run".into(), json!(self.header.run));
                *line = Value::Object(map).to_string();
            }
        }
        let mut file = file;
        file.write_all(&run_file::header_bytes(&self.header))?;
        self.file = Some(file);
        self.path = Some(path);
        self.index.insert(0, run_file::index_start(&self.header));
        self.unsynced = true;
        Ok(())
    }

    /// Write what is pending.
    fn write(&mut self) -> std::io::Result<()> {
        if self.file.is_none() {
            self.create()?;
        }
        if let Some(file) = &mut self.file
            && !self.pending.is_empty()
        {
            file.write_all(&self.pending)?;
            self.pending.clear();
            self.unsynced = true;
        }
        if !self.index.is_empty() {
            let mut index = OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.folder.join(INDEX))?;
            let mut text = self.index.join("\n");
            text.push('\n');
            index.write_all(text.as_bytes())?;
            self.index.clear();
        }
        Ok(())
    }

    fn sync(&mut self) {
        if let Some(file) = &self.file
            && self.unsynced
        {
            // A failed sync shows up as a failed write soon enough.
            let _ = file.sync_data();
        }
        self.unsynced = false;
    }
}

struct Writer {
    dir: PathBuf,
    shared: Arc<Shared>,
    limits: RecorderLimits,
    runs: Vec<RunState>,
    /// Rows whose run's start has not come, oldest first.
    early: VecDeque<Row>,
    next_flush: Instant,
    next_space: Instant,
}

impl Writer {
    fn run(mut self, rx: &Receiver<Msg>) {
        cut_short(&self.dir);
        loop {
            let wait = self.next_flush.saturating_duration_since(Instant::now());
            let mut closing = false;
            match rx.recv_timeout(wait) {
                Ok(Msg::Close) | Err(RecvTimeoutError::Disconnected) => closing = true,
                Ok(msg) => self.take(msg),
                Err(RecvTimeoutError::Timeout) => {}
            }
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Close => closing = true,
                    msg => self.take(msg),
                }
            }
            if closing {
                break;
            }
            let now = Instant::now();
            if now >= self.next_flush {
                self.flush();
                self.next_flush = now + FLUSH_EVERY;
            }
            if now >= self.next_space {
                self.check_space();
                self.next_space = now + SPACE_EVERY;
            }
        }
        // Closing: one last try.
        self.flush();
    }

    /// Bytes held in memory.
    fn memory(&self) -> usize {
        self.runs.iter().map(|r| r.pending.len()).sum()
    }

    fn take(&mut self, msg: Msg) {
        let lost = self.shared.channel_lost.swap(0, Ordering::Relaxed);
        self.count_lost(lost);
        match msg {
            Msg::Open(opening) => self.open(*opening),
            Msg::Rows(rows) => rows.into_iter().for_each(|row| self.row(row)),
            Msg::End(ending) => self.end(&ending),
            Msg::TaskLost(n) => self.count_lost(n),
            Msg::Close => {}
        }
    }

    fn count_lost(&mut self, n: u64) {
        if n == 0 {
            return;
        }
        for run in self.runs.iter_mut().filter(|r| !r.ended) {
            run.lost += n;
        }
    }

    fn open(&mut self, o: Opening) {
        // Rows of an earlier run of the system that never started here
        // will not be recorded.
        self.early
            .retain(|r| !(r.system == o.system && r.run < o.run));
        let folder = run_file::month_dir(&self.dir, &o.header.system, &o.started);
        let kept = (!o.header.results.is_empty()).then(Vec::new);
        self.runs.push(RunState {
            system: o.system,
            run: o.run,
            header: o.header,
            folder,
            file: None,
            path: None,
            pending: Vec::new(),
            index: Vec::new(),
            unsynced: false,
            rows: 0,
            lost: 0,
            last: None,
            steps: Steps::default(),
            kept,
            kept_over: false,
            ended: false,
        });
        let (mine, others): (VecDeque<Row>, VecDeque<Row>) = std::mem::take(&mut self.early)
            .into_iter()
            .partition(|r| r.system == o.system && r.run == o.run);
        self.early = others;
        for row in mine {
            self.row(row);
        }
    }

    fn row(&mut self, row: Row) {
        let memory = self.memory();
        let limit = self.limits.memory;
        let Some(run) = self
            .runs
            .iter_mut()
            .find(|r| r.system == row.system && r.run == row.run && !r.ended)
        else {
            if self.early.len() >= self.limits.early_rows {
                self.early.pop_front();
            }
            self.early.push_back(row);
            return;
        };
        if memory + run.header.row_bytes > limit {
            run.lost += 1;
            return;
        }
        run_file::push_row(&mut run.pending, &row);
        if let Some(kept) = &mut run.kept {
            if kept.len() + run.header.row_bytes > self.limits.result_rows {
                run.kept = None;
                run.kept_over = true;
            } else {
                run_file::push_row(kept, &row);
            }
        }
        run.rows += 1;
        run.steps
            .row(row.t_ms, row.step, row.counted_ms, row.retries);
        run.last = Some((row.t_ms, row.retries));
    }

    fn end(&mut self, e: &Ending) {
        let Some(run) = self
            .runs
            .iter_mut()
            .find(|r| r.system == e.system && r.run == e.run && !r.ended)
        else {
            return;
        };
        let (duration_ms, retries) = run.last.unwrap_or((0, 0));
        let steps = std::mem::take(&mut run.steps).finish(&run.header.steps);
        let results = if run.kept_over {
            let mb = self.limits.result_rows >> 20;
            results::no_values(
                &run.header,
                &format!("the run was longer than the {mb} MB of rows kept for its results"),
            )
        } else if let Some(kept) = run.kept.take() {
            let rows = run_file::decode_rows(&kept, run.header.row_bytes);
            results::calculate(&run.header, &rows, e.outcome, run.lost)
        } else {
            Vec::new()
        };
        let footer = Footer {
            ended: rfc3339(&e.ended),
            outcome: e.outcome.to_owned(),
            cause: e.cause.clone(),
            retries: u32::from(retries),
            rows: run.rows,
            lost_rows: run.lost,
            duration_ms: u64::from(duration_ms),
            steps,
            results,
        };
        run.pending.extend(run_file::footer_bytes(&footer));
        // Named again if the file, made later, takes another name.
        run.index
            .push(run_file::index_end(&footer, &run.header.run));
        run.ended = true;
        // Written at once, so a run that ends is on disk within a flush.
        self.next_flush = Instant::now();
    }

    fn flush(&mut self) {
        let mut problem = None;
        // Files are made, and named as open, before any start line reaches
        // an index: a reader that sees a start line with no end and no open
        // file takes the run as cut short.
        for run in &mut self.runs {
            if run.file.is_none()
                && let Err(e) = run.create()
            {
                problem = Some(format!("{}: {e}", run.folder.display()));
            }
        }
        self.publish_open();
        for run in &mut self.runs {
            if let Err(e) = run.write() {
                let at = run.path.as_ref().map_or(&run.folder, |p| p);
                problem = Some(format!("{}: {e}", at.display()));
                continue;
            }
            run.sync();
        }
        let before = self.runs.len();
        self.runs.retain(|r| !r.done());
        self.publish_open();
        let finished = u64::try_from(before - self.runs.len()).unwrap_or(0);
        self.shared.finished.fetch_add(finished, Ordering::AcqRel);
        *lock(&self.shared.problem) = problem;
    }

    /// Name the runs whose files exist as the ones being written.
    fn publish_open(&self) {
        *lock(&self.shared.open) = self
            .runs
            .iter()
            .filter(|r| r.file.is_some())
            .map(|r| r.header.run.clone())
            .collect();
    }

    fn check_space(&mut self) {
        let warning = free_bytes(&self.dir)
            .filter(|free| *free < self.limits.min_free_bytes)
            .map(|free| {
                format!(
                    "{:.1} GB free in {} (warning below {:.1} GB)",
                    free as f64 / 1e9,
                    self.dir.display(),
                    self.limits.min_free_bytes as f64 / 1e9
                )
            });
        *lock(&self.shared.low_space) = warning;
    }
}

/// Free space for an unprivileged writer where `dir` is, or its nearest
/// existing parent.
#[cfg(unix)]
pub fn free_bytes(dir: &Path) -> Option<u64> {
    let mut at = Some(dir);
    while let Some(path) = at {
        if path.exists() {
            let stat = rustix::fs::statvfs(path).ok()?;
            return Some(stat.f_bavail.saturating_mul(stat.f_frsize));
        }
        at = path.parent();
    }
    None
}

#[cfg(not(unix))]
pub fn free_bytes(_: &Path) -> Option<u64> {
    None
}

/// Every month's index under `dir`: `<system>/<year>/<month>/index.jsonl`.
pub(crate) fn indexes(dir: &Path) -> Vec<PathBuf> {
    let children = |p: &Path| -> Vec<PathBuf> {
        let Ok(read) = std::fs::read_dir(p) else {
            return Vec::new();
        };
        let mut out: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        out.sort();
        out
    };
    let mut out = Vec::new();
    for system in children(dir) {
        for year in children(&system) {
            for month in children(&year) {
                let index = month.join(INDEX);
                if index.is_file() {
                    out.push(index);
                }
            }
        }
    }
    out
}

/// Give each run an index started and never ended an end line, "cut
/// short" (D136): the application stopped without writing its footer.
fn cut_short(dir: &Path) {
    for index in indexes(dir) {
        let Ok(text) = std::fs::read_to_string(&index) else {
            continue;
        };
        let mut open: Vec<String> = Vec::new();
        for line in text.lines() {
            let Ok(Value::Object(map)) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let run = map.get("run").and_then(Value::as_str).map(str::to_owned);
            match (map.get("line").and_then(Value::as_str), run) {
                (Some("start"), Some(run)) => open.push(run),
                (Some("end"), Some(run)) => open.retain(|r| *r != run),
                _ => {}
            }
        }
        if open.is_empty() {
            continue;
        }
        let lines: String = open
            .iter()
            .map(|run| {
                format!(
                    "{}\n",
                    json!({ "line": "end", "run": run, "outcome": "cut short" })
                )
            })
            .collect();
        if let Ok(mut file) = OpenOptions::new().append(true).open(&index) {
            let _ = file.write_all(lines.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use vc_api::behavior::BehaviorId;

    use super::*;
    use crate::run_file::{Column, Started};

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vc-rec-unit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn opening(run: u32) -> Opening {
        let started = Local::now();
        Opening {
            system: 0,
            run,
            started,
            header: Header {
                run: format!("unit-{run}"),
                system: "chamber".into(),
                behavior: "process".into(),
                behavior_title: None,
                started: Started {
                    local: rfc3339(&started),
                    cycle: 0,
                },
                user: None,
                level: None,
                tool_run: None,
                recipe: None,
                steps: Vec::new(),
                settings: Vec::new(),
                windows: Vec::new(),
                results: Vec::new(),
                period_ms: 100,
                held_period_ms: 1000,
                cycle_ms: 10,
                columns: vec![Column {
                    name: "g.pressure".into(),
                    title: "g Pressure".into(),
                    unit: Some("Torr".into()),
                    device: "g".into(),
                    reading: "pressure".into(),
                }],
                encoding: "raw".into(),
                row_bytes: run_file::row_bytes(1),
                version: "test".into(),
            },
        }
    }

    fn rows(run: u32, from: u32, n: u32) -> Vec<Row> {
        (from..from + n)
            .map(|t| {
                let mut row = Row::new(0, BehaviorId(0), run);
                row.t_ms = t * 100;
                row.push(Some(t as f32));
                row
            })
            .collect()
    }

    fn end(run: u32) -> Ending {
        Ending {
            system: 0,
            run,
            ended: Local::now(),
            outcome: "succeeded",
            cause: None,
        }
    }

    fn wait(what: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !what() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        what()
    }

    fn files(dir: &Path) -> Vec<run_file::RunFile> {
        let mut out = Vec::new();
        for index in indexes(dir) {
            for e in std::fs::read_dir(index.parent().unwrap())
                .unwrap()
                .flatten()
            {
                if e.path().extension().is_some_and(|x| x == "vcrun") {
                    out.push(run_file::read(&e.path()).unwrap());
                }
            }
        }
        out
    }

    #[test]
    fn rows_before_their_start_are_kept_and_written() {
        let dir = dir("early");
        let recorder = Recorder::start(&dir).unwrap();
        let link = recorder.link().unwrap();
        link.send(Msg::Rows(rows(1, 0, 3)));
        link.send(Msg::Open(Box::new(opening(1))));
        link.send(Msg::Rows(rows(1, 3, 2)));
        link.send(Msg::End(Box::new(end(1))));
        recorder.close();
        let files = files(&dir);
        assert_eq!(files.len(), 1);
        let t: Vec<u32> = files[0].rows.iter().map(|r| r.t_ms).collect();
        assert_eq!(t, [0, 100, 200, 300, 400]);
        assert_eq!(files[0].footer.as_ref().unwrap().rows, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn while_it_cannot_write_rows_wait_up_to_the_bound_then_count_as_lost() {
        use std::os::unix::fs::PermissionsExt;
        let dir = dir("bound");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let writable = || {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        if std::fs::write(dir.join("probe"), b"").is_ok() {
            writable();
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let limits = RecorderLimits {
            memory: 4 * run_file::row_bytes(1),
            ..RecorderLimits::default()
        };
        let recorder = Recorder::start_with(&dir, limits).unwrap();
        let link = recorder.link().unwrap();
        link.send(Msg::Open(Box::new(opening(1))));
        link.send(Msg::Rows(rows(1, 0, 10)));
        assert!(wait(|| recorder.problem().is_some()), "a problem");
        // Room again: what waited is written, and the end with it.
        writable();
        link.send(Msg::End(Box::new(end(1))));
        assert!(wait(|| recorder.finished() == 1), "finished");
        assert_eq!(recorder.problem(), None);
        recorder.close();
        let files = files(&dir);
        let footer = files[0].footer.as_ref().unwrap();
        assert_eq!((footer.rows, footer.lost_rows), (4, 6));
        assert_eq!(files[0].rows.len(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn below_the_free_space_set_the_recorder_warns() {
        let dir = dir("space");
        let limits = RecorderLimits {
            min_free_bytes: u64::MAX,
            ..RecorderLimits::default()
        };
        let recorder = Recorder::start_with(&dir, limits).unwrap();
        assert!(wait(|| recorder.low_space().is_some()));
        assert!(recorder.low_space().unwrap().contains("GB free"));
        recorder.close();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
