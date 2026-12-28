use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use vc_config::{Catalogue, ResolvedBus, resolve};
use vc_io::IoBackend;
use vc_sim::{
    End, Fault, FaultKind, FaultValue, MAX_FAULTS, Model, Seat, SimBackend, SimCommand, link,
};

use super::*;

const RIE: &str = include_str!("../../../tools/rie/bus.toml");
const EVAPORATOR: &str = include_str!("../../../tools/evaporator/bus.toml");
const HEATER: &str = include_str!("../../../tools/bench/heater/bus.toml");

fn bus(text: &str) -> ResolvedBus {
    resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap()
}

fn theme() -> Theme {
    let light = vc_theme::builtin_source("light").unwrap();
    vc_theme::resolve_builtin(&light).unwrap().theme
}

/// A view of `text`'s bus, with a device for each signal that is not one of
/// the outputs with no name of its own.
fn view(text: &str) -> (SimView, SimBackend, ResolvedBus) {
    let bus = bus(text);
    let (handle, sim) = link(&bus, true);
    let names = bus.signals.iter().map(|s| Name {
        signal: s.name.clone(),
        device: Some(format!("dev.{}", s.name)),
        system: Some(0),
        status_bit: false,
    });
    let names = names.collect();
    (
        SimView::new(handle, names, vec!["All".to_owned()], bus.cycle_ms),
        sim,
        bus,
    )
}

/// The window's contents, with each reading its input's raw value.
fn harness(view: SimView, raw: Vec<i32>) -> Harness<'static, SimView> {
    let theme = theme();
    Harness::builder()
        .with_size(egui::Vec2::new(1900.0, 2600.0))
        .build_ui_state(
            move |ui, view: &mut SimView| {
                let read = |n: usize| Reading {
                    text: format!("<{}>", raw[n]),
                    raw: raw[n],
                };
                view.contents(ui, &theme, &read);
            },
            view,
        )
}

fn image(sim: &mut SimBackend, bus: &ResolvedBus, cycles: u32) -> Vec<i32> {
    let mut image = vec![0; bus.signals.len()];
    for _ in 0..cycles {
        sim.receive();
        sim.read_inputs(&mut image);
        sim.send();
    }
    image
}

#[test]
fn every_part_has_one_place_and_no_two_share_one() {
    for text in [RIE, EVAPORATOR, HEATER] {
        let (view, _, _) = view(text);
        let plan = &view.tabs[0].plan;
        let mut parts: Vec<usize> = plan.tiles.iter().map(|t| t.part).collect();
        parts.sort_unstable();
        let all: Vec<usize> = (0..view.handle.description().parts.len()).collect();
        assert_eq!(parts, all);
        let tiles = plan.tiles.iter().map(|t| (t.at, t.columns));
        let marks = plan.marks.iter().map(|(_, at)| (*at, 1.0));
        let places: Vec<Rect> = tiles
            .chain(marks)
            .map(|(at, columns)| Rect::from_min_size(at.into(), Vec2::new(columns, 1.0)))
            .collect();
        for (n, a) in places.iter().enumerate() {
            assert!(a.min.x >= 0.0 && a.max.x <= plan.size[0], "{a:?}");
            assert!(a.min.y >= 0.0 && a.max.y <= plan.size[1] + 0.001, "{a:?}");
            for b in &places[n + 1..] {
                assert!(!a.shrink(0.01).intersects(*b), "{a:?} and {b:?}");
            }
        }
        // The same tool gives the same picture.
        assert_eq!(
            *plan,
            Plan::new(view.handle.description(), &vec![true; all.len()])
        );
    }
}

