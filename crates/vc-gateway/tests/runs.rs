//! Reading recorded runs (Goal 12 step 12.6, D137, D140), from run files
//! and indexes made here with the format's own functions: the filters,
//! a recipe changed since, an index missing or broken and written again,
//! a file of an unknown format listed by name, a run cut short, and CSV.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::{Path, PathBuf};

use vc_api::behavior::BehaviorId;
use vc_api::process_data::{NO_STEP, Row, RowStatus, RunEnd, RunFilter};
use vc_gateway::run_file::{
    self, Column, Footer, Header, INDEX, ReadError, RecipeHeader, Started, StepRecord,
};
use vc_gateway::runs::{self, Runs};

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir(name: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("vc-runs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}

/// One run to write: when it started, on which recipe, how it ended.
struct Spec<'a> {
    /// `2026-12-13T10:14:55`.
    at: &'a str,
    system: &'a str,
    behavior: &'a str,
    recipe: Option<(&'a str, &'a str)>,
    /// `None`: cut short.
    end: Option<&'a str>,
    retries: u8,
}

fn spec(at: &str) -> Spec<'_> {
    Spec {
        at,
        system: "chamber",
        behavior: "process",
        recipe: Some(("descum", "aaaa")),
        end: Some("succeeded"),
        retries: 0,
    }
}

fn header(s: &Spec<'_>) -> Header {
    let id = format!(
        "{}-{}-{}-{}",
        s.at[..10].replace('-', ""),
        s.at[11..].replace(':', ""),
        s.system,
        s.behavior
    );
    Header {
        run: id,
        system: s.system.into(),
        behavior: s.behavior.into(),
        behavior_title: Some("Run process".into()),
        started: Started {
            local: format!("{}.000-05:00", s.at),
            cycle: 1,
        },
        user: Some("operator".into()),
        level: Some("operator".into()),
        tool_run: None,
        recipe: s.recipe.map(|(name, hash)| RecipeHeader {
            name: name.into(),
            hash: hash.into(),
            values: serde_json::json!({ "run": {}, "steps": [] }),
            asked: serde_json::json!([]),
        }),
        steps: vec!["Purge, then wait".into(), "Descum".into()],
        settings: Vec::new(),
        windows: Vec::new(),
        results: Vec::new(),
        period_ms: 100,
        held_period_ms: 1000,
        cycle_ms: 10,
        columns: vec![
            Column {
                name: "mfc_o2.flow".into(),
                title: "O2 flow".into(),
                unit: Some("sccm".into()),
                device: "mfc_o2".into(),
                reading: "flow".into(),
            },
            Column {
                name: "g_chamber.pressure".into(),
                title: "Chamber, \"main\" gauge".into(),
                unit: None,
                device: "g_chamber".into(),
                reading: "pressure".into(),
            },
        ],
        encoding: "raw".into(),
        row_bytes: run_file::row_bytes(2),
        version: "test".into(),
    }
}

fn rows(retries: u8) -> Vec<Row> {
    [(0, NO_STEP), (100, 0), (200, 1), (300, NO_STEP)]
        .into_iter()
        .map(|(t, step)| {
            let mut row = Row::new(0, BehaviorId(0), 1);
            row.t_ms = t;
            row.counted_ms = t / 2;
            row.step = step;
            row.retries = retries;
            row.status = if t == 200 && retries > 0 {
                RowStatus::Held
            } else {
                RowStatus::Running
            };
            row.push(Some(t as f32 / 10.0));
            row.push(if t == 100 { None } else { Some(1.5e-5) });
            row
        })
        .collect()
}

/// Write the run's file and its index lines; its id.
fn write(runs: &Path, s: &Spec<'_>) -> String {
    let h = header(s);
    let folder = runs.join(s.system).join(&s.at[..4]).join(&s.at[5..7]);
    std::fs::create_dir_all(&folder).unwrap();
    let mut bytes = run_file::header_bytes(&h);
    let rows = rows(s.retries);
    for row in &rows {
        run_file::push_row(&mut bytes, row);
    }
    let mut lines = vec![run_file::index_start(&h)];
    if let Some(outcome) = s.end {
        let footer = Footer {
            ended: format!("{}.300-05:00", s.at),
            outcome: outcome.into(),
            cause: (outcome == "aborted").then(|| "abort by operator".into()),
            retries: u32::from(s.retries),
            rows: rows.len() as u64,
            lost_rows: 0,
            duration_ms: 300,
            steps: vec![StepRecord {
                step: 0,
                name: Some("Purge, then wait".into()),
                started_ms: 100,
                counted_ms: 50,
                retries: 0,
            }],
            results: Vec::new(),
        };
        bytes.extend(run_file::footer_bytes(&footer));
        lines.push(run_file::index_end(&footer, &h.run));
    }
    std::fs::write(folder.join(format!("{}.vcrun", h.run)), bytes).unwrap();
    let mut text = std::fs::read_to_string(folder.join(INDEX)).unwrap_or_default();
    for line in lines {
        text.push_str(&line);
        text.push('\n');
    }
    std::fs::write(folder.join(INDEX), text).unwrap();
    h.run
}

