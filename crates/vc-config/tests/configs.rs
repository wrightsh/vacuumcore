//! Every bus file in `configs/` resolves against the built-in catalogue.

use std::path::Path;

use vc_config::{Catalogue, Direction, resolve};

fn load(name: &str) -> vc_config::ResolvedBus {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../configs")
        .join(name);
    let text = std::fs::read_to_string(&path).expect("read the bus file");
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    resolve(name, &text, &catalogue).expect("bus file resolves")
}

#[test]
fn every_file_resolves() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../configs");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("configs directory")
        .map(|e| {
            e.expect("directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|n| n.ends_with(".toml") && !n.ends_with("-devices.toml"))
        .collect();
    names.sort();
    assert!(names.len() >= 2, "{names:?}");
    for name in &names {
        load(name);
    }
}

#[test]
fn the_demo_tool_files_on_disk_resolve() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../configs/demo-tool");
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).expect("read a demo file");
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let bus = resolve("bus.toml", &read("bus.toml"), &catalogue).expect("bus");
    let devices =
        vc_config::resolve_devices("devices.toml", &read("devices.toml"), &bus).expect("devices");
    let layout =
        vc_config::resolve_layout("layout.json", &read("layout.json"), &devices).expect("layout");
    let titles: Vec<_> = devices.systems.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Chamber", "Load lock"], "D102, D104");
    assert_eq!(devices.devices.len(), 18, "the manometer: 18 (Goal 13)");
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
    // The load lock's: never roughed while venting, nor the reverse.
    assert_eq!(interlocks("loadlock.v_vent"), 1);
    assert_eq!(interlocks("loadlock.v_rough"), 1);
    assert_eq!(interlocks("loadlock.g_lock"), 0);
}

#[test]
fn the_sccm_file_differs_from_the_bench_only_in_the_rescaled_output() {
    let (bench, sccm) = (load("bench.toml"), load("bench-sccm.toml"));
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
    let (bench, j) = (load("bench.toml"), load("bench-tc-j.toml"));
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
        "bench.toml",
        "bench-sccm.toml",
        "bench-mfc.toml",
        "bench-rf.toml",
        "bench-tc-j.toml",
        "bench-apc.toml",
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
    let (bench, hold) = (load("bench.toml"), load("bench-ao-hold.toml"));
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
    let bus = load("bench.toml");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../configs/bench-devices.toml");
    let text = std::fs::read_to_string(path).expect("read the device file");
    let devices = vc_config::resolve_devices("bench-devices.toml", &text, &bus).expect("resolves");
    assert_eq!(devices.devices.len(), 1);
    assert_eq!(devices.devices[0].name, "v1");
}

#[test]
fn the_bench_interlock_file_resolves_against_the_bench() {
    let bus = load("bench.toml");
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
    let bus = load("bench-mfc.toml");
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
    let bus = load("bench-mfc.toml");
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
fn the_mfc_file_scales_both_ends_of_the_loopback_in_sccm() {
    let (bench, mfc) = (load("bench.toml"), load("bench-mfc.toml"));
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