#[test]
fn every_part_is_on_screen_once_with_its_truth_and_so_is_what_is_not_simulated() {
    for text in [RIE, EVAPORATOR] {
        let (view, mut sim, bus) = view(text);
        let raw = image(&mut sim, &bus, 10);
        let plant = view.handle.description().clone();
        let mut h = harness(view, raw);
        h.run_steps(2);
        for (n, part) in plant.parts.iter().enumerate() {
            let truth = words::truth(&plant, &h.state().now, n);
            let name = match part.kind {
                PartKind::Chamber => "dev".to_owned(),
                _ => format!("dev.{}", part.name),
            };
            let kind = words::kind(part.kind);
            let start = format!("{name}, {kind}");
            let found: Vec<String> = h
                .query_all(egui_kittest::kittest::By::new().predicate(move |node| {
                    node.label()
                        .is_some_and(|l| l == start || l.starts_with(&format!("{start}:")))
                }))
                .filter_map(|node| node.accesskit_node().label())
                .collect();
            let twins = plant.parts.iter().filter(|p| {
                p.kind == part.kind && (p.kind == PartKind::Chamber || p.name == part.name)
            });
            assert_eq!(found.len(), twins.count(), "{name} {kind}: {found:?}");
            if let Some(first) = truth.first() {
                assert!(found.iter().any(|l| l.contains(first)), "{found:?} {first}");
            }
        }
        for line in NOT_MODELLED {
            h.get_by_label(line);
        }
        for signal in &plant.unused_outputs {
            let name = &bus.signals[*signal].name;
            h.get_by_label(&format!("{name} (dev.{name})"));
        }
        for (signal, raw) in &plant.fixed_inputs {
            let name = &bus.signals[*signal].name;
            h.get_by_label(&format!("{name} (dev.{name}), always {raw}"));
        }
    }
}

#[test]
fn a_dead_gauge_is_beside_the_true_pressure() {
    let (mut view, mut sim, bus) = view(RIE);
    let gauge = bus.signal("ai.ch1.value").unwrap();
    let dead = Fault::on(gauge, FaultKind::Dead, None);
    view.handle.send(SimCommand::Set(dead)).unwrap();
    let raw = image(&mut sim, &bus, 3);
    assert_eq!(raw[gauge], 0);
    let mut h = harness(view, raw);
    h.run_steps(2);
    h.get_by_label_contains("dev.ai.ch1.value, Gauge: actual 760 Torr; tool reads <0>");
    // The demo has two chambers, and the test names both the same.
    let chambers = h.query_all_by_label_contains("dev, Chamber: actual pressure 760 Torr");
    assert_eq!(chambers.count(), 2);
}

#[test]
fn a_stuck_valve_is_shut_while_its_output_is_on() {
    let (mut view, mut sim, bus) = view(RIE);
    let rough = bus.signal("do.ch1").unwrap();
    let stuck = Fault::on(rough, FaultKind::Stuck, None);
    view.handle.send(SimCommand::Set(stuck)).unwrap();
    image(&mut sim, &bus, 1);
    let mut out = vec![0; bus.signals.len()];
    out[rough] = 1;
    sim.write_outputs(&out);
    let raw = image(&mut sim, &bus, 100);
    let mut h = harness(view, raw);
    h.run_steps(2);
    h.get_by_label_contains("dev.do.ch1, Valve: actual shut; tool reads actuated <0>, at rest <1>");
}

#[test]
fn a_part_that_is_clicked_is_told_on_the_right() {
    let (view, mut sim, bus) = view(RIE);
    let raw = image(&mut sim, &bus, 3);
    let mut h = harness(view, raw);
    h.run_steps(2);
    h.get_by_label_contains("Click a part");
    h.get_by_label_contains("dev.do_h2.ch2, Valve").click();
    h.run_steps(2);
    h.get_by_label("No sensor: the tool cannot tell how it is.");
    h.get_by_label("Valve, do_h2.ch2");
    let Some(Selected::Part(part)) = h.state().selected else {
        panic!("no part is selected");
    };
    let seat = h.state().handle.description().parts[part].belongs_to;
    assert_eq!(seat.map(|(_, s)| s), Some(Seat::Vent));
}

#[test]
fn fit_shows_all_of_it() {
    let (view, mut sim, bus) = view(RIE);
    let raw = image(&mut sim, &bus, 3);
    let theme = theme();
    let mut h = Harness::builder()
        .with_size(egui::Vec2::new(1100.0, 700.0))
        .build_ui_state(
            move |ui, view: &mut SimView| {
                let read = |n: usize| Reading {
                    text: String::new(),
                    raw: raw[n],
                };
                view.contents(ui, &theme, &read);
            },
            view,
        );
    h.run_steps(2);
    h.get_by_label("Fit").click();
    h.run_steps(3);
    let screen = Rect::from_min_size(Pos2::ZERO, egui::Vec2::new(1100.0, 700.0));
    let tiles = h.state().tabs[0].plan.tiles.len();
    let shown = h
        .query_all_by_role(Role::Button)
        .filter(|n| screen.contains_rect(n.rect()))
        .count();
    assert!(shown >= tiles, "{shown} of {tiles}");
}

