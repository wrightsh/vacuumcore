# Phase D checks

Codex · 2026-12-31 · Linux · rustc 1.101.0 · 54914ed667a4065efd9dc37cbcbb5ab0e56aa2ac

Two disposable git archives, isolated HOME, copied offline Cargo registry, existing rustup toolchain, default features. Set RUSTUP_HOME before changing HOME. Test debug info and incremental compilation disabled. Run each block from the workspace root. No installed station inspected, no bus opened by the reviewer, no ignored tests or approval changes.

## Baseline

```sh
cargo test --locked -j4 -p vc-gateway -p vc-host -p vc-config -p vc-operator -p vc-bench -p vc-panel -p vc-theme
```

Exit 0, 900 passed, zero failed or ignored in compiled targets. Feature-gated tests can produce empty targets. R17 itemises those. Useful controls include host path precedence and copied folders, recorder memory exhaustion and free-space warnings, every cut through the final row and footer, missing or malformed index rebuild, unknown format listing, idle logout without input, held retry/abort, preview/discard, layout selection without actuation and custom theme warnings.

## Six additional tests

In a second archive use a fresh TMPDIR. Insert the snippets just before the final closing brace of each indicated unit test module, except for settings.rs where the test goes at file scope. For review_history only, make month_runs in crates/vc-gateway/src/runs.rs pub(crate) to inspect its return. No other implementation changes. Tests assert observed behaviour, including defects. Filtering review_ in the operator also selects two existing preview tests.

```sh
cargo test --locked -j4 -p vc-host -p vc-gateway --lib review_
cargo test --locked -p vc-gateway --test settings review_split
cargo test --locked -j4 -p vc-operator review_
```

All six passed. R13 and R14 first ran together. The host suite ran again with the fixture test. The UI tests ran together. The IgH strings exercise location resolution only. Synthetic timestamps, a failed file write and altered run bytes model specific schedules and storage states. They provide no measured incident rates.

### review_identity in crates/vc-host/src/locations.rs

```rust
#[test]
fn review_identity() {
    let resolve = |name: &str, backend: &str| {
        let list = ["--tool", name, "--backend", backend];
        let tool = chosen(&list);
        Locations::resolve(&args(&list), &Start {
            tool: tool.as_ref(), ..Default::default()
        }, &homes()).unwrap()
    };
    let a = resolve("rie","sim");
    let disk = |name: &str| format!("{}/../../tools/{name}", env!("CARGO_MANIFEST_DIR"));
    let b = resolve(&disk("rie"),"sim");
    assert_eq!(a.settings_path(), b.settings_path());
    assert_eq!(a.runs_dir(), b.runs_dir());
    assert_ne!(a.runs_dir(), resolve("test-two-systems","sim").runs_dir());
    let c = resolve(&disk("rie"),"igh");
    let d = resolve(&disk("evaporator"),"igh");
    assert_eq!(c.settings_path(), d.settings_path());
    assert_eq!(c.log_dir(), d.log_dir());
}
```

### review_split in crates/vc-gateway/tests/settings.rs

```rust
#[test]
fn review_split() {
    let mut r = rig("review-split",None,"");
    redeclare(&mut r, |s| {
        s.push(parse_behavior_file(
            r#"{ "settings": [ { "name": "volume", "type": "float",
            "min": 1, "max": 500, "default": 20 } ] }"#)
            .unwrap().settings.remove(0));
    }).unwrap();
    r.save(Level::Engineer,&[None,None,Some(33.)]).unwrap();
    let file = r.dir.join("behaviors/chamber.json");
    assert!(std::fs::read_to_string(&file).unwrap().contains("volume"));
    std::fs::create_dir(r.dir.join("settings.json.tmp")).unwrap();
    assert!(matches!(redeclare(&mut r, |s| {s.remove(2);}),Err(EditError::File(_))));
    assert!(!std::fs::read_to_string(&file).unwrap().contains("volume"));
    assert_eq!(r.file().unwrap()["chamber"]["volume"],33.);
    assert_eq!(r.gateway.library().unwrap().behaviors().owner("chamber")
        .unwrap().file().settings.len(),3);
}
```

### review_history in crates/vc-gateway/src/run_file.rs

```rust
#[test]
fn review_history() {
    let mut bytes = file(true);
    let offset = header_bytes(&header(2)).len();
    bytes.drain(offset..offset + row_bytes(2));
    let read = parse(&bytes).unwrap();
    assert_eq!(read.rows.len(),1);
    assert_eq!(read.footer,Some(footer()));
    let dir = std::env::temp_dir().join(format!("review-{}",std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join(format!("{}.vcrun",header(2).run)), file(true)).unwrap();
    std::fs::write(dir.join(INDEX), "").unwrap();
    assert!(crate::runs::month_runs(&dir,&Vec::new).is_empty());
    std::fs::write(dir.join(INDEX), "{").unwrap();
    assert_eq!(crate::runs::month_runs(&dir,&Vec::new).len(),1);
}
```

### review_idle in apps/vc-operator/src/app.rs

```rust
#[test]
fn review_idle() {
    let mut h = demo_as(Session::login(vc_api::Level::Service), "dark");
    steps(&mut h,4);
    h.state_mut().last_input = -1.0e9;
    h.event(egui::Event::PointerMoved(egui::pos2(50.,50.)));
    steps(&mut h,2);
    assert!(h.state().session.is_logged_in());
    h.state_mut().last_input = -1.0e9;
    steps(&mut h,3);
    assert!(!h.state().session.is_logged_in());
}
```

