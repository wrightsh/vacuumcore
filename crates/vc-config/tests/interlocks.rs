//! Interlocks in the device file (Goal 6 step 6.2), on the demo tool's bus.

use vc_api::{ConditionState, DeviceCommand};
use vc_config::{
    Catalogue, Condition, DEMO_BUS, Error, ResolvedBus, ResolvedDevices, resolve, resolve_devices,
};

fn bus() -> ResolvedBus {
    let catalogue = Catalogue::builtin().expect("built-in catalogue");
    let text = format!("{DEMO_BUS}\n{PORT}");
    resolve("bus.toml", &text, &catalogue).expect("demo bus")
}

/// The demo tool has no temperature controller (Goal 17): a port and an
/// instrument for one.
const PORT: &str = r#"
[[slave]]
position = 15
type = "EL6021"
name = "com"
port = { protocol = "modbus-rtu", baud = 9600, frame = "8E1" }
[[instrument]]
name = "e5cc"
port = "com"
address = 1
type = "E5CC"
param = { decimals = 1 }
[[slave]]
position = 16
type = "EL2008"
name = "do_k"
[[slave]]
position = 17
type = "EL3064"
name = "ai_c"
"#;

/// One device of every kind with commands, and a gauge, as
/// `(full name, block)`.
const DEVICES: [(&str, &str); 12] = [
    (
        "chamber.v_gate",
        r#"
[[device]]
name = "v_gate"
system = "chamber"
type = "valve"
normally = "closed"
output = "do.ch2"
open_travel_ms = 300
close_travel_ms = 300
on_fault = "off"
"#,
    ),
    (
        "chamber.pins",
        r#"
[[device]]
name = "pins"
system = "chamber"
type = "two_position"
output = "do.ch1"
actuated_travel_ms = 300
rest_travel_ms = 300
on_fault = "off"
"#,
    ),
    (
        "chamber.g_chamber",
        r#"
[[device]]
name = "g_chamber"
system = "chamber"
type = "gauge"
input = "ai.ch1.value"
conversion = "log"
volts_per_decade = 1.0
offset_v = 6.0
min = 1e-6
max = 1000.0
unit = "Torr"
"#,
    ),
    (
        "chamber.tmp",
        r#"
[[device]]
name = "tmp"
system = "chamber"
type = "turbo_pump"
output = "do.ch5"
at_speed_input = "di.ch7"
accel_timeout_ms = 15000
rundown_ms = 5000
"#,
    ),
    (
        "chamber.rf",
        r#"
[[device]]
name = "rf"
system = "chamber"
type = "rf_generator"
rf_on = "do.ch6"
setpoint = "ao_rf.setpoint"
forward = "ai_rf.forward"
reflected = "ai_rf.reflected"
min_power = 6.25
max_power = 1250.0
tolerance_pct = 2.0
min_tolerance_w = 5.0
ramp_timeout_ms = 3000
deviation_ms = 1000
reflected_limit_w = 100.0
reflected_ms = 500
"#,
    ),
    (
        "gasbox.v_o2",
        r#"
[[device]]
name = "v_o2"
system = "gasbox"
type = "valve"
normally = "closed"
output = "do.ch4"
open_travel_ms = 250
close_travel_ms = 250
on_fault = "off"
"#,
    ),
    (
        "gasbox.v_h2",
        r#"
[[device]]
name = "v_h2"
system = "gasbox"
type = "valve"
normally = "closed"
output = "do.ch8"
open_travel_ms = 250
close_travel_ms = 250
on_fault = "off"
"#,
    ),
    (
        "gasbox.mfc_o2",
        r#"
[[device]]
name = "mfc_o2"
system = "gasbox"
type = "mfc"
setpoint = "ao.o2_setpoint"
flow = "ai_mfc.o2_flow"
full_scale = 50.0
tolerance_pct = 2.0
settle_ms = 300
settle_timeout_ms = 5000
deviation_ms = 1000
"#,
    ),
    (
        "chamber.apc",
        r#"
[[device]]
name = "apc"
system = "chamber"
type = "throttle_valve"
setpoint = "ao_rf.apc_setpoint"
pressure = "ai_apc.pressure"
position = "ai_apc.position"
open_output = "do_h2.apc_open"
close_output = "do_h2.apc_close"
open_input = "di_rf.apc_open"
closed_input = "di_rf.apc_closed"
full_scale = 1000.0
tolerance_pct = 5.0
min_tolerance = 1.0
settle_ms = 500
settle_timeout_ms = 10000
deviation_ms = 2000
travel_timeout_ms = 3000
"#,
    ),
    (
        "chamber.tc",
        r#"
[[device]]
name = "tc"
system = "chamber"
type = "temperature_controller"
setpoint = "e5cc.sp"
temperature = "e5cc.pv"
run_output = "e5cc.run"
min = 20.0
max = 150.0
tolerance = 2.0
settle_ms = 1000
settle_timeout_ms = 60000
deviation_ms = 5000
"#,
    ),
    (
        "chamber.k",
        r#"
[[device]]
name = "k"
system = "chamber"
type = "contactor"
output = "do_k.ch1"
switch_ms = 100
"#,
    ),
    (
        "chamber.cryo",
        r#"
[[device]]
name = "cryo"
system = "chamber"
type = "cryo_pump"
compressor = "do_k.ch2"
temperature = "ai_c.ch1.value"
curve = "DT-500DRC-E1"
cold_below_k = 20.0
warm_above_k = 25.0
cooldown_timeout_ms = 10800000
warm_ms = 60000
"#,
    ),
];