/// The demo's load lock has a tab of its own, and what is on the chamber is
/// on the chamber's tab, whoever's device it is.
#[test]
fn each_system_with_a_part_has_a_tab_and_a_part_is_on_one() {
    let bus = bus(RIE);
    let (handle, _sim) = link(&bus, true);
    let names = bus.signals.iter().map(|s| {
        let system = match s.name.as_str() {
            "ai_ll.ch1.value" | "do_h2.ch4" | "do_h2.ch5" => Some(1),
            // A valve on the chamber that another system has.
            "do.ch4" => Some(2),
            _ => Some(0),
        };
        Name {
            signal: s.name.clone(),
            device: None,
            system,
            status_bit: false,
        }
    });
    let titles = ["Chamber", "Load lock", "Gas box"].map(str::to_owned);
    let view = SimView::new(handle, names.collect(), titles.to_vec(), bus.cycle_ms);
    let shown: Vec<&str> = view.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(shown, ["Chamber", "Load lock"]);
    let mut parts: Vec<usize> = view
        .tabs
        .iter()
        .flat_map(|t| t.plan.tiles.iter().map(|t| t.part))
        .collect();
    parts.sort_unstable();
    let all: Vec<usize> = (0..view.handle.description().parts.len()).collect();
    assert_eq!(parts, all);

    let mut h = harness(view, vec![0; bus.signals.len()]);
    h.run_steps(2);
    h.get_by_label_contains("do.ch4, Valve");
    assert!(h.query_by_label_contains("do_h2.ch5, Valve").is_none());
    h.get_by_label("Load lock").click();
    h.run_steps(2);
    h.get_by_label_contains("do_h2.ch5, Valve");
    assert!(h.query_by_label_contains("do.ch4, Valve").is_none());
}

/// With no device file nothing has a system, and nothing is lost for it.
#[test]
fn parts_of_no_system_have_a_tab() {
    let bus = bus(HEATER);
    let (handle, _sim) = link(&bus, true);
    let names = bus.signals.iter().map(|s| Name {
        signal: s.name.clone(),
        device: None,
        system: None,
        status_bit: false,
    });
    let view = SimView::new(handle, names.collect(), Vec::new(), bus.cycle_ms);
    assert_eq!(view.tabs.len(), 1);
    assert_eq!(view.tabs[0].title, OTHER);
}

/// Every row of the table that a tool has is offered on one kind of part and
/// nowhere else: a chamber's leak on the chamber, its gauge's on the gauge.
#[test]
fn every_fault_is_offered_where_it_belongs() {
    for text in [RIE, EVAPORATOR, HEATER] {
        let (view, _, _) = view(text);
        let plant = view.handle.description();
        let mut offered: Vec<_> = plant.parts.iter().flat_map(|p| view.faults_of(p)).collect();
        offered.extend(plant.whole.iter().copied());
        for (n, a) in offered.iter().enumerate() {
            assert!(!offered[n + 1..].contains(a), "twice: {a:?}");
        }
        // `force` is offered on each input: of a part, or of none.
        let written = plant
            .parts
            .iter()
            .flat_map(|p| p.writes.iter().map(|w| w.1));
        let fixed = plant.fixed_inputs.iter().map(|f| f.0);
        let inputs: Vec<usize> = written.chain(fixed).collect();
        for (target, row, _) in view.handle.faults() {
            let found = match (row.model, target) {
                (Model::Input, Target::Signal(s)) => inputs.contains(&s),
                _ => offered.contains(&(target, row)),
            };
            assert!(found, "{target:?} {row:?}");
        }
        assert!(offered.iter().all(|(_, row)| row.model != Model::Input));
    }
}

/// Set as the panel sets it, from the typed text; in the snapshot after one
/// cycle, on its part; cleared, gone.
#[test]
fn every_fault_can_be_set_and_cleared() {
    for text in [RIE, EVAPORATOR, HEATER] {
        let (mut view, mut sim, _) = view(text);
        let all: Vec<_> = view.handle.faults().collect();
        for (target, row, raw) in all {
            let typed = match row.value {
                FaultValue::None => String::new(),
                FaultValue::Number { max, .. } => max.to_string(),
                FaultValue::Raw => raw.1.to_string(),
            };
            view.type_value(target, row.kind, &typed);
            view.set(target, row);
            assert_eq!(view.problem(target, row.kind), None, "{row:?}");
            sim.receive();
            sim.send();
            view.refresh();
            assert_eq!(view.faults_in_force(), 1, "{row:?}");
            let on: Vec<_> = view
                .handle
                .description()
                .parts
                .iter()
                .filter(|p| !view.on_part(p).is_empty())
                .collect();
            let loose = matches!(target, Target::Bus | Target::Plant) || row.model == Model::Input;
            assert!(loose || on.len() == 1, "{row:?} is on {}", on.len());
            view.send(SimCommand::Clear(target, row.kind));
            sim.receive();
            sim.send();
            view.refresh();
            assert_eq!(view.faults_in_force(), 0, "{row:?}");
        }
    }
}

