//! Every bus file and tool folder in `tools/` resolves against the
//! built-in catalogue.

use std::path::Path;

use vc_config::{Catalogue, Direction, resolve};

/// A bus file, by its path under `tools/`.
fn load(name: &str) -> vc_config::ResolvedBus {
    let path = tools_dir().join(name);
    let text = std::fs::read_to_string(&path).expect("read the bus file");
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    resolve(name, &text, &catalogue).expect("bus file resolves")
}

/// The files under `tools/`, as paths relative to it.
fn every_file() -> Vec<String> {
    let base = tools_dir();
    let mut out = Vec::new();
    files_under(&base, &base, &mut out);
    out.sort();
    out
}

#[test]
fn every_bus_file_resolves() {
    let names: Vec<String> = every_file()
        .into_iter()
        .filter(|n| {
            let file = n.rsplit('/').next().unwrap_or(n);
            file == "bus.toml" || (file.starts_with("bus-") && file.ends_with(".toml"))
        })
        .collect();
    assert!(names.len() >= 8, "{names:?}");
    for name in &names {
        load(name);
    }
}

#[test]
fn the_demo_tool_files_on_disk_resolve() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/rie");
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).expect("read a demo file");
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let bus = resolve("bus.toml", &read("bus.toml"), &catalogue).expect("bus");
    let devices =
        vc_config::resolve_devices("devices.toml", &read("devices.toml"), &bus).expect("devices");
    let layout =
        vc_config::resolve_layout("layout.json", &read("layout.json"), &devices).expect("layout");
    let titles: Vec<_> = devices.systems.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Chamber", "Load lock"], "D102, D104");
    assert_eq!(devices.devices.len(), 19, "the RF match: 19 (Goal 19)");
    assert!(layout.warnings.is_empty());
    let interlocks = |name: &str| {
        let d = devices.devices.iter().find(|d| d.full_name() == name);
        d.expect("a demo device").interlocks.len()
    };
    assert_eq!(interlocks("chamber.v_gate"), 2);
    assert_eq!(interlocks("chamber.v_o2"), 1);
    assert_eq!(interlocks("chamber.v_h2"), 1);
    assert_eq!(interlocks("chamber.v_ar"), 0);
    // The foreline's (D89).
    assert_eq!(interlocks("chamber.v_rough"), 1);
    assert_eq!(interlocks("chamber.v_fore"), 1);
    assert_eq!(interlocks("chamber.tmp"), 1);
    // The turbo and the gate, and the match (Goal 19).
    assert_eq!(interlocks("chamber.rf"), 2);
    // The load lock's: never roughed while venting, nor the reverse.
    assert_eq!(interlocks("loadlock.v_vent"), 1);
    assert_eq!(interlocks("loadlock.v_rough"), 1);
    assert_eq!(interlocks("loadlock.g_lock"), 0);
}

#[test]
fn the_sccm_file_differs_from_the_bench_only_in_the_rescaled_output() {
    let (bench, sccm) = (load("bench/bus.toml"), load("bench/bus-sccm.toml"));
    assert_eq!(bench.signals.len(), sccm.signals.len());
    let flow = sccm.signal("ao.flow").expect("ao.flow");
    assert_eq!(sccm.signal("ao.ch1.value"), None);
    assert_eq!(bench.signal("ao.ch1.value"), Some(flow));
    assert_eq!(sccm.signals[flow].direction, Direction::Output);

    let scale = sccm.signals[flow].scale.as_ref().expect("scaled");
    assert_eq!(scale.unit, "sccm");
    // 125 sccm is a quarter of full scale: 2.5 V on the wire.
    assert_eq!(scale.to_raw(125.0), 8192);
    assert_eq!(scale.to_raw(500.0), 32767);
    assert_eq!(scale.eng_range(), (0.0, 500.0));

    // The loopback still runs from that output to the EL3062.
    let ai = sccm.signal("ai.ch1.value").expect("ai.ch1.value");
    assert!(sccm.sim_links.iter().any(|l| l.from == flow && l.to == ai));

    // Nothing else changed.
    for (n, (a, b)) in bench.signals.iter().zip(&sccm.signals).enumerate() {
        if n != flow {
            assert_eq!(a, b);
        }
    }
}

#[test]
fn the_type_j_file_differs_from_the_bench_only_in_one_startup_write() {
    let (bench, j) = (load("bench/bus.toml"), load("bench/bus-tc-j.toml"));
    assert_eq!(bench.signals, j.signals);
    let (tc_bench, tc_j) = (&bench.slaves[5], &j.slaves[5]);
    assert_eq!(tc_j.terminal.name, "EL3314");
    let ch1 = |sdos: &[vc_config::Sdo]| {
        sdos.iter()
            .find(|s| (s.index, s.subindex) == (0x8000, 0x19))
            .map(|s| s.value)
    };
    assert_eq!(ch1(&tc_bench.sdos), Some(0));
    assert_eq!(ch1(&tc_j.sdos), Some(1));
    assert_eq!(tc_bench.sdos.len(), tc_j.sdos.len());
    for (a, b) in bench.slaves.iter().zip(&j.slaves) {
        if a.position != 5 {
            assert_eq!(a, b);
        }
    }
}