/// The devices above, each followed by the interlock text given for it.
fn file(interlocks: &[(&str, &str)]) -> String {
    let mut text = String::from("[[system]]\nname = \"chamber\"\n[[system]]\nname = \"gasbox\"\n");
    for (name, block) in DEVICES {
        text.push_str(block);
        for (on, extra) in interlocks {
            assert!(DEVICES.iter().any(|(n, _)| n == on), "{on}");
            if *on == name {
                text.push_str("\n[[device.interlock]]\n");
                text.push_str(extra);
                text.push('\n');
            }
        }
    }
    text
}

fn load(interlocks: &[(&str, &str)]) -> ResolvedDevices {
    resolve_devices("devices.toml", &file(interlocks), &bus()).expect("device file")
}

fn problem(interlocks: &[(&str, &str)]) -> String {
    match resolve_devices("devices.toml", &file(interlocks), &bus()) {
        Err(Error::Devices { problem, .. }) => problem,
        other => panic!("expected a device error, got {other:?}"),
    }
}

fn index(d: &ResolvedDevices, name: &str) -> usize {
    d.devices
        .iter()
        .position(|x| x.full_name() == name)
        .expect("a device of the file")
}

#[test]
fn a_file_with_no_interlocks_has_none() {
    let d = load(&[]);
    assert!(d.devices.iter().all(|x| x.interlocks.is_empty()));
}

#[test]
fn oxygen_and_hydrogen_interlock_each_other() {
    let d = load(&[
        (
            "gasbox.v_o2",
            r#"commands = ["valve.open"]
require = [{ device = "v_h2", state = "closed" }]
reason = "H2 valve must be closed""#,
        ),
        (
            "gasbox.v_h2",
            r#"commands = ["valve.open"]
require = [{ device = "gasbox.v_o2", state = "closed" }]"#,
        ),
    ]);
    let (o2, h2) = (index(&d, "gasbox.v_o2"), index(&d, "gasbox.v_h2"));
    let i = &d.devices[o2].interlocks[0];
    assert_eq!(i.commands, [DeviceCommand::Open]);
    assert_eq!(
        i.require,
        [Condition::State {
            device: h2,
            state: ConditionState::Closed
        }]
    );
    assert_eq!(i.reason, "H2 valve must be closed");
    assert!(i.overridable, "by default");
    assert!(i.blocks(DeviceCommand::Open) && !i.blocks(DeviceCommand::Close));

    // A short name and a full name find the same device; with no reason,
    // one is made.
    let i = &d.devices[h2].interlocks[0];
    assert_eq!(
        i.require,
        [Condition::State {
            device: o2,
            state: ConditionState::Closed
        }]
    );
    assert_eq!(i.reason, "needs gasbox.v_o2 closed");
}