#[test]
fn a_fault_is_set_and_cleared_by_clicking() {
    let (view, mut sim, bus) = view(RIE);
    let raw = image(&mut sim, &bus, 3);
    let mut h = harness(view, raw);
    h.run_steps(2);
    h.get_by_label("No fault in force");
    h.get_by_label_contains("dev.do.ch1, Valve").click();
    h.run_steps(2);
    h.get_by_label("Set Stuck, dev.do.ch1, do.ch1").click();
    h.run_steps(1);
    // Not in force until the simulator has taken it.
    h.get_by_label("No fault in force");
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label("1 fault in force");
    h.get_by_label_contains("at rest <1>; faults: Stuck");
    assert!(h.query_by_label("Set Stuck, dev.do.ch1, do.ch1").is_none());
    h.get_by_label("Clear Stuck, dev.do.ch1, do.ch1").click();
    h.run_steps(1);
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label("No fault in force");
}

/// The text field for `label`, with `text` typed into it, and Enter.
fn type_into(h: &mut Harness<'static, SimView>, label: &str, text: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
}

#[test]
fn a_value_is_checked_by_the_handle_and_enter_sets_it() {
    let (view, mut sim, bus) = view(RIE);
    let raw = image(&mut sim, &bus, 3);
    let mut h = harness(view, raw);
    h.run_steps(2);
    let chambers = h.query_all_by_label_contains("dev, Chamber").next();
    chambers.unwrap().click();
    h.run_steps(2);
    let set = "Set Leak, dev.ai.ch1.value, ai.ch1.value";
    h.get_by_label(set).click();
    h.run_steps(2);
    h.get_by_label("`leak` needs a value");
    type_into(&mut h, "Leak value", "5000");
    h.get_by_label("`leak` must be 0 to 1000 Torr·l/s");
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label("No fault in force");
    let target = Target::Signal(bus.signal("ai.ch1.value").unwrap());
    h.state_mut().type_value(target, FaultKind::Leak, "x");
    h.get_by_label(set).click();
    h.run_steps(2);
    h.get_by_label("`x` is not a number");
    h.state_mut().type_value(target, FaultKind::Leak, "");
    type_into(&mut h, "Leak value", "5");
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label("Leak 5 Torr·l/s");
    // Another value while it is in force takes its place.
    h.state_mut().type_value(target, FaultKind::Leak, "7");
    h.run_steps(1);
    h.get_by_label(set).click();
    h.run_steps(1);
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label("1 fault in force");
    h.get_by_label("Leak 7 Torr·l/s");
}

#[test]
fn an_input_that_no_part_has_can_be_forced_and_the_list_leads_back_to_it() {
    let (view, mut sim, bus) = view(EVAPORATOR);
    let door = bus.signal("di_105.door_closed").unwrap();
    let raw = image(&mut sim, &bus, 3);
    assert_eq!(raw[door], 1);
    let mut h = harness(view, raw);
    h.run_steps(2);
    let name = "di_105.door_closed (dev.di_105.door_closed)";
    h.get_by_label(&format!("{name}, always 1"))
        .click_accesskit();
    h.run_steps(2);
    type_into(&mut h, "Forced value", "0");
    let image = image(&mut sim, &bus, 1);
    assert_eq!(image[door], 0, "the door is open");
    h.run_steps(2);
    h.get_by_label(&format!("{name}, forced to 0"));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().selected, None);
    h.get_by_label("dev.di_105.door_closed, di_105.door_closed")
        .click();
    h.run_steps(2);
    assert_eq!(h.state().selected, Some(Selected::Input(door)));
}