#[test]
fn every_bench_file_sets_the_el4002_watchdog_to_zero_volts() {
    for name in [
        "bench/bus.toml",
        "bench/bus-sccm.toml",
        "bench/mfc/bus.toml",
        "bench/rf/bus.toml",
        "bench/bus-tc-j.toml",
        "bench/apc/bus.toml",
        "bench/heater/bus.toml",
        "bench/heater-omega/bus.toml",
        "bench/match/bus.toml",
        "bench/cryo/bus.toml",
        "bench/geneva/bus.toml",
        "bench/drive/bus.toml",
        "bench/evaporator/bus.toml",
        "bench/trials/bus.toml",
        "evaporator/bus.toml",
    ] {
        let bus = load(name);
        let ao = bus
            .slaves
            .iter()
            .find(|s| s.terminal.name == "EL4002")
            .expect("an EL4002");
        let mut writes: Vec<(u16, u8, u32)> = ao
            .sdos
            .iter()
            .map(|s| (s.index, s.subindex, s.value))
            .collect();
        writes.sort_unstable();
        assert_eq!(
            writes,
            [
                (0x8000, 0x05, 0),
                (0x8000, 0x13, 0),
                (0x8010, 0x05, 0),
                (0x8010, 0x13, 0)
            ],
            "{name}"
        );
    }
}

#[test]
fn the_hold_file_differs_from_the_bench_only_in_the_el4002_watchdog_mode() {
    let (bench, hold) = (load("bench/bus.toml"), load("bench/bus-ao-hold.toml"));
    assert_eq!(bench.signals, hold.signals);
    for (a, b) in bench.slaves.iter().zip(&hold.slaves) {
        if a.terminal.name != "EL4002" {
            assert_eq!(a, b);
            continue;
        }
        assert_eq!(a.sdos.len(), b.sdos.len());
        for (x, y) in a.sdos.iter().zip(&b.sdos) {
            assert_eq!((x.index, x.subindex), (y.index, y.subindex));
            if y.subindex == 0x05 {
                // "hold_last".
                assert_eq!((x.value, y.value), (0, 2));
            } else {
                assert_eq!(x, y);
            }
        }
    }
}

#[test]
fn the_bench_device_file_resolves_against_the_bench() {
    let bus = load("bench/bus.toml");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/bench/devices.toml");
    let text = std::fs::read_to_string(path).expect("read the device file");
    let devices = vc_config::resolve_devices("bench-devices.toml", &text, &bus).expect("resolves");
    assert_eq!(devices.devices.len(), 1);
    assert_eq!(devices.devices[0].name, "v1");
}

#[test]
fn the_bench_interlock_file_resolves_against_the_bench() {
    let bus = load("bench/bus.toml");
    let devices = vc_config::resolve_devices(
        "bench-interlock-devices.toml",
        vc_config::BENCH_INTERLOCK_DEVICES,
        &bus,
    )
    .expect("resolves");
    let found: Vec<_> = devices
        .devices
        .iter()
        .map(|d| (d.full_name(), d.interlocks.len()))
        .collect();
    assert_eq!(
        found,
        [
            ("gasbox.v_o2".to_owned(), 1),
            ("gasbox.v_h2".to_owned(), 1),
            ("chamber.g1".to_owned(), 0),
            ("chamber.v_gate".to_owned(), 2),
        ]
    );
}

#[test]
fn the_bench_tool_file_resolves_on_the_mfc_bus() {
    let bus = load("bench/mfc/bus.toml");
    let devices = vc_config::resolve_devices(
        "bench-tool-devices.toml",
        vc_config::BENCH_TOOL_DEVICES,
        &bus,
    )
    .expect("devices");
    let names: Vec<_> = devices.devices.iter().map(|d| d.full_name()).collect();
    assert_eq!(
        names,
        [
            "bench.v1",
            "bench.v2",
            "bench.g1",
            "bench.mfc1",
            "bench.tmp1"
        ]
    );
}