#[test]
fn a_gate_valve_interlocks_both_ways_on_pressures_and_an_input() {
    let bus = bus();
    let d = load(&[
        (
            "chamber.v_gate",
            r#"commands = ["valve.open"]
require = [
  { device = "g_chamber", below = 0.1 },
  { device = "chamber.g_chamber", above = 1e-6, below = 10.0 },
]"#,
        ),
        (
            "chamber.v_gate",
            r#"commands = ["valve.close"]
require = [{ signal = "di_rf.arm_home", on = true }]
override = false"#,
        ),
    ]);
    let gate = &d.devices[index(&d, "chamber.v_gate")];
    let gauge = index(&d, "chamber.g_chamber");
    assert_eq!(gate.interlocks.len(), 2);
    let open = &gate.interlocks[0];
    assert_eq!(
        open.require,
        [
            Condition::Threshold {
                device: gauge,
                above: None,
                below: Some(0.1)
            },
            Condition::Threshold {
                device: gauge,
                above: Some(1e-6),
                below: Some(10.0)
            },
        ]
    );
    assert_eq!(
        open.reason,
        "needs chamber.g_chamber below 0.1 Torr, chamber.g_chamber between 0.000001 and 10 Torr"
    );
    let close = &gate.interlocks[1];
    assert_eq!(close.commands, [DeviceCommand::Close]);
    assert_eq!(
        close.require,
        [Condition::Signal {
            signal: bus.signal("di_rf.arm_home").unwrap(),
            on: true
        }]
    );
    assert!(!close.overridable);
    assert_eq!(close.reason, "needs di_rf.arm_home on");
}

#[test]
fn every_interlockable_command_of_every_kind_loads() {
    let d = load(&[
        (
            "chamber.pins",
            r#"commands = ["two_position.actuate", "two_position.return"]
require = [{ device = "v_gate", state = "open" }, { device = "k", state = "off" }]"#,
        ),
        (
            "chamber.tmp",
            r#"commands = ["turbo.start"]
require = [{ device = "g_chamber", below = 1.0 }, { device = "pins", state = "rest" }]"#,
        ),
        (
            "chamber.rf",
            r#"commands = ["rf.on"]
require = [{ device = "tmp", state = "at_speed" }, { device = "gasbox.mfc_o2", state = "controlling" }]"#,
        ),
        (
            "gasbox.mfc_o2",
            r#"commands = ["mfc.set_flow"]
require = [{ device = "v_o2", state = "open" }, { device = "chamber.rf", state = "off" }]"#,
        ),
        (
            "gasbox.v_o2",
            r#"commands = ["valve.close"]
require = [{ device = "mfc_o2", state = "idle" }, { device = "chamber.tmp", state = "stopped" }, { device = "chamber.rf", state = "on" }, { device = "chamber.pins", state = "actuated" }]"#,
        ),
        // Two-way, and a set point moves it too (D124); each of its
        // settled states named by another device.
        (
            "chamber.apc",
            r#"commands = ["apc.open", "apc.close", "apc.set_pressure"]
require = [{ device = "tmp", state = "at_speed" }]"#,
        ),
        (
            "chamber.v_gate",
            r#"commands = ["valve.close"]
require = [{ device = "apc", state = "open" }, { device = "apc", state = "closed" }, { device = "apc", state = "controlling" }]"#,
        ),
        (
            "chamber.tc",
            r#"commands = ["temp.set"]
require = [{ device = "k", state = "on" }]"#,
        ),
        (
            "chamber.k",
            r#"commands = ["contactor.on"]
require = [{ device = "pins", state = "rest" }, { device = "tc", temperature_below = 160.0 }, { device = "tc", temperature_above = -5.0, temperature_below = 160.0 }]"#,
        ),
        (
            "gasbox.v_h2",
            r#"commands = ["valve.open"]
require = [{ device = "chamber.tc", state = "off" }, { device = "chamber.tc", state = "at_temperature" }]"#,
        ),
        // A temperature in K here (D203), and each settled state.
        (
            "chamber.cryo",
            r#"commands = ["cryo.start"]
require = [{ device = "k", state = "off" }]"#,
        ),
        (
            "gasbox.v_h2",
            r#"commands = ["valve.close"]
require = [{ device = "chamber.cryo", state = "off" }, { device = "chamber.cryo", state = "cold" }, { device = "chamber.cryo", temperature_above = 15.0, temperature_below = 320.0 }]"#,
        ),
    ]);
    let commands = |name: &str| d.devices[index(&d, name)].interlocks[0].commands.clone();
    assert_eq!(
        commands("chamber.pins"),
        [DeviceCommand::Actuate, DeviceCommand::Return]
    );
    assert_eq!(commands("chamber.tmp"), [DeviceCommand::Start]);
    assert_eq!(commands("chamber.cryo"), [DeviceCommand::Start]);
    assert_eq!(commands("chamber.rf"), [DeviceCommand::RfOn]);
    assert!(matches!(
        commands("gasbox.mfc_o2")[..],
        [DeviceCommand::SetFlow(_)]
    ));
    assert_eq!(commands("gasbox.v_o2"), [DeviceCommand::Close]);
    assert!(matches!(
        commands("chamber.apc")[..],
        [
            DeviceCommand::Open,
            DeviceCommand::Close,
            DeviceCommand::SetPressure(_)
        ]
    ));
    assert!(matches!(
        commands("chamber.tc")[..],
        [DeviceCommand::SetTemperature(_)]
    ));
    let tc = index(&d, "chamber.tc");
    let h2 = &d.devices[index(&d, "gasbox.v_h2")].interlocks[0];
    let state = |state| Condition::State { device: tc, state };
    assert_eq!(
        h2.require,
        [
            state(ConditionState::Off),
            state(ConditionState::AtTemperature)
        ]
    );
    let k = &d.devices[index(&d, "chamber.k")].interlocks[0];
    let within = |above, below| Condition::Threshold {
        device: tc,
        above,
        below,
    };
    let limits = [within(None, Some(160.0)), within(Some(-5.0), Some(160.0))];
    assert_eq!(k.require[1..], limits);
    assert_eq!(
        k.reason,
        "needs chamber.pins rest, chamber.tc below 160 °C, chamber.tc between -5 and 160 °C"
    );
    let gate = &d.devices[index(&d, "chamber.v_gate")].interlocks[0];
    let apc = index(&d, "chamber.apc");
    assert_eq!(
        gate.require,
        [
            Condition::State {
                device: apc,
                state: ConditionState::Open
            },
            Condition::State {
                device: apc,
                state: ConditionState::Closed
            },
            Condition::State {
                device: apc,
                state: ConditionState::Controlling
            },
        ]
    );
}

