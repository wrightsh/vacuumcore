//! The terminal catalogue and the bus configuration.
//!
//! A [`Catalogue`] describes terminal types; a bus file says which type
//! sits at which position and names its signals. [`resolve`] checks one
//! against the other and produces a [`ResolvedBus`], the single description
//! that the simulator, the IgH backend, and the panel are built from.
//!
//! Everything here runs at startup, outside the cyclic task, except
//! [`Scale`], whose conversions are plain arithmetic.

#![forbid(unsafe_code)]

mod behaviors;
mod bus;
mod catalogue;
mod curve;
mod device_keys;
mod devices;
mod error;
mod instruments;
mod interlocks;
mod layout;
mod recipes;
mod results;
mod run_screen;
mod scale;
mod settings;
mod tool;
mod trials;

pub use behaviors::{
    BehaviorDef, BehaviorProblem, BehaviorSource, Binding, Claim, ClaimDef, CommandDef,
    ConditionDef, DefaultDef, Definition, FileDef, LogDef, LogEntryDef, NodeDef, NodePath, Number,
    OptionDef, OwnerBehaviors, ParamKind, ParamScope, PathStep, ResolvedBehavior,
    ResolvedBehaviors, ResolvedLog, ResolvedLogEntry, ResolvedParam, ResolvedSetting,
    ResolvedShape, ResultDef, SettingDef, SettingKind, ShapeDef, ShapeParamDef,
    parse_behavior_file, resolve_behaviors,
};
pub use bus::{
    InstrumentRef, ResolvedBus, ResolvedSignal, ResolvedSlave, SIM_CONTROLLERS, Sdo, SimActuator,
    SimChamber, SimCryo, SimCryoInside, SimDrive, SimFault, SimForeline, SimGas, SimGeneva,
    SimHeater, SimInput, SimLine, SimLinearGauge, SimLink, SimLogGauge, SimThrottle, SimTurbo,
    resolve,
};
pub use catalogue::{
    Catalogue, Direction, ParamDef, ParamType, Pdo, PdoEntry, PortDef, RawType, SignalDef,
    SignalKind, SyncManager, TerminalType,
};
pub use curve::{CURVE_UNIT, Curve};
pub use device_keys::{
    DeviceKey, KeyDefault, KeyNeed, KeyType, KeyWhen, RangeEnd, device_keys, value_range_keys,
};
pub use devices::{
    DeviceSpec, MAX_KELVIN, MAX_POSITION_INPUTS, MIN_KELVIN, RF_STATUS_INPUTS, ResolvedDevice,
    ResolvedDevices, ResolvedSystem, TEMPERATURE_UNIT, resolve_devices,
};
pub use error::Error;
pub use instruments::{
    Form, InputLink, InstrumentType, MODBUS_RTU, OutputLink, Register, RegisterDef, RegisterScale,
    ResolvedInstrument, ResolvedPort, StoredSetting,
};
pub use interlocks::{Condition, ResolvedInterlock};
pub use layout::{
    Cell, LAYOUT_CONVERTER, LAYOUT_FORMAT, LayoutDef, LayoutItem, LayoutPlace, LayoutProblem,
    LayoutShape, LayoutSystem, Placement, ResolvedLayout, Shape, SystemLayout, ValueSide,
    check_layout, parse_layout, resolve_layout,
};
pub use recipes::{
    Asked, CheckedRecipe, RecipeCell, RecipeDef, RecipeProblem, StepDef, check_recipe,
    parse_recipe, problems_text, recipe_behavior, valid_recipe_name, with_asked,
};
pub use results::{
    MAX_RESULTS, MIN_WINDOW_ROWS, ResolvedResult, ResultKind, Source, rate_scale, torr_per,
};
pub use run_screen::{
    AskedPlace, ButtonDef, DEFAULT_GRID, LIST_MIN, ObjectKind, ObjectProblem, ObjectType,
    RunContext, RunObject, RunProblem, RunScreen, VALUES_MIN, VariableRow, check_run_screen,
    parse_run_screen,
};
pub use scale::Scale;
pub use settings::{SettingValues, SystemValues, parse_settings};
pub use tool::{
    BUILT_IN_FILES, BUILT_IN_TOOLS, BuiltInTool, TOOL_FILE, TOOL_FORMAT, ToolDef, built_in_file,
    built_in_tool, join_relative, parse_tool, valid_tool_name,
};
/// What a `[[sim.geneva]]` is described with.
pub use trials::{
    ALL, CaseAt, CaseDef, CaseFault, FaultValues, HazardDef, NodeAt, TRIALS_FILE, TRIALS_FORMAT,
    TrialDef, TrialsDef, Untried, UntriedDef, WhenDef, parse_trials,
};
pub use vc_device::{GenevaCount, PocketCodes};