/// Ten descum runs (two aborted, three with retries) in December, three
/// oxide etches in November, and a pump-down with no recipe.
fn many(runs: &Path) {
    for n in 0..10 {
        let at = format!("2026-12-{:02}T10:00:00", n + 1);
        let mut s = spec(&at);
        if n < 2 {
            s.end = Some("aborted");
        }
        if (4..7).contains(&n) {
            s.retries = 1;
        }
        write(runs, &s);
    }
    for n in 0..3 {
        let at = format!("2026-11-{:02}T09:00:00", n + 10);
        let mut s = spec(&at);
        s.recipe = Some(("oxide_etch", "bbbb"));
        write(runs, &s);
    }
    let mut s = spec("2026-12-05T08:00:00");
    s.behavior = "pump_down";
    s.recipe = None;
    write(runs, &s);
}

fn ids(list: &[vc_api::process_data::RunSummary]) -> Vec<&str> {
    list.iter().map(|r| r.id.as_str()).collect()
}

#[test]
fn the_filters_list_what_they_say_newest_first() {
    let d = dir("filters");
    many(&d.0);
    let runs = Runs::at(&d.0);
    let all = runs.list(&RunFilter::default());
    assert_eq!(all.len(), 14);
    assert!(all.windows(2).all(|w| w[0].started >= w[1].started));
    let count = |f: RunFilter| runs.list(&f).len();
    let recipe = |r: &str| RunFilter {
        recipe: Some(r.into()),
        ..RunFilter::default()
    };
    assert_eq!(count(recipe("descum")), 10);
    assert_eq!(count(recipe("oxide_etch")), 3);
    assert_eq!(
        count(RunFilter {
            ended: Some(RunEnd::Aborted),
            ..RunFilter::default()
        }),
        2
    );
    assert_eq!(
        count(RunFilter {
            with_retries: true,
            ..RunFilter::default()
        }),
        3
    );
    assert_eq!(
        count(RunFilter {
            behavior: Some("pump_down".into()),
            ..RunFilter::default()
        }),
        1
    );
    assert_eq!(
        count(RunFilter {
            from: Some("2026-12-01".into()),
            to: Some("2026-12-03".into()),
            ..RunFilter::default()
        }),
        3
    );
    assert_eq!(
        count(RunFilter {
            system: Some("loadlock".into()),
            ..RunFilter::default()
        }),
        0
    );
    assert_eq!(
        count(RunFilter {
            text: "OXIDE".into(),
            ..RunFilter::default()
        }),
        3
    );
    // What the list says of one.
    let aborted = runs
        .list(&RunFilter {
            ended: Some(RunEnd::Aborted),
            ..RunFilter::default()
        })
        .pop()
        .unwrap();
    assert_eq!(aborted.cause.as_deref(), Some("abort by operator"));
    assert_eq!((aborted.rows, aborted.duration_ms), (4, Some(300)));
    assert_eq!(aborted.recipe.as_deref(), Some("descum"));
    assert_eq!(aborted.user.as_deref(), Some("operator"));
}

#[test]
fn a_run_on_a_recipe_changed_since_is_marked() {
    let d = dir("changed");
    write(&d.0, &spec("2026-12-01T10:00:00"));
    let mut newer = spec("2026-12-02T10:00:00");
    newer.recipe = Some(("descum", "cccc"));
    write(&d.0, &newer);
    let list = Runs::at(&d.0).list(&RunFilter::default());
    let marks: Vec<(&str, bool)> = list
        .iter()
        .map(|r| (r.recipe_hash.as_deref().unwrap(), r.recipe_changed))
        .collect();
    assert_eq!(marks, [("cccc", false), ("aaaa", true)]);
}