#[test]
fn the_bench_behaviors_resolve_against_the_bench_tool() {
    let bus = load("bench/mfc/bus.toml");
    let devices = vc_config::resolve_devices(
        "bench-tool-devices.toml",
        vc_config::BENCH_TOOL_DEVICES,
        &bus,
    )
    .expect("devices");
    let sources: Vec<_> = vc_config::BENCH_BEHAVIORS
        .iter()
        .map(|(owner, text)| vc_config::BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let behaviors = vc_config::resolve_behaviors(&sources, &devices, &bus).expect("behaviors");
    let bench = behaviors
        .owners
        .iter()
        .find(|o| o.owner == vc_api::behavior::Owner::System(0))
        .expect("the bench system");
    let names: Vec<_> = bench.behaviors.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "exercise",
            "cycle",
            "rest",
            "spin",
            "recipe",
            "hold_cycle",
            "flow_check"
        ]
    );
    // The flow check (Goal 13 step 13.15) reads three settings.
    let settings: Vec<_> = bench.settings.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(settings, ["check_flow", "check_time", "flow_drift_limit"]);
    // The bench's recipe (Goal 9 step 9.10) is valid for it.
    for (name, text) in vc_config::BENCH_RECIPES {
        let def = vc_config::parse_recipe(text).expect("parses");
        let checked = vc_config::check_recipe(&def, &behaviors)
            .unwrap_or_else(|p| panic!("{name}: {}", vc_config::problems_text(&p)));
        assert_eq!(checked.steps.len(), 3);
    }
}

#[test]
fn the_bench_heaters_behavior_resolves() {
    use vc_config::{BENCH_HEATER_BEHAVIORS, BENCH_HEATER_DEVICES};
    use vc_config::{BENCH_OMEGA_BEHAVIORS, BENCH_OMEGA_DEVICES};
    for (bus, devices, behaviors) in [
        (
            "bench/heater/bus.toml",
            BENCH_HEATER_DEVICES,
            BENCH_HEATER_BEHAVIORS,
        ),
        (
            "bench/heater-omega/bus.toml",
            BENCH_OMEGA_DEVICES,
            BENCH_OMEGA_BEHAVIORS,
        ),
    ] {
        let bus = load(bus);
        let devices = vc_config::resolve_devices("devices.toml", devices, &bus).expect("devices");
        let sources = behaviors.map(|(owner, text)| vc_config::BehaviorSource {
            owner,
            file: owner,
            text,
        });
        let all = vc_config::resolve_behaviors(&sources, &devices, &bus).expect("behaviors");
        let heater = all.owner("heater").expect("the heater system");
        assert_eq!(heater.behaviors[0].name, "heat");
        assert_eq!(heater.settings.len(), 3);
    }
}

#[test]
fn the_mfc_file_scales_both_ends_of_the_loopback_in_sccm() {
    let (bench, mfc) = (load("bench/bus.toml"), load("bench/mfc/bus.toml"));
    assert_eq!(bench.signals.len(), mfc.signals.len());
    let (out, inp) = (
        mfc.signal("ao.flow").unwrap(),
        mfc.signal("ai.flow").unwrap(),
    );
    for n in [out, inp] {
        let scale = mfc.signals[n].scale.as_ref().expect("scaled");
        assert_eq!(
            (scale.unit.as_str(), scale.eng_range()),
            ("sccm", (0.0, 500.0))
        );
    }
    assert!(mfc.sim_links.iter().any(|l| l.from == out && l.to == inp));
    let devices =
        vc_config::resolve_devices("d.toml", vc_config::BENCH_MFC_DEVICES, &mfc).expect("devices");
    assert_eq!(devices.devices.len(), 1);
    for (n, (a, b)) in bench.signals.iter().zip(&mfc.signals).enumerate() {
        if n != out && n != inp {
            assert_eq!(a, b);
        }
    }
}

/// Where the tool folders are in the repository (D157).
fn tools_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools")
}