/// The bus file for the VacuumCore bench, used when no `--config` is given.
pub const BENCH_CONFIG: &str = include_str!("../../../tools/bench/bus.toml");
/// The device file for the VacuumCore bench.
pub const BENCH_DEVICES: &str = include_str!("../../../tools/bench/devices.toml");

/// A pressure gauge on the bench, played through `ao.ch2`.
pub const BENCH_GAUGE_DEVICES: &str = include_str!("../../../tools/bench/gauge/devices.toml");

/// The bench with channel 1 of the EL4002 and the EL3062 scaled in sccm.
pub const BENCH_MFC_CONFIG: &str = include_str!("../../../tools/bench/mfc/bus.toml");
/// An MFC on the bench, played by the `ao.ch1` to `ai.ch1` loopback wire.
pub const BENCH_MFC_DEVICES: &str = include_str!("../../../tools/bench/mfc/devices.toml");

/// A turbo pump on the bench, its inputs played through `relay.ch2` and
/// `relay.ch3`.
pub const BENCH_TURBO_DEVICES: &str = include_str!("../../../tools/bench/turbo/devices.toml");

/// The bench with its analog channels scaled in watts for the RF generator.
pub const BENCH_RF_CONFIG: &str = include_str!("../../../tools/bench/rf/bus.toml");
/// An RF generator on the bench, played by the loopback wires and relays.
pub const BENCH_RF_DEVICES: &str = include_str!("../../../tools/bench/rf/devices.toml");
/// The bench for the throttle valve check (Goal 11 step 11.3, D124), as
/// the bench is now, without the EL3314; its wires play an MKS 153E.
pub const BENCH_APC_CONFIG: &str = include_str!("../../../tools/bench/apc/bus.toml");
/// A throttle valve on [`BENCH_APC_CONFIG`].
pub const BENCH_APC_DEVICES: &str = include_str!("../../../tools/bench/apc/devices.toml");

/// The bench for the RF match check (Goal 19); its wires play a match.
pub const BENCH_MATCH_CONFIG: &str = include_str!("../../../tools/bench/match/bus.toml");
/// An RF match on [`BENCH_MATCH_CONFIG`].
pub const BENCH_MATCH_DEVICES: &str = include_str!("../../../tools/bench/match/devices.toml");

/// The bench for the cryo pump check (Goal 21), its wires playing the pump;
/// on the simulator, a chamber on one.
pub const BENCH_CRYO_CONFIG: &str = include_str!("../../../tools/bench/cryo/bus.toml");
/// A cryo pump on [`BENCH_CRYO_CONFIG`].
pub const BENCH_CRYO_DEVICES: &str = include_str!("../../../tools/bench/cryo/devices.toml");

/// The bench for the Geneva indexer check (Goal 21), its relays playing the
/// sensors; on the simulator, a crucible of six pockets.
pub const BENCH_GENEVA_CONFIG: &str = include_str!("../../../tools/bench/geneva/bus.toml");
/// A Geneva indexer on [`BENCH_GENEVA_CONFIG`].
pub const BENCH_GENEVA_DEVICES: &str = include_str!("../../../tools/bench/geneva/devices.toml");

/// The bench for the rotation drive check (Goal 21), a relay playing the
/// sensor; on the simulator, a dome.
pub const BENCH_DRIVE_CONFIG: &str = include_str!("../../../tools/bench/drive/bus.toml");
/// A rotation drive on [`BENCH_DRIVE_CONFIG`].
pub const BENCH_DRIVE_DEVICES: &str = include_str!("../../../tools/bench/drive/devices.toml");

/// The bench with an Omron E5CC on the EL6021 (Goal 17).
pub const BENCH_HEATER_CONFIG: &str = include_str!("../../../tools/bench/heater/bus.toml");
/// A heater's contactor and temperature controller on
/// [`BENCH_HEATER_CONFIG`].
pub const BENCH_HEATER_DEVICES: &str = include_str!("../../../tools/bench/heater/devices.toml");

/// The bench heater's behaviors, as `(owner, text)`.
pub const BENCH_HEATER_BEHAVIORS: [(&str, &str); 1] = [(
    "heater",
    include_str!("../../../tools/bench/heater/behaviors/heater.json"),
)];

/// The bench with an Omega CN16DPT on the EL6021 (Goal 24).
pub const BENCH_OMEGA_CONFIG: &str = include_str!("../../../tools/bench/heater-omega/bus.toml");
/// The bench heater's two devices on [`BENCH_OMEGA_CONFIG`].
pub const BENCH_OMEGA_DEVICES: &str =
    include_str!("../../../tools/bench/heater-omega/devices.toml");