#[test]
fn a_missing_or_broken_index_is_written_again_from_its_files() {
    let d = dir("rebuild");
    many(&d.0);
    let runs = Runs::at(&d.0);
    let before = runs.list(&RunFilter::default());
    let december = d.0.join("chamber/2026/12").join(INDEX);
    std::fs::remove_file(&december).unwrap();
    assert_eq!(runs.list(&RunFilter::default()), before);
    assert!(december.exists(), "written again");
    // A line cut in half, as a power failure leaves it.
    let mut text = std::fs::read_to_string(&december).unwrap();
    text.push_str("{\"line\":\"start\",\"ru");
    std::fs::write(&december, text).unwrap();
    assert_eq!(runs.list(&RunFilter::default()), before);
    let lines = std::fs::read_to_string(&december).unwrap();
    assert!(
        lines
            .lines()
            .all(|l| serde_json::from_str::<serde_json::Value>(l).is_ok())
    );
}

#[test]
fn a_file_of_an_unknown_format_is_listed_by_name_and_the_rest_works() {
    let d = dir("unknown");
    write(&d.0, &spec("2026-12-01T10:00:00"));
    let id = write(&d.0, &spec("2026-12-02T10:00:00"));
    let folder = d.0.join("chamber/2026/12");
    let path = folder.join(format!("{id}.vcrun"));
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[6] = b'7';
    std::fs::write(&path, bytes).unwrap();
    std::fs::remove_file(folder.join(INDEX)).unwrap();
    let runs = Runs::at(&d.0);
    let list = runs.list(&RunFilter::default());
    assert_eq!(list.len(), 2);
    let odd = list.iter().find(|r| r.id == id).unwrap();
    assert!(
        odd.unreadable.as_deref().unwrap().contains("format 7"),
        "{odd:?}"
    );
    assert!(list.iter().any(|r| r.id != id && r.unreadable.is_none()));
    assert_eq!(runs.read(&id), Err(ReadError::UnknownFormat("7".into())));
    // Listed the same from the index written again.
    assert_eq!(runs.list(&RunFilter::default()), list);
}

#[test]
fn a_run_with_no_end_is_cut_short_and_read_to_its_last_row() {
    let d = dir("cut");
    let mut s = spec("2026-12-01T10:00:00");
    s.end = None;
    let id = write(&d.0, &s);
    let runs = Runs::at(&d.0);
    let list = runs.list(&RunFilter {
        ended: Some(RunEnd::CutShort),
        ..RunFilter::default()
    });
    assert_eq!(ids(&list), [id.as_str()]);
    let file = runs.read(&id).unwrap();
    assert_eq!((file.rows.len(), file.footer), (4, None));
}

#[test]
fn a_run_is_read_back_by_its_id() {
    let d = dir("read");
    let id = write(&d.0, &spec("2026-12-01T10:00:00"));
    let runs = Runs::at(&d.0);
    assert_eq!(
        runs.path(&id).unwrap(),
        d.0.join("chamber/2026/12").join(format!("{id}.vcrun"))
    );
    let file = runs.read(&id).unwrap();
    assert_eq!(file.header.run, id);
    assert_eq!(file.rows.len(), 4);
    assert_eq!(file.footer.unwrap().outcome, "succeeded");
    assert!(runs.read("nonsense").is_err());
}

#[test]
fn a_run_as_csv_names_each_column_with_its_unit_and_has_a_row_per_sample() {
    let d = dir("csv");
    let mut s = spec("2026-12-01T10:00:00");
    s.retries = 1;
    let id = write(&d.0, &s);
    let file = Runs::at(&d.0).read(&id).unwrap();
    let text = runs::csv(&file);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "time (s),step,step name,status,retries,step time (s),O2 flow (sccm),\"Chamber, \"\"main\"\" gauge\""
    );
    assert_eq!(lines.len() - 1, file.footer.as_ref().unwrap().rows as usize);
    assert_eq!(lines[1], "0.000,,,running,1,0.000,0,0.000015");
    // Step 1, its name quoted; no pressure: an empty cell.
    assert_eq!(lines[2], "0.100,1,\"Purge, then wait\",running,1,0.050,10,");
    assert_eq!(lines[3], "0.200,2,Descum,held,1,0.100,20,0.000015");

    let out = d.0.join("out");
    // No results: no results CSV.
    let written = runs::export(&file, &out).unwrap();
    assert_eq!(written.len(), 2);
    let [csv, json] = [written[0].clone(), written[1].clone()];
    assert_eq!(csv, out.join(format!("{id}.csv")));
    assert_eq!(std::fs::read_to_string(csv).unwrap(), text);
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(json).unwrap()).unwrap();
    assert_eq!(doc["header"]["run"], id.as_str());
    assert_eq!(doc["footer"]["outcome"], "succeeded");
}