/// The reason begins `device `<name>`, interlock <n>` and names the key.
#[test]
fn bad_interlocks_say_what_is_wrong() {
    let o2 = "gasbox.v_o2";
    let h2_closed = r#"require = [{ device = "v_h2", state = "closed" }]"#;
    let open = r#"commands = ["valve.open"]"#;
    let with = |require: &str| format!("{open}\nrequire = [{require}]");
    let cases: Vec<(&str, String, &str)> = vec![
        // The commands.
        (o2, h2_closed.into(), "key `commands`: missing"),
        (
            o2,
            format!("commands = []\n{h2_closed}"),
            "key `commands`: empty",
        ),
        (
            o2,
            format!("commands = [\"valve.shut\"]\n{h2_closed}"),
            "there is no command `valve.shut`",
        ),
        (
            o2,
            format!("commands = [\"turbo.start\"]\n{h2_closed}"),
            "`turbo.start` is not a command of this device",
        ),
        (
            o2,
            format!("commands = [\"valve.reset\"]\n{h2_closed}"),
            "`valve.reset` cannot be interlocked",
        ),
        (
            "chamber.tmp",
            "commands = [\"turbo.stop\"]\nrequire = [{ device = \"v_gate\", state = \"closed\" }]"
                .into(),
            "`turbo.stop` cannot be interlocked",
        ),
        (
            "chamber.cryo",
            "commands = [\"cryo.stop\"]\nrequire = [{ device = \"v_gate\", state = \"closed\" }]"
                .into(),
            "`cryo.stop` cannot be interlocked",
        ),
        (
            "chamber.rf",
            "commands = [\"rf.on\"]\nrequire = [{ device = \"cryo\", state = \"cooling\" }]"
                .into(),
            "cooling",
        ),
        (
            "chamber.rf",
            "commands = [\"rf.off\"]\nrequire = [{ device = \"v_gate\", state = \"closed\" }]"
                .into(),
            "`rf.off` cannot be interlocked",
        ),
        (
            "chamber.rf",
            "commands = [\"rf.set_power\"]\nrequire = [{ device = \"v_gate\", state = \"closed\" }]"
                .into(),
            "`rf.set_power` cannot be interlocked",
        ),
        (
            o2,
            format!("commands = [\"valve.open\", \"valve.open\"]\n{h2_closed}"),
            "`valve.open` is named twice",
        ),
        (
            "chamber.apc",
            "commands = [\"apc.reset\"]\nrequire = [{ device = \"v_gate\", state = \"open\" }]"
                .into(),
            "`apc.reset` cannot be interlocked",
        ),
        (
            "chamber.tc",
            "commands = [\"temp.off\"]\nrequire = [{ device = \"v_gate\", state = \"open\" }]"
                .into(),
            "`temp.off` cannot be interlocked",
        ),
        (
            "chamber.k",
            "commands = [\"contactor.off\"]\nrequire = [{ device = \"v_gate\", state = \"open\" }]"
                .into(),
            "`contactor.off` cannot be interlocked",
        ),
        (
            o2,
            with("{ device = \"chamber.tc\", state = \"settling\" }"),
            "`settling` is not a state of `chamber.tc`; use \"off\" or \"at_temperature\"",
        ),
        (
            o2,
            with("{ device = \"chamber.tc\", below = 60.0 }"),
            "key `below`: `chamber.tc` is not a gauge; use `temperature_below`, \
             `temperature_above`, or a `state`",
        ),
        (
            o2,
            with("{ device = \"chamber.g_chamber\", temperature_below = 60.0 }"),
            "key `temperature_below`: `chamber.g_chamber` is a gauge; use `below` or `above`",
        ),
        (
            o2,
            with("{ device = \"v_h2\", temperature_above = 60.0 }"),
            "key `temperature_above`: `v_h2` has no temperature; name a `state`",
        ),
        (
            o2,
            with("{ device = \"chamber.tc\", state = \"off\", temperature_below = 60.0 }"),
            "key `state`: a condition has a `state` or a threshold",
        ),
        (
            o2,
            with("{ device = \"chamber.tc\", temperature_below = 40.0, temperature_above = 60.0 }"),
            "key `temperature_above`: 60 must be below `temperature_below` (40)",
        ),
        (
            o2,
            with("{ device = \"chamber.tc\", temperature_below = nan }"),
            "key `temperature_below`: must be a finite number",
        ),
        (
            o2,
            with("{ device = \"chamber.tc\" }"),
            "key `state`: missing",
        ),
        (
            o2,
            with("{ signal = \"di_rf.arm_home\", on = true, temperature_below = 60.0 }"),
            "key `temperature_below`: does not apply to a signal",
        ),
        // The conditions.
        (o2, open.into(), "key `require`: missing"),
        (o2, with(""), "key `require`: empty"),
        (
            o2,
            with(&["{ device = \"v_h2\", state = \"closed\" }"; 9].join(", ")),
            "at most 8",
        ),
        (
            o2,
            with("{ state = \"closed\" }"),
            "condition 1, key `device`: missing",
        ),
        (
            o2,
            with("{ device = \"v_h2\", signal = \"di.ch1\", on = true }"),
            "`device` and `signal` are both given",
        ),
        (
            o2,
            with("{ device = \"v_n2\", state = \"closed\" }"),
            "there is no device `v_n2`",
        ),
        (
            o2,
            with("{ device = \"v_gate\", state = \"closed\" }"),
            "full name, `<system>.v_gate`",
        ),
        (
            o2,
            with("{ device = \"v_o2\", state = \"closed\" }"),
            "`v_o2` is this device",
        ),
        (
            o2,
            with("{ device = \"v_h2\" }"),
            "key `state`: missing; use \"open\" or \"closed\"",
        ),
        (
            o2,
            with("{ device = \"v_h2\", state = \"opening\" }"),
            "`opening` is not a state of `v_h2`",
        ),
        (
            o2,
            with("{ device = \"chamber.tmp\", state = \"closed\" }"),
            "use \"stopped\" or \"at_speed\"",
        ),
        // Idle, the valve left to itself, and its moving states are not
        // states a condition can name.
        (
            o2,
            with("{ device = \"chamber.apc\", state = \"idle\" }"),
            "`idle` is not a state of `chamber.apc`; use \"open\" or \"closed\" or \"controlling\"",
        ),
        (
            o2,
            with("{ device = \"chamber.apc\", state = \"settling\" }"),
            "`settling` is not a state of `chamber.apc`",
        ),
        (
            o2,
            with("{ device = \"v_h2\", below = 1.0 }"),
            "`v_h2` is not a gauge; name a `state`",
        ),
        (
            o2,
            with("{ device = \"v_h2\", state = \"closed\", on = true }"),
            "key `on`: applies only to a `signal`",
        ),
        (
            o2,
            with("{ device = \"chamber.g_chamber\", state = \"ok\" }"),
            "is a gauge; use `below` or `above`",
        ),
        (
            o2,
            with("{ device = \"chamber.g_chamber\" }"),
            "key `below`: missing",
        ),
        (
            o2,
            with("{ device = \"chamber.g_chamber\", below = nan }"),
            "key `below`: must be a finite number",
        ),
        (
            o2,
            with("{ device = \"chamber.g_chamber\", above = 1.0, below = 0.1 }"),
            "key `above`: 1 must be below `below` (0.1)",
        ),
        (
            o2,
            with("{ signal = \"di.nope\", on = true }"),
            "there is no signal `di.nope`",
        ),
        (
            o2,
            with("{ signal = \"do.ch3\", on = true }"),
            "`do.ch3` is not a digital input",
        ),
        (
            o2,
            with("{ signal = \"ai.ch1.value\", on = true }"),
            "`ai.ch1.value` is not a digital input",
        ),
        (o2, with("{ signal = \"di.ch1\" }"), "key `on`: missing"),
        (
            o2,
            with("{ signal = \"di.ch1\", on = true, state = \"closed\" }"),
            "key `state`: does not apply to a signal",
        ),
        // The rest.
        (
            o2,
            format!("{open}\n{h2_closed}\nreason = \"  \""),
            "key `reason`: empty",
        ),
        (
            "chamber.g_chamber",
            format!("{open}\n{h2_closed}"),
            "key `interlock`: this device has no commands",
        ),
    ];
    for (device, text, expected) in &cases {
        let p = problem(&[(device, text)]);
        assert!(
            p.starts_with(&format!("device `{device}`")),
            "{text}\n -> {p}"
        );
        assert!(
            p.contains(expected),
            "{text}\n -> {p}\n expected: {expected}"
        );
    }
}