/// The behaviors of the bench heater on the Omega, as `(owner, text)`.
pub const BENCH_OMEGA_BEHAVIORS: [(&str, &str); 1] = [(
    "heater",
    include_str!("../../../tools/bench/heater-omega/behaviors/heater.json"),
)];

/// Software interlocks on the bench (Goal 6 step 6.8): two valves that
/// block each other, and a gate valve on a played gauge and arm switch.
pub const BENCH_INTERLOCK_DEVICES: &str =
    include_str!("../../../tools/bench/interlocks/devices.toml");

/// The bench as a small tool (Goal 4 step 4.11), on [`BENCH_MFC_CONFIG`]:
/// one system, `bench`, with two valves, a gauge, an MFC, and a turbo pump.
pub const BENCH_TOOL_DEVICES: &str = include_str!("../../../tools/bench/small-tool/devices.toml");
/// The bench system's behaviors (Goal 7), as `(owner, text)` like
/// [`DEMO_BEHAVIORS`].
pub const BENCH_BEHAVIORS: [(&str, &str); 1] = [(
    "bench",
    include_str!("../../../tools/bench/small-tool/behaviors/bench.json"),
)];

/// The bench tool's run screen (Goal 10), for `--run-screen`.
pub const BENCH_RUN_SCREEN: &str = include_str!("../../../tools/bench/small-tool/run.json");

/// The bench system's recipes (Goal 9), as `(name, text)`.
pub const BENCH_RECIPES: [(&str, &str); 1] = [(
    "flow_steps",
    include_str!("../../../tools/bench/small-tool/recipes/flow_steps.json"),
)];

/// The demo tool, which runs on the simulator with no other files.
pub const DEMO_BUS: &str = include_str!("../../../tools/rie/bus.toml");
pub const DEMO_DEVICES: &str = include_str!("../../../tools/rie/devices.toml");
pub const DEMO_LAYOUT: &str = include_str!("../../../tools/rie/layout.json");
/// The demo tool's behavior files, as `(owner, text)`: used until a file
/// for that owner exists in the behaviors directory (Goal 7).
pub const DEMO_BEHAVIORS: [(&str, &str); 3] = [
    (
        "tool",
        include_str!("../../../tools/rie/behaviors/tool.json"),
    ),
    (
        "chamber",
        include_str!("../../../tools/rie/behaviors/chamber.json"),
    ),
    (
        "loadlock",
        include_str!("../../../tools/rie/behaviors/loadlock.json"),
    ),
];

/// The demo tool's recipes (Goal 9), as `(name, text)`: written into an
/// empty recipe folder when the demo starts, to be edited like any other.
pub const DEMO_RECIPES: [(&str, &str); 4] = [
    (
        "oxide_etch",
        include_str!("../../../tools/rie/recipes/oxide_etch.json"),
    ),
    (
        "descum",
        include_str!("../../../tools/rie/recipes/descum.json"),
    ),
    (
        "ar_points",
        include_str!("../../../tools/rie/recipes/ar_points.json"),
    ),
    (
        "o2_points",
        include_str!("../../../tools/rie/recipes/o2_points.json"),
    ),
];

/// The demo tool's run screen (Goal 10): used until a `run.json` exists.
pub const DEMO_RUN_SCREEN: &str = include_str!("../../../tools/rie/run.json");

/// The evaporator (Goal 21): a chamber on a cryo pump, a crucible, and a
/// dome, on the simulator.
pub const EVAPORATOR_BUS: &str = include_str!("../../../tools/evaporator/bus.toml");
pub const EVAPORATOR_DEVICES: &str = include_str!("../../../tools/evaporator/devices.toml");
/// Its behavior files, as `(owner, text)` like [`DEMO_BEHAVIORS`].
pub const EVAPORATOR_BEHAVIORS: [(&str, &str); 1] = [(
    "chamber",
    include_str!("../../../tools/evaporator/behaviors/chamber.json"),
)];

/// Simulator inputs, as `(signal, raw)`, that stand the demo chamber
/// pumped down: the chamber at 1 mTorr (3 V), the foreline at 10 mTorr
/// (4 V), and the turbo reporting at speed and not accelerating. With
/// them the turbo is at speed as soon as it starts, and the gate valve
/// may open, so the trips on RF and the gases hold (Goal 11 step 11.4)
/// without pumping down first; and the 1 Torr manometer at 1 mTorr (Goal
/// 13), so the gases' ceiling holds too. For tests; `--sim-force` takes
/// the same.
pub const DEMO_PUMPED: [(&str, i32); 5] = [
    ("ai.ch1.value", 9830),
    ("ai.ch2.value", 13107),
    ("di.ch7", 1),
    ("di.ch8", 0),
    ("ai_ll.ch2.value", 33),
];