#[test]
fn the_bus_and_the_air_are_in_the_bar_and_clear_all_clears_all() {
    let (view, mut sim, bus) = view(RIE);
    let raw = image(&mut sim, &bus, 3);
    let mut h = harness(view, raw);
    h.run_steps(2);
    for (word, set) in [("Bus", "Set Lost, Bus"), ("Air", "Set Air lost, Air")] {
        h.get_by_label(&format!("{word}: all right")).click();
        h.run_steps(2);
        h.get_by_label(set).click();
        h.run_steps(1);
    }
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label("Bus: lost");
    h.get_by_label("Air: air_lost");
    h.get_by_label("2 faults in force");
    h.get_by_label("Clear all").click();
    h.run_steps(1);
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label("No fault in force");
}

#[test]
fn a_fault_with_no_slot_says_that_it_was_not_set() {
    let (mut view, mut sim, bus) = view(RIE);
    let inputs: Vec<_> = view
        .handle
        .faults()
        .filter(|(_, row, _)| row.kind == FaultKind::Force)
        .map(|(target, row, _)| (target, row))
        .take(MAX_FAULTS + 1)
        .collect();
    assert_eq!(inputs.len(), MAX_FAULTS + 1);
    for (target, row) in inputs {
        view.type_value(target, row.kind, "0");
        view.set(target, row);
    }
    let raw = image(&mut sim, &bus, 1);
    view.refresh();
    let refused: Vec<_> = view
        .take_done()
        .into_iter()
        .filter(|d| d.event == "refused")
        .collect();
    assert_eq!((refused.len(), refused[0].count), (1, Some(1)));
    let mut h = harness(view, raw);
    h.run_steps(2);
    h.get_by_label("32 faults in force");
    h.get_by_label_contains("1 not set: only 32 faults can be in force at once");
    h.get_by_label("Clear all").click();
    h.run_steps(1);
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    assert!(h.query_by_label_contains("not set").is_none());
}

#[test]
fn a_fault_to_come_is_listed_until_it_is_in_force() {
    let (mut view, mut sim, bus) = view(RIE);
    let fault = vc_config::SimFault::parse("ai.ch1.value:leak=5@0.1").unwrap();
    let to_come = sim.set_named(&bus, &[fault]).unwrap();
    view.started_with(&[], to_come);
    let raw = image(&mut sim, &bus, 3);
    let mut h = harness(view, raw);
    h.run_steps(2);
    let coming = "dev, ai.ch1.value: Leak 5 Torr·l/s at 0.100 s";
    h.get_by_label(coming);
    h.get_by_label("No fault in force");
    image(&mut sim, &bus, 8);
    h.run_steps(2);
    assert!(h.query_by_label(coming).is_none());
    h.get_by_label("1 fault in force");
    h.get_by_label("since 0.1 s");
    // By the chamber's name, not its gauge's, and it leads to the chamber.
    h.get_by_label("dev, ai.ch1.value").click();
    h.run_steps(2);
    h.get_by_label("• Volume: 20 l");
    h.get_by_label("• Leak: 0.0025 Torr·l/s");
}

/// A serial instrument: its faults, and turning it off and on.
#[test]
fn an_instrument_can_be_silent_and_power_cycled() {
    let (view, mut sim, bus) = view(HEATER);
    let raw = image(&mut sim, &bus, 3);
    let mut h = harness(view, raw);
    h.run_steps(2);
    h.get_by_label_contains("e5cc, Serial instrument").click();
    h.run_steps(2);
    h.get_by_label("Set Silent, e5cc").click();
    h.run_steps(1);
    h.get_by_label("Power cycle").click();
    h.run_steps(1);
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label_contains("faults: Silent");
    assert_eq!(h.state().notice, None);
}