#[test]
fn the_first_bad_interlock_and_condition_are_named() {
    let ok = r#"commands = ["valve.open"]
require = [{ device = "v_h2", state = "closed" }]"#;
    let bad = r#"commands = ["valve.close"]
require = [{ device = "v_h2", state = "closed" }, { device = "v_h2", state = "shut" }]"#;
    let p = problem(&[("gasbox.v_o2", ok), ("gasbox.v_o2", bad)]);
    assert!(
        p.starts_with("device `gasbox.v_o2`, interlock 2, condition 2, key `state`"),
        "{p}"
    );
}

#[test]
fn a_device_can_have_at_most_16_interlocks() {
    let one = r#"commands = ["valve.open"]
require = [{ device = "v_h2", state = "closed" }]"#;
    let p = problem(&vec![("gasbox.v_o2", one); 17]);
    assert!(
        p.contains("17 interlocks; a device can have at most 16"),
        "{p}"
    );
    load(&vec![("gasbox.v_o2", one); 16]);
}

#[test]
fn unknown_interlock_and_condition_keys_are_errors() {
    for text in [
        "commands = [\"valve.open\"]\nrequire = [{ device = \"v_h2\", state = \"closed\" }]\nwhen = 1",
        "commands = [\"valve.open\"]\nrequire = [{ device = \"v_h2\", is = \"closed\" }]",
    ] {
        let p = problem(&[("gasbox.v_o2", text)]);
        assert!(p.contains("unknown field"), "{p}");
    }
}