/// Every file under `dir`, as paths relative to `base` with `/`.
fn files_under(base: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("read a tool folder") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            files_under(base, &path, out);
        } else {
            let rel = path.strip_prefix(base).expect("under the tools directory");
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

#[test]
fn every_tool_folder_loads() {
    let base = tools_dir();
    let mut found = 0;
    for path in every_file() {
        let Some(folder) = path.strip_suffix(vc_config::TOOL_FILE) else {
            continue;
        };
        let dir = base.join(folder);
        let file = dir.join(vc_config::TOOL_FILE);
        found += 1;
        let name = file.display().to_string();
        let text = std::fs::read_to_string(&file).expect("read tool.toml");
        let def = vc_config::parse_tool(&name, &text).expect("tool.toml");
        let mut catalogue = Catalogue::builtin().expect("built-in catalogue");
        for extra in &def.catalog {
            catalogue.add_dir(&dir.join(extra)).expect("catalog folder");
        }
        let read = |f: &str| {
            std::fs::read_to_string(dir.join(f)).unwrap_or_else(|e| panic!("{name}: {f}: {e}"))
        };
        let bus = resolve(&def.bus, &read(&def.bus), &catalogue).expect("bus");
        let devices =
            vc_config::resolve_devices(&def.devices, &read(&def.devices), &bus).expect("devices");
        if dir.join("layout.json").exists() {
            let layout = vc_config::parse_layout(&read("layout.json")).expect("layout.json");
            let (drawn, problems) = vc_config::check_layout(&layout, &devices);
            assert!(problems.is_empty(), "{name}: {problems:?}");
            assert!(drawn.warnings.is_empty(), "{name}: {:?}", drawn.warnings);
        }
    }
    assert_eq!(
        found, 19,
        "rie, evaporator, test-two-systems, and the bench's sixteen"
    );
}

#[test]
fn the_built_in_list_is_the_folders_on_disk() {
    let base = tools_dir();
    let mut on_disk = Vec::new();
    for tool in vc_config::BUILT_IN_TOOLS {
        files_under(&base, &base.join(tool.folder), &mut on_disk);
    }
    on_disk.sort();
    let mut listed: Vec<String> = vc_config::BUILT_IN_FILES
        .iter()
        .map(|(p, _)| (*p).to_owned())
        .collect();
    listed.sort();
    assert_eq!(
        listed, on_disk,
        "a file under a built-in tool folder is not in the list"
    );
    for (path, text) in vc_config::BUILT_IN_FILES {
        let disk = std::fs::read_to_string(base.join(path)).expect("read a built-in file");
        assert_eq!(text, disk, "{path}");
    }
}

/// What a built-in tool's run screen may name. Its recipes are not looked at.
struct Named {
    devices: vc_config::ResolvedDevices,
    behaviors: vc_config::ResolvedBehaviors,
}

impl vc_config::RunContext for Named {
    fn behavior(&self, behavior: &str) -> Option<bool> {
        let (owner, name) = behavior.split_once('.')?;
        let list = &self.behaviors.owner(owner)?.behaviors;
        let found = list.iter().find(|b| b.name == name)?;
        Some(found.recipe.is_some() || found.passes.is_some())
    }

    fn recipe_problem(&self, _: &str, _: &str) -> Option<String> {
        None
    }

    fn has_reading(&self, reading: &str) -> bool {
        self.devices.devices.iter().any(|d| {
            let mut readings = d.kind().readings().iter();
            readings.any(|r| format!("{}.{}", d.full_name(), r.name()) == reading)
        })
    }

    fn has_owner(&self, owner: &str) -> bool {
        self.behaviors.owner(owner).is_some()
    }
}

#[test]
fn every_built_in_tool_is_whole() {
    let mut names = Vec::new();
    for tool in vc_config::BUILT_IN_TOOLS {
        let def = tool.def().expect("tool.toml");
        assert!(
            def.catalog.is_empty(),
            "{}: a built-in tool has no catalogue of its own",
            tool.folder
        );
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus_text = tool.file(&def.bus).expect("its bus file is built in");
        let bus = resolve(&def.bus, bus_text, &catalogue).expect("bus");
        let devices_text = tool
            .file(&def.devices)
            .expect("its device file is built in");
        let devices =
            vc_config::resolve_devices(&def.devices, devices_text, &bus).expect("devices");
        let behaviors = tool.files_in("behaviors");
        let sources: Vec<_> = behaviors
            .iter()
            .map(|(file, text)| vc_config::BehaviorSource {
                file,
                owner: file.trim_end_matches(".json"),
                text,
            })
            .collect();
        let behaviors = vc_config::resolve_behaviors(&sources, &devices, &bus).expect("behaviors");
        if let Some(text) = tool.file("run.json") {
            let screen = vc_config::parse_run_screen(text).expect("run.json");
            let named = Named { devices, behaviors };
            assert_eq!(vc_config::check_run_screen(&screen, &named), []);
        }
        assert_eq!(
            vc_config::built_in_tool(&def.name).map(|t| t.folder),
            Some(tool.folder)
        );
        names.push(def.name);
    }
    names.sort();
    assert_eq!(names, ["evaporator", "rie", "test-two-systems"]);
    assert!(
        vc_config::built_in_tool("bench").is_none(),
        "the bench is not built in (D157)"
    );
}

/// The chiller by contact of docs/target-setup.md, section 12 (Goal 17).
#[test]
fn the_chiller_example_loads_on_the_bench_bus() {
    let doc = include_str!("../../../docs/target-setup.md");
    let section = doc.split("## 12. A chiller by contact").nth(1).unwrap();
    let example = section.split("```toml\n").nth(1).unwrap();
    let example = example.split("```").next().unwrap();
    let catalogue = Catalogue::builtin().unwrap();
    let bus = resolve("bus.toml", vc_config::BENCH_CONFIG, &catalogue).unwrap();
    let devices = vc_config::resolve_devices("the example", example, &bus).unwrap();
    assert_eq!(devices.devices[1].interlocks.len(), 1);
}
