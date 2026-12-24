<!-- Built by `cargo xtask device-docs` from the files of tools/bench/mfc. Do not edit it: change those and build again. -->

# Bench: MFC

|  |  |
| --- | --- |
| Name | `bench-mfc` |
| Bus file | [tools/bench/mfc/bus.toml](../../tools/bench/mfc/bus.toml) |
| Device file | [tools/bench/mfc/devices.toml](../../tools/bench/mfc/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.16.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`mfc1`](#mfc1) | [Mass flow controller (MFC)](../devices/mfc.md) |  |

### `mfc1`

[Mass flow controller (MFC)](../devices/mfc.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `setpoint` | analog output | `ao.flow` | EL4002 at position 4, `ch1.value` | 0 to 500 sccm for raw 0 to 32767 |
| `flow` | analog input | `ai.flow` | EL3062 at position 3, `ch1.value` | 0 to 500 sccm for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `full_scale` | 500 |
| `tolerance_pct` | 2 |
| `settle_ms` | 200 |
| `settle_timeout_ms` | 3000 |
| `deviation_ms` | 1000 |
| `on_fault` | `"zero"` |
| `unit` | `"sccm"` (default) |

`mfc.set_flow` takes 0 to 500 sccm.