// Goal 8 step 8.2: `on_lost`.

const BELOW: &str = r#"require = [{ device = "g_chamber", below = 0.1 }]"#;

#[test]
fn an_interlock_without_on_lost_sends_nothing() {
    let d = load(&[(
        "chamber.v_gate",
        &format!("commands = [\"valve.open\"]\n{BELOW}"),
    )]);
    let i = &d.devices[index(&d, "chamber.v_gate")].interlocks[0];
    assert_eq!((i.on_lost, i.on_lost_delay_ms), (None, 0));
    assert_eq!(i.commands, [DeviceCommand::Open]);
}

#[test]
fn a_gate_valve_closes_when_the_pressure_is_lost() {
    let d = load(&[(
        "chamber.v_gate",
        &format!(
            "commands = [\"valve.open\"]\n{BELOW}\non_lost = \"valve.close\"\non_lost_delay_ms = 50"
        ),
    )]);
    let i = &d.devices[index(&d, "chamber.v_gate")].interlocks[0];
    assert_eq!(i.on_lost, Some(DeviceCommand::Close));
    assert_eq!(i.on_lost_delay_ms, 50);
    // Listed once, not twice.
    assert_eq!(i.commands, [DeviceCommand::Open]);
    assert!(i.blocks(DeviceCommand::Open) && !i.blocks(DeviceCommand::Close));
    assert!(i.overridable);
}

/// Opening needs 0.1 Torr; the valve trips only at 0.5 Torr.
#[test]
fn an_interlock_with_only_on_lost_blocks_what_it_undoes() {
    let trip = r#"require = [{ device = "g_chamber", below = 0.5 }]
on_lost = "valve.close""#;
    let d = load(&[
        (
            "chamber.v_gate",
            &format!("commands = [\"valve.open\"]\n{BELOW}"),
        ),
        ("chamber.v_gate", trip),
    ]);
    let interlocks = &d.devices[index(&d, "chamber.v_gate")].interlocks;
    assert_eq!(interlocks[0].on_lost, None);
    assert_eq!(interlocks[1].on_lost, Some(DeviceCommand::Close));
    assert_eq!(interlocks[1].commands, [DeviceCommand::Open]);
    assert_eq!(interlocks[1].on_lost_delay_ms, 0);
    assert_eq!(
        interlocks[1].reason,
        "needs chamber.g_chamber below 0.5 Torr"
    );
}

