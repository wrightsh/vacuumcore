<!-- Built by `cargo xtask device-docs`. Do not edit it. -->

# Device documents

How each kind of device works, how it is meant to work, and what it takes for granted.
They describe equipment protection and process correctness, not safety functions.

| Kind | In a device file | What it is |
| --- | --- | --- |
| [Two-position device](two_position.md) | `two_position` | Something that is at one of two ends, moved by one digital output, with a position input or a travel time at each end. |
| [Valve](valve.md) | `valve` | A valve that is open or closed, moved by one digital output, with a position switch or a travel time at each end. |
| [Gauge](gauge.md) | `gauge` | A pressure gauge with one analog output. |
| [Mass flow controller (MFC)](mfc.md) | `mfc` | A mass flow controller with an analog setpoint and an analog flow readback. |
| [Turbo pump](turbo_pump.md) | `turbo_pump` | A turbo pump run by its own controller: one digital output starts and stops it, one digital input says that it is at speed, and a second, which may be left out, that it is accelerating. |
| [RF generator](rf_generator.md) | `rf_generator` | An RF generator with an analog interface: a digital output switches RF on, an analog output gives the power setpoint, and two analog inputs read forward and reflected power. |
| [Throttle valve](throttle_valve.md) | `throttle_valve` | A throttle valve that holds a pressure with its own control loop, from a transducer wired to it. |
| [Temperature controller](temperature_controller.md) | `temperature_controller` | A temperature controller that closes its own loop, such as one on a serial line. |
| [Contactor](contactor.md) | `contactor` | A contactor that switches power, such as a heater's: one digital output closes it, and an auxiliary contact, which may be left out, says whether it is closed. |
| [RF match](rf_match.md) | `rf_match` | An RF matching network that tunes by itself, from its own magnitude and phase detector. |
| [Cryo pump](cryo_pump.md) | `cryo_pump` | A cryo pump: one digital output runs its helium compressor, and one analog input reads the temperature of its cold head, in kelvin or as the volts of a sensor whose curve is in the catalogue. |
| [Geneva indexer](geneva_indexer.md) | `geneva_indexer` | A turntable of pockets, such as the crucible of an e-beam evaporator, turned by a Geneva mechanism: each turn of the motor's drive moves it on by one pocket and holds it there. |
| [Rotation drive](rotation_drive.md) | `rotation_drive` | Something that turns at a speed and has a sensor that is on once a turn, such as the substrate dome of an evaporator. |

## Tools

The devices of each tool folder in the repository, with their settings, signals, and
interlocks, and the behaviors that use them.

| Tool | Folder | Devices |
| --- | --- | --- |
| [Bench](../tools/bench.md) | [tools/bench](../../tools/bench) | 1 |
| [Bench: throttle valve](../tools/bench-apc.md) | [tools/bench/apc](../../tools/bench/apc) | 1 |
| [Bench: cryo pump](../tools/bench-cryo.md) | [tools/bench/cryo](../../tools/bench/cryo) | 1 |
| [Bench: rotation drive](../tools/bench-drive.md) | [tools/bench/drive](../../tools/bench/drive) | 1 |
| [Bench: evaporator devices](../tools/bench-evaporator.md) | [tools/bench/evaporator](../../tools/bench/evaporator) | 3 |
| [Bench: gauge](../tools/bench-gauge.md) | [tools/bench/gauge](../../tools/bench/gauge) | 1 |
| [Bench: Geneva indexer](../tools/bench-geneva.md) | [tools/bench/geneva](../../tools/bench/geneva) | 1 |
| [Bench: heater](../tools/bench-heater.md) | [tools/bench/heater](../../tools/bench/heater) | 2 |
| [Bench: heater on an Omega](../tools/bench-heater-omega.md) | [tools/bench/heater-omega](../../tools/bench/heater-omega) | 2 |
| [Bench: interlocks](../tools/bench-interlocks.md) | [tools/bench/interlocks](../../tools/bench/interlocks) | 4 |
| [Bench: RF match](../tools/bench-match.md) | [tools/bench/match](../../tools/bench/match) | 1 |
| [Bench: MFC](../tools/bench-mfc.md) | [tools/bench/mfc](../../tools/bench/mfc) | 1 |
| [Bench: RF generator](../tools/bench-rf.md) | [tools/bench/rf](../../tools/bench/rf) | 1 |
| [Bench as a small tool](../tools/bench-small-tool.md) | [tools/bench/small-tool](../../tools/bench/small-tool) | 5 |
| [Bench: trials by hand](../tools/bench-trials.md) | [tools/bench/trials](../../tools/bench/trials) | 2 |
| [Bench: turbo pump](../tools/bench-turbo.md) | [tools/bench/turbo](../../tools/bench/turbo) | 1 |
| [Evaporator (demo)](../tools/evaporator.md) | [tools/evaporator](../../tools/evaporator) | 13 |
| [RIE (demo)](../tools/rie.md) | [tools/rie](../../tools/rie) | 19 |
| [Two systems (test)](../tools/test-two-systems.md) | [tools/test-two-systems](../../tools/test-two-systems) | 13 |