/// A line of the log can be typed back as a flag, and means the same fault.
#[test]
fn what_was_done_is_told_in_the_words_of_the_flag() {
    for text in [RIE, EVAPORATOR, HEATER] {
        let (mut view, mut sim, bus) = view(text);
        let all: Vec<_> = view.handle.faults().collect();
        for (target, row, raw) in all {
            let value = match row.value {
                FaultValue::None => None,
                FaultValue::Number { max, .. } => Some(max),
                FaultValue::Raw => Some(raw.1.into()),
            };
            let fault = Fault {
                target,
                kind: row.kind,
                value,
            };
            assert_eq!(view.send(SimCommand::Set(fault)), None);
            let did = view.take_done().remove(0);
            assert_eq!((did.event, did.cycle), ("set", Some(view.now.cycle + 1)));
            let mut flag = format!("{}:{}", did.target.unwrap(), did.fault.unwrap());
            if let Some(v) = did.value {
                flag += &format!("={v}");
            }
            let named = vc_config::SimFault::parse(&flag).unwrap();
            let mut other = SimBackend::new(&bus, true);
            other.set_named(&bus, &[named]).unwrap();
            let mut plant = view.handle.description().snapshot();
            other.plant(&mut plant);
            let set: Vec<Fault> = plant.faults.iter().flatten().map(|f| f.fault).collect();
            assert_eq!(set, [fault], "{flag}");
            view.send(SimCommand::ClearAll);
            sim.receive();
            sim.send();
            view.refresh();
            view.take_done();
        }
    }
}

#[test]
fn each_thing_that_is_done_is_told_once() {
    let (mut view, mut sim, bus) = view(HEATER);
    let input = view
        .handle
        .faults()
        .find(|(_, row, _)| row.kind == FaultKind::Force)
        .map(|(target, ..)| target)
        .unwrap();
    let Target::Signal(signal) = input else {
        panic!("`force` is on an input");
    };
    let start = Fault::on(signal, FaultKind::Force, Some(0.0));
    let late = vc_sim::TimedFault {
        after_ms: 40_000,
        fault: start,
    };
    view.started_with(&[start], vec![late]);
    let cycle = |view: &mut SimView, sim: &mut SimBackend| {
        sim.receive();
        sim.send();
        view.refresh();
    };
    cycle(&mut view, &mut sim);
    view.send(SimCommand::Set(start));
    cycle(&mut view, &mut sim);
    view.send(SimCommand::Clear(input, FaultKind::Force));
    view.send(SimCommand::PowerCycle(0));
    view.send(SimCommand::ClearAll);
    // Refused by the handle, so never sent, and not told.
    view.send(SimCommand::Set(Fault::on(signal, FaultKind::Leak, None)));
    let done = view.take_done();
    let events: Vec<_> = done
        .iter()
        .map(|d| (d.event, d.value, d.after_s, d.count, d.cycle))
        .collect();
    assert_eq!(
        events,
        [
            ("at_start", Some(0.0), None, None, None),
            ("at_start", Some(0.0), Some(40.0), None, None),
            ("set", Some(0.0), None, None, Some(1)),
            ("cleared", Some(0.0), None, None, Some(2)),
            ("power_cycle", None, None, None, Some(2)),
            ("cleared_all", None, None, Some(1), Some(2)),
        ]
    );
    assert_eq!(done[4].target.as_deref(), Some("e5cc"));
    let name = &bus.signals[signal].name;
    assert_eq!(done[2].target.as_ref(), Some(name));
    assert_eq!(done[2].device, Some(format!("dev.{name}")));
    assert!(view.take_done().is_empty());
}