#[test]
fn every_trip_of_every_kind_loads() {
    let closed = r#"require = [{ device = "g_chamber", below = 1.0 }]"#;
    let with = |on_lost: &str| format!("{closed}\non_lost = \"{on_lost}\"");
    let cases = [
        (
            "chamber.v_gate",
            "valve.close",
            DeviceCommand::Close,
            DeviceCommand::Open,
        ),
        (
            "chamber.pins",
            "two_position.return",
            DeviceCommand::Return,
            DeviceCommand::Actuate,
        ),
        (
            "chamber.tmp",
            "turbo.stop",
            DeviceCommand::Stop,
            DeviceCommand::Start,
        ),
        (
            "chamber.cryo",
            "cryo.stop",
            DeviceCommand::Stop,
            DeviceCommand::Start,
        ),
        (
            "chamber.rf",
            "rf.off",
            DeviceCommand::RfOff,
            DeviceCommand::RfOn,
        ),
        (
            "chamber.tc",
            "temp.off",
            DeviceCommand::TempOff,
            DeviceCommand::SetTemperature(0.0),
        ),
        (
            "chamber.k",
            "contactor.off",
            DeviceCommand::SwitchOff,
            DeviceCommand::SwitchOn,
        ),
    ];
    for (device, on_lost, sent, blocked) in cases {
        let d = load(&[(device, &with(on_lost))]);
        let i = &d.devices[index(&d, device)].interlocks[0];
        assert_eq!(i.on_lost, Some(sent), "{on_lost}");
        assert_eq!(i.commands, [blocked], "{on_lost}");
    }
    // A flow is sent as zero and blocked above zero, listed or not.
    let flow = r#"require = [{ device = "chamber.g_chamber", below = 1.0 }]
on_lost = "mfc.set_flow""#;
    for text in [
        flow.to_owned(),
        format!("commands = [\"mfc.set_flow\"]\n{flow}"),
    ] {
        let d = load(&[("gasbox.mfc_o2", &text)]);
        let i = &d.devices[index(&d, "gasbox.mfc_o2")].interlocks[0];
        assert_eq!(i.on_lost, Some(DeviceCommand::SetFlow(0.0)));
        assert!(matches!(i.commands[..], [DeviceCommand::SetFlow(_)]));
    }
    // Several trips of one device, as long as they send the same command.
    let d = load(&[
        ("chamber.v_gate", &with("valve.close")),
        (
            "chamber.v_gate",
            "require = [{ device = \"tmp\", state = \"at_speed\" }]\non_lost = \"valve.close\"",
        ),
    ]);
    assert_eq!(d.devices[index(&d, "chamber.v_gate")].interlocks.len(), 2);
}

#[test]
fn bad_trips_say_what_is_wrong() {
    let gate = "chamber.v_gate";
    let with = |rest: &str| format!("{BELOW}\n{rest}");
    let cases: Vec<(&str, String, &str)> = vec![
        (
            gate,
            with("on_lost = \"valve.shut\""),
            "interlock 1, key `on_lost`: there is no command `valve.shut`",
        ),
        (
            gate,
            with("on_lost = \"turbo.stop\""),
            "key `on_lost`: `turbo.stop` is not a command of this device",
        ),
        (
            gate,
            with("on_lost = \"valve.reset\""),
            "key `on_lost`: `valve.reset` cannot be sent by an interlock; \
             use \"valve.close\"",
        ),
        (
            "chamber.tmp",
            with("on_lost = \"turbo.start\""),
            "`turbo.start` cannot be sent by an interlock: it would switch the output on, again after All off; use \"turbo.stop\"",
        ),
        (
            "chamber.rf",
            with("on_lost = \"rf.set_power\""),
            "`rf.set_power` cannot be sent by an interlock; use \"rf.off\"",
        ),
        (
            gate,
            with("commands = [\"valve.close\"]\non_lost = \"valve.close\""),
            "key `commands`: `valve.close` is what `on_lost` sends",
        ),
        (
            gate,
            with("commands = [\"valve.open\", \"valve.close\"]\non_lost = \"valve.close\""),
            "key `commands`: `valve.close` is what `on_lost` sends",
        ),
        (
            gate,
            with("commands = [\"valve.open\"]\non_lost_delay_ms = 50"),
            "key `on_lost_delay_ms`: applies only with `on_lost`",
        ),
        (
            gate,
            with("on_lost = \"valve.close\"\non_lost_delay_ms = 60001"),
            "key `on_lost_delay_ms`: 60001 ms; at most 60000",
        ),
        (
            gate,
            with("commands = []\non_lost = \"valve.close\""),
            "key `commands`: empty",
        ),
        (
            gate,
            BELOW.into(),
            "key `commands`: missing; name the commands it blocks, or give `on_lost`",
        ),
    ];
    for (device, text, expected) in &cases {
        let p = problem(&[(device, text)]);
        assert!(
            p.starts_with(&format!("device `{device}`")),
            "{text}\n -> {p}"
        );
        assert!(
            p.contains(expected),
            "{text}\n -> {p}\n expected: {expected}"
        );
    }
    // The longest delay loads.
    load(&[(
        gate,
        &with("on_lost = \"valve.close\"\non_lost_delay_ms = 60000"),
    )]);
    // On a gauge, as for any interlock.
    let p = problem(&[(
        "chamber.g_chamber",
        "require = [{ device = \"v_gate\", state = \"closed\" }]\non_lost = \"valve.close\"",
    )]);
    assert!(
        p.contains("key `interlock`: this device has no commands"),
        "{p}"
    );
}