/// A test fixture: [`DEMO_BUS`] without its `[[sim.plasma]]` (Goal 20), so
/// that RF needs no strike. For tests that hold the chamber's readings where
/// they want them, and not the chamber.
pub fn demo_bus_without_plasma() -> String {
    let start = DEMO_BUS.find("[[sim.plasma]]").unwrap_or(DEMO_BUS.len());
    let (before, rest) = DEMO_BUS.split_at(start);
    let end = rest.find("[[sim.input]]").unwrap_or(rest.len());
    format!("{before}{}", &rest[end..])
}

/// A test fixture: a Geneva indexer of six pockets that turns both ways
/// (Goal 21), until a tool has one.
pub const GENEVA_BUS: &str = r#"
cycle_ms = 10

[[slave]]
position = 0
type = "EK1100"
name = "coupler"

[[slave]]
position = 1
type = "EL2008"
name = "do"

[[slave]]
position = 2
type = "EL1008"
name = "di"

[[sim.geneva]]
run = "do.ch1"
reverse = "do.ch2"
index_input = "di.ch1"
position_inputs = ["di.ch2", "di.ch3", "di.ch4"]
codes = [1, 2, 3, 4, 5, 6]
turn_ms = 1000
index_deg = 36.0
"#;

/// [`GENEVA_BUS`]'s device.
pub const GENEVA_DEVICES: &str = r#"[[device]]
name = "crucible"
type = "geneva_indexer"
run = "do.ch1"
reverse = "do.ch2"
index_input = "di.ch1"
position_inputs = ["di.ch2", "di.ch3", "di.ch4"]
codes = [1, 2, 3, 4, 5, 6]
step_timeout_ms = 1500
leave_ms = 500
reverse_wait_ms = 200
shortest = true
"#;

/// A test fixture: a chamber on a cryo pump (Goal 21), with nothing else on
/// its bus. The vent, roughing, and high-vacuum valves are `do.ch1` to
/// `do.ch3` and the compressor `do.ch4`, with its contact on `di.ch1`; the
/// chamber's gauge is `ai.ch1`, 1 V a decade from 6 V at 1 Torr, and the
/// pump's sensor `ai.ch2`. It cools in 60 s and warms in 120 s.
pub const CRYO_CHAMBER_BUS: &str = r#"
cycle_ms = 10

[[slave]]
position = 0
type = "EK1100"
name = "coupler"

[[slave]]
position = 1
type = "EL2008"
name = "do"

[[slave]]
position = 2
type = "EL1008"
name = "di"

[[slave]]
position = 3
type = "EL3064"
name = "ai"

[[sim.chamber]]
gauge = "ai.ch1.value"
volts_per_decade = 1.0
offset_v = 6.0
volume_l = 100.0
atmosphere = 760.0
leak = 1e-4

[sim.chamber.vent]
valve = "do.ch1"
conductance = 5.0

[sim.chamber.rough]
valve = "do.ch2"
conductance = 20.0

[sim.chamber.foreline]
volume_l = 5.0
pump_speed = 10.0
pump_base = 1e-3

[sim.chamber.cryo]
compressor = "do.ch4"
temperature = "ai.ch2.value"
running_input = "di.ch1"
curve = "DT-500DRC-E1"
valve = "do.ch3"
speed = 1500.0
cold_k = 15.0
warm_k = 290.0
cooldown_s = 60.0
warmup_s = 120.0
pumps_below_k = 20.0
"#;

/// A test fixture, not a demo: the demo tool as it was before Goal 9, with
/// its gases in a second system, `gasbox` (D102). For tests about two
/// systems; it runs on [`DEMO_BUS`]. The applications never load it.
pub const TWO_SYSTEM_DEVICES: &str = include_str!("../../../tools/test-two-systems/devices.toml");
pub const TWO_SYSTEM_LAYOUT: &str = include_str!("../../../tools/test-two-systems/layout.json");
/// The fixture's behavior files, as `(owner, text)` like [`DEMO_BEHAVIORS`].
pub const TWO_SYSTEM_BEHAVIORS: [(&str, &str); 3] = [
    (
        "tool",
        include_str!("../../../tools/test-two-systems/behaviors/tool.json"),
    ),
    (
        "chamber",
        include_str!("../../../tools/test-two-systems/behaviors/chamber.json"),
    ),
    (
        "gasbox",
        include_str!("../../../tools/test-two-systems/behaviors/gasbox.json"),
    ),
];