/// Drag the picture by a tile, zoom about the pointer, and fit it again.
#[test]
fn the_picture_is_dragged_and_zoomed() {
    let (view, mut sim, bus) = view(RIE);
    let raw = image(&mut sim, &bus, 3);
    let mut h = harness(view, raw);
    h.run_steps(2);
    let valve = "dev.do.ch1, Valve";
    let place = |h: &Harness<'static, SimView>| h.get_by_label_contains(valve).rect();
    let before = place(&h);
    let start = before.center();
    let by = Vec2::new(60.0, 40.0);
    h.event(egui::Event::PointerMoved(start));
    h.run_steps(1);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(button(start, true));
    h.run_steps(1);
    h.event(egui::Event::PointerMoved(start + by));
    h.run_steps(1);
    h.event(button(start + by, false));
    h.run_steps(2);
    let moved = place(&h);
    assert!((moved.min - before.min - by).length() < 1.0, "{moved:?}");
    assert_eq!(h.state().selected, None, "a drag is no click");
    assert!(!h.state().tabs[0].view.fit);

    // The pointer is in the middle of the tile, which stays there.
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Unknown,
        delta: Vec2::new(0.0, 100.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(30);
    let larger = place(&h);
    assert!(larger.width() > moved.width() * 1.1, "{larger:?}");
    assert!((larger.center() - moved.center()).length() < 1.0);

    h.get_by_label("Fit").click();
    h.run_steps(2);
    assert_eq!(place(&h), before);
}

/// What the list of faults leads to is in sight, wherever the picture was.
#[test]
fn a_part_that_is_out_of_sight_is_brought_back() {
    let mut view = View {
        offset: Vec2::new(-900.0, 0.0),
        ..View::FULL_SIZE
    };
    let part = Rect::from_min_size(Pos2::new(100.0, 100.0), Vec2::new(200.0, 100.0));
    view.show(part, Vec2::new(800.0, 600.0));
    assert_eq!(view.offset, Vec2::new(200.0, 150.0));
    let as_it_is = view;
    view.show(part, Vec2::new(800.0, 600.0));
    assert_eq!(view, as_it_is);
}

/// A foreline and its pump are told by themselves, and the pump's fault is
/// the pump's, though the simulator keeps it under the chamber's name.
#[test]
fn a_foreline_and_its_pump_can_be_clicked() {
    let (view, mut sim, bus) = view(RIE);
    let raw = image(&mut sim, &bus, 3);
    let mut h = harness(view, raw);
    h.run_steps(2);
    let click = |h: &mut Harness<'static, SimView>, label: &str| {
        let found = h.query_all_by_label_contains(label).next();
        found.unwrap_or_else(|| panic!("no {label}")).click();
        h.run_steps(2);
    };
    click(&mut h, "dev foreline: actual");
    h.get_by_label("• Volume: 2 l");
    h.get_by_label("• Leak: none, it is not simulated");
    h.get_by_label_contains("dev.ai.ch2.value <");
    assert!(h.query_by_label("What can go wrong").is_none());

    // The chamber has its leak and not the pump's fault.
    click(&mut h, "dev, Chamber");
    h.get_by_label("Set Leak, dev.ai.ch1.value, ai.ch1.value");
    let set = "Set Roughing pump off, dev.ai.ch1.value, ai.ch1.value";
    assert!(h.query_by_label(set).is_none());

    click(&mut h, "dev roughing pump: actual runs");
    h.get_by_label("• Speed: 8 l/s");
    h.get_by_label(set).click();
    h.run_steps(1);
    image(&mut sim, &bus, 1);
    h.run_steps(2);
    h.get_by_label("dev roughing pump: actual stopped; faults: Roughing pump off");
    assert!(h.query_by_label_contains("Torr; faults").is_none());
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    h.get_by_label("dev roughing pump").click();
    h.run_steps(2);
    let Some(Selected::Mark(Mark::RoughingPump(_))) = h.state().selected else {
        panic!("the list leads to {:?}", h.state().selected);
    };
}

/// The vent open: gas on its line and into the chamber, and what sets it.
#[test]
fn what_a_line_carries_is_at_the_line_and_in_the_panel() {
    let (view, mut sim, bus) = view(RIE);
    let on = |names: &[&str]| {
        let mut out = vec![0; bus.signals.len()];
        for name in names {
            out[bus.signal(name).unwrap()] = 1;
        }
        out
    };
    image(&mut sim, &bus, 1);
    // Roughed for a while, then vented.
    sim.write_outputs(&on(&["do.ch1"]));
    image(&mut sim, &bus, 1000);
    sim.write_outputs(&on(&["do_h2.ch2"]));
    let raw = image(&mut sim, &bus, 100);
    let mut h = harness(view, raw);
    h.run_steps(2);
    let line = |h: &Harness<'static, SimView>, end: &str| {
        let found = h.query_all_by_label_contains(end);
        let labels: Vec<String> = found
            .filter_map(|n| n.accesskit_node().value())
            .filter(|l| l.contains("Torr·l/s from") || l.starts_with("no gas"))
            .collect();
        labels[0].clone()
    };
    let vent = line(&h, "from the air outside to dev");
    assert!(vent.contains("Torr·l/s"), "{vent}");
    h.get_by_label_contains("dev.do_h2.ch2, Valve").click();
    h.run_steps(2);
    h.get_by_label("Gas through it");
    h.get_by_label("• 760 Torr in the air outside");
    h.get_by_label("• 4.00 l/s through it now");
    let chamber = h.query_all_by_label_contains("dev, Chamber").next();
    chamber.unwrap().click();
    h.run_steps(2);
    h.get_by_label("Gas in and out");
    h.get_by_label("In: 2.50e-3 Torr·l/s, a leak");
    h.get_by_label_contains("Torr·l/s, dev.do_h2.ch2");
    // Shut, the roughing valve passes nothing.
    h.get_by_label_contains("dev.do.ch1, Valve").click();
    h.run_steps(2);
    h.get_by_label("none");
}