/// D95: a trip never switches an output on. Which of Open and Close that
/// is depends on how the valve is made.
#[test]
fn a_trip_that_switches_an_output_on_is_refused() {
    let refused = |text: &str, sent: &str, instead: &str| {
        let p = match resolve_devices("devices.toml", text, &bus()) {
            Err(Error::Devices { problem, .. }) => problem,
            other => panic!("{sent}: expected a device error, got {other:?}"),
        };
        assert!(
            p.contains(&format!(
                "key `on_lost`: `{sent}` cannot be sent by an interlock: it would switch the \
                 output on, again after All off; use \"{instead}\""
            )),
            "{p}"
        );
    };
    let with = |device, sent: &str| file(&[(device, &format!("{BELOW}\non_lost = \"{sent}\""))]);
    let gate = "chamber.v_gate";
    refused(&with(gate, "valve.open"), "valve.open", "valve.close");
    refused(
        &with("chamber.pins", "two_position.actuate"),
        "two_position.actuate",
        "two_position.return",
    );
    refused(&with("chamber.rf", "rf.on"), "rf.on", "rf.off");
    refused(
        &with("chamber.k", "contactor.on"),
        "contactor.on",
        "contactor.off",
    );

    // A normally-open valve, the other way round.
    let open = |sent| with(gate, sent).replacen("normally = \"closed\"", "normally = \"open\"", 1);
    refused(&open("valve.close"), "valve.close", "valve.open");
    let d = resolve_devices("devices.toml", &open("valve.open"), &bus()).unwrap();
    let i = &d.devices[index(&d, gate)].interlocks[0];
    assert_eq!(i.on_lost, Some(DeviceCommand::Open));
    assert_eq!(i.commands, [DeviceCommand::Close]);
}

/// A trip can be held by another interlock of its device (D93): closing
/// on pressure, with the close blocked while the arm is not home.
#[test]
fn another_interlock_may_block_what_a_trip_sends() {
    let d = load(&[
        (
            "chamber.v_gate",
            &format!("{BELOW}\non_lost = \"valve.close\""),
        ),
        (
            "chamber.v_gate",
            "commands = [\"valve.close\"]\nrequire = [{ signal = \"di_rf.arm_home\", on = true }]\noverride = false",
        ),
    ]);
    let interlocks = &d.devices[index(&d, "chamber.v_gate")].interlocks;
    assert_eq!(interlocks[0].on_lost, Some(DeviceCommand::Close));
    assert!(interlocks[1].blocks(DeviceCommand::Close) && !interlocks[1].overridable);
}

/// A throttle valve has no trip (D124): open and close both drive a line
/// on (D95), and a set point is not a command towards rest.
#[test]
fn a_throttle_valve_has_no_trip() {
    for sent in ["apc.open", "apc.close", "apc.set_pressure", "apc.reset"] {
        let p = problem(&[(
            "chamber.apc",
            &format!("require = [{{ device = \"g_chamber\", below = 1.0 }}]\non_lost = \"{sent}\""),
        )]);
        assert!(
            p.starts_with("device `chamber.apc`")
                && p.contains(&format!(
                    "key `on_lost`: `{sent}` cannot be sent by an interlock"
                ))
                && p.ends_with("; this device has no command an interlock can send"),
            "{p}"
        );
    }
}