### review_handoff in apps/vc-operator/src/app.rs

```rust
#[test]
fn review_handoff() {
    let mut h = layout_editing();
    h.state_mut().log_out();
    steps(&mut h,3);
    assert!(h.state().manual.editing());
    let cell = layout_cell(&h);
    let from = h.get_by_label("chamber.v_vent Closed").rect().center();
    drag(&mut h,from,from + egui::vec2(2.0 * cell,0.0));
    assert_eq!(drafted_place(&h,"v_vent").1.at,[24,6]);
    button(&h,"Save").click();
    steps(&mut h,4);
    assert!(h.state().manual.editing());
    h.state_mut().log_in(Session::login(vc_api::Level::Admin));
    steps(&mut h,3);
    button(&h,"Save").click();
    steps(&mut h,5);
    assert!(!h.state().manual.editing());
    let layout = h.state().gateway.layout().unwrap().def().unwrap();
    assert_eq!(layout.systems[0].1.devices.iter().find(|p| p.name=="v_vent").unwrap().at,[24,6]);
}
```

### review_fixtures in crates/vc-host/src/load.rs

```rust
#[test]
fn review_fixtures() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/bench");
    let mut folders = vec![base.clone()];
    for item in std::fs::read_dir(&base).unwrap() {
        let path = item.unwrap().path();
        if path.join("tool.toml").exists() { folders.push(path); }
    }
    assert_eq!(folders.len(),15);
    for dir in folders { load(&dir).unwrap(); }
}
```

## Seventh test in a separate pass

After the six tests above, append this test to crates/vc-gateway/tests/recorder.rs. In the disposable copy only, in crates/vc-gateway/src/ring_drain.rs:109 replace `p.event(&event, time)` with `p.event(&event, SystemTime::UNIX_EPOCH + Duration::from_secs(1800000000))` to pin only the process event clock. Leave the host clock and logging code unchanged. Run `cargo test --locked -p vc-gateway --test recorder review_restart`. One passed. Both starts reference the first run, despite distinct files. This forces the collision precondition and does not establish its incidence.

```rust
#[test]
fn review_restart() {
    let mut a = demo("review-restart");
    let run = |r: &mut Rig| {
        r.act("chamber","pump_down",BehaviorAction::Start);
        r.cycles(30);
        r.act("chamber","pump_down",BehaviorAction::Halt);
        r.cycles(5);
        r.close();
    };
    run(&mut a);
    let mut b = demo_in(a.dir.clone(),true);
    run(&mut b);
    let files = b.files("chamber");
    let starts = b.logged_starts();
    assert_eq!(files.len(),2);
    assert_eq!(starts.len(),2);
    assert_eq!(starts[0]["run"],files[0].0);
    assert_eq!(starts[1]["run"],files[0].0);
    assert_eq!(files[1].1.header.run,format!("{}-2",files[0].0));
}
```

## Reading the criteria register

Use the following baseline Cargo test filters alongside the cited source sections. A component check covers only the named behaviour. All historical judgements are preserved.

| Review | Criteria | Representative passing filters and boundaries |
|---|---|---|
| R13 | G15-01–12, 14 | a_copied_tool_folder_runs_from_disk, a_flag_comes_before_the_tool_file_by_file, the_recipe_folder_is_the_flag_then_the_station_file_then_the_default, a_station_file_that_differs_from_the_tool_folder_s_is_marked. Path comparisons do not establish correct migration. |
| R14 | G12-01–10, 13, 22, 24 | a_recipe_run_leaves_one_file_with_its_header_rows_and_footer, a_held_and_retried_run_has_its_rows_held_its_retry_and_the_held_period, an_aborted_run_has_rows_through_on_abort_and_says_by_whom, a_run_with_no_recipe_has_one_column_and_a_behavior_with_no_log_no_file, a_run_the_tool_started_has_the_tools_run_and_its_starter, a_missing_or_broken_index_is_written_again_from_its_files, a_run_as_csv_names_each_column_with_its_unit_and_has_a_row_per_sample, a_file_of_an_unknown_format_is_listed_by_name_and_the_rest_works. A normal run joins correctly. G12-02 fails under repeated timestamps across sessions. |
| R15 | G04-02–04, G05-07, G10-07–08, 13 | the_tray_shows_the_interlocks_and_why_a_command_is_blocked, a_system_behavior_in_manual_is_greyed_and_says_so, each_level_has_its_own_idle_logout. G05-07 fails under overdue input, even though the ordinary idle case passes. |
| R16 | G04-07–10, G10-09–11, G14-01, 09–12, 14–15, 19 | applying_a_theme_sets_the_egui_style_and_switching_replaces_it, an_object_is_dragged_on_whole_cells_and_a_drop_on_another_goes_back, at_engineer_the_layouts_edit_is_greyed_with_the_level_it_needs, a_device_dragged_moves_by_whole_cells_and_off_the_grid_is_put_back, a_saved_layout_is_drawn_without_a_restart. No installed screen comparison. |
| R17 | Goals 1–4 and later load-specific trials | R17 fixture matrix and differential configuration tests for hold, sccm and type J. Physical criteria remain open. |