/// Every way that gas takes has its line and its text, but for what is no
/// line: a leak, and what the cold of a cryo pump takes.
#[test]
fn every_gas_path_has_a_line_and_a_text() {
    for text in [RIE, EVAPORATOR] {
        let (view, _, _) = view(text);
        let plan = &view.tabs[0].plan;
        for (n, path) in view.handle.description().paths.iter().enumerate() {
            let drawn = !path.through.is_empty() || matches!(path.to, End::RoughingPump(..));
            let lines = plan.pipes.iter().filter(|p| p.flow == Flow::Gas(n));
            assert_eq!(lines.count() > 0, drawn, "{path:?}");
            let texts = plan.labels.iter().filter(|l| l.path == n);
            assert_eq!(texts.count(), usize::from(drawn), "{path:?}");
        }
    }
}

/// One deadline of the loop: a cycle, if the pace gives it one.
fn deadline(pace: &mut vc_io::Pace, sim: &mut SimBackend) -> bool {
    let runs = pace.take();
    if runs {
        sim.receive();
        sim.send();
    }
    runs
}

#[test]
fn it_is_paused_and_stepped_by_clicking_and_by_the_space_key() {
    let (mut view, mut sim, bus) = view(RIE);
    let (hand, mut pace) = vc_io::pace();
    view.set_pace(Some(hand));
    let mut h = harness(view, vec![0; bus.signals.len()]);
    let mut run = |n: usize| (0..n).filter(|_| deadline(&mut pace, &mut sim)).count();
    assert_eq!(run(5), 5);
    h.run_steps(2);
    let off = |h: &Harness<'static, SimView>, label: &str| {
        let node = h.get_by_label(label);
        node.accesskit_node().is_disabled()
    };
    assert!(off(&h, "Step 1 cycle"), "nothing to step while it runs");
    h.get_by_label("Pause").click();
    h.run_steps(2);
    assert_eq!(run(5), 0);
    h.run_steps(2);
    assert!(h.state().is_paused());
    h.get_by_label("Paused");
    h.get_by_label("Step 1 cycle").click();
    h.run_steps(2);
    h.get_by_label("Stepping");
    assert_eq!(run(5), 1);
    h.get_by_label("Step 1 s").click();
    h.run_steps(1);
    assert_eq!(run(500), 100);
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    assert!(!h.state().is_paused());
    h.get_by_label("Pause");
    assert_eq!(run(5), 5);
    h.run_steps(2);
    let done = h.state_mut().take_done();
    let done: Vec<_> = done.iter().map(|d| (d.event, d.count, d.cycle)).collect();
    // The last cycle before the pause, and the first each can act in.
    assert_eq!(
        done,
        [
            ("paused", None, Some(4)),
            ("stepped", Some(1), Some(5)),
            ("stepped", Some(100), Some(6)),
            ("resumed", None, Some(106)),
        ]
    );
    assert!(h.state_mut().take_used());

    // In a field, a space is a space.
    h.get_by_label_contains("dev.do.ch1, Valve").click();
    h.run_steps(2);
    h.get_by_label("Slow value").click();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    assert!(!h.state().is_paused());
}

/// A fault that is set while it stands still is in the first cycle of a step.
#[test]
fn a_fault_set_in_a_pause_acts_in_the_next_cycle() {
    let (mut view, mut sim, bus) = view(RIE);
    let (hand, mut pace) = vc_io::pace();
    hand.pause();
    view.set_pace(Some(hand));
    let gauge = bus.signal("ai.ch1.value").unwrap();
    view.send(SimCommand::Set(Fault::on(gauge, FaultKind::Dead, None)));
    assert!(!deadline(&mut pace, &mut sim));
    view.refresh();
    assert_eq!(view.faults_in_force(), 0);
    view.pace.as_ref().unwrap().step(1);
    assert!(deadline(&mut pace, &mut sim));
    view.refresh();
    assert_eq!(view.faults_in_force(), 1);
}

/// On a loop with no pace there is nothing to pause it with.
#[test]
fn without_a_pace_there_are_no_controls() {
    let (view, _sim, bus) = view(RIE);
    let mut h = harness(view, vec![0; bus.signals.len()]);
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    assert!(h.query_by_label("Pause").is_none() && !h.state().is_paused());
}
